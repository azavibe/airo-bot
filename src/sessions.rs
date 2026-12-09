//! Sessions: a room's messages grouped by the task they belong to.
//!
//! A session is a `tasks` row whose `thread_id` is the room: a bot's job, a
//! scheduled run, an approval, or a chat (executor `chat`, payload kind
//! `chat`) that closes after three hours of quiet. Every message written
//! goes into one, chosen by [`attach`], and [`count_note`] moves the
//! session's counters in the same transaction, the way `threads.note_count`
//! is kept, so a list of sessions never counts messages.

use std::future::Future;

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgConnection;
use uuid::Uuid;

/// A chat session closes after this many hours without a message.
pub const CHAT_QUIET_HOURS: i32 = 3;

/// A session's state in the list, from its task's status and outcome.
/// `needs_reply` is set while a bot waits on a person (a question, or a
/// job that needs an OK or is blocked) and cleared when a person writes.
pub const STATE_SQL: &str = "CASE
    WHEN t.status = 'waiting_approval' OR t.needs_reply THEN 'needs_you'
    WHEN t.status IN ('failed', 'cancelled') THEN 'failed'
    WHEN t.status = 'completed' OR t.outcome = 'nothing_to_do' THEN 'done'
    WHEN t.payload->>'kind' = 'chat'
         AND COALESCE(t.last_note_at, t.created_at) <= now() - interval '3 hours' THEN 'done'
    WHEN t.status IN ('queued', 'assigned', 'running') THEN 'working'
    ELSE 'done'
END";

/// The tasks of a room that are shown as sessions: not a scheduled run
/// that has not started, nor a desktop bot's internal reply request, nor
/// an "Earlier messages" left empty (each side of a desktop and cloud sync
/// made its own; their messages end up in one).
pub const VISIBLE_SQL: &str = "t.deleted_at IS NULL AND t.status <> 'scheduled'
    AND COALESCE(t.payload->>'kind', '') <> 'chat_reply'
    AND NOT (COALESCE(t.payload->>'kind', '') = 'earlier' AND t.note_count = 0)";

tokio::task_local! {
    static CURRENT: Uuid;
}

/// Runs `work` with `session` as where its messages go when they name no
/// session (a bot answering in a session, a job's run).
pub async fn within<F: Future>(session: Option<Uuid>, work: F) -> F::Output {
    match session {
        Some(id) => CURRENT.scope(id, work).await,
        None => work.await,
    }
}

/// The session the running work writes into, if any.
pub fn current() -> Option<Uuid> {
    CURRENT.try_with(|id| *id).ok()
}

/// Where a message goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pick {
    /// The running work's session; else a bot's task in progress in the
    /// room; else the room's chat that is still going; else a new chat.
    #[default]
    Auto,
    /// This session (checked to be the room's; otherwise as `Auto`).
    In(Uuid),
    /// A new chat session: a message sent from the list of sessions.
    New,
}

/// The session a new message in `thread_id` belongs to, starting a chat
/// session when none fits. `None` only for a room with no office to keep
/// tasks in. Run inside the transaction that writes the message.
pub async fn attach(
    conn: &mut PgConnection,
    thread_id: Uuid,
    pick: Pick,
    author_agent: Option<Uuid>,
    author_user: Option<Uuid>,
    body: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    let wanted = match pick {
        Pick::In(id) => Some(id),
        Pick::Auto => current(),
        Pick::New => None,
    };
    if let Some(id) = wanted {
        let found: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM tasks WHERE id = $1 AND thread_id = $2 AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(thread_id)
        .fetch_optional(&mut *conn)
        .await?;
        if found.is_some() {
            return Ok(found);
        }
    }
    if pick != Pick::New {
        // A bot posting while it works a task here.
        if let Some(agent) = author_agent {
            let working: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM tasks
                 WHERE thread_id = $1 AND assigned_agent_id = $2 AND deleted_at IS NULL
                   AND status IN ('assigned', 'running')
                   AND COALESCE(payload->>'kind', '') NOT IN ('chat', 'chat_reply', 'earlier')
                 ORDER BY updated_at DESC LIMIT 1",
            )
            .bind(thread_id)
            .bind(agent)
            .fetch_optional(&mut *conn)
            .await?;
            if working.is_some() {
                return Ok(working);
            }
        }
        // The room's chat, while it is still going.
        let open: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM tasks
             WHERE thread_id = $1 AND deleted_at IS NULL AND payload->>'kind' = 'chat'
               AND status = 'running'
               AND COALESCE(last_note_at, created_at) > now() - make_interval(hours => $2)
             ORDER BY COALESCE(last_note_at, created_at) DESC LIMIT 1",
        )
        .bind(thread_id)
        .bind(CHAT_QUIET_HOURS)
        .fetch_optional(&mut *conn)
        .await?;
        if open.is_some() {
            return Ok(open);
        }
    }
    // The room's quiet chats are over; a new one starts.
    sqlx::query(
        "UPDATE tasks SET status = 'completed', fsm_state = 'COMPLETED', updated_at = now()
         WHERE thread_id = $1 AND deleted_at IS NULL AND payload->>'kind' = 'chat'
           AND status = 'running'
           AND COALESCE(last_note_at, created_at) <= now() - make_interval(hours => $2)",
    )
    .bind(thread_id)
    .bind(CHAT_QUIET_HOURS)
    .execute(&mut *conn)
    .await?;
    let started: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO tasks (
            workspace_id, thread_id, title, status, fsm_state, executor, payload,
            created_by_actor_type, created_by_actor_id, assigned_agent_id
         )
         SELECT ws.id, t.id, $2, 'running', 'CLAIMED', 'chat', '{\"kind\": \"chat\"}'::jsonb,
                CASE WHEN $3::uuid IS NULL THEN 'user' ELSE 'agent' END,
                COALESCE($3, $4),
                COALESCE($3, (SELECT min(ta.agent_id::text)::uuid FROM thread_agents ta
                              WHERE ta.thread_id = t.id HAVING count(*) = 1))
         FROM threads t
         JOIN LATERAL (
             SELECT w.id FROM workspaces w
             WHERE w.id = t.workspace_id
                OR (t.workspace_id IS NULL AND w.owner_user_id = t.user_id AND w.deleted_at IS NULL)
             ORDER BY (w.id = t.workspace_id) DESC, w.created_at ASC
             LIMIT 1
         ) ws ON true
         WHERE t.id = $1
         RETURNING id",
    )
    .bind(thread_id)
    .bind(title_from(body))
    .bind(author_agent)
    .bind(author_user)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(started)
}

/// Counts a new message in its session: one more message, the newest one,
/// and whether a bot now waits on a person (it asked something) or a person
/// wrote, which ends the wait. Run in the transaction that wrote the message.
pub async fn count_note(
    conn: &mut PgConnection,
    task_id: Uuid,
    seq: i64,
    created_at: DateTime<Utc>,
    author_agent: Option<Uuid>,
    body: &str,
) -> Result<(), sqlx::Error> {
    let needs_reply = author_agent.is_some() && asks_question(body);
    sqlx::query(
        "UPDATE tasks SET note_count = note_count + 1,
                last_note_at = GREATEST(COALESCE(last_note_at, $3), $3),
                last_note_seq = GREATEST(COALESCE(last_note_seq, $2), $2),
                needs_reply = CASE WHEN $5::uuid IS NULL THEN false ELSE needs_reply OR $4 END,
                assigned_agent_id = COALESCE(assigned_agent_id, $5),
                updated_at = now()
         WHERE id = $1",
    )
    .bind(task_id)
    .bind(seq)
    .bind(created_at)
    .bind(needs_reply)
    .bind(author_agent)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// A deleted message leaves its session's count.
pub async fn uncount_note(conn: &mut PgConnection, task_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE tasks SET note_count = GREATEST(note_count - 1, 0), updated_at = now() WHERE id = $1",
    )
    .bind(task_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Tells the room's live listeners that a session changed.
pub fn announce(
    sender: &tokio::sync::broadcast::Sender<crate::state::NoteEvent>,
    thread_id: Uuid,
    task_id: Option<Uuid>,
) {
    if let Some(id) = task_id {
        let _ = sender.send(crate::state::NoteEvent::session_updated(thread_id, id));
    }
}

/// [`announce`] for a task known by its id (a decision, an outcome): the
/// room it belongs to, if any, is told.
pub async fn announce_task(
    pool: &sqlx::PgPool,
    sender: &tokio::sync::broadcast::Sender<crate::state::NoteEvent>,
    task_id: Uuid,
) {
    let thread: Option<Uuid> = sqlx::query_scalar("SELECT thread_id FROM tasks WHERE id = $1")
        .bind(task_id)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .flatten();
    if let Some(thread_id) = thread {
        announce(sender, thread_id, Some(task_id));
    }
}

/// A chat session's title: the first line of its first message, short.
pub fn title_from(body: &str) -> String {
    let line = body
        .lines()
        .map(|l| {
            l.replace("**", "")
                .trim()
                .trim_matches(|c: char| c == '_' || c == '#' || c == '>')
                .trim()
                .to_string()
        })
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    let mut title: String = line.chars().take(80).collect();
    if line.chars().count() > 80 {
        title = title.trim_end().to_string();
        title.push('…');
    }
    if title.is_empty() {
        "Chat".to_string()
    } else {
        title
    }
}

/// Whether a bot's message asks the person something, as the web app reads
/// it (`questionsIn` in web/src/utils/markdown.tsx): a "Question:" line, or
/// a last line that is a plain question.
pub fn asks_question(body: &str) -> bool {
    let lines: Vec<&str> = body.lines().collect();
    let marked = lines.iter().any(|line| {
        let l = line.trim().trim_start_matches("**").trim_start();
        let lower = l.to_lowercase();
        let rest = if let Some(r) = lower.strip_prefix("question") {
            r
        } else if let Some(r) = lower.strip_prefix('q') {
            r
        } else {
            return false;
        };
        let rest = rest
            .trim_start()
            .trim_start_matches(|c: char| c.is_ascii_digit());
        let rest = rest.trim_start();
        let Some(after) = rest.strip_prefix(':').or_else(|| rest.strip_prefix('：')) else {
            return false;
        };
        !after.trim_start_matches("**").trim().is_empty()
    });
    if marked {
        return true;
    }
    let Some(last) = lines.iter().rev().map(|l| l.trim()).find(|l| !l.is_empty()) else {
        return false;
    };
    let listish = last.starts_with(['-', '*', '•', '>', '#']) || last.starts_with("**") || {
        let digits = last.chars().take_while(|c| c.is_ascii_digit()).count();
        digits > 0 && matches!(last[digits..].chars().next(), Some('.') | Some(')'))
    };
    last.ends_with('?')
        && last.chars().count() <= 300
        && !listish
        && !last.contains(['"', '“', '”'])
}

/// A session as the list shows it, for one viewer (`unread`).
#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
pub struct SessionRow {
    pub id: Uuid,
    pub thread_id: Uuid,
    pub title: String,
    /// needs_you, working, failed or done.
    pub state: String,
    pub status: String,
    pub outcome: Option<String>,
    pub outcome_note: Option<String>,
    /// chat, chat_job, scheduled, earlier, … (the task's payload kind).
    pub kind: Option<String>,
    pub executor: String,
    pub bot_id: Option<Uuid>,
    pub bot_name: Option<String>,
    pub note_count: i32,
    /// Messages after the viewer's last read one, not their own (at most 100).
    pub unread: i64,
    pub last_note_at: Option<DateTime<Utc>>,
    pub last_note_seq: Option<i64>,
    /// The first line of the newest message.
    pub preview: Option<String>,
    /// Where the job came from, when the server knows: the app a proposed
    /// change is for.
    // TODO(air): only app changes name their source; a scheduled job or a
    // delegated one could name its schedule or the person who asked, at the
    // cost of storing it on the task.
    pub source: Option<String>,
    /// The approval this session waits on or decided, if any.
    pub approval_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// When anything last happened: the newest message, else the start.
    pub activity_at: DateTime<Utc>,
}

/// The columns of [`SessionRow`] for `tasks t`; `$1` is the viewer.
pub fn row_select() -> String {
    format!(
        "SELECT t.id, t.thread_id, t.title, {STATE_SQL} AS state, t.status, t.outcome,
                t.outcome_note, t.payload->>'kind' AS kind, t.executor,
                t.assigned_agent_id AS bot_id, a.name AS bot_name, t.note_count,
                (SELECT count(*) FROM (
                    SELECT 1 FROM notes n
                    WHERE n.task_id = t.id AND n.deleted_at IS NULL
                      AND n.seq > COALESCE(r.last_read_seq, 0)
                      AND n.author_user_id IS DISTINCT FROM $1
                    LIMIT 100) u) AS unread,
                t.last_note_at, t.last_note_seq,
                left(split_part(btrim(ln.body), E'\\n', 1), 160) AS preview,
                (SELECT oa.title FROM office_apps oa
                 WHERE oa.workspace_id = t.workspace_id AND oa.slug = t.payload->>'app_slug'
                   AND t.payload->>'kind' = 'record_change') AS source,
                (SELECT ap.id FROM approvals ap WHERE ap.task_id = t.id AND ap.deleted_at IS NULL
                 ORDER BY ap.created_at DESC LIMIT 1) AS approval_id,
                t.created_at, t.updated_at,
                COALESCE(t.last_note_at, t.created_at) AS activity_at
         FROM tasks t
         LEFT JOIN agents a ON a.id = t.assigned_agent_id
         LEFT JOIN session_reads r ON r.task_id = t.id AND r.user_id = $1
         LEFT JOIN notes ln ON ln.thread_id = t.thread_id AND ln.seq = t.last_note_seq
                           AND ln.deleted_at IS NULL"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn questions_are_read_like_the_web_app() {
        assert!(asks_question("Here is the plan.\nShall I send it?"));
        assert!(asks_question("**Question:** Which price list?\nThanks"));
        assert!(asks_question("Q1: Which day works?"));
        assert!(!asks_question("Sent the invoice."));
        assert!(!asks_question("- Is this a list item?"));
        assert!(!asks_question("1. What about this?"));
        assert!(!asks_question("She asked \"why?\""));
        assert!(!asks_question("Quick note: done."));
        assert!(!asks_question(""));
    }

    #[test]
    fn chat_titles_are_the_first_line() {
        assert_eq!(
            title_from("\n  **Find 5 leads** in Lyon\nmore"),
            "Find 5 leads in Lyon"
        );
        assert_eq!(title_from(""), "Chat");
        let long = "a".repeat(100);
        assert_eq!(title_from(&long).chars().count(), 81);
    }
}
