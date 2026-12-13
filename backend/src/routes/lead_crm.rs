use axum::extract::{Path, State};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::{ApiKeyAuth, Auth};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/projects/{id}/lead-lists", get(lists).post(create_list))
        .route("/lead-lists/{id}", axum::routing::patch(rename_list))
        .route("/lead-lists/{id}/members", axum::routing::patch(members))
        .route("/leads/{id}/crm-profile", get(profile).put(save_profile))
        .route("/leads/{id}/activity", get(lead_activity))
        .route("/companies/{id}/activity", get(company_activity))
}

async fn lead_activity(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>) -> AppResult<Json<Vec<Value>>> {
    let _: crate::models::Lead = super::util_scope::load(&state.db, "leads", id, auth.org_id).await?;
    Ok(Json(activity(&state.db, auth.org_id, Some(id), None).await?))
}

async fn company_activity(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>) -> AppResult<Json<Vec<Value>>> {
    let _: crate::models::Company = super::util_scope::load(&state.db, "companies", id, auth.org_id).await?;
    Ok(Json(activity(&state.db, auth.org_id, None, Some(id)).await?))
}

async fn activity(db: &PgPool, org: Uuid, lead: Option<Uuid>, company: Option<Uuid>) -> sqlx::Result<Vec<Value>> {
    sqlx::query_scalar(
        "with people as (
          select l.id,coalesce(nullif(l.full_name,''),l.email::text,'') as name from leads l
          join projects p on p.id=l.project_id left join companies c on c.id=$3 and c.project_id=p.id
          where p.org_id=$1 and (l.id=$2 or (c.id is not null and
            (l.company_id=c.id or (l.company_id is null and l.company_domain=c.domain))))
         ), events as (
          select m.lead_id,m.id::text as id,coalesce(m.sent_at,m.created_at) as at,
            'email' as kind,m.subject as title,coalesce(m.classification,m.status) as result
            from email_messages m join people p on p.id=m.lead_id
          union all select m.lead_id,m.id::text,coalesce(m.done_at,m.created_at),'linkedin',m.kind,m.status
            from linkedin_messages m join people p on p.id=m.lead_id
          union all select c.lead_id,c.id::text,coalesce(c.closed_at,c.called_at,c.created_at),'call',c.notes,coalesce(c.outcome,c.status)
            from calls c join people p on p.id=c.lead_id
          union all select m.lead_id,m.id::text,m.started_at,'meeting',m.title,m.provider
            from meetings m join people p on p.id=m.lead_id
          union all select r.lead_id,r.id::text,coalesce(r.done_at,r.created_at),'reminder',r.note,
            case when r.done_at is null then 'open' else 'done' end from lead_reminders r join people p on p.id=r.lead_id
          union all select e.lead_id,v.id::text,v.created_at,'workflow',s.name || ' · ' || v.node_id,v.outcome
            from campaign_workflow_enrollments e join people p on p.id=e.lead_id
            join campaign_workflow_events v on v.enrollment_id=e.id join campaign_workflows w on w.id=e.workflow_id join segments s on s.id=w.segment_id
          union all select d.lead_id,v.id::text,v.at,'deal',coalesce(st.name,''),v.kind
            from deal_activity v join deals d on d.id=v.deal_id join people p on p.id=d.lead_id
            left join deal_stages st on st.id=coalesce(v.detail->>'to',v.detail->>'stage_id')::uuid
         )
         select jsonb_build_object('id',e.kind||':'||e.id,'at',e.at,'kind',e.kind,'title',left(e.title,300),
            'result',e.result,'lead_id',p.id,'lead_name',p.name)
         from events e join people p on p.id=e.lead_id order by e.at desc,e.id desc limit 200"
    ).bind(org).bind(lead).bind(company).fetch_all(db).await
}

#[derive(Deserialize)]
struct Name {
    name: String,
    #[serde(default)]
    description: String,
}

fn name_and_description(body: &Name) -> AppResult<(&str,&str)> {
    let name = body.name.trim();
    let description = body.description.trim();
    if name.is_empty() || name.chars().count()>120 || description.chars().count()>5000 {
        return Err(AppError::BadRequest("Use a name of 1–120 characters and a description under 5,001 characters.".into()));
    }
    Ok((name,description))
}

async fn read_lists(db: &PgPool, org: Uuid, project: Uuid) -> AppResult<Vec<Value>> {
    let valid: bool = sqlx::query_scalar("select exists(select 1 from projects where id=$1 and org_id=$2)")
        .bind(project).bind(org).fetch_one(db).await?;
    if !valid { return Err(AppError::NotFound); }
    Ok(sqlx::query_scalar(
        "select jsonb_build_object('id',l.id,'name',l.name,'description',l.description,'members',
          (select count(*) from crm_lead_list_members m where m.list_id=l.id))
         from crm_lead_lists l where l.project_id=$1 order by lower(l.name),l.id"
    ).bind(project).fetch_all(db).await?)
}

async fn lists(State(state): State<AppState>, auth: Auth, Path(project): Path<Uuid>) -> AppResult<Json<Vec<Value>>> {
    Ok(Json(read_lists(&state.db, auth.org_id, project).await?))
}
pub(super) async fn public_lists(State(state): State<AppState>, auth: ApiKeyAuth, Path(project): Path<Uuid>) -> AppResult<Json<Vec<Value>>> {
    Ok(Json(read_lists(&state.db, auth.org_id, project).await?))
}
async fn create_list(State(state): State<AppState>, auth: Auth, Path(project): Path<Uuid>, Json(body): Json<Name>) -> AppResult<Json<Value>> {
    auth.project(&state.db, project).await?;
    let (name,description) = name_and_description(&body)?;
    let id: Uuid = sqlx::query_scalar("insert into crm_lead_lists(project_id,name,description) values($1,$2,$3) returning id")
        .bind(project).bind(name).bind(description).fetch_one(&state.db).await?;
    Ok(Json(json!({"id":id,"name":name,"description":description,"members":0})))
}
async fn rename_list(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>, Json(body): Json<Name>) -> AppResult<Json<Value>> {
    let (name,description) = name_and_description(&body)?;
    let id: Uuid = sqlx::query_scalar("update crm_lead_lists l set name=$2,description=$3 from projects p
        where l.project_id=p.id and p.org_id=$4 and l.id=$1 returning l.id")
        .bind(id).bind(name).bind(description).bind(auth.org_id).fetch_one(&state.db).await?;
    Ok(Json(json!({"id":id,"name":name,"description":description})))
}

#[derive(Deserialize)]
struct Members {
    ids: Vec<Uuid>,
    #[serde(default)]
    remove: bool,
}
async fn members(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>, Json(body): Json<Members>) -> AppResult<Json<Value>> {
    if body.ids.is_empty() || body.ids.len()>5000 {
        return Err(AppError::BadRequest("Choose between 1 and 5,000 leads.".into()));
    }
    let project: Uuid = sqlx::query_scalar("select l.project_id from crm_lead_lists l join projects p on p.id=l.project_id
        where l.id=$1 and p.org_id=$2")
        .bind(id).bind(auth.org_id).fetch_one(&state.db).await?;
    let query = if body.remove {
        "delete from crm_lead_list_members m using leads l where m.lead_id=l.id and m.list_id=$1 and l.project_id=$2 and l.id=any($3)"
    } else {
        "insert into crm_lead_list_members(list_id,lead_id) select $1,l.id from leads l where l.project_id=$2 and l.id=any($3) on conflict do nothing"
    };
    let changed = sqlx::query(query).bind(id).bind(project).bind(body.ids).execute(&state.db).await?.rows_affected();
    Ok(Json(json!({"changed":changed})))
}

async fn profile(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    let v = sqlx::query_scalar("select jsonb_build_object('tags',coalesce(to_jsonb(c.tags),'[]'::jsonb),
        'fields',coalesce(c.fields,'{}'),'contact_channels',coalesce(c.contact_channels,'{}'))
        from leads l join projects p on p.id=l.project_id left join crm_lead_profiles c on c.lead_id=l.id
        where l.id=$1 and p.org_id=$2").bind(id).bind(auth.org_id).fetch_one(&state.db).await?;
    Ok(Json(v))
}
#[derive(Deserialize)]
struct Profile {
    tags: Vec<String>,
    fields: serde_json::Map<String,Value>,
    contact_channels: serde_json::Map<String,Value>,
}
async fn save_profile(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>, Json(body): Json<Profile>) -> AppResult<Json<Value>> {
    if body.tags.len()>50 || body.fields.len()>50 || body.tags.iter().any(|tag| tag.trim().is_empty() || tag.len()>60)
        || body.fields.iter().any(|(key,value)| key.trim().is_empty() || key.len()>60 || value.to_string().len()>2000)
        || body.contact_channels.iter().any(|(key,value)| !["email","linkedin","phone"].contains(&key.as_str())
            || value["allowed"].as_bool().is_none() || value["basis"].as_str().is_none_or(|s| s.trim().is_empty() || s.len()>1000))
    {
        return Err(AppError::BadRequest("Use valid tags and fields. Each recorded channel needs an allowed value and its basis.".into()));
    }
    let mut tags = body.tags.iter().map(|tag| tag.trim().to_lowercase()).collect::<Vec<_>>();
    tags.sort_unstable();
    tags.dedup();
    let changed = sqlx::query("insert into crm_lead_profiles(lead_id,tags,fields,contact_channels)
      select l.id,$3,$4,$5 from leads l join projects p on p.id=l.project_id where l.id=$1 and p.org_id=$2
      on conflict(lead_id) do update set tags=excluded.tags,fields=excluded.fields,contact_channels=excluded.contact_channels,updated_at=now()")
        .bind(id).bind(auth.org_id).bind(&tags).bind(json!(body.fields)).bind(json!(body.contact_channels))
        .execute(&state.db).await?;
    if changed.rows_affected()==0 { return Err(AppError::NotFound); }
    Ok(Json(json!({"tags":tags,"fields":body.fields,"contact_channels":body.contact_channels})))
}
