use std::sync::Arc;

use chrono::{Duration, Utc};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::config::Config;
use crate::routes::workflows::{ReportQuery, build_report};
use crate::state::AppState;

use super::{engine, graph, *};

#[test]
fn stays_at_the_same_local_time_across_summer_time() {
    let start = "2026-03-28T08:00:00Z".parse::<DateTime<Utc>>().unwrap();
    assert_eq!(day_at(start, 2, "Europe/Berlin").to_rfc3339(), "2026-03-29T07:00:00+00:00");
}

#[sqlx::test]
#[ignore = "requires local Postgres"]
async fn example_routes_replies_and_reports_manual_results(db: PgPool) {
    let org: Uuid = sqlx::query_scalar("insert into organizations(name,referral_code) values('Workflow Test','workflow') returning id")
        .fetch_one(&db).await.unwrap();
    let user: Uuid = sqlx::query_scalar("insert into users(email,password_hash) values('user@example.test','test') returning id")
        .fetch_one(&db).await.unwrap();
    let project: Uuid = sqlx::query_scalar("insert into projects(org_id,name) values($1,'CRM test') returning id")
        .bind(org).fetch_one(&db).await.unwrap();
    sqlx::query("insert into project_settings(project_id,timezone) values($1,'Europe/Berlin')")
        .bind(project).execute(&db).await.unwrap();
    let segment: Uuid = sqlx::query_scalar("insert into segments(project_id,name) values($1,'Sample') returning id")
        .bind(project).fetch_one(&db).await.unwrap();
    let mut ids = Vec::new();
    for name in ["Positive", "Negative", "Away", "Silent", "Review"] {
        let lead: Uuid = sqlx::query_scalar("insert into leads(project_id,segment_id,first_name,full_name,email,company_name)
             values($1,$2,$3,$3,$4,'Example') returning id")
            .bind(project).bind(segment).bind(name).bind(format!("{name}@example.test"))
            .fetch_one(&db).await.unwrap();
        ids.push(lead);
    }

    let state = AppState { db: db.clone(), cfg: Arc::new(Config::test()), events: tokio::sync::broadcast::channel(16).0,
        rate_limits: Default::default() };
    let start = Utc::now() - Duration::days(18);
    let day = |day| day_at(start, day, "Europe/Berlin");
    let pipeline = crate::deals::add_pipeline(&db, org, "New business").await.unwrap();
    let stage = crate::deals::stages(&db, org).await.unwrap().into_iter()
        .find(|stage| stage.pipeline_id==Some(pipeline.id) && stage.kind=="open").unwrap();
    let mut example: Graph = serde_json::from_str(graph::EXAMPLE).unwrap();
    for node in &mut example.nodes {
        match &mut node.action {
            Action::Email { reviewer_id, .. } if node.id == "first-email" => *reviewer_id = Some(user),
            Action::Deal { stage_id } => *stage_id = Some(stage.id),
            _ => {}
        }
    }
    sqlx::query("insert into memberships(org_id,user_id,role) values($1,$2,'owner')")
        .bind(org).bind(user).execute(&db).await.unwrap();
    let loaded = save(&db, org, segment, None, example).await.unwrap();
    assert!(loaded.paused);
    assert_eq!(enroll(&db, org, segment, &ids, None, start).await.unwrap(), 5);
    assert_eq!(enroll(&db, org, segment, &ids, None, start).await.unwrap(), 0);
    assert_eq!(engine::process(&state, Some(segment), day(1)).await.unwrap(), 0);
    pause(&db, org, segment, false).await.unwrap();
    assert_eq!(engine::process(&state, Some(segment), day(1)).await.unwrap(), 5);
    let initial: Vec<(Uuid,String,String)> = sqlx::query_as(
        "select lead_id,status,body from email_messages where workflow_enrollment_id is not null")
        .fetch_all(&db).await.unwrap();
    assert_eq!(initial.len(),5);
    assert!(initial.iter().all(|(_,status,body)| status=="draft" && !body.contains("{{")));
    let approved: Uuid = sqlx::query_scalar("select id from email_messages where lead_id=$1")
        .bind(ids[0]).fetch_one(&db).await.unwrap();
    let approve = || crate::routes::emails::UpdateBody { status: Some("approved".into()), ..Default::default() };
    assert!(matches!(crate::routes::emails::update_one_as(&db,org,None,approved,approve()).await, Err(AppError::Forbidden(_))));
    assert!(crate::routes::emails::update_one_as(&db,org,Some(user),approved,approve()).await.is_ok());
    crate::routes::emails::update_one_as(&db,org,Some(user),approved,crate::routes::emails::UpdateBody {
        subject: Some("A revised subject".into()), ..Default::default()
    }).await.unwrap();
    let draft: String = sqlx::query_scalar("select status from email_messages where id=$1")
        .bind(approved).fetch_one(&db).await.unwrap();
    assert_eq!(draft,"draft");

    // Stub the mail worker in the disposable database. No mailbox, connection or contact is involved.
    let mark_sent = |day, kind: &'static str| {
        let db = db.clone();
        async move {
            sqlx::query("update email_messages set status='sent',message_id=id::text,sent_at=$1,cost_micros=100000
                 where workflow_enrollment_id is not null and status='draft' and kind=$2")
                .bind(day).bind(kind).execute(&db).await.unwrap().rows_affected()
        }
    };
    assert_eq!(mark_sent(day(1),"initial").await,5);
    engine::process(&state, Some(segment), day(3)).await.unwrap();
    let pending = tasks(&db, org, None, Some(user)).await.unwrap();
    assert_eq!(pending.len(),5);
    for task in pending {
        let completion = engine::Completion {
            outcome: if task.lead_id == ids[0] {"connected"} else {"done"}.into(),
            note: "Synthetic result".into()
        };
        assert_eq!(task.kind,"linkedin_connect");
        engine::complete(&state, org, user, task.id, completion, day(3)).await.unwrap();
    }
    assert!(tasks(&db, org, None, Some(user)).await.unwrap().is_empty());

    for (lead, answer) in [(ids[0],"hot"),(ids[1],"not_interested"),(ids[2],"ooo"),(ids[4],"question")] {
        sqlx::query("insert into email_messages(project_id,segment_id,lead_id,direction,kind,status,classification,in_reply_to,created_at)
            select project_id,segment_id,lead_id,'inbound','inbound','received',$2,message_id,$3
            from email_messages where lead_id=$1 and direction='outbound'")
            .bind(lead).bind(answer).bind(day(5)).execute(&db).await.unwrap();
    }
    engine::process(&state, Some(segment), day(6)).await.unwrap();
    let deal: Uuid = sqlx::query_scalar("select id from deals where lead_id=$1")
        .bind(ids[0]).fetch_one(&db).await.unwrap();
    let stored_stage: Uuid = sqlx::query_scalar("select stage_id from deals where id=$1")
        .bind(deal).fetch_one(&db).await.unwrap();
    assert_eq!(stored_stage,stage.id);
    let default = crate::deals::board_for(&db,org,None,crate::ownership::OwnerFilter::Everyone,None).await.unwrap();
    let custom = crate::deals::board_for(&db,org,None,crate::ownership::OwnerFilter::Everyone,Some(pipeline.id)).await.unwrap();
    assert!(default.deals.is_empty());
    assert_eq!(custom.deals[0].id,deal);
    let waiting_until: Ts = sqlx::query_scalar("select due_at from campaign_workflow_enrollments where lead_id=$1")
        .bind(ids[2]).fetch_one(&db).await.unwrap();
    assert_eq!(waiting_until.timestamp(),day(9).timestamp());
    let review = tasks(&db, org, None, Some(user)).await.unwrap();
    assert_eq!(review.len(),1);
    assert_eq!(review[0].lead_id,ids[4]);
    engine::complete(&state, org, user, review[0].id, engine::Completion { outcome:"negative".into(), note:String::new() },
        day(6)).await.unwrap();
    engine::process(&state, Some(segment), day(7)).await.unwrap();
    assert_eq!(mark_sent(day(7),"follow_up").await,1);
    engine::process(&state, Some(segment), day(9)).await.unwrap();
    assert_eq!(mark_sent(day(9),"follow_up").await,1);
    let threads: i64 = sqlx::query_scalar("select count(*) from email_messages f
        join email_messages i on i.message_id=f.in_reply_to and i.subject=f.subject and i.lead_id=f.lead_id
        where f.kind='follow_up' and f.workflow_enrollment_id=i.workflow_enrollment_id")
        .fetch_one(&db).await.unwrap();
    assert_eq!(threads,2);

    engine::process(&state, Some(segment), day(10)).await.unwrap();
    let calls = tasks(&db, org, None, Some(user)).await.unwrap();
    assert_eq!(calls.len(),2);
    for task in calls {
        assert_eq!(task.kind,"call");
        engine::complete(&state, org, user, task.id, engine::Completion {
            outcome: if task.lead_id == ids[3] {"appointment"} else {"unreachable"}.into(), note:String::new()
        }, day(10)).await.unwrap();
    }
    engine::process(&state, Some(segment), day(14)).await.unwrap();
    sqlx::query("update deals set status='won',value_cents=45000 where id=$1")
        .bind(deal).execute(&db).await.unwrap();
    let report = build_report(&state, org, segment, ReportQuery::default()).await.unwrap();
    assert_eq!(report["population"], json!({"leads":5,"finished":5,"stopped":0,"active":0,"positive":2,"negative":2}));
    assert_eq!(report["task_metrics"],json!({"linkedin_attempts":5,"linkedin_connected":1,"calls":2,"calls_connected":1,"appointments":1}));
    assert_eq!(report["sales"][0]["won_cents"],45000);
    assert_eq!(report["sales"][0]["deals"],1);
    let first = report["email_metrics"].as_array().unwrap().iter().find(|row| row["node"]=="first-email").unwrap();
    assert_eq!(first["sent"],5);
    assert_eq!(first["reply_count"],3);
    assert_eq!(first["delivered_estimated"],5);
    assert_eq!(first["spend_micros"],500000);
    let metric = serde_json::from_value(json!({"metric":"replied","node_id":"first-email"})).unwrap();
    assert_eq!(build_report(&state, org, segment, metric).await.unwrap()["total"],3);
    assert!(build_report(&state, Uuid::new_v4(), segment, ReportQuery::default()).await.is_err());
}
