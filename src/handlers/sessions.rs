//! The office chat's sessions: a room's list of them (filtered by state and
//! bot, with a count per filter), one session's messages a page at a time,
//! how far the person has read each, and what happened since their last
//! visit ("While you were away"). See `crate::sessions` for what a session
//! is. Every route checks the room the same way the room itself is checked:
//! its owner, or someone the office's owner invited.

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::Caller;
use crate::error::AppError;
use crate::models::{Note, Thread};
use crate::sessions::{row_select, SessionRow, STATE_SQL, VISIBLE_SQL};
use crate::state::AppState;

use super::threads::{find_thread, may_view, notes_json};
use super::{wants_html, JsonOrForm};

/// Sessions per page of the list.
const SESSIONS_PAGE: i64 = 30;
/// Messages per page of a session, by default and at most.
const NOTES_PAGE: i64 = 50;
const MAX_NOTES_PAGE: i64 = 200;

/// The room, when the caller may read it: missing is "not found", someone
/// else's is "forbidden", the same answers as the room itself gives.
async fn viewable_room(
    pool: &PgPool,
    caller: &Caller,
    thread_id: Uuid,
) -> Result<Thread, AppError> {
    let thread = find_thread(pool, thread_id)
        .await?
        .ok_or(AppError::NotFound)?;
    if !may_view(pool, Some(caller), &thread).await? {
        return Err(AppError::Forbidden);
    }
    Ok(thread)
}

/// A session and its room, when the caller may read the room.
async fn viewable_session(
    pool: &PgPool,
    caller: &Caller,
    task_id: Uuid,
) -> Result<(SessionRow, Thread), AppError> {
    let thread_id: Option<Uuid> = sqlx::query_scalar(&format!(
        "SELECT t.thread_id FROM tasks t WHERE t.id = $1 AND t.thread_id IS NOT NULL AND {VISIBLE_SQL}"
    ))
    .bind(task_id)
    .fetch_optional(pool)
    .await?
    .flatten();
    let thread = viewable_room(pool, caller, thread_id.ok_or(AppError::NotFound)?).await?;
    let row = sqlx::query_as::<_, SessionRow>(&format!("{} WHERE t.id = $2", row_select()))
        .bind(caller.user_id())
        .bind(task_id)
        .fetch_one(pool)
        .await?;
    Ok((row, thread))
}

/// Only a person keeps a reading place and a last visit; their bots read
/// with the API but do not move them.
fn person(caller: &Caller) -> Result<Uuid, AppError> {
    match caller {
        Caller::User(user) => Ok(user.id),
        Caller::Agent(_) => Err(AppError::Forbidden),
    }
}

fn chat_link(thread_id: Uuid, session: Option<Uuid>) -> String {
    match session {
        Some(id) => format!("/chat?room={thread_id}&session={id}"),
        None => format!("/chat?room={thread_id}"),
    }
}

// ---------- GET /threads/:id/sessions ----------

#[derive(Debug, Default, Deserialize)]
pub struct ListQuery {
    /// open (the default), needs_you, working, failed, done or all.
    #[serde(default)]
    pub show: Option<String>,
    /// Only this bot's sessions.
    #[serde(default)]
    pub bot: Option<Uuid>,
    /// `next_cursor` of the page before.
    #[serde(default)]
    pub cursor: Option<String>,
}

/// The states a filter shows; `None` for all of them.
fn states_for(show: &str) -> Result<Option<Vec<String>>, AppError> {
    let states: &[&str] = match show {
        "open" => &["needs_you", "working", "failed"],
        "needs_you" => &["needs_you"],
        "working" => &["working"],
        "failed" => &["failed"],
        "done" => &["done"],
        "all" => return Ok(None),
        _ => {
            return Err(AppError::BadRequest(
                "show must be open, needs_you, working, failed, done or all".into(),
            ))
        }
    };
    Ok(Some(states.iter().map(|s| s.to_string()).collect()))
}

/// A place in the list: the last row's activity time and id.
fn cursor_of(row: &SessionRow) -> String {
    format!("{}_{}", row.activity_at.timestamp_micros(), row.id)
}

fn parse_cursor(cursor: &str) -> Result<(DateTime<Utc>, Uuid), AppError> {
    let bad = || AppError::BadRequest("invalid cursor".into());
    let (micros, id) = cursor.split_once('_').ok_or_else(bad)?;
    let at = micros
        .parse::<i64>()
        .ok()
        .and_then(DateTime::<Utc>::from_timestamp_micros)
        .ok_or_else(bad)?;
    Ok((at, id.parse().map_err(|_| bad())?))
}

/// A room's sessions, most recently active first, 30 at a time, with how
/// many there are under each filter (for the bot chosen, if any).
pub async fn list_sessions(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path(thread_id): Path<Uuid>,
    Query(query): Query<ListQuery>,
) -> Result<Response, AppError> {
    let thread = viewable_room(&state.pool, &caller, thread_id).await?;
    if wants_html(&headers) {
        return Ok(Redirect::to(&chat_link(thread.id, None)).into_response());
    }
    let show = query.show.as_deref().unwrap_or("open");
    let states = states_for(show)?;
    let after = query.cursor.as_deref().map(parse_cursor).transpose()?;

    let mut rows = sqlx::query_as::<_, SessionRow>(&format!(
        "SELECT * FROM (
             {select}
             WHERE t.thread_id = $2 AND {VISIBLE_SQL}
               AND ($3::uuid IS NULL OR t.assigned_agent_id = $3)
         ) s
         WHERE ($4::text[] IS NULL OR s.state = ANY($4))
           AND ($5::timestamptz IS NULL OR (s.activity_at, s.id) < ($5, $6))
         ORDER BY s.activity_at DESC, s.id DESC
         LIMIT $7",
        select = row_select()
    ))
    .bind(caller.user_id())
    .bind(thread.id)
    .bind(query.bot)
    .bind(&states)
    .bind(after.map(|(at, _)| at))
    .bind(after.map(|(_, id)| id).unwrap_or_else(Uuid::nil))
    .bind(SESSIONS_PAGE + 1)
    .fetch_all(&state.pool)
    .await?;
    let next_cursor = if rows.len() as i64 > SESSIONS_PAGE {
        rows.truncate(SESSIONS_PAGE as usize);
        rows.last().map(cursor_of)
    } else {
        None
    };

    let by_state: Vec<(String, i64)> = sqlx::query_as(&format!(
        "SELECT {STATE_SQL} AS state, count(*) FROM tasks t
         WHERE t.thread_id = $1 AND {VISIBLE_SQL}
           AND ($2::uuid IS NULL OR t.assigned_agent_id = $2)
         GROUP BY 1"
    ))
    .bind(thread.id)
    .bind(query.bot)
    .fetch_all(&state.pool)
    .await?;
    let count = |s: &str| {
        by_state
            .iter()
            .filter(|(state, _)| state == s)
            .map(|(_, n)| n)
            .sum::<i64>()
    };
    let counts = json!({
        "open": count("needs_you") + count("working") + count("failed"),
        "needs_you": count("needs_you"),
        "working": count("working"),
        "failed": count("failed"),
        "done": count("done"),
        "all": by_state.iter().map(|(_, n)| n).sum::<i64>(),
    });

    Ok(Json(json!({
        "thread_id": thread.id,
        "show": show,
        "bot": query.bot,
        "sessions": rows,
        "counts": counts,
        "next_cursor": next_cursor,
    }))
    .into_response())
}

// ---------- GET /sessions/:id/notes ----------

#[derive(Debug, Default, Deserialize)]
pub struct NotesQuery {
    /// Only messages older than this one (by `seq`).
    #[serde(default)]
    pub before_seq: Option<i64>,
    /// At most this many messages (50 by default, 200 at most).
    #[serde(default)]
    pub limit: Option<i64>,
    /// Only messages containing these words (search in the session).
    #[serde(default)]
    pub q: Option<String>,
}

/// `text` as a literal ILIKE pattern piece.
fn like_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// One session's messages in reading order: the newest page, or with
/// `before_seq` the page just older, so the chat opens on the latest ones
/// and loads earlier ones without gaps or repeats. Also the session itself
/// and how far the caller has read it.
pub async fn session_notes(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path(task_id): Path<Uuid>,
    Query(query): Query<NotesQuery>,
) -> Result<Response, AppError> {
    let (session, thread) = viewable_session(&state.pool, &caller, task_id).await?;
    if wants_html(&headers) {
        return Ok(Redirect::to(&chat_link(thread.id, Some(session.id))).into_response());
    }
    let limit = query.limit.unwrap_or(NOTES_PAGE).clamp(1, MAX_NOTES_PAGE);
    let search = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(|q| {
            format!(
                "%{}%",
                like_escape(&q.chars().take(200).collect::<String>())
            )
        });
    let mut notes = sqlx::query_as::<_, Note>(
        "SELECT * FROM (
             SELECT * FROM notes
             WHERE task_id = $1 AND deleted_at IS NULL
               AND ($2::bigint IS NULL OR seq < $2)
               AND ($3::text IS NULL OR body ILIKE $3 ESCAPE '\\')
             ORDER BY seq DESC
             LIMIT $4
         ) newest
         ORDER BY seq ASC",
    )
    .bind(session.id)
    .bind(query.before_seq)
    .bind(&search)
    .bind(limit + 1)
    .fetch_all(&state.pool)
    .await?;
    let has_more = notes.len() as i64 > limit;
    if has_more {
        notes.remove(0);
    }
    // How many older messages the first page leaves out, from the
    // session's counter rather than a count.
    // TODO(air): as for a room, an older page or a search says null; the
    // web app subtracts what it loaded from the first page's number.
    let earlier: Option<i64> = match (has_more, query.before_seq, &search) {
        (false, _, _) => Some(0),
        (true, None, None) => Some((i64::from(session.note_count) - notes.len() as i64).max(1)),
        (true, _, _) => None,
    };
    let last_read_seq: i64 = sqlx::query_scalar(
        "SELECT last_read_seq FROM session_reads WHERE user_id = $1 AND task_id = $2",
    )
    .bind(caller.user_id())
    .bind(session.id)
    .fetch_optional(&state.pool)
    .await?
    .unwrap_or(0);
    let notes = notes_json(&state.pool, notes).await?;
    Ok(Json(json!({
        "session": session,
        "thread_id": thread.id,
        "notes": notes,
        "has_more": has_more,
        "earlier": earlier,
        "last_read_seq": last_read_seq,
    }))
    .into_response())
}

// ---------- POST /sessions/:id/read ----------

#[derive(Debug, Deserialize)]
pub struct ReadRequest {
    /// The newest message the person has seen.
    pub seq: i64,
    #[serde(default)]
    pub idempotency_key: Option<String>,
}

/// Moves the caller's reading place in a session forward (never back, and
/// never past its newest message). Repeating it changes nothing.
pub async fn mark_read(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path(task_id): Path<Uuid>,
    JsonOrForm(body): JsonOrForm<ReadRequest>,
) -> Result<Response, AppError> {
    crate::idempotency::key(&headers, body.idempotency_key.as_deref())?;
    let user_id = person(&caller)?;
    let (session, thread) = viewable_session(&state.pool, &caller, task_id).await?;
    let seq = body.seq.clamp(0, session.last_note_seq.unwrap_or(0));
    let last_read_seq: i64 = sqlx::query_scalar(
        "INSERT INTO session_reads (user_id, task_id, last_read_seq) VALUES ($1, $2, $3)
         ON CONFLICT (user_id, task_id) DO UPDATE
             SET last_read_seq = GREATEST(session_reads.last_read_seq, EXCLUDED.last_read_seq),
                 updated_at = now()
         RETURNING last_read_seq",
    )
    .bind(user_id)
    .bind(session.id)
    .bind(seq)
    .fetch_one(&state.pool)
    .await?;
    let unread: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM (
             SELECT 1 FROM notes
             WHERE task_id = $1 AND deleted_at IS NULL AND seq > $2
               AND author_user_id IS DISTINCT FROM $3
             LIMIT 100) u",
    )
    .bind(session.id)
    .bind(last_read_seq)
    .bind(user_id)
    .fetch_one(&state.pool)
    .await?;
    if wants_html(&headers) {
        return Ok(Redirect::to(&chat_link(thread.id, Some(session.id))).into_response());
    }
    Ok(Json(json!({
        "task_id": session.id,
        "last_read_seq": last_read_seq,
        "unread": unread,
    }))
    .into_response())
}

// ---------- GET /threads/:id/away, POST /threads/:id/away/seen ----------

/// The office a room's visits are kept for: its own, else its owner's
/// first one (a room made before offices).
async fn office_of(pool: &PgPool, thread: &Thread) -> Result<Option<Uuid>, AppError> {
    if thread.workspace_id.is_some() {
        return Ok(thread.workspace_id);
    }
    Ok(sqlx::query_scalar(
        "SELECT id FROM workspaces WHERE owner_user_id = $1 AND deleted_at IS NULL
         ORDER BY created_at ASC LIMIT 1",
    )
    .bind(thread.user_id)
    .fetch_optional(pool)
    .await?)
}

/// The person's last visit to the office, and, with `now`, records this
/// one. A first look counts as a visit, so the first summary starts from
/// it. The office's owner gets the member row offices are made with if it
/// is missing.
async fn visit(
    pool: &PgPool,
    office: Uuid,
    user_id: Uuid,
    now: bool,
) -> Result<Option<DateTime<Utc>>, AppError> {
    let mut tx = pool.begin().await?;
    let found: Option<Option<DateTime<Utc>>> = sqlx::query_scalar(
        "SELECT last_visit_at FROM workspace_members
         WHERE workspace_id = $1 AND user_id = $2 AND deleted_at IS NULL
         FOR UPDATE",
    )
    .bind(office)
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let before = match found {
        Some(before) => {
            if now || before.is_none() {
                sqlx::query(
                    "UPDATE workspace_members SET last_visit_at = now(), updated_at = now()
                     WHERE workspace_id = $1 AND user_id = $2 AND deleted_at IS NULL",
                )
                .bind(office)
                .bind(user_id)
                .execute(&mut *tx)
                .await?;
            }
            before
        }
        None => {
            sqlx::query(
                "INSERT INTO workspace_members (workspace_id, user_id, role, last_visit_at)
                 SELECT w.id, $2, 'owner', now() FROM workspaces w
                 WHERE w.id = $1 AND w.owner_user_id = $2
                 ON CONFLICT DO NOTHING",
            )
            .bind(office)
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
            None
        }
    };
    tx.commit().await?;
    Ok(before)
}

/// What happened in a room's sessions since the person's last visit to its
/// office: how many now need them, finished, or failed.
// TODO(air): a visit is recorded on "Mark seen" (and the first look), not
// on every open, so the line stays until the person dismisses it; counting
// every open would hide it before it is read.
pub async fn away(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path(thread_id): Path<Uuid>,
) -> Result<Response, AppError> {
    let thread = viewable_room(&state.pool, &caller, thread_id).await?;
    if wants_html(&headers) {
        return Ok(Redirect::to(&chat_link(thread.id, None)).into_response());
    }
    let since = match (&caller, office_of(&state.pool, &thread).await?) {
        (Caller::User(user), Some(office)) => visit(&state.pool, office, user.id, false).await?,
        _ => None,
    };
    let (need_you, finished, failed): (i64, i64, i64) = match since {
        None => (0, 0, 0),
        Some(since) => {
            sqlx::query_as(&format!(
                "SELECT count(*) FILTER (WHERE s.state = 'needs_you'),
                        count(*) FILTER (WHERE s.state = 'done'
                                           AND s.kind NOT IN ('chat', 'earlier')),
                        count(*) FILTER (WHERE s.state = 'failed')
                 FROM (
                     SELECT {STATE_SQL} AS state, COALESCE(t.payload->>'kind', '') AS kind
                     FROM tasks t
                     WHERE t.thread_id = $1 AND {VISIBLE_SQL} AND t.updated_at > $2
                 ) s"
            ))
            .bind(thread.id)
            .bind(since)
            .fetch_one(&state.pool)
            .await?
        }
    };
    Ok(Json(json!({
        "thread_id": thread.id,
        "since": since,
        "need_you": need_you,
        "finished": finished,
        "failed": failed,
    }))
    .into_response())
}

/// "Mark seen": the summary starts again from now. Repeating it is
/// harmless; an `Idempotency-Key` header is accepted like everywhere else.
pub async fn away_seen(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path(thread_id): Path<Uuid>,
) -> Result<Response, AppError> {
    crate::idempotency::key(&headers, None)?;
    let user_id = person(&caller)?;
    let thread = viewable_room(&state.pool, &caller, thread_id).await?;
    if let Some(office) = office_of(&state.pool, &thread).await? {
        visit(&state.pool, office, user_id, true).await?;
    }
    if wants_html(&headers) {
        return Ok(Redirect::to(&chat_link(thread.id, None)).into_response());
    }
    Ok(Json(json!({
        "thread_id": thread.id,
        "need_you": 0,
        "finished": 0,
        "failed": 0,
    }))
    .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_name_their_states() {
        assert_eq!(states_for("all").ok(), Some(None));
        assert_eq!(states_for("open").ok().flatten().map(|s| s.len()), Some(3));
        assert!(states_for("closed").is_err());
    }

    #[test]
    fn cursors_round_trip() {
        let id = Uuid::new_v4();
        let at = DateTime::<Utc>::from_timestamp_micros(1_765_000_000_123_456).unwrap();
        let text = format!("{}_{id}", at.timestamp_micros());
        let (back_at, back_id) = parse_cursor(&text).ok().unwrap();
        assert_eq!((back_at, back_id), (at, id));
        assert!(parse_cursor("nope").is_err());
        assert!(parse_cursor("12_not-a-uuid").is_err());
    }

    #[test]
    fn search_words_are_literal() {
        assert_eq!(like_escape("50%_off\\"), "50\\%\\_off\\\\");
    }
}
