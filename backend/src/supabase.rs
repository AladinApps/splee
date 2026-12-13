use std::env;
use std::time::Duration;

use axum::extract::{FromRequestParts, Request, State};
use axum::http::{Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::auth::Auth;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

#[derive(Clone, Debug)]
pub struct Supabase {
    pub url: String,
    pub publishable_key: String,
    pub http: reqwest::Client,
}

#[derive(Deserialize)]
pub struct Session {
    pub user: User,
    pub access_token: String,
    pub expires_in: i64,
}

#[derive(Deserialize)]
pub struct User {
    pub id: Uuid,
}

impl Supabase {
    pub fn from_env() -> anyhow::Result<Self> {
        let url = env::var("SUPABASE_URL")?.trim_end_matches('/').to_owned();
        let parsed = reqwest::Url::parse(&url)?;
        anyhow::ensure!(parsed.scheme() == "https" && parsed.path() == "/", "Use the HTTPS Supabase project URL");
        Ok(Self {
            url,
            publishable_key: env::var("SUPABASE_PUBLISHABLE_KEY")?,
            http: reqwest::Client::builder().timeout(Duration::from_secs(12)).build()?,
        })
    }

    pub async fn sign_in(&self, email: &str, password: &str) -> AppResult<Option<Session>> {
        let response = self.http.post(format!("{}/auth/v1/token?grant_type=password", self.url))
            .header("apikey", &self.publishable_key)
            .json(&json!({ "email": email, "password": password }))
            .send()
            .await
            .map_err(anyhow::Error::from)?;
        match response.status().as_u16() {
            200 => Ok(Some(response.json().await.map_err(anyhow::Error::from)?)),
            400 | 401 | 403 | 422 => Ok(None),
            429 => Err(AppError::TooManyRequests("Try again later.".into())),
            status => Err(anyhow::anyhow!("Supabase authentication returned HTTP {status}").into()),
        }
    }
}

pub async fn store_token(state: &AppState, session_token: &str, access_token: &str) -> AppResult<()> {
    let ciphertext = crate::crypto::encrypt(&state.cfg.app_secret, access_token);
    sqlx::query("update sessions set supabase_access_token = $2 where token_hash = $1")
        .bind(crate::crypto::sha256_hex(session_token))
        .bind(ciphertext)
        .execute(&state.db)
        .await?;
    Ok(())
}

pub async fn access_token(state: &AppState, auth: &Auth) -> AppResult<String> {
    let ciphertext: Option<String> = sqlx::query_scalar(
        "select supabase_access_token from sessions where token_hash = $1 and expires_at > now()",
    )
    .bind(&auth.token_hash)
    .fetch_one(&state.db)
    .await?;
    let ciphertext = ciphertext.ok_or(AppError::Unauthorized)?;
    Ok(crate::crypto::decrypt(&state.cfg.app_secret, &ciphertext)?)
}

pub async fn protect_test_api(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let method = request.method();
    let public = matches!((method, path),
        (&Method::GET, "/api/health") |
        (&Method::GET, "/api/workflows/scheduled") |
        (&Method::POST, "/api/auth/login" | "/api/auth/logout"));
    let path_parts: Vec<_> = path.split('/').collect();
    let external_crm = crate::auth::bearer(request.headers()).is_some() && (
        (method == Method::POST && path == "/api/mcp")
        || (method == Method::GET && match path_parts.as_slice() {
            ["", "api", "v1", "projects", id, "lead-lists"]
            | ["", "api", "v1", "campaigns", id, "workflow"]
            | ["", "api", "v1", "campaigns", id, "workflow", "report"] => uuid::Uuid::parse_str(id).is_ok(),
            _ => false,
        }));
    let disabled = path.starts_with("/api/auth/")
        && !matches!(path, "/api/auth/login" | "/api/auth/logout" | "/api/auth/me");
    let mut response = if disabled {
        AppError::NotFound.into_response()
    } else if public || external_crm {
        next.run(request).await
    } else {
        let (mut parts, body) = request.into_parts();
        match Auth::from_request_parts(&mut parts, &state).await {
            Ok(auth) => {
                parts.extensions.insert(auth);
                next.run(Request::from_parts(parts, body)).await
            }
            Err(error) => error.into_response(),
        }
    };
    response.headers_mut().insert(header::CACHE_CONTROL, header::HeaderValue::from_static("private, no-store"));
    response
}
