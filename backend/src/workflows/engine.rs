use chrono::Utc;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::models::{Lead, Ts};
use crate::state::AppState;
use super::graph::{Action, Graph, Node, Reply};

#[derive(FromRow)]
struct Due {
    id: Uuid,
    segment_id: Uuid,
    project_id: Uuid,
    org_id: Uuid,
    node_id: String,
    status: String,
    lead_id: Uuid,
    graph: Value,
    started_at: Ts,
    due_at: Ts,
    reply: Option<String>,
    timezone: String,
}

const DUE_SELECT: &str = "select e.id,w.segment_id,s.project_id,p.org_id,e.node_id,e.status,e.lead_id,e.graph,
      e.created_at as started_at,e.reply,e.due_at,coalesce(ps.timezone,'UTC') as timezone
    from campaign_workflow_enrollments e join campaign_workflows w on w.id=e.workflow_id
    join segments s on s.id=w.segment_id join projects p on p.id=s.project_id
    left join project_settings ps on ps.project_id=p.id";

pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(30));
        loop {
            tick.tick().await;
            if let Err(error) = process(&state, None, Utc::now()).await {
                tracing::warn!(%error, "campaign workflow worker");
            }
        }
    });
}

pub async fn process(state: &AppState, segment: Option<Uuid>, at: Ts) -> AppResult<usize> {
    let mut processed = 0;
    for _ in 0..50 {
        if !tick(state, segment, at).await? { break; }
        processed += 1;
    }
    Ok(processed)
}

async fn tick(state: &AppState, segment: Option<Uuid>, at: Ts) -> AppResult<bool> {
    let mut tx = state.db.begin().await?;
    let due: Option<Due> = sqlx::query_as(&format!("{DUE_SELECT}
        where not w.paused and s.archived_at is null and ($1::uuid is null or s.id=$1)
          and e.due_at <= $2 and (e.status='running' or (e.status='waiting_for_email' and (exists(
             select 1 from campaign_workflow_events v left join email_messages m on m.id=v.email_id
             where v.enrollment_id=e.id and v.node_id=e.node_id and v.outcome='draft'
               and (m.id is null or m.status in ('sent','failed','cancelled'))) or exists(
             select 1 from email_messages m where m.lead_id=e.lead_id and m.direction='inbound' and m.created_at>=e.created_at
               and (m.classification is distinct from 'ooo' or not exists(
                 select 1 from campaign_workflow_events v where v.enrollment_id=e.id and v.outcome='waiting' and v.created_at>=m.created_at))))))
        order by e.due_at,e.id for update of e skip locked limit 1"))
        .bind(segment).bind(at).fetch_optional(&mut *tx).await?;
    let Some(due) = due else { return Ok(false); };
    let graph: Graph = serde_json::from_value(due.graph.clone()).map_err(anyhow::Error::from)?;
    let node = graph.node(&due.node_id).ok_or(AppError::NotFound)?;
    let lead: Lead = sqlx::query_as("select * from leads where id=$1 and project_id=$2").bind(due.lead_id)
        .bind(due.project_id).fetch_one(&mut *tx).await?;
    let webhook = execute(state.cfg.sending_enabled, &mut tx, &due, &graph, node, &lead, at).await?;
    tx.commit().await?;
    if webhook {
        let step = json!({"campaign_id":due.segment_id,"enrollment_id":due.id,"step_id":node.id,
            "title":node.title,"day":node.day,"processed_at":at});
        crate::hooks::send_lead_event(state, due.project_id, "workflow.step", &lead, Some(("workflow",step))).await;
    }
    Ok(true)
}

fn replace_variables(text: &str, lead: &Lead) -> String {
    // Values are consumed once; a literal token inside a lead's name cannot expand again.
    let mut result = String::new();
    let mut cursor = text;
    while let Some((before, after)) = cursor.split_once("{{") {
        result.push_str(before);
        let Some((key, rest)) = after.split_once("}}") else {
            result.push_str("{{");
            result.push_str(after);
            return result;
        };
        match key {
            "first_name" => result.push_str(&lead.first_name),
            "full_name" => result.push_str(&lead.full_name),
            "company" => result.push_str(&lead.company_name),
            "job_title" => result.push_str(&lead.title),
            _ => { result.push_str("{{"); result.push_str(key); result.push_str("}}"); }
        }
        cursor = rest;
    }
    result.push_str(cursor);
    result
}

async fn execute(
    sending_enabled: bool, tx: &mut PgConnection, due: &Due, graph: &Graph, node: &Node, lead: &Lead, at: Ts,
) -> AppResult<bool> {
    if due.status == "waiting_for_email" {
        let status: String = sqlx::query_scalar("select coalesce(m.status,'cancelled') from campaign_workflow_events v
            left join email_messages m on m.id=v.email_id
            where v.enrollment_id=$1 and v.node_id=$2 and v.outcome='draft' order by v.created_at desc limit 1")
            .bind(due.id).bind(&node.id).fetch_one(&mut *tx).await?;
        if status != "sent" {
            if reply(tx, due).await? != Reply::NoReply {
                route_reply(tx, due, graph, node, at).await?;
            } else {
                record(tx, due.id, node, &status, json!({}), None, at).await?;
                stop(tx, due.id, at).await?;
            }
            return Ok(false);
        }
        record(tx, due.id, node, "sent", json!({}), None, at).await?;
        advance(tx, due, graph, node, None, at, at).await?;
        return Ok(false);
    }
    let suppressed = blocked(tx, due, lead).await?;
    if suppressed && !matches!(node.action, Action::Condition | Action::End) {
        record(tx, due.id, node, "suppressed", json!({}), None, at).await?;
        stop(tx, due.id, at).await?;
        return Ok(false);
    }
    let mut next_at = at;
    let mut branch = None;
    let mut webhook = false;
    let mut detail = json!({});
    let mut outcome = "completed";
    match &node.action {
        Action::Email { subject, body, follow_up, reviewer_id } => {
            if reply(tx, due).await? != Reply::NoReply {
                route_reply(tx, due, graph, node, at).await?;
                return Ok(false);
            }
            if lead.email.is_none() || channel_denied(tx, lead.id, "email").await? {
                let reason = if lead.email.is_none() { "no_email" } else { "channel_denied" };
                record(tx, due.id, node, reason, json!({}), None, at).await?;
                advance(tx, due, graph, node, None, at, at).await?;
                return Ok(false);
            }
            let previous: Option<(String, String, i32)> = sqlx::query_as(
                "select message_id,subject,step from email_messages where workflow_enrollment_id=$1 and direction='outbound'
                 and status='sent' and message_id is not null order by sent_at desc, id desc limit 1"
            ).bind(due.id).fetch_optional(&mut *tx).await?;
            let (kind, parent, subject, step) = match (*follow_up, previous) {
                (true, Some((parent, subject, step))) => ("follow_up", Some(parent), subject, step + 1),
                (true, None) => {
                    record(tx, due.id, node, "missing_thread", json!({}), None, at).await?;
                    stop(tx, due.id, at).await?;
                    return Ok(false);
                }
                (false, _) => ("initial", None, replace_variables(subject, lead).replace(['\r','\n'], " "), 0),
            };
            let email: Uuid = sqlx::query_scalar(
                "insert into email_messages(project_id,lead_id,segment_id,direction,kind,step,subject,body,status,in_reply_to,to_email,language,
                     workflow_enrollment_id,workflow_reviewer_id)
                 values($1,$2,$3,'outbound',$4,$5,$6,$7,'draft',$8,$9,$10,$11,$12) returning id"
            ).bind(due.project_id).bind(lead.id).bind(due.segment_id).bind(kind).bind(step).bind(subject)
                .bind(replace_variables(body, lead)).bind(parent).bind(&lead.email).bind(&lead.language).bind(due.id).bind(reviewer_id)
                .fetch_one(&mut *tx).await?;
            record(tx, due.id, node, "draft", json!({}), Some(email), at).await?;
            sqlx::query("update campaign_workflow_enrollments set status='waiting_for_email',updated_at=$2 where id=$1")
                .bind(due.id).bind(at).execute(tx).await?;
            return Ok(false);
        }
        Action::LinkedinConnect { body } | Action::LinkedinMessage { body } | Action::Call { body } | Action::Manual { body } => {
            let channel = match node.action {
                Action::LinkedinConnect { .. } | Action::LinkedinMessage { .. } => Some("linkedin"),
                Action::Call { .. } => Some("phone"),
                _ => None,
            };
            if let Some(channel) = channel {
                if reply(tx, due).await? != Reply::NoReply {
                    route_reply(tx, due, graph, node, at).await?;
                    return Ok(false);
                }
                if channel_denied(tx, lead.id, channel).await? {
                    record(tx, due.id, node, "channel_denied", json!({}), None, at).await?;
                    advance(tx, due, graph, node, None, at, at).await?;
                    return Ok(false);
                }
            }
            sqlx::query("insert into campaign_workflow_tasks(enrollment_id,node_id,kind,title,body,due_at)
                values($1,$2,$3,$4,$5,$6) on conflict do nothing")
                .bind(due.id).bind(&node.id).bind(node.action.kind()).bind(&node.title).bind(replace_variables(body,lead))
                .bind(due.due_at).execute(&mut *tx).await?;
            sqlx::query("update campaign_workflow_enrollments set status='waiting_for_task',updated_at=$2 where id=$1")
                .bind(due.id).bind(at).execute(&mut *tx).await?;
            record(tx, due.id, node, "task_created", json!({}), None, at).await?;
            return Ok(false);
        }
        Action::Wait { days } => {
            next_at = super::day_at(at, *days + 1, &due.timezone);
            sqlx::query("update campaign_workflow_enrollments set reply=null where id=$1 and reply='out_of_office'")
                .bind(due.id).execute(&mut *tx).await?;
            outcome = "waiting";
        }
        Action::Condition => {
            let found = reply(tx, due).await?;
            if found == Reply::NeedsReview {
                sqlx::query("insert into campaign_workflow_tasks(enrollment_id,node_id,kind,title,body,due_at)
                    values($1,$2,'manual',$3,'Antwort prüfen und Ergebnis auswählen.', $4) on conflict do nothing")
                    .bind(due.id).bind(&node.id).bind(&node.title).bind(at).execute(&mut *tx).await?;
                sqlx::query("update campaign_workflow_enrollments set status='waiting_for_task',updated_at=$2 where id=$1")
                    .bind(due.id).bind(at).execute(&mut *tx).await?;
                record(tx, due.id, node, "task_created", json!({}), None, at).await?;
                return Ok(false);
            }
            outcome = found.code();
            branch = Some(found);
        }
        Action::LeadStatus { status } => {
            if matches!(status.as_str(), "do_not_contact" | "unsubscribed" | "bounced") {
                crate::mail::end_sequence(tx, lead.id, "Workflow contact restriction").await?;
            }
            sqlx::query("update leads set status=$2 where id=$1 and status not in ('do_not_contact','unsubscribed','bounced')")
                .bind(lead.id).bind(status).execute(&mut *tx).await?;
        }
        Action::AddToList { list_id } => {
            let changed = sqlx::query("insert into crm_lead_list_members(list_id,lead_id)
                select id,$2 from crm_lead_lists where id=$1 and project_id=$3 on conflict do nothing")
                .bind(list_id).bind(lead.id).bind(due.project_id).execute(&mut *tx).await?;
            if changed.rows_affected()==0 { outcome = "already_added_or_unavailable"; }
        }
        Action::Deal { stage_id } => {
            crate::deals::ensure_stages_in(tx, due.org_id).await?;
            let created: Option<Uuid> = sqlx::query_scalar(
                "insert into deals(org_id,project_id,lead_id,stage_id,status,currency,owner_id,notes)
                 select $1,$2,$3,s.id,'open',o.currency,$4,'Campaign workflow' from deal_stages s join organizations o on o.id=s.org_id
                 where s.org_id=$1 and s.kind='open' and (($5::uuid is not null and s.id=$5) or ($5 is null and s.pipeline_id is null))
                 order by (s.auto is not distinct from 'hot') desc,s.position limit 1 on conflict (lead_id) where status='open' do nothing returning id"
            ).bind(due.org_id).bind(due.project_id).bind(lead.id).bind(lead.owner_id).bind(stage_id).fetch_optional(&mut *tx).await?;
            if let Some(deal) = created {
                detail = json!({"deal_id":deal});
                outcome = "deal_created";
            } else if let Some(stage) = stage_id {
                let moved: Option<Uuid> = sqlx::query_scalar("update deals d set stage_id=s.id,stage_changed_at=$4
                     from deal_stages s where d.org_id=$1 and d.lead_id=$2 and d.status='open' and s.org_id=$1
                       and s.id=$3 and s.kind='open' and d.stage_id<>s.id returning d.id")
                    .bind(due.org_id).bind(lead.id).bind(stage).bind(at).fetch_optional(&mut *tx).await?;
                if let Some(deal) = moved {
                    detail = json!({"deal_id":deal});
                    outcome = "deal_moved";
                } else {
                    outcome = "existing_deal_or_missing_stage";
                }
            } else {
                outcome = "existing_deal_or_missing_stage";
            }
        }
        Action::Webhook => {
            webhook = sending_enabled;
            outcome = if webhook { "webhook_queued" } else { "webhook_simulated" };
        }
        Action::End => {}
    }
    record(tx, due.id, node, outcome, detail, None, at).await?;
    advance(tx, due, graph, node, branch, at, next_at).await?;
    Ok(webhook)
}

async fn channel_denied(tx: &mut PgConnection, lead: Uuid, channel: &str) -> AppResult<bool> {
    Ok(sqlx::query_scalar(
        "select exists(select 1 from crm_lead_profiles where lead_id=$1 and contact_channels->$2->>'allowed'='false')"
    ).bind(lead).bind(channel).fetch_one(tx).await?)
}

async fn route_reply(tx: &mut PgConnection, due: &Due, graph: &Graph, node: &Node, at: Ts) -> AppResult<()> {
    record(tx, due.id, node, "reply_detected", json!({}), None, at).await?;
    sqlx::query("update email_messages set status='cancelled',error='Reply received' where workflow_enrollment_id=$1
        and status in ('draft','approved','scheduled')")
        .bind(due.id).execute(&mut *tx).await?;
    if let Some(decision) = graph.next_condition(&node.id) {
        set_position(tx, due.id, Some(decision), at, at).await
    } else {
        stop(tx, due.id, at).await
    }
}

async fn blocked(tx: &mut PgConnection, due: &Due, lead: &Lead) -> AppResult<bool> {
    if matches!(lead.status.as_str(), "bounced" | "unsubscribed" | "do_not_contact") { return Ok(true); }
    let listed = crate::routes::suppression_lists::listed("$1", "$2", "$3", "$4");
    let query = format!("select exists(select 1 from suppressions where org_id=$1
        and value in (lower($3::text),lower(split_part($3::text,'@',2)),lower($4::text)))
        or {listed}");
    Ok(sqlx::query_scalar(&query).bind(due.org_id).bind(due.project_id).bind(&lead.email).bind(&lead.company_domain)
        .fetch_one(tx).await?)
}

async fn reply(tx: &mut PgConnection, due: &Due) -> AppResult<Reply> {
    let latest: Option<String> = sqlx::query_scalar(
        "select coalesce(m.classification,'needs_review') from email_messages m
         where m.lead_id=$1 and m.direction='inbound' and m.created_at >= $2
           and (m.classification is distinct from 'ooo' or not exists(
             select 1 from campaign_workflow_events e where e.enrollment_id=$3 and e.outcome='waiting' and e.created_at>=m.created_at))
         order by m.created_at desc limit 1"
    ).bind(due.lead_id).bind(due.started_at).bind(due.id).fetch_optional(tx).await?;
    let manual = due.reply.as_deref().and_then(Reply::classify);
    Ok(match (latest.as_deref().and_then(Reply::classify), manual) {
        (Some(Reply::NeedsReview), Some(answer)) => answer,
        (Some(answer), _) | (_, Some(answer)) => answer,
        _ => Reply::NoReply,
    })
}

async fn advance(tx: &mut PgConnection, due: &Due, graph: &Graph, node: &Node, branch: Option<Reply>, at: Ts, earliest: Ts) -> AppResult<()> {
    let next = graph.next(&node.id, branch);
    let next_at = next.map(|n| super::day_at(due.started_at, n.day, &due.timezone).max(earliest)).unwrap_or(at);
    set_position(tx, due.id, next, next_at, at).await
}

async fn set_position(tx: &mut PgConnection, id: Uuid, next: Option<&Node>, at: Ts, updated: Ts) -> AppResult<()> {
    sqlx::query("update campaign_workflow_enrollments set node_id=coalesce($2,node_id),
        status=case when $2::text is null then 'finished' else 'running' end,due_at=$3,updated_at=$4 where id=$1")
        .bind(id).bind(next.map(|n| &n.id)).bind(at).bind(updated).execute(tx).await?;
    Ok(())
}

async fn stop(tx: &mut PgConnection, id: Uuid, at: Ts) -> AppResult<()> {
    sqlx::query("update campaign_workflow_enrollments set status='stopped',updated_at=$2 where id=$1").bind(id).bind(at)
        .execute(&mut *tx).await?;
    sqlx::query("update email_messages set status='cancelled',error='Workflow stopped' where workflow_enrollment_id=$1
        and status in ('draft','approved','scheduled')").bind(id).execute(tx).await?;
    Ok(())
}

async fn record(tx: &mut PgConnection, id: Uuid, node: &Node, outcome: &str, detail: Value, email: Option<Uuid>, at: Ts) -> AppResult<()> {
    sqlx::query("insert into campaign_workflow_events(enrollment_id,node_id,kind,outcome,detail,email_id,created_at)
        values($1,$2,$3,$4,$5,$6,$7)").bind(id).bind(&node.id).bind(node.action.kind()).bind(outcome).bind(detail)
        .bind(email).bind(at).execute(tx).await?;
    Ok(())
}

#[derive(Deserialize)]
pub struct Completion {
    pub outcome: String,
    #[serde(default)]
    pub note: String,
}

pub async fn complete(state: &AppState, org: Uuid, user: Uuid, task: Uuid, data: Completion, at: Ts) -> AppResult<()> {
    let allowed = ["done","skipped","connected","unreachable","positive","negative","out_of_office","appointment","no_reply"];
    crate::routes::util_input::one_of("outcome",&data.outcome,&allowed)?;
    let note = crate::routes::util_input::notes(Some(data.note.trim()))?.unwrap_or_default();
    let mut tx = state.db.begin().await?;
    let due: Due = sqlx::query_as(&format!("{DUE_SELECT} join campaign_workflow_tasks t on t.enrollment_id=e.id
        where t.id=$1 and p.org_id=$2 and e.node_id=t.node_id and e.status='waiting_for_task'
          and t.completed_at is null and not w.paused and s.archived_at is null for update of e,t"))
        .bind(task).bind(org).fetch_optional(&mut *tx).await?.ok_or(AppError::NotFound)?;
    let graph: Graph = serde_json::from_value(due.graph.clone()).map_err(anyhow::Error::from)?;
    let node = graph.node(&due.node_id).ok_or(AppError::NotFound)?;
    let choice = Reply::classify(if data.outcome == "appointment" { "meeting_booked" } else { &data.outcome });
    if matches!(node.action, Action::Condition) && choice.is_none() {
        return Err(AppError::BadRequest("Classify the reply before completing the decision step.".into()));
    }
    sqlx::query("update campaign_workflow_tasks set completed_at=$2,completed_by=$3,outcome=$4,note=$5 where id=$1")
        .bind(task).bind(at).bind(user).bind(&data.outcome).bind(&note).execute(&mut *tx).await?;
    if let Some(reply) = choice {
        sqlx::query("update campaign_workflow_enrollments set reply=$2 where id=$1")
            .bind(due.id).bind(reply.code()).execute(&mut *tx).await?;
    }
    record(&mut tx, due.id, node, &data.outcome, json!({"note":note}), None, at).await?;
    let branch = if matches!(node.action, Action::Condition) { choice } else { None };
    advance(&mut tx, &due, &graph, node, branch, at, at).await?;
    tx.commit().await?;
    Ok(())
}
