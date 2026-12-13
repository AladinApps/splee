use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth::Auth;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

const BUCKET: &str = "splee-outreach-materials";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/segments/{id}/outreach-history", get(history).post(add_result))
        .route("/segments/{id}/outreach-history/documents/{doc_id}", get(document))
}

async fn load(state: &AppState, auth: &Auth, segment: Uuid) -> AppResult<Option<Value>> {
    sqlx::query_scalar(
        "select h.history from segments s join projects p on p.id = s.project_id
         left join outreach_campaign_history h on h.segment_id = s.id
         where s.id = $1 and p.org_id = $2",
    )
    .bind(segment)
    .bind(auth.org_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)
}

async fn history(State(state): State<AppState>, auth: Auth, Path(segment): Path<Uuid>) -> AppResult<Json<Option<Value>>> {
    let Some(history) = load(&state, &auth, segment).await? else { return Ok(Json(None)) };
    let documents: Value = sqlx::query_scalar(
        "select coalesce(jsonb_agg(jsonb_build_object('id', id, 'phase_id', phase_id, 'filename', filename)
         order by filename, id), '[]'::jsonb) from outreach_campaign_documents where segment_id = $1",
    )
    .bind(segment)
    .fetch_one(&state.db)
    .await?;
    let results: Value = sqlx::query_scalar(
        "select coalesce(jsonb_agg(to_jsonb(r) order by r.created_at desc), '[]'::jsonb)
         from (select id, phase_id, result, note, created_at from outreach_campaign_results
               where segment_id = $1 order by created_at desc limit 200) r",
    )
    .bind(segment)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(Some(json!({ "history": history, "documents": documents, "results": results }))))
}

#[derive(Deserialize)]
struct ResultInput {
    phase_id: Option<String>,
    result: String,
    note: String,
}

async fn add_result(
    State(state): State<AppState>,
    auth: Auth,
    Path(segment): Path<Uuid>,
    Json(input): Json<ResultInput>,
) -> AppResult<StatusCode> {
    let history = load(&state, &auth, segment).await?.ok_or(AppError::NotFound)?;
    if let Some(phase) = input.phase_id.as_deref() {
        let exists = history["phases"].as_array().is_some_and(|phases| phases.iter().any(|p| p["id"].as_str() == Some(phase)));
        if !exists {
            return Err(AppError::BadRequest("Unbekannter Kampagnenschritt".into()));
        }
    }
    let note = input.note.trim();
    if !(1..=2000).contains(&note.chars().count()) {
        return Err(AppError::BadRequest("Die Notiz muss 1 bis 2.000 Zeichen enthalten".into()));
    }
    crate::routes::util_input::one_of("Ergebnis", &input.result, &["note", "reply", "interested", "declined", "appointment"])?;
    sqlx::query("insert into outreach_campaign_results (segment_id, phase_id, result, note, author_id) values ($1,$2,$3,$4,$5)")
        .bind(segment)
        .bind(input.phase_id)
        .bind(input.result)
        .bind(note)
        .bind(auth.user_id)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn document(
    State(state): State<AppState>,
    auth: Auth,
    Path((segment, document)): Path<(Uuid, Uuid)>,
) -> AppResult<Response> {
    let provider = state.cfg.supabase.as_ref().ok_or(AppError::NotFound)?;
    let (storage_path, filename): (String, String) = sqlx::query_as(
        "select d.storage_path, d.filename from outreach_campaign_documents d
           join segments s on s.id = d.segment_id join projects p on p.id = s.project_id
          where d.id = $1 and d.segment_id = $2 and p.org_id = $3",
    )
    .bind(document)
    .bind(segment)
    .bind(auth.org_id)
    .fetch_one(&state.db)
    .await?;
    let token = crate::supabase::access_token(&state, &auth).await?;
    let response = provider.http
        .get(format!("{}/storage/v1/object/authenticated/{BUCKET}/{storage_path}", provider.url))
        .header("apikey", &provider.publishable_key)
        .bearer_auth(token)
        .send().await.map_err(anyhow::Error::from)?;
    if !response.status().is_success() {
        return match response.status().as_u16() {
            401 | 403 => Err(AppError::Unauthorized),
            404 => Err(AppError::NotFound),
            status => Err(anyhow::anyhow!("Supabase Storage returned HTTP {status}").into()),
        };
    }
    let encoded: String = reqwest::Url::parse_with_params("https://example.invalid", [("file", filename)])
        .map_err(anyhow::Error::from)?
        .query().unwrap_or_default().trim_start_matches("file=").replace('+', "%20");
    let disposition = format!("attachment; filename*=UTF-8''{encoded}");
    Ok((
        [(header::CONTENT_TYPE, "application/pdf"), (header::CONTENT_DISPOSITION, &disposition),
         (header::CACHE_CONTROL, "private, no-store"), (header::X_CONTENT_TYPE_OPTIONS, "nosniff")],
        response.bytes().await.map_err(anyhow::Error::from)?,
    ).into_response())
}
