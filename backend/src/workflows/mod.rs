pub mod engine;
pub mod graph;
pub mod outreach;
#[cfg(test)]
mod tests;

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::models::Ts;
use graph::{Action, Graph};

#[derive(Serialize, FromRow)]
pub struct Workflow {
    pub id: Uuid,
    pub segment_id: Uuid,
    pub graph: Value,
    pub version: i32,
    pub paused: bool,
    pub updated_at: Ts,
}

pub async fn project(db: &PgPool, org: Uuid, segment: Uuid) -> AppResult<Uuid> {
    sqlx::query_scalar("select s.project_id from segments s join projects p on p.id=s.project_id
        where s.id=$1 and p.org_id=$2 and s.archived_at is null
          and not coalesce(s.imported_from='aladinoutreach' and s.imported_id like 'list:%', false)")
        .bind(segment).bind(org).fetch_optional(db).await?.ok_or(AppError::NotFound)
}

pub async fn load(db: &PgPool, org: Uuid, segment: Uuid) -> AppResult<Option<Workflow>> {
    project(db, org, segment).await?;
    Ok(sqlx::query_as("select * from campaign_workflows where segment_id=$1")
        .bind(segment).fetch_optional(db).await?)
}

pub async fn owns_reply(db: &PgPool, lead: Uuid, at: Ts) -> sqlx::Result<bool> {
    sqlx::query_scalar("select exists(select 1 from campaign_workflow_enrollments
       where lead_id=$1 and status in ('running','waiting_for_task','waiting_for_email') and created_at<=$2)")
        .bind(lead).bind(at).fetch_one(db).await
}

pub async fn check_references(db: &PgPool, org: Uuid, project: Uuid, graph: &Graph) -> AppResult<()> {
    graph.validate()?;
    for node in &graph.nodes {
        let exists: bool = match node.action {
            Action::AddToList { list_id } => sqlx::query_scalar(
                "select exists(select 1 from crm_lead_lists where id=$1 and project_id=$2)"
            ).bind(list_id).bind(project).fetch_one(db).await?,
            Action::Deal { stage_id: Some(stage) } => sqlx::query_scalar(
                "select exists(select 1 from deal_stages where id=$1 and org_id=$2 and kind='open')"
            ).bind(stage).bind(org).fetch_one(db).await?,
            Action::Email { reviewer_id: Some(reviewer), .. } => sqlx::query_scalar(
                "select exists(select 1 from memberships where org_id=$1 and user_id=$2)"
            ).bind(org).bind(reviewer).fetch_one(db).await?,
            _ => continue,
        };
        if !exists {
            return Err(AppError::BadRequest(format!("Check the list, open deal stage or reviewer for ‘{}’.", node.title)));
        }
    }
    Ok(())
}

pub async fn save(db: &PgPool, org: Uuid, segment: Uuid, expected: Option<i32>, graph: Graph) -> AppResult<Workflow> {
    let project = project(db, org, segment).await?;
    check_references(db, org, project, &graph).await?;
    let graph = json!(graph);
    let result = if let Some(version) = expected {
        sqlx::query_as("update campaign_workflows set graph=$3,version=version+1,updated_at=now()
            where segment_id=$1 and version=$2 returning *")
            .bind(segment).bind(version).bind(graph).fetch_optional(db).await?
    } else {
        sqlx::query_as("insert into campaign_workflows(segment_id,graph) values($1,$2)
            on conflict(segment_id) do nothing returning *")
            .bind(segment).bind(graph).fetch_optional(db).await?
    };
    result.ok_or_else(|| AppError::Conflict("The workflow changed. Reload before saving.".into()))
}

pub async fn pause(db: &PgPool, org: Uuid, segment: Uuid, paused: bool) -> AppResult<Workflow> {
    project(db, org, segment).await?;
    Ok(sqlx::query_as("update campaign_workflows set paused=$2,updated_at=now()
        where segment_id=$1 returning *").bind(segment).bind(paused).fetch_one(db).await?)
}

pub async fn enroll(db: &PgPool, org: Uuid, segment: Uuid, leads: &[Uuid], list: Option<Uuid>, at: Ts) -> AppResult<u64> {
    let project = project(db, org, segment).await?;
    if leads.len() > 5000 || (list.is_none() && leads.is_empty()) || (list.is_some() && !leads.is_empty()) {
        return Err(AppError::BadRequest("Choose a lead list or supply up to 5,000 leads.".into()));
    }
    if let Some(list) = list {
        let valid: bool = sqlx::query_scalar("select exists(select 1 from crm_lead_lists where id=$1 and project_id=$2)")
            .bind(list).bind(project).fetch_one(db).await?;
        if !valid { return Err(AppError::NotFound); }
    }
    let workflow = load(db, org, segment).await?.ok_or(AppError::NotFound)?;
    let graph: Graph = serde_json::from_value(workflow.graph.clone()).map_err(anyhow::Error::from)?;
    let start = graph.node(&graph.start).ok_or(AppError::NotFound)?;
    let timezone: String = sqlx::query_scalar("select timezone from project_settings where project_id=$1")
        .bind(project).fetch_optional(db).await?.unwrap_or_else(|| "UTC".into());
    let due = day_at(at, start.day, &timezone);
    let added = sqlx::query(
        "insert into campaign_workflow_enrollments(workflow_id,lead_id,graph,version,node_id,status,due_at,created_at)
         select $1,l.id,$2,$3,$4,'running',$5,$6 from leads l
         where l.project_id=$7 and (l.id=any($8) or exists(select 1 from crm_lead_list_members x where x.list_id=$9 and x.lead_id=l.id))
           and l.status not in ('do_not_contact','unsubscribed','bounced')
           and not exists(select 1 from email_messages e where e.lead_id=l.id and e.direction='outbound'
             and e.kind in ('initial','follow_up') and e.workflow_enrollment_id is null
             and e.status in ('draft','approved','scheduled','sending','sent'))
         on conflict do nothing",
    )
    .bind(workflow.id).bind(&workflow.graph).bind(workflow.version).bind(&graph.start).bind(due).bind(at)
    .bind(project).bind(leads).bind(list).execute(db).await?;
    Ok(added.rows_affected())
}

pub fn day_at(start: DateTime<Utc>, day: u16, timezone: &str) -> DateTime<Utc> {
    use chrono::{Days, TimeZone};
    let zone = timezone.parse::<chrono_tz::Tz>().unwrap_or(chrono_tz::UTC);
    let local = start.with_timezone(&zone).naive_local();
    let target = local.checked_add_days(Days::new(u64::from(day.saturating_sub(1)))).unwrap_or(local);
    zone.from_local_datetime(&target).earliest()
        .or_else(|| zone.from_local_datetime(&(target + chrono::Duration::hours(1))).earliest())
        .map(|at| at.with_timezone(&Utc)).unwrap_or(start)
}

#[derive(Serialize, FromRow)]
pub struct Task {
    pub id: Uuid,
    pub project_id: Uuid,
    pub segment_id: Uuid,
    pub lead_id: Uuid,
    pub lead_name: String,
    pub linkedin_url: String,
    pub phone: String,
    pub title: String,
    pub body: String,
    pub kind: String,
    pub due_at: Ts,
    pub completed_at: Option<Ts>,
    pub outcome: Option<String>,
    pub note: String,
    pub actionable: bool,
    pub requires_reply: bool,
}

pub async fn tasks(db: &PgPool, org: Uuid, segment: Option<Uuid>, owner: Option<Uuid>) -> AppResult<Vec<Task>> {
    Ok(sqlx::query_as(
        "select t.id, s.project_id,s.id as segment_id,l.id as lead_id,l.full_name as lead_name,l.linkedin_url,l.phone,
            t.title,t.body,t.kind,t.due_at,t.completed_at,t.outcome,t.note,
            (not w.paused and s.archived_at is null and e.status='waiting_for_task' and t.completed_at is null) as actionable,
            exists(select 1 from jsonb_array_elements(e.graph->'nodes') n where n->>'id'=t.node_id and n->>'kind'='condition') as requires_reply
         from campaign_workflow_tasks t join campaign_workflow_enrollments e on e.id=t.enrollment_id
         join campaign_workflows w on w.id=e.workflow_id join segments s on s.id=w.segment_id join projects p on p.id=s.project_id
         join leads l on l.id=e.lead_id
         where p.org_id=$1 and ($2::uuid is null or s.id=$2) and ($3::uuid is null or l.owner_id is null or l.owner_id=$3)
           and ($2::uuid is not null or (e.status='waiting_for_task' and t.completed_at is null))
         order by t.completed_at is not null,t.due_at,t.id limit 200"
    ).bind(org).bind(segment).bind(owner).fetch_all(db).await?)
}
