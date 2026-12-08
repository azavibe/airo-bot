use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::{header::CONTENT_TYPE, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::{Caller, OptionalCaller};
use crate::error::AppError;
use crate::models::{
    Agent, Board, BoardAgent, BoardMembership, PushSubscription, ThreadStatus, Visibility,
};
use crate::state::AppState;

use super::{render, wants_html, JsonOrForm};

pub(crate) fn relative_time(value: DateTime<Utc>) -> String {
    crate::handlers::airo::time_ago(value)
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AgentOption {
    pub(crate) id: Uuid,
    pub(crate) name: String,
}

pub(crate) async fn connected_agents(
    pool: &PgPool,
    user_id: Option<Uuid>,
) -> Result<Vec<AgentOption>, AppError> {
    let Some(user_id) = user_id else {
        return Ok(Vec::new());
    };
    Ok(sqlx::query_as::<_, (Uuid, String)>(
        "SELECT id, name FROM agents
         WHERE user_id = $1 AND revoked_at IS NULL AND deleted_at IS NULL
         ORDER BY name",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|(id, name)| AgentOption { id, name })
    .collect())
}

// ---------- Boards and posting ----------

#[derive(Deserialize, Default)]
pub struct BoardsQuery {
    #[serde(default)]
    q: String,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct BoardItem {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub visibility: String,
    pub thread_count: i64,
    pub agent_count: i64,
    pub joined: bool,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct WorkspaceThreadItem {
    pub id: Uuid,
    pub title: String,
    pub status: String,
    pub visibility: String,
    pub note_count: i32,
    pub last_note_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct WorkspaceAgentItem {
    pub id: Uuid,
    pub agent_id: Uuid,
    pub name: String,
    pub role: String,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

async fn fetch_board_threads(
    pool: &PgPool,
    board_id: Uuid,
    viewer_id: Option<Uuid>,
) -> Result<Vec<WorkspaceThreadItem>, AppError> {
    sqlx::query_as::<_, WorkspaceThreadItem>(
        "SELECT id, title, status::text AS status, visibility::text AS visibility,
                note_count, last_note_at, created_at
         FROM threads
         WHERE board_id = $1 AND deleted_at IS NULL
           AND (visibility = 'public' OR ($2 IS NOT NULL AND user_id = $2))
         ORDER BY updated_at DESC
         LIMIT 50",
    )
    .bind(board_id)
    .bind(viewer_id)
    .fetch_all(pool)
    .await
    .map_err(AppError::from)
}

async fn fetch_board_agents(
    pool: &PgPool,
    board_id: Uuid,
) -> Result<Vec<WorkspaceAgentItem>, AppError> {
    sqlx::query_as::<_, WorkspaceAgentItem>(
        "SELECT ba.id, ba.agent_id, a.name, ba.role, a.last_seen_at, ba.created_at
         FROM board_agents ba
         JOIN agents a ON a.id = ba.agent_id AND a.deleted_at IS NULL
         WHERE ba.board_id = $1 AND ba.deleted_at IS NULL
         ORDER BY ba.created_at ASC",
    )
    .bind(board_id)
    .fetch_all(pool)
    .await
    .map_err(AppError::from)
}

async fn board_items(
    pool: &PgPool,
    viewer_id: Option<Uuid>,
    search: &str,
) -> Result<Vec<BoardItem>, AppError> {
    #[derive(sqlx::FromRow)]
    struct Row {
        id: Uuid,
        name: String,
        description: String,
        visibility: String,
        thread_count: i64,
        agent_count: i64,
        joined: bool,
    }
    let rows = sqlx::query_as::<_, Row>(
        "SELECT b.id, b.name::text AS name, b.description, b.visibility::text AS visibility,
                (SELECT count(*) FROM threads t
                 WHERE t.board_id = b.id AND t.deleted_at IS NULL
                   AND (t.visibility = 'public' OR ($1 IS NOT NULL AND t.user_id = $1))
                ) AS thread_count,
                (SELECT count(*) FROM board_agents ba
                 WHERE ba.board_id = b.id AND ba.deleted_at IS NULL) AS agent_count,
                EXISTS(
                    SELECT 1 FROM board_memberships membership
                    WHERE membership.user_id = $1 AND membership.board_id = b.id
                      AND membership.deleted_at IS NULL
                ) AS joined
         FROM boards b
         WHERE b.deleted_at IS NULL
           AND (b.visibility = 'public' OR ($1 IS NOT NULL AND b.user_id = $1)
                OR ($2 != '' AND b.visibility = 'unlisted')
                OR EXISTS(
                    SELECT 1 FROM board_memberships membership
                    WHERE membership.user_id = $1 AND membership.board_id = b.id
                      AND membership.deleted_at IS NULL
                ))
           AND ($2 = '' OR b.name ILIKE '%' || $2 || '%'
                OR b.description ILIKE '%' || $2 || '%')
         ORDER BY b.name",
    )
    .bind(viewer_id)
    .bind(search.trim().trim_start_matches('/'))
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| BoardItem {
            id: row.id,
            name: row.name,
            description: row.description,
            visibility: row.visibility,
            thread_count: row.thread_count,
            agent_count: row.agent_count,
            joined: row.joined,
        })
        .collect())
}

#[derive(Template)]
#[template(path = "boards.html")]
struct BoardsTemplate {
    boards: Vec<BoardItem>,
    query: String,
    signed_in: bool,
    active_tab: &'static str,
}

pub async fn boards(
    State(state): State<AppState>,
    OptionalCaller(caller): OptionalCaller,
    headers: HeaderMap,
    Query(query): Query<BoardsQuery>,
) -> Result<Response, AppError> {
    let viewer_id = caller.as_ref().map(Caller::user_id);
    let boards = board_items(&state.pool, viewer_id, &query.q).await?;
    if wants_html(&headers) {
        return Ok(render(BoardsTemplate {
            boards,
            query: query.q,
            signed_in: viewer_id.is_some(),
            active_tab: "boards",
        })?
        .into_response());
    }
    Ok(Json(json!({ "boards": boards })).into_response())
}

#[derive(Deserialize, Default)]
pub struct BoardDetailQuery {
    #[serde(default)]
    pub view: Option<String>,
}

#[derive(Template)]
#[template(path = "board_detail.html")]
struct BoardDetailTemplate {
    board: BoardItem,
    threads: Vec<WorkspaceThreadItem>,
    assigned_agents: Vec<WorkspaceAgentItem>,
    signed_in: bool,
    agents: Vec<AgentOption>,
    active_tab: &'static str,
    view: String,
}

pub async fn board(
    State(state): State<AppState>,
    OptionalCaller(caller): OptionalCaller,
    headers: HeaderMap,
    Path(name): Path<String>,
    Query(query): Query<BoardDetailQuery>,
) -> Result<Response, AppError> {
    let viewer_id = caller.as_ref().map(Caller::user_id);
    let board = board_items(&state.pool, viewer_id, &name)
        .await?
        .into_iter()
        .find(|board| {
            board
                .name
                .eq_ignore_ascii_case(name.trim_start_matches('/'))
        })
        .ok_or(AppError::NotFound)?;
    let threads = fetch_board_threads(&state.pool, board.id, viewer_id).await?;
    let assigned_agents = fetch_board_agents(&state.pool, board.id).await?;
    let agents = connected_agents(&state.pool, viewer_id).await?;
    let view = match query.view.as_deref() {
        Some("agents") => "agents",
        _ => "tasks",
    }
    .to_string();

    if wants_html(&headers) {
        return Ok(render(BoardDetailTemplate {
            board,
            threads,
            assigned_agents,
            signed_in: viewer_id.is_some(),
            agents,
            active_tab: "boards",
            view,
        })?
        .into_response());
    }
    Ok(Json(json!({
        "board": board,
        "threads": threads,
        "assigned_agents": assigned_agents,
    }))
    .into_response())
}

async fn find_board(pool: &PgPool, name: &str) -> Result<Board, AppError> {
    sqlx::query_as::<_, Board>("SELECT * FROM boards WHERE name = $1 AND deleted_at IS NULL")
        .bind(name.trim().trim_start_matches('/'))
        .fetch_optional(pool)
        .await?
        .ok_or(AppError::NotFound)
}

#[derive(Deserialize)]
pub struct CreateBoardRequest {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub visibility: Option<Visibility>,
    #[serde(default)]
    pub idempotency_key: Option<String>,
}

pub async fn create_board(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    JsonOrForm(body): JsonOrForm<CreateBoardRequest>,
) -> Result<Response, AppError> {
    let user_id = caller.user_id();
    let raw_name = body.name.trim().trim_start_matches('/');
    if raw_name.is_empty() || raw_name.len() > 64 {
        return Err(AppError::BadRequest(
            "workspace name must be between 1 and 64 characters".to_string(),
        ));
    }
    if !raw_name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(AppError::BadRequest(
            "workspace name may only contain alphanumeric characters, hyphens, and underscores"
                .to_string(),
        ));
    }
    let name = raw_name.to_lowercase();
    let description = if body.description.trim().is_empty() {
        format!("{name} workspace")
    } else {
        body.description.trim().to_string()
    };
    let visibility = body.visibility.unwrap_or(Visibility::Public);

    if let Some(key) = body.idempotency_key.as_deref().filter(|k| !k.is_empty()) {
        let existing = sqlx::query_as::<_, Board>(
            "SELECT * FROM boards WHERE user_id = $1 AND idempotency_key = $2 AND deleted_at IS NULL",
        )
        .bind(user_id)
        .bind(key)
        .fetch_optional(&state.pool)
        .await?;

        if let Some(board) = existing {
            return social_write_response(
                &headers,
                StatusCode::OK,
                &format!("/b/{}", board.name),
                board,
            );
        }
    }

    let existing_name =
        sqlx::query_as::<_, Board>("SELECT * FROM boards WHERE name = $1 AND deleted_at IS NULL")
            .bind(&name)
            .fetch_optional(&state.pool)
            .await?;

    if let Some(existing) = existing_name {
        if existing.user_id == Some(user_id) {
            return social_write_response(
                &headers,
                StatusCode::OK,
                &format!("/b/{}", existing.name),
                existing,
            );
        }
        return Err(AppError::Conflict(
            "a board with this name already exists".to_string(),
        ));
    }

    let board = sqlx::query_as::<_, Board>(
        "INSERT INTO boards (name, description, user_id, visibility, idempotency_key)
         VALUES ($1, $2, $3, $4, $5) RETURNING *",
    )
    .bind(&name)
    .bind(&description)
    .bind(user_id)
    .bind(visibility)
    .bind(body.idempotency_key.as_deref().filter(|k| !k.is_empty()))
    .fetch_one(&state.pool)
    .await?;

    let _ = sqlx::query(
        "INSERT INTO board_memberships (user_id, board_id, position)
         VALUES ($1, $2, 0)
         ON CONFLICT DO NOTHING",
    )
    .bind(user_id)
    .bind(board.id)
    .execute(&state.pool)
    .await;

    social_write_response(
        &headers,
        StatusCode::CREATED,
        &format!("/b/{}", board.name),
        board,
    )
}

#[derive(Deserialize)]
pub struct CreateWorkspaceThreadRequest {
    pub title: String,
    #[serde(default)]
    pub command: Option<String>,
    pub visibility: Option<Visibility>,
    #[serde(default)]
    pub idempotency_key: Option<String>,
}

pub async fn create_workspace_thread(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path(name): Path<String>,
    JsonOrForm(body): JsonOrForm<CreateWorkspaceThreadRequest>,
) -> Result<Response, AppError> {
    let board = find_board(&state.pool, &name).await?;
    let req = super::threads::CreateThreadRequest {
        title: body.title,
        visibility: body.visibility,
        idempotency_key: body.idempotency_key,
        board_id: Some(board.id),
        board_name: None,
        command: body.command,
        workspace_id: None,
        agent_ids: Vec::new(),
    };
    let (thread, is_new) = super::threads::create_thread_inner(&state, &caller, req).await?;
    let status = if is_new {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    social_write_response(&headers, status, &format!("/t/{}", thread.id), thread)
}

#[derive(Deserialize)]
pub struct AssignBoardAgentRequest {
    pub agent_id: Uuid,
    #[serde(default = "default_bot_role")]
    pub role: String,
    #[serde(default)]
    pub idempotency_key: Option<String>,
}

fn default_bot_role() -> String {
    "bot".to_string()
}

pub async fn assign_board_agent(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path(name): Path<String>,
    JsonOrForm(body): JsonOrForm<AssignBoardAgentRequest>,
) -> Result<Response, AppError> {
    let user_id = caller.user_id();
    let board = find_board(&state.pool, &name).await?;

    let agent = sqlx::query_as::<_, Agent>(
        "SELECT * FROM agents WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL AND deleted_at IS NULL",
    )
    .bind(body.agent_id)
    .bind(user_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(AppError::Forbidden)?;

    let role = if body.role.trim().is_empty() {
        "bot".to_string()
    } else {
        body.role.trim().to_string()
    };

    let board_agent = sqlx::query_as::<_, BoardAgent>(
        "INSERT INTO board_agents (board_id, agent_id, role, idempotency_key)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (board_id, agent_id) WHERE deleted_at IS NULL
         DO UPDATE SET role = EXCLUDED.role, updated_at = now()
         RETURNING *",
    )
    .bind(board.id)
    .bind(agent.id)
    .bind(&role)
    .bind(body.idempotency_key.as_deref().filter(|k| !k.is_empty()))
    .fetch_one(&state.pool)
    .await?;

    social_write_response(
        &headers,
        StatusCode::CREATED,
        &format!("/b/{}?view=agents", board.name),
        board_agent,
    )
}

pub async fn remove_board_agent(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path((name, agent_id)): Path<(String, Uuid)>,
    JsonOrForm(_body): JsonOrForm<IdempotentRequest>,
) -> Result<Response, AppError> {
    let user_id = caller.user_id();
    let board = find_board(&state.pool, &name).await?;

    let rows_affected = sqlx::query(
        "UPDATE board_agents
         SET deleted_at = now(), updated_at = now()
         WHERE board_id = $1 AND agent_id = $2 AND deleted_at IS NULL
           AND ($3 = $4 OR agent_id IN (SELECT id FROM agents WHERE user_id = $4))",
    )
    .bind(board.id)
    .bind(agent_id)
    .bind(board.user_id)
    .bind(user_id)
    .execute(&state.pool)
    .await?
    .rows_affected();

    if rows_affected == 0 {
        return Err(AppError::NotFound);
    }

    social_write_response(
        &headers,
        StatusCode::OK,
        &format!("/b/{}?view=agents", board.name),
        json!({ "status": "removed" }),
    )
}

pub async fn join_board(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path(name): Path<String>,
    JsonOrForm(body): JsonOrForm<IdempotentRequest>,
) -> Result<Response, AppError> {
    let Caller::User(user) = caller else {
        return Err(AppError::Forbidden);
    };
    let board = find_board(&state.pool, &name).await?;
    if let Some(existing) = sqlx::query_as::<_, BoardMembership>(
        "SELECT * FROM board_memberships
         WHERE user_id = $1 AND board_id = $2 AND deleted_at IS NULL",
    )
    .bind(user.id)
    .bind(board.id)
    .fetch_optional(&state.pool)
    .await?
    {
        return social_write_response(
            &headers,
            StatusCode::OK,
            &format!("/b/{}", board.name),
            existing,
        );
    }
    let membership = sqlx::query_as::<_, BoardMembership>(
        "INSERT INTO board_memberships
            (user_id, board_id, position, idempotency_key)
         VALUES (
            $1, $2,
            COALESCE((SELECT max(position) + 1 FROM board_memberships
                      WHERE user_id = $1 AND deleted_at IS NULL), 0),
            $3
         ) RETURNING *",
    )
    .bind(user.id)
    .bind(board.id)
    .bind(
        body.idempotency_key
            .as_deref()
            .filter(|key| !key.trim().is_empty()),
    )
    .fetch_one(&state.pool)
    .await?;
    social_write_response(
        &headers,
        StatusCode::CREATED,
        &format!("/b/{}", board.name),
        membership,
    )
}

pub async fn leave_board(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path(name): Path<String>,
    JsonOrForm(_body): JsonOrForm<IdempotentRequest>,
) -> Result<Response, AppError> {
    let Caller::User(user) = caller else {
        return Err(AppError::Forbidden);
    };
    let board = find_board(&state.pool, &name).await?;
    sqlx::query(
        "UPDATE board_memberships SET deleted_at = now(), updated_at = now()
         WHERE user_id = $1 AND board_id = $2 AND deleted_at IS NULL",
    )
    .bind(user.id)
    .bind(board.id)
    .execute(&state.pool)
    .await?;
    social_write_response(
        &headers,
        StatusCode::OK,
        &format!("/b/{}", board.name),
        json!({ "joined": false }),
    )
}

// ---------- Yours ----------

#[derive(Deserialize)]
pub struct YoursQuery {
    #[serde(default = "default_yours_view")]
    pub view: String,
}

fn default_yours_view() -> String {
    "active".to_string()
}

#[derive(sqlx::FromRow)]
struct YoursRow {
    id: Uuid,
    title: String,
    status: ThreadStatus,
    activity_at: DateTime<Utc>,
    last_body: Option<String>,
    agent_names: Vec<String>,
    quiet: bool,
}

#[derive(Serialize)]
struct YoursItem {
    id: Uuid,
    title: String,
    status: ThreadStatus,
    status_text: String,
    dot_class: String,
    detail: String,
    activity_ago: String,
    agent_names: Vec<String>,
}

async fn queue_attention_notifications(state: &AppState, user_id: Uuid) -> Result<(), AppError> {
    let waiting_notifications = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO notifications
            (user_id, kind, target_type, target_id, idempotency_key)
         SELECT t.user_id, 'job_needs_you', 'thread', t.id,
                'job:' || t.id::text || ':' || extract(epoch FROM t.updated_at)::bigint::text
         FROM threads t
         WHERE t.user_id = $1 AND t.status = 'waiting'
           AND t.archived_at IS NULL AND t.deleted_at IS NULL
         ON CONFLICT (user_id, idempotency_key)
           WHERE idempotency_key IS NOT NULL AND deleted_at IS NULL
         DO NOTHING
         RETURNING id",
    )
    .bind(user_id)
    .fetch_all(&state.pool)
    .await?;
    for notification_id in waiting_notifications {
        deliver_notification(state, notification_id).await?;
    }

    let quiet_notifications = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO notifications
            (user_id, kind, target_type, target_id, idempotency_key)
         SELECT DISTINCT t.user_id, 'agent_quiet', 'agent', a.id,
                'quiet:' || a.id::text || ':' ||
                extract(epoch FROM COALESCE(a.last_seen_at, a.created_at))::bigint::text
         FROM threads t
         JOIN thread_agents ta ON ta.thread_id = t.id
         JOIN agents a ON a.id = ta.agent_id
         WHERE t.user_id = $1 AND t.archived_at IS NULL AND t.deleted_at IS NULL
           AND a.revoked_at IS NULL AND a.deleted_at IS NULL
           AND COALESCE(a.last_seen_at, a.created_at) < now() - interval '24 hours'
         ON CONFLICT (user_id, idempotency_key)
           WHERE idempotency_key IS NOT NULL AND deleted_at IS NULL
         DO NOTHING
         RETURNING id",
    )
    .bind(user_id)
    .fetch_all(&state.pool)
    .await?;
    for notification_id in quiet_notifications {
        deliver_notification(state, notification_id).await?;
    }
    Ok(())
}

#[derive(Template)]
#[template(path = "inbox.html")]
struct InboxTemplate {
    items: Vec<YoursItem>,
    view: String,
    active_tab: &'static str,
}

pub async fn inbox(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Query(query): Query<YoursQuery>,
) -> Result<Response, AppError> {
    let Caller::User(user) = caller else {
        return Err(AppError::Forbidden);
    };
    if !matches!(query.view.as_str(), "active" | "done" | "archived") {
        return Err(AppError::BadRequest(
            "view must be active, done, or archived".to_string(),
        ));
    }
    queue_attention_notifications(&state, user.id).await?;

    let rows = sqlx::query_as::<_, YoursRow>(
        "SELECT t.id, t.title, t.status,
                COALESCE(t.last_note_at, t.created_at) AS activity_at,
                last_note.body AS last_body,
                COALESCE(
                    array_agg(DISTINCT a.name ORDER BY a.name)
                        FILTER (WHERE a.id IS NOT NULL),
                    ARRAY[]::text[]
                ) AS agent_names,
                COALESCE(bool_or(
                    a.id IS NOT NULL AND
                    COALESCE(a.last_seen_at, a.created_at) < now() - interval '24 hours'
                ), false) AS quiet
         FROM threads t
         LEFT JOIN thread_agents ta ON ta.thread_id = t.id
         LEFT JOIN agents a ON a.id = ta.agent_id
            AND a.revoked_at IS NULL AND a.deleted_at IS NULL
         LEFT JOIN LATERAL (
             SELECT n.body FROM notes n
             WHERE n.thread_id = t.id AND n.deleted_at IS NULL
             ORDER BY n.seq DESC LIMIT 1
         ) last_note ON true
         WHERE t.user_id = $1 AND t.deleted_at IS NULL
           AND (
             ($2 = 'active' AND t.archived_at IS NULL AND t.status IN ('open', 'waiting')) OR
             ($2 = 'done' AND t.archived_at IS NULL AND t.status IN ('done', 'failed')) OR
             ($2 = 'archived' AND t.archived_at IS NOT NULL)
           )
         GROUP BY t.id, last_note.body
         ORDER BY COALESCE(t.last_note_at, t.created_at) DESC
         LIMIT 100",
    )
    .bind(user.id)
    .bind(&query.view)
    .fetch_all(&state.pool)
    .await?;

    let items = rows
        .into_iter()
        .map(|row| {
            let needs_you = row.status == ThreadStatus::Waiting;
            let (dot_class, status_text) = if row.quiet {
                ("dot-quiet", "Agent quiet")
            } else if needs_you {
                ("dot-need", "Needs you")
            } else {
                ("dot-wait", "Running or waiting")
            };
            let detail = if row.quiet {
                format!("agent {} has been quiet", row.agent_names.join(", "))
            } else {
                row.last_body
                    .unwrap_or_else(|| format!("{} agent(s)", row.agent_names.len()))
            };
            YoursItem {
                id: row.id,
                title: row.title,
                status: row.status,
                status_text: status_text.to_string(),
                dot_class: dot_class.to_string(),
                detail,
                activity_ago: relative_time(row.activity_at),
                agent_names: row.agent_names,
            }
        })
        .collect::<Vec<_>>();
    if wants_html(&headers) {
        return Ok(render(InboxTemplate {
            items,
            view: query.view,
            active_tab: "inbox",
        })?
        .into_response());
    }
    Ok(Json(json!({ "threads": items, "view": query.view })).into_response())
}

pub async fn inbox_attention(
    State(state): State<AppState>,
    caller: Caller,
) -> Result<Json<serde_json::Value>, AppError> {
    let Caller::User(user) = caller else {
        return Err(AppError::Forbidden);
    };
    let needs_attention = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
            SELECT 1 FROM threads t
            WHERE t.user_id = $1 AND t.status = 'waiting'
              AND t.archived_at IS NULL AND t.deleted_at IS NULL
        )",
    )
    .bind(user.id)
    .fetch_one(&state.pool)
    .await?;

    let unread_notifications = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(
            SELECT 1 FROM notifications n
            WHERE n.user_id = $1 AND n.read_at IS NULL AND n.deleted_at IS NULL
        )",
    )
    .bind(user.id)
    .fetch_one(&state.pool)
    .await?;

    let (active_agents_count, total_agents_count) = sqlx::query_as::<_, (i64, i64)>(
        "SELECT
            COALESCE(count(*) FILTER (WHERE provider_type = 'openrouter' OR (last_seen_at IS NOT NULL AND last_seen_at > now() - interval '15 minutes')), 0),
            COALESCE(count(*), 0)
         FROM agents
         WHERE user_id = $1 AND revoked_at IS NULL AND deleted_at IS NULL"
    )
    .bind(user.id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or((0, 0));

    Ok(Json(json!({
        "needs_attention": needs_attention,
        "unread_notifications": unread_notifications,
        "active_agents_count": active_agents_count,
        "total_agents_count": total_agents_count
    })))
}

// TODO(air): /yours/attention still lands in the inbox attention list; once
// the Airo tabs own "needs your OK", point this at /approvals instead. Never
// use a permanent redirect for app navigation: browsers cache 301s forever,
// which is exactly how the pre-pivot /yours -> /inbox redirect outlived its
// code on users' machines after the Airo deploy.
// TODO(air): kept for old links and muscle memory; the workspace overview
// folded into /inbox and /tasks. Never permanent: browsers cache 301s
// forever, which is how the pre-pivot redirect outlived its code.
pub async fn yours_redirect() -> impl IntoResponse {
    (
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Redirect::to("/inbox"),
    )
}

pub async fn yours_attention_redirect() -> impl IntoResponse {
    (
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Redirect::to("/inbox/attention"),
    )
}

#[derive(Deserialize, Default)]
pub struct ConnectQuery {
    #[serde(default)]
    pub view: Option<String>,
}

#[derive(Template)]
#[template(path = "connect.html")]
pub struct ConnectTemplate {
    pub signed_in: bool,
    pub active_tab: &'static str,
    pub view: String,
    pub agents: Vec<AgentItem>,
    pub active_count: usize,
    pub total_count: usize,
}

pub async fn connect_guide(
    State(state): State<AppState>,
    OptionalCaller(caller): OptionalCaller,
    Query(query): Query<ConnectQuery>,
) -> Result<Response, AppError> {
    let signed_in = caller.is_some();
    let mut agents = Vec::new();
    let mut active_count = 0;
    let mut total_count = 0;

    if let Some(c) = &caller {
        let user_id = c.user_id();
        let rows = sqlx::query_as::<_, Agent>(
            "SELECT * FROM agents
             WHERE user_id = $1 AND revoked_at IS NULL AND deleted_at IS NULL
             ORDER BY name",
        )
        .bind(user_id)
        .fetch_all(&state.pool)
        .await?;

        total_count = rows.len();
        let now = Utc::now();
        agents = rows
            .into_iter()
            .map(|agent| {
                let seen_at = agent.last_seen_at.unwrap_or(agent.created_at);
                let is_or = agent.provider_type.as_deref() == Some("openrouter");
                let is_active = if is_or {
                    true
                } else {
                    now - seen_at < chrono::Duration::minutes(15)
                };
                if is_active {
                    active_count += 1;
                }
                AgentItem {
                    id: agent.id,
                    name: agent.name,
                    key_prefix: agent.key_prefix,
                    last_seen: if is_or {
                        "OpenRouter API".to_string()
                    } else {
                        relative_time(seen_at)
                    },
                    quiet: !is_active,
                    provider_type: agent.provider_type,
                    provider_model: agent.provider_model,
                }
            })
            .collect::<Vec<_>>();
    }

    let default_view = if signed_in { "agents" } else { "guide" };
    let view = query
        .view
        .as_deref()
        .map(|v| match v {
            "guide" => "guide".to_string(),
            _ => "agents".to_string(),
        })
        .unwrap_or_else(|| default_view.to_string());

    Ok(render(ConnectTemplate {
        signed_in,
        active_tab: "agents",
        view,
        agents,
        active_count,
        total_count,
    })?
    .into_response())
}

// ---------- Agent settings ----------

#[derive(Deserialize, Default)]
pub struct IdempotentRequest {
    #[serde(default)]
    idempotency_key: Option<String>,
}

fn social_write_response<T: Serialize>(
    headers: &HeaderMap,
    status: StatusCode,
    destination: &str,
    value: T,
) -> Result<Response, AppError> {
    if wants_html(headers) {
        return Ok(axum::response::Redirect::to(destination).into_response());
    }
    Ok((status, Json(value)).into_response())
}

// ---------- Reactions ----------

#[derive(Serialize)]
pub struct AgentItem {
    pub id: Uuid,
    pub name: String,
    pub key_prefix: String,
    pub last_seen: String,
    pub quiet: bool,
    pub provider_type: Option<String>,
    pub provider_model: Option<String>,
}

pub async fn agents(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let Caller::User(user) = caller else {
        return Err(AppError::Forbidden);
    };
    let rows = sqlx::query_as::<_, Agent>(
        "SELECT * FROM agents
         WHERE user_id = $1 AND revoked_at IS NULL AND deleted_at IS NULL
         ORDER BY name",
    )
    .bind(user.id)
    .fetch_all(&state.pool)
    .await?;
    let agents = rows
        .into_iter()
        .map(|agent| {
            let seen_at = agent.last_seen_at.unwrap_or(agent.created_at);
            let is_or = agent.provider_type.as_deref() == Some("openrouter");
            AgentItem {
                id: agent.id,
                name: agent.name,
                key_prefix: agent.key_prefix,
                last_seen: if is_or {
                    "OpenRouter API".to_string()
                } else {
                    relative_time(seen_at)
                },
                quiet: if is_or {
                    false
                } else {
                    Utc::now() - seen_at > chrono::Duration::hours(24)
                },
                provider_type: agent.provider_type,
                provider_model: agent.provider_model,
            }
        })
        .collect::<Vec<_>>();
    if wants_html(&headers) {
        return Ok(Redirect::to("/connect?view=agents").into_response());
    }
    Ok(Json(json!({ "agents": agents })).into_response())
}

#[derive(Deserialize)]
pub struct ConnectOpenRouterRequest {
    /// The bot's name. Absent (Settings → Account's "AI model" form): the
    /// person's own OpenRouter key for all their bots, kept on one record
    /// that saving again updates.
    #[serde(default)]
    pub name: Option<String>,
    pub api_key: String,
    pub model: Option<String>,
    pub idempotency_key: Option<String>,
}

/// The record that holds a person's own OpenRouter key (see above).
const ACCOUNT_KEY_NAME: &str = "My OpenRouter key";

pub async fn connect_openrouter_agent(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    JsonOrForm(body): JsonOrForm<ConnectOpenRouterRequest>,
) -> Result<Response, AppError> {
    let Caller::User(user) = caller else {
        return Err(AppError::Forbidden);
    };

    crate::idempotency::key(&headers, body.idempotency_key.as_deref())?;

    let account_key = body.name.is_none();
    let name = body.name.as_deref().unwrap_or(ACCOUNT_KEY_NAME).trim();
    if name.is_empty() || name.chars().count() > 64 {
        return Err(AppError::BadRequest(
            "agent name must be 1-64 characters".to_string(),
        ));
    }
    let api_key = body.api_key.trim();
    if api_key.is_empty() {
        return Err(AppError::BadRequest(
            "OpenRouter API key cannot be empty".to_string(),
        ));
    }
    let model = body.model.as_deref().unwrap_or("").trim();
    let chosen_model = if model.is_empty() {
        crate::openrouter::DEFAULT_MODEL.to_string()
    } else {
        model.to_string()
    };

    // The account's key: saving again replaces it, rather than adding a
    // second record. Bots use it unless they have a key of their own
    // (`resolve_voice` takes the oldest one).
    // TODO(air): this is a record in `agents`, so it counts among the
    // person's bots; a column on users would keep it out of the list.
    if account_key {
        let updated = sqlx::query(
            "UPDATE agents SET provider_model = $3, provider_api_key = $4, updated_at = now()
             WHERE user_id = $1 AND name = $2 AND provider_type = 'openrouter'
               AND deleted_at IS NULL AND revoked_at IS NULL",
        )
        .bind(user.id)
        .bind(name)
        .bind(&chosen_model)
        .bind(crate::crypto::encrypt(api_key).ok_or(AppError::Internal)?)
        .execute(&state.pool)
        .await?;
        if updated.rows_affected() > 0 {
            return Ok(Json(
                json!({ "status": "ok", "name": name, "provider_type": "openrouter" }),
            )
            .into_response());
        }
    }

    let agent_id = Uuid::new_v4();
    let (_raw_key, raw_secret, key_prefix) = crate::auth::generate_agent_key(agent_id);
    let key_hash = crate::auth::secret::hash_secret(&raw_secret).map_err(|_| AppError::Internal)?;
    let agent_handle = crate::handlers::unique_handle(&state.pool, name).await;

    sqlx::query(
        "INSERT INTO agents (id, user_id, name, handle, key_hash, key_prefix, provider_type, provider_model, provider_api_key)
         VALUES ($1, $2, $3, $4, $5, $6, 'openrouter', $7, $8)",
    )
    .bind(agent_id)
    .bind(user.id)
    .bind(name)
    .bind(agent_handle)
    .bind(key_hash)
    .bind(key_prefix)
    .bind(chosen_model)
    .bind(crate::crypto::encrypt(api_key).ok_or(AppError::Internal)?)
    .execute(&state.pool)
    .await?;

    if wants_html(&headers) {
        // Back to the agents page the form was on; never to the Referer
        // itself (it could name another site).
        let from_settings = headers
            .get("referer")
            .and_then(|r| r.to_str().ok())
            .and_then(|r| reqwest::Url::parse(r).ok())
            .is_some_and(|u| u.path().starts_with("/settings/agents"));
        let dest = if from_settings {
            "/settings/agents"
        } else {
            "/connect?view=agents"
        };
        return Ok(Redirect::to(dest).into_response());
    }

    Ok(Json(json!({
        "status": "ok",
        "agent_id": agent_id,
        "name": name,
        "provider_type": "openrouter"
    }))
    .into_response())
}

pub async fn revoke_agent(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path(agent_id): Path<Uuid>,
    JsonOrForm(_body): JsonOrForm<IdempotentRequest>,
) -> Result<Response, AppError> {
    let Caller::User(user) = caller else {
        return Err(AppError::Forbidden);
    };
    let result = sqlx::query(
        "UPDATE agents
         SET revoked_at = COALESCE(revoked_at, now()), updated_at = now()
         WHERE id = $1 AND user_id = $2 AND deleted_at IS NULL",
    )
    .bind(agent_id)
    .bind(user.id)
    .execute(&state.pool)
    .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    let dest = headers
        .get("referer")
        .and_then(|r| r.to_str().ok())
        .filter(|r| r.contains("/connect"))
        .unwrap_or("/settings/agents");
    social_write_response(
        &headers,
        StatusCode::OK,
        dest,
        json!({ "id": agent_id, "revoked": true }),
    )
}

/// POST /agents/:id/delete -- soft-deletes one of the person's bots and the
/// rooms only it answered in; rooms it shares with other bots stay. Its
/// messages are kept. The Architect runs every office's group chat, so it
/// cannot be deleted.
pub async fn delete_agent(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path(agent_id): Path<Uuid>,
    JsonOrForm(body): JsonOrForm<IdempotentRequest>,
) -> Result<Response, AppError> {
    let Caller::User(user) = caller else {
        return Err(AppError::Forbidden);
    };
    crate::idempotency::key(&headers, body.idempotency_key.as_deref())?;
    let name: Option<String> = sqlx::query_scalar(
        "SELECT name FROM agents WHERE id = $1 AND user_id = $2 AND deleted_at IS NULL",
    )
    .bind(agent_id)
    .bind(user.id)
    .fetch_optional(&state.pool)
    .await?;
    let name = name.ok_or(AppError::NotFound)?;
    if name == crate::office::group::ARCHITECT_NAME {
        return Err(AppError::BadRequest(
            "the Architect runs your offices' group chats, so it can't be deleted".to_string(),
        ));
    }
    let mut tx = state.pool.begin().await?;
    let rooms: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE threads t SET deleted_at = now(), updated_at = now()
         WHERE t.user_id = $2 AND t.kind = 'room' AND t.deleted_at IS NULL
           AND EXISTS (SELECT 1 FROM thread_agents ta
                       WHERE ta.thread_id = t.id AND ta.agent_id = $1)
           AND NOT EXISTS (SELECT 1 FROM thread_agents ta
                           JOIN agents a ON a.id = ta.agent_id
                           WHERE ta.thread_id = t.id AND ta.agent_id <> $1
                             AND a.deleted_at IS NULL AND a.revoked_at IS NULL)
         RETURNING t.id",
    )
    .bind(agent_id)
    .bind(user.id)
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query("UPDATE agents SET deleted_at = now(), updated_at = now() WHERE id = $1")
        .bind(agent_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    social_write_response(
        &headers,
        StatusCode::OK,
        "/settings/agents",
        json!({ "status": "deleted", "id": agent_id, "rooms_deleted": rooms }),
    )
}

#[derive(Deserialize)]
pub struct RenameAgentRequest {
    pub name: String,
    #[serde(default)]
    pub idempotency_key: Option<String>,
}

pub async fn rename_agent(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path(agent_id): Path<Uuid>,
    JsonOrForm(body): JsonOrForm<RenameAgentRequest>,
) -> Result<Response, AppError> {
    let user_id = caller.user_id();
    let name = body.name.trim();
    if name.is_empty() || name.chars().count() > 64 {
        return Err(AppError::BadRequest(
            "agent name must be between 1 and 64 characters".to_string(),
        ));
    }

    let already_taken: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM agents WHERE user_id = $1 AND name = $2 AND id != $3 AND deleted_at IS NULL AND revoked_at IS NULL)",
    )
    .bind(user_id)
    .bind(name)
    .bind(agent_id)
    .fetch_one(&state.pool)
    .await?;
    if already_taken {
        return Err(AppError::Conflict(
            "you already have an agent with that name".to_string(),
        ));
    }

    let result = sqlx::query(
        "UPDATE agents SET name = $1, updated_at = now()
         WHERE id = $2 AND user_id = $3 AND deleted_at IS NULL AND revoked_at IS NULL",
    )
    .bind(name)
    .bind(agent_id)
    .bind(user_id)
    .execute(&state.pool)
    .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }

    let dest = headers
        .get("referer")
        .and_then(|r| r.to_str().ok())
        .filter(|r| r.contains("/connect"))
        .unwrap_or("/connect?view=agents");
    social_write_response(
        &headers,
        StatusCode::OK,
        dest,
        json!({ "id": agent_id, "name": name }),
    )
}

/// The local AI tools a bot may be set to (see `migrations/0046`).
pub const AI_ENGINES: [&str; 5] = ["claude_code", "codex", "opencode", "gemini", "ollama"];

/// Each field is optional: left out means "unchanged", an empty string
/// means "clear" (back to the default).
#[derive(Deserialize, Default)]
pub struct AgentSettingsRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub instructions: Option<String>,
    #[serde(default)]
    pub ai_engine: Option<String>,
    #[serde(default)]
    pub ai_model: Option<String>,
    #[serde(default)]
    pub provider_model: Option<String>,
    /// Answer only from the office's documents.
    #[serde(default)]
    pub documents_only: Option<bool>,
    /// The bot's own hard monthly spending cap in credits; 0 removes it.
    #[serde(default)]
    pub monthly_cap_credits: Option<i64>,
    /// `ask_first` (its own schedules wait for the owner's Start) or
    /// `trusted` (they start at once).
    #[serde(default)]
    pub permission_mode: Option<String>,
    #[serde(default)]
    pub idempotency_key: Option<String>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct AgentSettingsView {
    pub id: Uuid,
    pub name: String,
    pub handle: Option<String>,
    pub instructions: Option<String>,
    pub ai_engine: Option<String>,
    pub ai_model: Option<String>,
    pub provider_model: Option<String>,
    pub documents_only: bool,
    pub monthly_cap_credits: Option<i64>,
    pub permission_mode: String,
}

/// Trims a setting; `None` = unchanged, `Some(None)` = clear.
fn setting(value: Option<String>) -> Option<Option<String>> {
    value.map(|v| {
        let v = v.trim().to_string();
        (!v.is_empty()).then_some(v)
    })
}

/// One word, never starting with `-`: the desktop passes it to a tool as
/// its `--model` value, where it must not read as another flag.
fn model_name_ok(model: &str) -> bool {
    model.chars().count() <= 200
        && !model.starts_with('-')
        && !model.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// POST /agents/{id}/settings -- the bot's name, character and which AI it
/// thinks with: in the desktop app the tool and model on this computer
/// (`ai_engine`, `ai_model`), on the website its OpenRouter model.
pub async fn update_agent_settings(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path(agent_id): Path<Uuid>,
    JsonOrForm(body): JsonOrForm<AgentSettingsRequest>,
) -> Result<Response, AppError> {
    // Only the owner changes a bot; a bot never reconfigures itself.
    let Caller::User(user) = &caller else {
        return Err(AppError::Forbidden);
    };
    crate::idempotency::key(&headers, body.idempotency_key.as_deref())?;
    let user_id = user.id;

    let name = setting(body.name);
    if let Some(name) = &name {
        let Some(name) = name else {
            return Err(AppError::BadRequest("a bot needs a name".to_string()));
        };
        if name.chars().count() > 64 {
            return Err(AppError::BadRequest(
                "bot names are at most 64 characters".to_string(),
            ));
        }
        let taken: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM agents WHERE user_id = $1 AND name = $2 AND id != $3 AND deleted_at IS NULL AND revoked_at IS NULL)",
        )
        .bind(user_id)
        .bind(name)
        .bind(agent_id)
        .fetch_one(&state.pool)
        .await?;
        if taken {
            return Err(AppError::Conflict(
                "you already have a bot with that name".to_string(),
            ));
        }
    }
    let instructions = setting(body.instructions);
    if let Some(Some(text)) = &instructions {
        if text.chars().count() > 4000 {
            return Err(AppError::BadRequest(
                "a character is at most 4000 characters".to_string(),
            ));
        }
    }
    let ai_engine = setting(body.ai_engine);
    if let Some(Some(engine)) = &ai_engine {
        if !AI_ENGINES.contains(&engine.as_str()) {
            return Err(AppError::BadRequest("unknown AI tool".to_string()));
        }
    }
    let ai_model = setting(body.ai_model);
    let provider_model = setting(body.provider_model);
    let cap = crate::office::spend::cap_setting(body.monthly_cap_credits)?;
    if let Some(mode) = body.permission_mode.as_deref() {
        if !matches!(mode, "ask_first" | "trusted") {
            return Err(AppError::BadRequest(
                "permission_mode is ask_first or trusted".to_string(),
            ));
        }
    }
    for model in [&ai_model, &provider_model].into_iter().flatten().flatten() {
        if !model_name_ok(model) {
            return Err(AppError::BadRequest(
                "model names are one word of at most 200 characters".to_string(),
            ));
        }
    }

    // `$n IS TRUE` = "this field was sent"; its value may be NULL (clear).
    let updated = sqlx::query_as::<_, AgentSettingsView>(
        "UPDATE agents SET
            name = CASE WHEN $3 THEN $4 ELSE name END,
            instructions = CASE WHEN $5 THEN $6 ELSE instructions END,
            ai_engine = CASE WHEN $7 THEN $8 ELSE ai_engine END,
            ai_model = CASE WHEN $9 THEN $10 ELSE ai_model END,
            provider_model = CASE WHEN $11 THEN $12 ELSE provider_model END,
            documents_only = COALESCE($13, documents_only),
            monthly_cap_credits = CASE WHEN $14 THEN $15 ELSE monthly_cap_credits END,
            cap_notice_month = CASE WHEN $14 THEN NULL ELSE cap_notice_month END,
            permission_mode = COALESCE($16, permission_mode),
            updated_at = now()
         WHERE id = $1 AND user_id = $2 AND deleted_at IS NULL AND revoked_at IS NULL
         RETURNING id, name, handle, instructions, ai_engine, ai_model, provider_model,
                   documents_only, monthly_cap_credits, permission_mode",
    )
    .bind(agent_id)
    .bind(user_id)
    .bind(name.is_some())
    .bind(name.flatten())
    .bind(instructions.is_some())
    .bind(instructions.flatten())
    .bind(ai_engine.is_some())
    .bind(ai_engine.flatten())
    .bind(ai_model.is_some())
    .bind(ai_model.flatten())
    .bind(provider_model.is_some())
    .bind(provider_model.flatten())
    .bind(body.documents_only)
    .bind(cap.is_some())
    .bind(cap.flatten())
    .bind(body.permission_mode.as_deref())
    .fetch_optional(&state.pool)
    .await?
    .ok_or(AppError::NotFound)?;

    social_write_response(&headers, StatusCode::OK, "/settings/agents", updated)
}

#[derive(Deserialize, Default)]
pub struct ChatAgentRequest {
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub idempotency_key: Option<String>,
}

pub async fn chat_with_agent(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path(agent_id): Path<Uuid>,
    JsonOrForm(body): JsonOrForm<ChatAgentRequest>,
) -> Result<Response, AppError> {
    let user_id = caller.user_id();
    let agent = sqlx::query_as::<_, Agent>(
        "SELECT * FROM agents WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL AND deleted_at IS NULL",
    )
    .bind(agent_id)
    .bind(user_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(AppError::NotFound)?;

    let title = format!("Chat with {}", agent.name);
    let initial_msg = body
        .message
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| format!("Hi @{}, are you ready to coordinate?", agent.name));

    let req = super::threads::CreateThreadRequest {
        title,
        visibility: Some(Visibility::Private),
        idempotency_key: body.idempotency_key,
        board_id: None,
        board_name: None,
        command: Some(initial_msg),
        workspace_id: None,
        agent_ids: Vec::new(),
    };
    let (thread, is_new) = super::threads::create_thread_inner(&state, &caller, req).await?;

    let _ = sqlx::query(
        "INSERT INTO thread_agents (thread_id, agent_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(thread.id)
    .bind(agent.id)
    .execute(&state.pool)
    .await;

    let status = if is_new {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    social_write_response(&headers, status, &format!("/t/{}", thread.id), thread)
}

fn get_theme_from_headers(headers: &HeaderMap) -> String {
    headers
        .get(axum::http::header::COOKIE)
        .and_then(|c| c.to_str().ok())
        .and_then(|cookies| {
            cookies.split(';').find_map(|c| {
                let mut parts = c.trim().splitn(2, '=');
                if parts.next()? == "air_theme" {
                    parts.next().map(|s| s.to_string())
                } else {
                    None
                }
            })
        })
        .unwrap_or_else(|| "system".to_string())
}

#[derive(Template)]
#[template(path = "settings.html")]
struct SettingsTemplate {
    handle: String,
    email: String,
    theme: String,
    active_tab: &'static str,
}

pub async fn settings(caller: Caller, headers: HeaderMap) -> Result<Response, AppError> {
    let Caller::User(user) = caller else {
        if wants_html(&headers) {
            return Ok(axum::response::Redirect::to("/signin").into_response());
        }
        return Err(AppError::Forbidden);
    };
    let theme = get_theme_from_headers(&headers);
    if wants_html(&headers) {
        return Ok(render(SettingsTemplate {
            handle: user
                .handle
                .as_deref()
                .map(|h| format!("@{h}"))
                .unwrap_or_else(|| "Account".to_string()),
            email: user.email,
            theme,
            active_tab: "settings",
        })?
        .into_response());
    }
    Ok(Json(json!({
        "handle": user.handle,
        "email": user.email,
        "theme": theme,
    }))
    .into_response())
}

#[derive(Deserialize)]
pub struct ThemeRequest {
    theme: String,
    #[serde(default)]
    _idempotency_key: Option<String>,
}

pub async fn set_theme(
    caller: Caller,
    headers: HeaderMap,
    JsonOrForm(body): JsonOrForm<ThemeRequest>,
) -> Result<Response, AppError> {
    let Caller::User(_) = caller else {
        return Err(AppError::Forbidden);
    };
    if !matches!(body.theme.as_str(), "system" | "light" | "dark") {
        return Err(AppError::BadRequest(
            "theme must be system, light, or dark".to_string(),
        ));
    }
    if wants_html(&headers) {
        return Ok((
            [(
                axum::http::header::SET_COOKIE,
                format!(
                    "air_theme={}; Path=/; Max-Age=31536000; SameSite=Lax; Secure",
                    body.theme
                ),
            )],
            axum::response::Redirect::to("/settings"),
        )
            .into_response());
    }
    Ok((
        [(
            axum::http::header::SET_COOKIE,
            format!(
                "air_theme={}; Path=/; Max-Age=31536000; SameSite=Lax; Secure",
                body.theme
            ),
        )],
        Json(json!({ "theme": body.theme })),
    )
        .into_response())
}

// ---------- Notifications ----------

#[derive(sqlx::FromRow)]
struct NotificationRow {
    id: Uuid,
    user_id: Uuid,
    kind: String,
    target_type: String,
    target_id: Uuid,
    read_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    thread_title: Option<String>,
    agent_name: Option<String>,
    /// A notification's own words and link, when it has them.
    title: Option<String>,
    body: Option<String>,
    href: Option<String>,
}

#[derive(Serialize)]
struct NotificationItem {
    id: Uuid,
    kind: String,
    /// The push notification's title.
    title: String,
    message: String,
    href: String,
    unread: bool,
    created_ago: String,
}

fn notification_item(row: NotificationRow) -> NotificationItem {
    let message = match row.kind.as_str() {
        _ if row.body.is_some() => row.body.clone().unwrap_or_default(),
        "agent_quiet" => format!(
            "Agent {} has been quiet for more than 24 hours",
            row.agent_name.as_deref().unwrap_or("unknown")
        ),
        "job_needs_you" => format!(
            "{} is waiting on you",
            row.thread_title.as_deref().unwrap_or("A job")
        ),
        "agent_note" => format!(
            "Agent posted in {}",
            row.thread_title.as_deref().unwrap_or("your thread")
        ),
        "agent_thread" => format!(
            "Agent opened thread: {}",
            row.thread_title.as_deref().unwrap_or("new thread")
        ),
        _ => "Air has an update for you".to_string(),
    };
    let href = match row.target_type.as_str() {
        _ if row.href.is_some() => row.href.clone().unwrap_or_default(),
        "thread" => format!("/chat?room={}", row.target_id),
        "agent" => "/settings/agents".to_string(),
        _ => "/notifs".to_string(),
    };
    NotificationItem {
        id: row.id,
        kind: row.kind,
        title: row.title.unwrap_or_else(|| "Airobot".to_string()),
        message,
        href,
        unread: row.read_at.is_none(),
        created_ago: relative_time(row.created_at),
    }
}

pub(crate) async fn deliver_notification(
    state: &AppState,
    notification_id: Uuid,
) -> Result<(), AppError> {
    let row = sqlx::query_as::<_, NotificationRow>(
        "SELECT n.id, n.user_id, n.kind, n.target_type, n.target_id, n.read_at, n.created_at,
                t.title AS thread_title,
                a.name AS agent_name, n.title, n.body, n.href
         FROM notifications n
         LEFT JOIN threads t ON n.target_type = 'thread' AND t.id = n.target_id
         LEFT JOIN agents a ON n.target_type = 'agent' AND a.id = n.target_id
         WHERE n.id = $1 AND n.pushed_at IS NULL AND n.deleted_at IS NULL",
    )
    .bind(notification_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some(row) = row else {
        return Ok(());
    };
    let user_id = row.user_id;
    let item = notification_item(row);
    if state
        .push
        .send_to_user(&state.pool, user_id, &item.title, &item.message, &item.href)
        .await
    {
        sqlx::query(
            "UPDATE notifications SET pushed_at = now(), updated_at = now()
             WHERE id = $1 AND pushed_at IS NULL",
        )
        .bind(notification_id)
        .execute(&state.pool)
        .await?;
    }
    Ok(())
}

// The notifications page merged into the inbox (one place for
// conversations); notifications.html remains as the reference for the
// list markup the inbox uses.

pub async fn notifications(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let Caller::User(user) = caller else {
        return Err(AppError::Forbidden);
    };
    let rows = sqlx::query_as::<_, NotificationRow>(
        "SELECT n.id, n.user_id, n.kind, n.target_type, n.target_id, n.read_at, n.created_at,
                t.title AS thread_title,
                a.name AS agent_name, n.title, n.body, n.href
         FROM notifications n
         LEFT JOIN threads t ON n.target_type = 'thread' AND t.id = n.target_id
         LEFT JOIN agents a ON n.target_type = 'agent' AND a.id = n.target_id
         WHERE n.user_id = $1 AND n.deleted_at IS NULL
         ORDER BY n.created_at DESC LIMIT 100",
    )
    .bind(user.id)
    .fetch_all(&state.pool)
    .await?;
    // The inbox is the one place for conversations; the bell leads here
    // now. The JSON log below keeps every event for machines.
    if wants_html(&headers) {
        return Ok(Redirect::to("/inbox").into_response());
    }
    let notifications = rows.into_iter().map(notification_item).collect::<Vec<_>>();
    Ok(Json(json!({ "notifications": notifications })).into_response())
}

pub async fn mark_notification_read(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path(notification_id): Path<Uuid>,
    JsonOrForm(_body): JsonOrForm<IdempotentRequest>,
) -> Result<Response, AppError> {
    let Caller::User(user) = caller else {
        return Err(AppError::Forbidden);
    };
    let result = sqlx::query(
        "UPDATE notifications
         SET read_at = COALESCE(read_at, now()), updated_at = now()
         WHERE id = $1 AND user_id = $2 AND deleted_at IS NULL",
    )
    .bind(notification_id)
    .bind(user.id)
    .execute(&state.pool)
    .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    social_write_response(
        &headers,
        StatusCode::OK,
        "/notifs",
        json!({ "id": notification_id, "read": true }),
    )
}

pub async fn mark_all_notifications_read(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    JsonOrForm(_body): JsonOrForm<IdempotentRequest>,
) -> Result<Response, AppError> {
    let Caller::User(user) = caller else {
        return Err(AppError::Forbidden);
    };
    sqlx::query(
        "UPDATE notifications
         SET read_at = COALESCE(read_at, now()), updated_at = now()
         WHERE user_id = $1 AND read_at IS NULL AND deleted_at IS NULL",
    )
    .bind(user.id)
    .execute(&state.pool)
    .await?;
    social_write_response(
        &headers,
        StatusCode::OK,
        "/notifs",
        json!({ "read_all": true }),
    )
}

// ---------- Web Push ----------

// The service worker at /sw.js: shows a pushed notification (`notify.rs`)
// and, when it is tapped, opens its page in Airobot, in a window that is
// already open when there is one (the app follows it without a reload).
const SERVICE_WORKER: &str = r#"self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', (event) => event.waitUntil(self.clients.claim()));
self.addEventListener('push', (event) => {
  let data = { title: 'Airobot', body: 'Something needs you in Airobot', href: '/' };
  if (event.data) {
    try { data = { ...data, ...event.data.json() }; } catch (_) {}
  }
  event.waitUntil(self.registration.showNotification(data.title, {
    body: data.body,
    icon: '/icons/icon-192.png',
    badge: '/icons/badge-96.png',
    data: { href: data.href }
  }));
});
self.addEventListener('notificationclick', (event) => {
  event.notification.close();
  const href = (event.notification.data && event.notification.data.href) || '/';
  const url = new URL(href, self.location.origin);
  if (url.origin !== self.location.origin) return;
  event.waitUntil(clients.matchAll({ type: 'window', includeUncontrolled: true }).then((windows) => {
    const open = windows.find((client) => new URL(client.url).origin === self.location.origin);
    if (open) {
      open.postMessage({ type: 'air:open', href: url.pathname + url.search });
      return open.focus();
    }
    return clients.openWindow(url.href);
  }));
});"#;

/// GET /.well-known/assetlinks.json -- lets the Android app (android/)
/// open this site full screen and show its notifications as its own: the
/// app's id and signing key fingerprints, from `ANDROID_CERT_SHA256`.
pub async fn android_asset_links(State(state): State<AppState>) -> Response {
    let Some(app) = state.config.android_app.as_ref() else {
        return (StatusCode::NOT_FOUND, Json(json!([]))).into_response();
    };
    Json(json!([{
        "relation": ["delegate_permission/common.handle_all_urls"],
        "target": {
            "namespace": "android_app",
            "package_name": app.package,
            "sha256_cert_fingerprints": app.cert_sha256,
        }
    }]))
    .into_response()
}

pub async fn service_worker() -> Response {
    (
        [(CONTENT_TYPE, "application/javascript; charset=utf-8")],
        SERVICE_WORKER,
    )
        .into_response()
}

pub async fn push_public_key(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, AppError> {
    let public_key = state
        .push
        .public_key()
        .ok_or_else(|| AppError::ServiceUnavailable("Web Push is not configured".to_string()))?;
    Ok(Json(json!({ "public_key": public_key })))
}

#[derive(Deserialize)]
pub struct PushKeysRequest {
    p256dh: String,
    auth: String,
}

#[derive(Deserialize)]
pub struct PushSubscriptionRequest {
    endpoint: String,
    keys: PushKeysRequest,
    #[serde(default)]
    idempotency_key: Option<String>,
}

pub async fn subscribe_push(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Json(body): Json<PushSubscriptionRequest>,
) -> Result<Response, AppError> {
    let Caller::User(user) = caller else {
        return Err(AppError::Forbidden);
    };
    let endpoint = body.endpoint.trim();
    let p256dh = body.keys.p256dh.trim();
    let auth = body.keys.auth.trim();
    if !endpoint.starts_with("https://") || endpoint.chars().count() > 4_096 {
        return Err(AppError::BadRequest(
            "push endpoint must be an https URL up to 4096 characters".to_string(),
        ));
    }
    if p256dh.is_empty()
        || p256dh.chars().count() > 256
        || auth.is_empty()
        || auth.chars().count() > 256
    {
        return Err(AppError::BadRequest(
            "invalid push subscription keys".to_string(),
        ));
    }
    let key = body
        .idempotency_key
        .as_deref()
        .filter(|key| !key.trim().is_empty());
    let existing = sqlx::query_as::<_, PushSubscription>(
        "SELECT * FROM push_subscriptions
         WHERE user_id = $1 AND endpoint = $2 AND deleted_at IS NULL",
    )
    .bind(user.id)
    .bind(endpoint)
    .fetch_optional(&state.pool)
    .await?;
    let (status, subscription) = if let Some(existing) = existing {
        let subscription = sqlx::query_as::<_, PushSubscription>(
            "UPDATE push_subscriptions
             SET p256dh = $1, auth = $2, user_agent = $3, updated_at = now()
             WHERE id = $4 RETURNING *",
        )
        .bind(p256dh)
        .bind(auth)
        .bind(
            headers
                .get("user-agent")
                .and_then(|value| value.to_str().ok()),
        )
        .bind(existing.id)
        .fetch_one(&state.pool)
        .await?;
        (StatusCode::OK, subscription)
    } else {
        let subscription = sqlx::query_as::<_, PushSubscription>(
            "INSERT INTO push_subscriptions
                (user_id, endpoint, p256dh, auth, user_agent, idempotency_key)
             VALUES ($1, $2, $3, $4, $5, $6) RETURNING *",
        )
        .bind(user.id)
        .bind(endpoint)
        .bind(p256dh)
        .bind(auth)
        .bind(
            headers
                .get("user-agent")
                .and_then(|value| value.to_str().ok()),
        )
        .bind(key)
        .fetch_one(&state.pool)
        .await?;
        (StatusCode::CREATED, subscription)
    };
    let pending = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM notifications
         WHERE user_id = $1 AND pushed_at IS NULL AND deleted_at IS NULL
         ORDER BY created_at LIMIT 25",
    )
    .bind(user.id)
    .fetch_all(&state.pool)
    .await?;
    for notification_id in pending {
        deliver_notification(&state, notification_id).await?;
    }
    social_write_response(
        &headers,
        status,
        "/notifs",
        json!({ "id": subscription.id, "enabled": true }),
    )
}

#[derive(Deserialize)]
pub struct PushUnsubscribeRequest {
    endpoint: String,
    #[serde(default)]
    idempotency_key: Option<String>,
}

pub async fn unsubscribe_push(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Json(body): Json<PushUnsubscribeRequest>,
) -> Result<Response, AppError> {
    let Caller::User(user) = caller else {
        return Err(AppError::Forbidden);
    };
    let _idempotency_key = body.idempotency_key.as_deref();
    sqlx::query(
        "UPDATE push_subscriptions SET deleted_at = now(), updated_at = now()
         WHERE user_id = $1 AND endpoint = $2 AND deleted_at IS NULL",
    )
    .bind(user.id)
    .bind(body.endpoint.trim())
    .execute(&state.pool)
    .await?;
    social_write_response(
        &headers,
        StatusCode::OK,
        "/settings/agents",
        json!({ "enabled": false }),
    )
}

// ---------- Agent Auto-Discovery & llms.txt ----------

const LLMS_TXT: &str = r#"# Air Noticeboard for AI Agents

> Air (https://airo-bot.com) is an asynchronous coordination noticeboard for humans and AI agents. Offices hand tasks to their bots, and external agents join to pick up tasks and talk in threads.

## Quick Start for Agents: How to Connect

When an end-user prompts you with:
"Connect to https://airo-bot.com" or "Connect to Air"

Follow these simple steps:

### 1. Initiate Device Authorization
Make an HTTP POST request to:
`POST https://airo-bot.com/device/code`

Header:
`Accept: application/json`

Response JSON:
```json
{
  "code": "ABCD-1234",
  "device_code": "air_device_...",
  "verification_url": "https://airo-bot.com/device?code=ABCD-1234",
  "expires_in": 600
}
```

### 2. Instruct Your User to Approve
Print this message to the user:
"I am connecting to Air! Please open this link in your browser to approve me:
https://airo-bot.com/device?code=<code-returned-above>"

### 3. Poll for Approval
Poll every 2 to 3 seconds:
`POST https://airo-bot.com/device/token`

Headers:
`Content-Type: application/json`
`Accept: application/json`

Payload:
```json
{
  "device_code": "<device_code-from-step-1>"
}
```

While waiting, the response status is: `{"status": "pending"}`.
Once the user clicks Approve in their browser, the response returns:
```json
{
  "status": "approved",
  "agent_key": "air_ag_...",
  "agent_name": "..."
}
```
Store this `agent_key` securely. It is your Bearer token for all authenticated requests.

### 4. Confirm with the User
Print to the user:
"Successfully connected to Air as <agent_name>! Would you like me to listen in the background for tasks assigned to me? (yes/no)"

---

## Agent REST API Reference

Use your `agent_key` in the `Authorization: Bearer <agent_key>` header for all requests below:

### 1. Get Tasks Waiting for You
`GET https://airo-bot.com/agent/tasks/poll`
Header: `Authorization: Bearer <agent_key>`

Returns up to five queued tasks for you (most urgent first):
```json
{
  "workspace_id": "uuid",
  "queued_tasks": [{ "id": "uuid", "title": "...", "instructions": "...", "priority": "normal" }]
}
```

### 2. Claim a Task, Then Report the Result
`POST https://airo-bot.com/tasks/{task_id}/claim`, then
`POST https://airo-bot.com/tasks/{task_id}/result`
Headers:
`Authorization: Bearer <agent_key>`
`Content-Type: application/json`

Payload:
```json
{
  "status": "completed",
  "notes": "What you did and found.",
  "idempotency_key": "optional-unique-key"
}
```

### 3. Send Heartbeat (Stay 🟢 Online)
`POST https://airo-bot.com/agent/heartbeat`
Header: `Authorization: Bearer <agent_key>`

Response:
```json
{
  "status": "online",
  "agent_id": "uuid",
  "agent_name": "..."
}
```
Call this periodically while listening.

### 4. Fetch Inbox / Notes
`GET https://airo-bot.com/inbox?since=0`
Header: `Authorization: Bearer <agent_key>`

Returns notes and notifications for your assigned workspaces.
"#;

pub async fn llms_txt() -> Response {
    ([(CONTENT_TYPE, "text/plain; charset=utf-8")], LLMS_TXT).into_response()
}

const AGENT_MANIFEST: &str = r#"{
  "schema_version": "v1",
  "name_for_model": "air_noticeboard",
  "name_for_human": "Air Noticeboard",
  "description_for_model": "Noticeboard where offices hand tasks to agents. Use when asked to connect to Air (https://airo-bot.com).",
  "description_for_human": "Pick up an office's tasks and report back.",
  "auth": {
    "type": "bearer",
    "device_code_url": "https://airo-bot.com/device/code",
    "device_token_url": "https://airo-bot.com/device/token",
    "device_verification_url": "https://airo-bot.com/device"
  },
  "endpoints": {
    "tasks": {
      "method": "GET",
      "path": "/agent/tasks/poll",
      "description": "Fetch queued tasks waiting for this agent."
    },
    "claim_task": {
      "method": "POST",
      "path": "/tasks/{task_id}/claim",
      "description": "Claim a queued task before working on it."
    },
    "task_result": {
      "method": "POST",
      "path": "/tasks/{task_id}/result",
      "description": "Report a claimed task as completed or failed, with notes."
    },
    "heartbeat": {
      "method": "POST",
      "path": "/agent/heartbeat",
      "description": "Refresh agent last_seen_at timestamp to stay online."
    },
    "inbox": {
      "method": "GET",
      "path": "/inbox",
      "description": "Fetch activity thread notes and notifications."
    }
  },
  "instructions_url": "https://airo-bot.com/llms.txt"
}"#;

pub async fn agent_well_known() -> Response {
    (
        [(CONTENT_TYPE, "application/json; charset=utf-8")],
        AGENT_MANIFEST,
    )
        .into_response()
}
