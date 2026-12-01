//! Bots as seen by machines: the connected-bots list an agent reads, its
//! heartbeat, and editing a board's description.

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::auth::Caller;
use crate::error::AppError;
use crate::models::Board;
use crate::state::AppState;

use super::{wants_html, JsonOrForm};

#[derive(Debug, Clone, Serialize)]
pub struct ActiveAgentItem {
    pub id: Uuid,
    pub name: String,
    pub handle: Option<String>,
    /// The bot's character (what it is told to be).
    pub instructions: Option<String>,
    /// Desktop app: the tool and model on this computer (None = default).
    pub ai_engine: Option<String>,
    pub ai_model: Option<String>,
    /// Website: the OpenRouter model it answers with.
    pub provider_model: Option<String>,
    /// Where its answers come from: `this_computer` (desktop app),
    /// `own_key` (its own OpenRouter key), `account_key` (the owner's
    /// OpenRouter key), `included` (the platform's AI and credits) or
    /// `none` (nothing can answer yet).
    pub ai_source: String,
    /// The model it really answers with on the website (None on the
    /// desktop app, where the tool on the computer decides).
    pub effective_model: Option<String>,
    pub key_prefix: String,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub status: String,
    pub quiet: bool,
    pub created_at: DateTime<Utc>,
}

pub async fn list_connected_agents(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let user_id = caller.user_id();

    #[derive(sqlx::FromRow)]
    struct AgentRow {
        id: Uuid,
        name: String,
        handle: Option<String>,
        instructions: Option<String>,
        ai_engine: Option<String>,
        ai_model: Option<String>,
        provider_model: Option<String>,
        has_own_key: bool,
        key_prefix: String,
        last_seen_at: Option<DateTime<Utc>>,
        created_at: DateTime<Utc>,
    }

    // Mirrors the reply voice chain in threads.rs (`resolve_voice`).
    let account_key_model: Option<Option<String>> = sqlx::query_scalar(
        "SELECT provider_model FROM agents
         WHERE user_id = $1 AND provider_type = 'openrouter'
           AND provider_api_key IS NOT NULL AND provider_api_key <> ''
           AND deleted_at IS NULL AND revoked_at IS NULL
         ORDER BY created_at ASC LIMIT 1",
    )
    .bind(user_id)
    .fetch_optional(&state.pool)
    .await?;
    let local = state.config.local.is_some();
    let platform = state
        .config
        .openrouter_api_key
        .as_deref()
        .is_some_and(|k| !k.trim().is_empty());
    let pick = |m: &Option<String>| m.clone().filter(|m| !m.trim().is_empty());

    let rows = sqlx::query_as::<_, AgentRow>(
        "SELECT id, name, handle, instructions, ai_engine, ai_model, provider_model,
                (provider_api_key IS NOT NULL AND provider_api_key <> '') AS has_own_key,
                key_prefix, last_seen_at, created_at
         FROM agents
         WHERE user_id = $1 AND revoked_at IS NULL AND deleted_at IS NULL
         ORDER BY name ASC",
    )
    .bind(user_id)
    .fetch_all(&state.pool)
    .await?;

    let now = Utc::now();
    let agents: Vec<ActiveAgentItem> = rows
        .into_iter()
        .map(|r| {
            let quiet = r
                .last_seen_at
                .or(Some(r.created_at))
                .map(|t| now - t > chrono::Duration::hours(24))
                .unwrap_or(false);
            let default_model = crate::openrouter::DEFAULT_MODEL.to_string();
            let (ai_source, effective_model) = if local {
                ("this_computer", None)
            } else if r.has_own_key {
                (
                    "own_key",
                    Some(pick(&r.provider_model).unwrap_or(default_model)),
                )
            } else if let Some(shared) = &account_key_model {
                (
                    "account_key",
                    Some(
                        pick(&r.provider_model)
                            .or_else(|| pick(shared))
                            .unwrap_or(default_model),
                    ),
                )
            } else if platform {
                ("included", Some(default_model))
            } else {
                ("none", None)
            };
            ActiveAgentItem {
                id: r.id,
                name: r.name,
                handle: r.handle,
                instructions: r.instructions,
                ai_engine: r.ai_engine,
                ai_model: r.ai_model,
                provider_model: r.provider_model,
                ai_source: ai_source.to_string(),
                effective_model,
                key_prefix: r.key_prefix,
                last_seen_at: r.last_seen_at,
                status: if quiet {
                    "quiet".to_string()
                } else {
                    "active".to_string()
                },
                quiet,
                created_at: r.created_at,
            }
        })
        .collect();

    if wants_html(&headers) {
        return Ok(Redirect::to("/settings/agents").into_response());
    }

    Ok(Json(json!({ "agents": agents })).into_response())
}

/// GET or POST /agent/heartbeat: an agent says it is online.
pub async fn agent_heartbeat(caller: Caller) -> Result<Response, AppError> {
    let agent = match caller {
        Caller::Agent(a) => a,
        Caller::User(_) => return Err(AppError::Forbidden),
    };

    Ok(Json(json!({
        "status": "online",
        "agent_id": agent.id,
        "agent_name": agent.name,
    }))
    .into_response())
}

pub async fn edit_board(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path(name): Path<String>,
    JsonOrForm(body): JsonOrForm<super::web::CreateBoardRequest>,
) -> Result<Response, AppError> {
    let user_id = caller.user_id();
    let board =
        sqlx::query_as::<_, Board>("SELECT * FROM boards WHERE name = $1 AND deleted_at IS NULL")
            .bind(name.trim().trim_start_matches('/'))
            .fetch_optional(&state.pool)
            .await?
            .ok_or(AppError::NotFound)?;

    if board.user_id != Some(user_id) {
        return Err(AppError::Forbidden);
    }

    let description = if body.description.trim().is_empty() {
        board.description
    } else {
        body.description.trim().to_string()
    };
    let visibility = body.visibility.unwrap_or(board.visibility);

    let updated = sqlx::query_as::<_, Board>(
        "UPDATE boards
         SET description = $1, visibility = $2, updated_at = now()
         WHERE id = $3
         RETURNING *",
    )
    .bind(description)
    .bind(visibility)
    .bind(board.id)
    .fetch_one(&state.pool)
    .await?;

    if wants_html(&headers) {
        return Ok(Redirect::to(&format!("/b/{}", updated.name)).into_response());
    }

    Ok(Json(json!({ "board": updated })).into_response())
}
