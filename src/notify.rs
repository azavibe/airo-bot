//! Telling the owner when something needs them, wherever they are.
//!
//! What counts: an approval waiting (a bot's change to a record, an
//! improvement, a server job), a bot's question to them, and a job that
//! needs their OK, is blocked or failed. Each becomes a notification with
//! its own words and link. It goes to their phone and browsers at once
//! (Web Push, `push.rs`) and, by email, in one message with the others
//! they haven't dealt with a few minutes later, at most every 15 minutes.
//! Something already dealt with (the approval decided, the question
//! answered) is left out of the email.
//!
//! TODO(air): only the office's owner is told; members who may decide
//! approvals could be too, at the cost of asking each how much they want.

use std::time::Duration;

use axum::extract::State;
use axum::http::HeaderMap;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::Caller;
use crate::error::AppError;
use crate::state::AppState;

/// How often the loop pushes and emails.
const TICK: Duration = Duration::from_secs(20);
/// Time to see something in the app before it is emailed.
const EMAIL_AFTER_MINUTES: i32 = 3;
/// At most one email per person this often.
const EMAIL_EVERY_MINUTES: i32 = 15;
/// Lines in one email.
const EMAIL_ITEMS: i64 = 20;

/// One notification: what it says and where it leads.
pub struct Notice<'a> {
    /// `approval`, `bot_question`, `job_needs_you` or `job_failed`.
    pub kind: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    pub href: &'a str,
    /// What it is about: `approval` or `thread`, and its id.
    pub target_type: &'a str,
    pub target_id: Uuid,
    /// The same key twice is one notification.
    pub key: String,
    /// Push it to their phone (false: they are in that chat right now, so
    /// only the email, if it is still open later).
    pub push: bool,
}

fn cut(text: &str, max: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= max {
        text
    } else {
        format!("{}…", text.chars().take(max - 1).collect::<String>())
    }
}

/// Keeps a notification for `user_id`; the loop pushes and emails it.
pub async fn queue(pool: &PgPool, user_id: Uuid, notice: Notice<'_>) -> Option<Uuid> {
    let result = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO notifications
            (user_id, kind, target_type, target_id, idempotency_key, title, body, href, pushed_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, CASE WHEN $9 THEN NULL ELSE now() END)
         ON CONFLICT (user_id, idempotency_key)
           WHERE idempotency_key IS NOT NULL AND deleted_at IS NULL
         DO NOTHING
         RETURNING id",
    )
    .bind(user_id)
    .bind(notice.kind)
    .bind(notice.target_type)
    .bind(notice.target_id)
    .bind(&notice.key)
    .bind(cut(notice.title, 120))
    .bind(cut(notice.body, 500))
    .bind(notice.href)
    .bind(notice.push)
    .fetch_optional(pool)
    .await;
    match result {
        Ok(id) => id,
        Err(error) => {
            tracing::warn!(?error, kind = notice.kind, "notification not kept");
            None
        }
    }
}

/// The owner wrote in this chat in the last two minutes: they are there.
async fn owner_is_here(pool: &PgPool, thread_id: Uuid, owner: Uuid) -> bool {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM notes WHERE thread_id = $1 AND author_user_id = $2
                        AND created_at > now() - interval '2 minutes')",
    )
    .bind(thread_id)
    .bind(owner)
    .fetch_one(pool)
    .await
    .unwrap_or(false)
}

/// An approval was just made: its office's owner is told.
pub async fn approval_waiting(pool: &PgPool, approval_id: Uuid) {
    let row: Option<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT w.owner_user_id, w.name, a.requested_action, a.requested_by
         FROM approvals a JOIN workspaces w ON w.id = a.workspace_id
         WHERE a.id = $1 AND a.status = 'pending'",
    )
    .bind(approval_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();
    let Some((owner, office, action, by)) = row else {
        return;
    };
    let by = match by.trim().trim_start_matches("agent:") {
        "office-bot" => String::new(),
        name => name.replace('_', " "),
    };
    let title = if by.trim().is_empty() {
        format!("Needs your OK · {office}")
    } else {
        format!("{by} needs your OK · {office}")
    };
    queue(
        pool,
        owner,
        Notice {
            kind: "approval",
            title: &title,
            body: &action,
            href: "/approvals",
            target_type: "approval",
            target_id: approval_id,
            key: format!("approval:{approval_id}"),
            push: true,
        },
    )
    .await;
}

/// A bot's message to the owner asks something of them: a question, or a
/// job that needs their OK, is blocked or failed.
pub async fn bot_needs_owner(
    pool: &PgPool,
    thread_id: Uuid,
    session: Option<Uuid>,
    note_key: &str,
    bot: &str,
    kind: &'static str,
    text: &str,
) {
    let row: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT w.owner_user_id, w.name FROM threads t JOIN workspaces w ON w.id = t.workspace_id
         WHERE t.id = $1 AND w.deleted_at IS NULL",
    )
    .bind(thread_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();
    let Some((owner, office)) = row else {
        return;
    };
    // A job that needs the owner's OK has usually just made an approval,
    // which they are told about already.
    if kind == "job_needs_you" {
        let approval_made: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM approvals a JOIN threads t ON t.workspace_id = a.workspace_id
                            WHERE t.id = $1 AND a.status = 'pending' AND a.deleted_at IS NULL
                              AND a.created_at > now() - interval '2 minutes')",
        )
        .bind(thread_id)
        .fetch_one(pool)
        .await
        .unwrap_or(false);
        if approval_made {
            return;
        }
    }
    let title = match kind {
        "bot_question" => format!("{bot} asks · {office}"),
        "job_failed" => format!("{bot}: a job failed · {office}"),
        _ => format!("{bot} needs you · {office}"),
    };
    let push = !owner_is_here(pool, thread_id, owner).await;
    queue(
        pool,
        owner,
        Notice {
            kind,
            title: &title,
            body: text,
            // Opens the session it happened in.
            href: &match session {
                Some(session) => format!("/chat?room={thread_id}&session={session}"),
                None => format!("/chat?room={thread_id}"),
            },
            target_type: "thread",
            target_id: thread_id,
            key: format!("{kind}:{note_key}"),
            push,
        },
    )
    .await;
}

/// The question in a bot's message: its last line starting "Question:".
pub fn question_in(body: &str) -> Option<String> {
    body.lines()
        .rev()
        .map(|l| l.trim().trim_start_matches(['*', '_', ' ']))
        .find_map(|l| {
            l.strip_prefix("Question:").map(|q| {
                q.trim_matches(|c: char| c == '*' || c == '_' || c.is_whitespace())
                    .to_string()
            })
        })
        .filter(|q| !q.is_empty())
}

/// Pushes what is new and emails what is still open.
pub async fn run_loop(state: AppState) {
    tracing::info!("notifications loop starting");
    loop {
        tokio::time::sleep(TICK).await;
        tick(&state).await;
    }
}

/// One round: new approvals become notifications, new notifications are
/// pushed, and what is still open is emailed.
pub async fn tick(state: &AppState) {
    if let Err(error) = notice_new_approvals(&state.pool).await {
        tracing::warn!(?error, "notifications: approvals tick failed");
    }
    if let Err(error) = push_new(state).await {
        tracing::warn!(?error, "notifications: push tick failed");
    }
    if let Err(error) = email_open(state).await {
        tracing::warn!(?error, "notifications: email tick failed");
    }
}

/// Approvals made in the last ten minutes that their owner wasn't told
/// about yet, wherever they were made (a bot's change to a record, an
/// improvement, a server job).
async fn notice_new_approvals(pool: &PgPool) -> Result<(), sqlx::Error> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT a.id FROM approvals a JOIN workspaces w ON w.id = a.workspace_id
         WHERE a.status = 'pending' AND a.deleted_at IS NULL
           AND a.created_at > now() - interval '10 minutes'
           AND NOT EXISTS (
               SELECT 1 FROM notifications n
               WHERE n.user_id = w.owner_user_id
                 AND n.idempotency_key = 'approval:' || a.id::text
                 AND n.deleted_at IS NULL)
         ORDER BY a.created_at LIMIT 100",
    )
    .fetch_all(pool)
    .await?;
    for id in ids {
        approval_waiting(pool, id).await;
    }
    Ok(())
}

/// New notifications to phones and browsers, each tried once: a phone that
/// is off gets it from the push service when it is back.
async fn push_new(state: &AppState) -> Result<(), sqlx::Error> {
    if state.push.public_key().is_none() {
        return Ok(());
    }
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM notifications
         WHERE pushed_at IS NULL AND read_at IS NULL AND deleted_at IS NULL AND title IS NOT NULL
           AND created_at > now() - interval '10 minutes'
         ORDER BY created_at LIMIT 100",
    )
    .fetch_all(&state.pool)
    .await?;
    if ids.is_empty() {
        return Ok(());
    }
    for id in &ids {
        if let Err(error) = crate::handlers::web::deliver_notification(state, *id).await {
            tracing::warn!(?error, %id, "notification not pushed");
        }
    }
    sqlx::query(
        "UPDATE notifications SET pushed_at = now(), updated_at = now()
         WHERE id = ANY($1) AND pushed_at IS NULL",
    )
    .bind(&ids)
    .execute(&state.pool)
    .await?;
    Ok(())
}

/// SQL: a notification still open (the approval undecided, the owner
/// hasn't written in that chat since).
const STILL_OPEN: &str = "(
      (n.target_type = 'approval' AND EXISTS (
           SELECT 1 FROM approvals a WHERE a.id = n.target_id AND a.status = 'pending'))
   OR (n.target_type = 'thread' AND NOT EXISTS (
           SELECT 1 FROM notes x WHERE x.thread_id = n.target_id
             AND x.author_user_id = n.user_id AND x.created_at > n.created_at))
)";

/// One email per person with what is still open after a few minutes.
async fn email_open(state: &AppState) -> Result<(), sqlx::Error> {
    if !state.mailer.configured() {
        return Ok(());
    }
    let people: Vec<(Uuid, String)> = sqlx::query_as(&format!(
        "UPDATE users u SET last_notify_email_at = now()
         WHERE u.id IN (
             SELECT u2.id FROM users u2
             WHERE u2.notify_email AND u2.deleted_at IS NULL AND u2.email IS NOT NULL
               AND (u2.last_notify_email_at IS NULL
                    OR u2.last_notify_email_at < now() - make_interval(mins => $2))
               AND EXISTS (
                   SELECT 1 FROM notifications n
                   WHERE n.user_id = u2.id AND n.emailed_at IS NULL AND n.read_at IS NULL
                     AND n.deleted_at IS NULL AND n.title IS NOT NULL
                     AND n.created_at < now() - make_interval(mins => $1)
                     AND n.created_at > now() - interval '2 days'
                     AND {STILL_OPEN})
             LIMIT 50
             FOR UPDATE SKIP LOCKED)
         RETURNING u.id, u.email::text"
    ))
    .bind(EMAIL_AFTER_MINUTES)
    .bind(EMAIL_EVERY_MINUTES)
    .fetch_all(&state.pool)
    .await?;
    for (user, email) in people {
        let items: Vec<(Uuid, String, String, String)> = sqlx::query_as(&format!(
            "SELECT n.id, n.title, COALESCE(n.body, ''), COALESCE(n.href, '/') FROM notifications n
             WHERE n.user_id = $1 AND n.emailed_at IS NULL AND n.read_at IS NULL
               AND n.deleted_at IS NULL AND n.title IS NOT NULL
               AND n.created_at < now() - make_interval(mins => $2)
               AND n.created_at > now() - interval '2 days'
               AND {STILL_OPEN}
             ORDER BY n.created_at LIMIT $3"
        ))
        .bind(user)
        .bind(EMAIL_AFTER_MINUTES)
        .bind(EMAIL_ITEMS)
        .fetch_all(&state.pool)
        .await?;
        if items.is_empty() {
            continue;
        }
        let base = state.config.app_base_url.trim_end_matches('/');
        let subject = if items.len() == 1 {
            items[0].1.clone()
        } else {
            format!("{} things need you in Airobot", items.len())
        };
        let digest = crate::email::Email {
            preheader: items
                .iter()
                .map(|i| i.1.as_str())
                .collect::<Vec<_>>()
                .join(" · "),
            heading: if items.len() == 1 {
                "Something is waiting for you".into()
            } else {
                format!("{} things are waiting for you", items.len())
            },
            paragraphs: vec!["Your bots need you to look at these in Airobot.".into()],
            items: items
                .iter()
                .map(|(_, title, body, href)| crate::email::EmailItem {
                    title: title.clone(),
                    body: body.clone(),
                    url: format!("{base}{href}"),
                })
                .collect(),
            button: Some(crate::email::EmailLink {
                label: "Open Airobot".into(),
                url: format!("{base}/"),
            }),
            footer: Some(crate::email::EmailFooter {
                text: "You get these emails when something has waited for you for a few minutes and you haven't seen it in Airobot.".into(),
                link: Some(crate::email::EmailLink {
                    label: "Notification settings".into(),
                    url: format!("{base}/settings"),
                }),
            }),
            subject,
            ..Default::default()
        };
        match state.mailer.send_notification(&email, &digest).await {
            Ok(()) => {
                let ids: Vec<Uuid> = items.iter().map(|i| i.0).collect();
                sqlx::query("UPDATE notifications SET emailed_at = now(), updated_at = now() WHERE id = ANY($1)")
                    .bind(&ids)
                    .execute(&state.pool)
                    .await?;
            }
            Err(error) => tracing::warn!(%user, %error, "notification email not sent"),
        }
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct NotifySettings {
    /// Email what needs you.
    pub email: bool,
    #[serde(default)]
    pub idempotency_key: Option<String>,
}

/// PUT /api/me/notifications -- turns notification email on or off.
pub async fn save_settings(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Json(body): Json<NotifySettings>,
) -> Result<Json<Value>, AppError> {
    crate::idempotency::key(&headers, body.idempotency_key.as_deref())?;
    let Caller::User(user) = caller else {
        return Err(AppError::Forbidden);
    };
    sqlx::query("UPDATE users SET notify_email = $2, updated_at = now() WHERE id = $1")
        .bind(user.id)
        .bind(body.email)
        .execute(&state.pool)
        .await?;
    Ok(Json(json!({ "email": body.email })))
}

/// GET /api/me/notifications -- whether notification email is on, and what
/// this server can send (push needs VAPID keys, email needs SMTP).
pub async fn get_settings(
    State(state): State<AppState>,
    caller: Caller,
) -> Result<Json<Value>, AppError> {
    let Caller::User(user) = caller else {
        return Err(AppError::Forbidden);
    };
    let email: bool = sqlx::query_scalar("SELECT notify_email FROM users WHERE id = $1")
        .bind(user.id)
        .fetch_one(&state.pool)
        .await?;
    Ok(Json(json!({
        "email": email,
        "email_available": state.mailer.configured(),
        "push_available": state.push.public_key().is_some(),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bots_question_is_its_last_question_line() {
        assert_eq!(
            question_in("Drafted it.\n\nQuestion: Send it to all 12 leads?").as_deref(),
            Some("Send it to all 12 leads?")
        );
        assert_eq!(
            question_in("**Question:** Which price list?").as_deref(),
            Some("Which price list?")
        );
        assert!(question_in("No questions here.").is_none());
        assert!(question_in("Question:   ").is_none());
    }

    #[test]
    fn long_text_is_cut_on_a_character() {
        assert_eq!(cut("a  b\n c", 10), "a b c");
        assert_eq!(cut(&"é".repeat(20), 5).chars().count(), 5);
    }
}
