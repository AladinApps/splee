use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth::{ApiKeyAuth, Auth};
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::workflows::{self, engine, graph};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/workflows/scheduled", get(scheduled))
        .route("/segments/{id}/workflow", get(get_workflow).put(save))
        .route("/segments/{id}/workflow/import-outreach", post(import_outreach))
        .route("/segments/{id}/workflow/status", post(pause))
        .route("/segments/{id}/workflow/enroll", post(enroll))
        .route("/segments/{id}/workflow/run-due", post(due))
        .route("/segments/{id}/workflow/report", get(report))
        .route("/segments/{id}/workflow/tasks", get(campaign_tasks))
        .route("/workflow-tasks", get(tasks))
        .route("/workflow-tasks/{id}/complete", post(complete))
        .route("/projects/{id}/workflow-comparison", get(comparison))
        .route("/projects/{id}/workflow-templates", get(templates).post(template))
}

#[derive(Deserialize)]
struct Change {
    version: Option<i32>,
    graph: graph::Graph,
}
#[derive(Deserialize)]
struct Pause { paused: bool }
#[derive(Deserialize)]
struct Enroll {
    #[serde(default)]
    leads: Vec<Uuid>,
    list_id: Option<Uuid>,
}
#[derive(Default, Deserialize)]
pub struct ReportQuery {
    node_id: Option<String>,
    outcome: Option<String>,
    metric: Option<String>,
    date: Option<chrono::NaiveDate>,
    page: Option<i64>,
}
#[derive(Deserialize)]
struct NewTemplate {
    name: String,
    graph: graph::Graph,
}

async fn get_workflow(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>) -> AppResult<Json<Option<workflows::Workflow>>> {
    Ok(Json(workflows::load(&state.db, auth.org_id, id).await?))
}
pub(super) async fn public_workflow(State(state): State<AppState>, auth: ApiKeyAuth, Path(id): Path<Uuid>) -> AppResult<Json<Option<workflows::Workflow>>> {
    Ok(Json(workflows::load(&state.db, auth.org_id, id).await?))
}
async fn save(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>, Json(change): Json<Change>) -> AppResult<Json<workflows::Workflow>> {
    Ok(Json(workflows::save(&state.db, auth.org_id, id, change.version, change.graph).await?))
}
async fn import_outreach(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>) -> AppResult<Json<workflows::Workflow>> {
    auth.require_admin()?;
    Ok(Json(workflows::outreach::import(&state.db, auth.org_id, id).await?))
}
async fn pause(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>, Json(pause): Json<Pause>) -> AppResult<Json<workflows::Workflow>> {
    Ok(Json(workflows::pause(&state.db, auth.org_id, id, pause.paused).await?))
}
async fn enroll(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>, Json(input): Json<Enroll>) -> AppResult<Json<Value>> {
    let count = workflows::enroll(&state.db, auth.org_id, id, &input.leads, input.list_id, Utc::now()).await?;
    Ok(Json(json!({"added":count})))
}
async fn due(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    workflows::project(&state.db, auth.org_id, id).await?;
    let count = engine::process(&state, Some(id), Utc::now()).await?;
    Ok(Json(json!({"processed":count})))
}
async fn scheduled(State(state): State<AppState>, headers: HeaderMap) -> AppResult<Json<Value>> {
    let expected = std::env::var("CRON_SECRET").ok().filter(|secret| !secret.is_empty()).ok_or(AppError::NotFound)?;
    let provided = crate::auth::bearer(&headers).ok_or(AppError::Unauthorized)?;
    let hash = crate::crypto::keyed_hash(&state.cfg.app_secret, "workflow-cron", &expected);
    if !crate::crypto::verify_keyed_hash(&state.cfg.app_secret, "workflow-cron", provided, &hash) {
        return Err(AppError::Unauthorized);
    }
    let count = engine::process(&state, None, Utc::now()).await?;
    Ok(Json(json!({"processed":count})))
}
async fn campaign_tasks(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>) -> AppResult<Json<Vec<workflows::Task>>> {
    workflows::project(&state.db, auth.org_id, id).await?;
    Ok(Json(workflows::tasks(&state.db, auth.org_id, Some(id), None).await?))
}
async fn tasks(State(state): State<AppState>, auth: Auth) -> AppResult<Json<Vec<workflows::Task>>> {
    Ok(Json(workflows::tasks(&state.db, auth.org_id, None, Some(auth.user_id)).await?))
}
async fn complete(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>, Json(body): Json<engine::Completion>) -> AppResult<Json<Value>> {
    engine::complete(&state, auth.org_id, auth.user_id, id, body, Utc::now()).await?;
    Ok(Json(json!({"ok":true})))
}
async fn templates(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>) -> AppResult<Json<Vec<Value>>> {
    auth.project(&state.db, id).await?;
    let mut list = vec![json!({"id":"example","name":graph::EXAMPLE_NAME,
        "graph":serde_json::from_str::<Value>(graph::EXAMPLE).map_err(anyhow::Error::from)?})];
    let saved: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id',id,'name',name,'graph',graph)
         from campaign_workflow_templates where project_id=$1 order by created_at desc")
        .bind(id).fetch_all(&state.db).await?;
    list.extend(saved);
    Ok(Json(list))
}
async fn template(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>, Json(body): Json<NewTemplate>) -> AppResult<Json<Value>> {
    auth.project(&state.db, id).await?;
    workflows::check_references(&state.db,auth.org_id,id,&body.graph).await?;
    let name = body.name.trim();
    if name.is_empty() || name.chars().count()>120 { return Err(AppError::BadRequest("Give the template a name under 121 characters.".into())); }
    let template: Uuid = sqlx::query_scalar("insert into campaign_workflow_templates(project_id,name,graph) values($1,$2,$3) returning id")
        .bind(id).bind(name).bind(json!(body.graph)).fetch_one(&state.db).await?;
    Ok(Json(json!({"id":template})))
}

async fn report(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>, Query(q): Query<ReportQuery>) -> AppResult<Json<Value>> {
    Ok(Json(build_report(&state,auth.org_id,id,q).await?))
}
async fn comparison(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>) -> AppResult<Json<Vec<Value>>> {
    auth.project(&state.db, id).await?;
    let rows = sqlx::query_scalar("select jsonb_build_object('id',s.id,'name',s.name,'leads',count(e.id),
        'finished',count(e.id) filter(where e.status='finished'),
        'positive',count(e.id) filter(where exists(select 1 from campaign_workflow_events v
          where v.enrollment_id=e.id and v.outcome='positive')),
        'deals',count(e.id) filter(where exists(select 1 from campaign_workflow_events v
          where v.enrollment_id=e.id and v.outcome='deal_created')))
        from campaign_workflows w join segments s on s.id=w.segment_id
        left join campaign_workflow_enrollments e on e.workflow_id=w.id
        where s.project_id=$1 and s.archived_at is null group by s.id order by s.name")
        .bind(id).fetch_all(&state.db).await?;
    Ok(Json(rows))
}
pub(super) async fn public_report(State(state): State<AppState>, auth: ApiKeyAuth, Path(id): Path<Uuid>, Query(q): Query<ReportQuery>) -> AppResult<Json<Value>> {
    Ok(Json(build_report(&state,auth.org_id,id,q).await?))
}

pub(crate) async fn build_report(state: &AppState, org: Uuid, segment: Uuid, q: ReportQuery) -> AppResult<Value> {
    let db = &state.db;
    let workflow = workflows::load(db, org, segment).await?.ok_or(AppError::NotFound)?;
    let mut snapshot = db.begin().await?;
    // The KPI cards, counts and drill-down all describe the same worker state.
    sqlx::query("set transaction isolation level repeatable read, read only").execute(&mut *snapshot).await?;
    let population: Value = sqlx::query_scalar(
        "select jsonb_build_object('leads',count(*),'finished',count(*) filter(where status='finished'),
         'stopped',count(*) filter(where status='stopped'),'active',count(*) filter(where status not in ('finished','stopped')),
         'positive',count(*) filter(where exists(select 1 from campaign_workflow_events v where v.enrollment_id=e.id and v.outcome='positive')),
         'negative',count(*) filter(where exists(select 1 from campaign_workflow_events v where v.enrollment_id=e.id and v.outcome='negative')))
         from campaign_workflow_enrollments e where workflow_id=$1"
    ).bind(workflow.id).fetch_one(&mut *snapshot).await?;
    let counts: Vec<Value> = sqlx::query_scalar(
        "select jsonb_build_object('node',v.node_id,'kind',v.kind,'outcome',v.outcome,'count',count(distinct v.enrollment_id))
         from campaign_workflow_events v join campaign_workflow_enrollments e on e.id=v.enrollment_id
         where e.workflow_id=$1 group by v.node_id,v.kind,v.outcome order by v.node_id,v.outcome"
    ).bind(workflow.id).fetch_all(&mut *snapshot).await?;
    let positions: Vec<Value> = sqlx::query_scalar(
        "select jsonb_build_object('node',node_id,'status',status,'count',count(*)) from campaign_workflow_enrollments
         where workflow_id=$1 group by node_id,status order by node_id,status"
    ).bind(workflow.id).fetch_all(&mut *snapshot).await?;
    let funnel: Vec<Value> = sqlx::query_scalar(
        "select jsonb_build_object('node',node_id,'reached',count(distinct enrollment_id),
          'progressed',count(distinct enrollment_id) filter(where progressed)) from (
          select e.id as enrollment_id,e.node_id,false as progressed from campaign_workflow_enrollments e where e.workflow_id=$1
          union all
          select v.enrollment_id,v.node_id,v.outcome not in ('draft','task_created','failed','cancelled','suppressed')
          from campaign_workflow_events v join campaign_workflow_enrollments e on e.id=v.enrollment_id where e.workflow_id=$1
         ) steps group by node_id"
    ).bind(workflow.id).fetch_all(&mut *snapshot).await?;
    let timezone: String = sqlx::query_scalar("select coalesce(ps.timezone,'UTC') from segments s
        left join project_settings ps on ps.project_id=s.project_id where s.id=$1")
        .bind(segment).fetch_one(&mut *snapshot).await?;
    let timezone = timezone.parse::<chrono_tz::Tz>().unwrap_or(chrono_tz::UTC).name();
    let timeline: Vec<Value> = sqlx::query_scalar(
        "select jsonb_build_object('date',date,'node',node_id,'outcome',outcome,'count',count(*)) from (
          select (v.created_at at time zone $2::text)::date as date,v.node_id,v.outcome
          from campaign_workflow_events v join campaign_workflow_enrollments e on e.id=v.enrollment_id
          where e.workflow_id=$1 and v.created_at>=now()-interval '90 days'
         ) events group by date,node_id,outcome order by date"
    ).bind(workflow.id).bind(timezone).fetch_all(&mut *snapshot).await?;
    let email_metrics: Vec<Value> = sqlx::query_scalar(
        "select jsonb_build_object('node',v.node_id,'sent',count(*) filter(where m.status='sent'),
           'delivered_estimated',count(*) filter(where m.status='sent' and not exists(
                select 1 from email_messages inbound where inbound.lead_id=m.lead_id and inbound.in_reply_to=m.message_id and inbound.classification='bounce')),
           'reply_count',count(*) filter(where m.status='sent' and exists(
                select 1 from email_messages inbound where inbound.lead_id=m.lead_id and inbound.in_reply_to=m.message_id
                 and inbound.classification not in ('bounce','ooo','unsubscribe'))),
           'open_tracked',count(*) filter(where m.status='sent' and m.track_opens),
           'opened',count(*) filter(where m.status='sent' and m.track_opens and exists(
                select 1 from tracking_hits h where h.email_id=m.id and h.kind='open' and h.filter_reason is null)),
           'click_tracked',count(*) filter(where m.status='sent' and m.track_clicks),
           'clicked',count(*) filter(where m.status='sent' and m.track_clicks and exists(
                select 1 from tracking_hits h where h.email_id=m.id and h.kind='click' and h.filter_reason is null)),
           'spend_micros',coalesce(sum(m.cost_micros) filter(where m.status='sent'),0),
           'cancelled',count(*) filter(where m.status='cancelled'),'failed',count(*) filter(where m.status='failed'))
         from campaign_workflow_events v join campaign_workflow_enrollments e on e.id=v.enrollment_id
         join email_messages m on m.id=v.email_id where e.workflow_id=$1 group by v.node_id"
    ).bind(workflow.id).fetch_all(&mut *snapshot).await?;
    let sales: Vec<Value> = sqlx::query_scalar(
        "select jsonb_build_object('currency',d.currency,'deals',count(*),'won',count(*) filter(where d.status='won'),
                     'won_cents',coalesce(sum(d.value_cents) filter (where d.status='won'),0))
         from campaign_workflow_events v join campaign_workflow_enrollments e on e.id=v.enrollment_id
         join deals d on d.id=(v.detail->>'deal_id')::uuid
         where e.workflow_id=$1 and v.outcome='deal_created' group by d.currency"
    ).bind(workflow.id).fetch_all(&mut *snapshot).await?;
    let task_metrics: Value = sqlx::query_scalar(
        "select jsonb_build_object('linkedin_attempts', count(*) filter(where t.kind='linkedin_connect' and t.outcome in ('done','connected','unreachable')),
             'linkedin_connected',count(*) filter(where t.kind='linkedin_connect' and t.outcome='connected'),
             'calls',count(*) filter(where t.kind='call' and t.completed_at is not null and t.outcome is distinct from 'skipped'),
             'calls_connected',count(*) filter(where t.kind='call' and t.outcome in ('connected','positive','negative','appointment')),
             'appointments',count(distinct e.id) filter(where t.outcome='appointment'))
         from campaign_workflow_tasks t join campaign_workflow_enrollments e on e.id=t.enrollment_id
         where e.workflow_id=$1"
    ).bind(workflow.id).fetch_one(&mut *snapshot).await?;
    let offset=(q.page.unwrap_or(1).clamp(1,1_000_000)-1)*50;
    let metric = report_metric(q.metric.as_deref())?;
    let filter = format!("from campaign_workflow_enrollments e join leads l on l.id=e.lead_id
         where e.workflow_id=$1 and ($2::text is null or e.node_id=$2 or exists(
          select 1 from campaign_workflow_events v where v.enrollment_id=e.id and v.node_id=$2))
         and ($3::text is null or exists(select 1 from campaign_workflow_events v
          where v.enrollment_id=e.id and ($2::text is null or v.node_id=$2) and v.outcome=$3))
         and ($4::date is null or exists(select 1 from campaign_workflow_events v
          where v.enrollment_id=e.id and ($2::text is null or v.node_id=$2)
            and ($3::text is null or v.outcome=$3) and (v.created_at at time zone $5::text)::date=$4))
         and ({metric})");
    let total: i64 = sqlx::query_scalar(&format!("select count(*) {filter}")).bind(workflow.id)
        .bind(&q.node_id).bind(&q.outcome).bind(q.date).bind(timezone).fetch_one(&mut *snapshot).await?;
    let leads: Vec<Value> = sqlx::query_scalar(&format!(
        "select jsonb_build_object('id',l.id,'name',l.full_name,'company',l.company_name,'status',e.status,'node',e.node_id)
         {filter} order by e.created_at,e.id limit 50 offset $6"
    )).bind(workflow.id).bind(&q.node_id).bind(&q.outcome).bind(q.date).bind(timezone).bind(offset).fetch_all(&mut *snapshot).await?;
    snapshot.commit().await?;
    Ok(json!({"population":population,"counts":counts,"positions":positions,"timeline":timeline,"funnel":funnel,
              "email_metrics":email_metrics,"task_metrics":task_metrics,"sales":sales,"leads":leads,"total":total}))
}

fn report_metric(metric: Option<&str>) -> AppResult<String> {
    let predicate = match metric {
        None | Some("leads") => "true",
        Some("active") => "e.status not in ('finished','stopped')",
        Some("finished") => "e.status='finished'",
        Some("stopped") => "e.status='stopped'",
        Some("position") => "e.node_id=$2",
        Some("positive") => "exists(select 1 from campaign_workflow_events v where v.enrollment_id=e.id and v.outcome='positive')",
        Some("negative") => "exists(select 1 from campaign_workflow_events v where v.enrollment_id=e.id and v.outcome='negative')",
        Some("deals" | "won") => {
            let won = if metric == Some("won") { "and d.status='won'" } else { "" };
            return Ok(format!("exists(select 1 from campaign_workflow_events v join deals d on d.id=(v.detail->>'deal_id')::uuid
             where v.enrollment_id=e.id and v.outcome='deal_created' and ($2::text is null or v.node_id=$2) {won})"));
        }
        Some("sent" | "delivered" | "opened" | "clicked" | "replied") => {
            let status = match metric {
                Some("delivered") => "not exists(select 1 from email_messages incoming where incoming.lead_id=m.lead_id
                    and incoming.in_reply_to=m.message_id and incoming.classification='bounce')",
                Some("opened") => "m.track_opens and exists(select 1 from tracking_hits h where h.email_id=m.id
                    and h.kind='open' and h.filter_reason is null)",
                Some("clicked") => "m.track_clicks and exists(select 1 from tracking_hits h where h.email_id=m.id
                    and h.kind='click' and h.filter_reason is null)",
                Some("replied") => "exists(select 1 from email_messages incoming where incoming.lead_id=m.lead_id
                    and incoming.in_reply_to=m.message_id and incoming.classification not in ('bounce','ooo','unsubscribe'))",
                _ => "true",
            };
            return Ok(format!("exists(select 1 from campaign_workflow_events v join email_messages m on m.id=v.email_id
                where v.enrollment_id=e.id and ($2::text is null or v.node_id=$2) and m.status='sent' and {status})"));
        }
        Some("linkedin_connected" | "calls" | "calls_connected" | "appointments") => {
            let condition = match metric {
                Some("linkedin_connected") => "t.kind='linkedin_connect' and t.outcome='connected'",
                Some("calls_connected") => "t.kind='call' and t.outcome in ('connected','positive','negative','appointment')",
                Some("appointments") => "t.outcome='appointment'",
                _ => "t.kind='call' and t.completed_at is not null and t.outcome is distinct from 'skipped'",
            };
            return Ok(format!("exists(select 1 from campaign_workflow_tasks t where t.enrollment_id=e.id
             and ($2::text is null or t.node_id=$2) and {condition})"));
        }
        _ => return Err(AppError::BadRequest("Unknown workflow metric.".into())),
    };
    Ok(predicate.into())
}
