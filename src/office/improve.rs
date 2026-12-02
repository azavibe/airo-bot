//! Improving the team, with the owner's OK.
//!
//! The Architect looks at how the office worked: what the owner corrected
//! (feedback on replies, rejected approvals and their reasons), how the
//! bots' jobs ended, and each bot's character. It proposes at most a few
//! changes, each one rule for one bot and why, as `IMPROVE @handle: rule —
//! because …` lines in the office chat. Each proposal waits as an approval
//! ("Improve Sales Lead: …"); approved, the rule is added to that bot's
//! character, which it follows from its next answer. Nothing changes
//! without the owner.
//!
//! The review is the office's, not one bot's: one look at the whole team
//! sees who repeats a mistake and keeps two bots from getting the same rule.
//! TODO(air): it runs when the owner asks; running it with the weekly
//! report would find problems sooner, at the cost of an AI call a week.

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::Caller;
use crate::error::AppError;
use crate::state::AppState;

/// Proposals one review may make.
const MAX_PROPOSALS: usize = 3;
/// Characters of one rule.
const MAX_RULE_CHARS: usize = 300;
/// A bot's character stays under this many characters.
const MAX_INSTRUCTIONS_CHARS: usize = 8000;

/// One `IMPROVE @handle: rule — because reason` line: (handle, rule, reason).
fn parse_line(line: &str) -> Option<(String, String, String)> {
    let trimmed = line
        .trim()
        .trim_start_matches(['-', '*', ' '])
        .trim_matches('*')
        .trim();
    let rest = trimmed.strip_prefix("IMPROVE ")?;
    let (who, what) = rest.split_once(':')?;
    let handle = who.trim().trim_start_matches('@').to_ascii_lowercase();
    if handle.is_empty() || handle.contains(char::is_whitespace) {
        return None;
    }
    let what = what.trim();
    let (rule, reason) = ["— because", "- because", "because"]
        .iter()
        .find_map(|sep| what.split_once(sep))
        .map(|(r, why)| {
            (
                r.trim().trim_end_matches([',', ';', '—', '-']).trim(),
                why.trim(),
            )
        })
        .unwrap_or((what, ""));
    let rule: String = rule.chars().take(MAX_RULE_CHARS).collect();
    (!rule.is_empty()).then(|| (handle, rule, reason.chars().take(300).collect()))
}

/// Takes the Architect's `IMPROVE` lines out of its answer and keeps each
/// as an approval. Returns the answer and a line saying what waits.
pub async fn apply(pool: &PgPool, thread_id: Uuid, agent_id: Uuid, body: &str) -> (String, usize) {
    if !body.contains("IMPROVE ") {
        return (body.to_string(), 0);
    }
    let architect: bool = sqlx::query_scalar("SELECT name = $2 FROM agents WHERE id = $1")
        .bind(agent_id)
        .bind(super::group::ARCHITECT_NAME)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .unwrap_or(false);
    if !architect {
        return (body.to_string(), 0);
    }
    let office: Option<Uuid> = sqlx::query_scalar("SELECT workspace_id FROM threads WHERE id = $1")
        .bind(thread_id)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .flatten();
    let Some(office) = office else {
        return (body.to_string(), 0);
    };
    let team = super::group::roster(pool, thread_id, agent_id)
        .await
        .unwrap_or_default();
    let mut kept = Vec::new();
    let mut made = 0;
    for line in body.lines() {
        let Some((handle, rule, reason)) = parse_line(line) else {
            kept.push(line);
            continue;
        };
        // A proposal for a bot that isn't on this team is dropped.
        let Some(bot) = team.iter().find(|t| t.handle == handle) else {
            continue;
        };
        if made >= MAX_PROPOSALS {
            continue;
        }
        match propose(
            pool, office, thread_id, agent_id, bot.id, &bot.name, &rule, &reason,
        )
        .await
        {
            Ok(()) => made += 1,
            Err(error) => tracing::warn!(?error, "improvement not kept"),
        }
    }
    let mut text = kept.join("\n").trim().to_string();
    if made > 0 {
        let line = if made == 1 {
            "I proposed 1 improvement. It waits for your OK in Approvals.".to_string()
        } else {
            format!("I proposed {made} improvements. They wait for your OK in Approvals.")
        };
        text = if text.is_empty() {
            line
        } else {
            format!("{text}\n\n{line}")
        };
    }
    (text, made)
}

/// Keeps one proposal as an approval (and its job, waiting).
#[allow(clippy::too_many_arguments)]
async fn propose(
    pool: &PgPool,
    office: Uuid,
    thread_id: Uuid,
    architect: Uuid,
    bot: Uuid,
    bot_name: &str,
    rule: &str,
    reason: &str,
) -> Result<(), sqlx::Error> {
    let what: String = if reason.is_empty() {
        format!("Improve {bot_name}: add “{rule}”")
    } else {
        format!("Improve {bot_name}: add “{rule}” (because {reason})")
    }
    .chars()
    .take(500)
    .collect();
    let changes = json!({ "kind": "improve", "agent_id": bot, "rule": rule, "reason": reason });
    let mut tx = pool.begin().await?;
    let task_id: Uuid = sqlx::query_scalar(
        "INSERT INTO tasks (workspace_id, thread_id, title, status, payload, created_by_actor_type,
                            created_by_actor_id, assigned_agent_id, executor, fsm_state)
         VALUES ($1, $2, $3, 'waiting_approval', $4, 'agent', $5, $5, 'chat', 'WAITING_APPROVAL')
         RETURNING id",
    )
    .bind(office)
    .bind(thread_id)
    .bind(what.chars().take(200).collect::<String>())
    .bind(&changes)
    .bind(architect)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO approvals (workspace_id, task_id, requested_action, risk_level, requested_by, changes)
         VALUES ($1, $2, $3, 'low', $4, $5)",
    )
    .bind(office)
    .bind(task_id)
    .bind(&what)
    .bind(super::group::ARCHITECT_NAME)
    .bind(&changes)
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

/// After the owner decided an improvement: approved, the rule (the owner's
/// edited one, when given) joins the bot's character; its job ends either
/// way. False when the approval isn't an improvement.
pub async fn finish(
    pool: &PgPool,
    approval_id: Uuid,
    approved: bool,
    edited: Option<&Map<String, Value>>,
) -> Result<bool, AppError> {
    let row: Option<(Uuid, Uuid, Option<Value>)> =
        sqlx::query_as("SELECT task_id, workspace_id, changes FROM approvals WHERE id = $1")
            .bind(approval_id)
            .fetch_optional(pool)
            .await?;
    let Some((task_id, office, Some(changes))) = row else {
        return Ok(false);
    };
    if changes["kind"] != "improve" {
        return Ok(false);
    }
    if !approved {
        sqlx::query(
            "UPDATE tasks SET status = 'failed', fsm_state = 'FAILED',
                    outcome_note = 'you rejected it', updated_at = now()
             WHERE id = $1",
        )
        .bind(task_id)
        .execute(pool)
        .await?;
        return Ok(true);
    }
    let rule = edited
        .and_then(|e| e.get("rule"))
        .and_then(Value::as_str)
        .or_else(|| changes["rule"].as_str())
        .map(|r| r.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|r| !r.is_empty())
        .map(|r| r.chars().take(MAX_RULE_CHARS).collect::<String>());
    let bot: Option<Uuid> = changes["agent_id"].as_str().and_then(|s| s.parse().ok());
    let (Some(rule), Some(bot)) = (rule, bot) else {
        return Ok(true);
    };
    // The bot must still be in this office's team.
    let current: Option<Option<String>> = sqlx::query_scalar(
        "SELECT a.instructions FROM agents a
         WHERE a.id = $1 AND a.deleted_at IS NULL AND EXISTS (
             SELECT 1 FROM thread_agents ta JOIN threads t ON t.id = ta.thread_id
             WHERE ta.agent_id = a.id AND t.workspace_id = $2 AND t.deleted_at IS NULL)",
    )
    .bind(bot)
    .bind(office)
    .fetch_optional(pool)
    .await?;
    let Some(current) = current else {
        return Ok(true);
    };
    let current = current.unwrap_or_default();
    let note = if current.contains(&rule) {
        "it already had that rule"
    } else if current.chars().count() + rule.chars().count() + 3 > MAX_INSTRUCTIONS_CHARS {
        "its character is full; shorten it first"
    } else {
        let next = if current.trim().is_empty() {
            format!("- {rule}")
        } else {
            format!("{}\n- {rule}", current.trim_end())
        };
        sqlx::query("UPDATE agents SET instructions = $2, updated_at = now() WHERE id = $1")
            .bind(bot)
            .bind(next)
            .execute(pool)
            .await?;
        "added to its character"
    };
    sqlx::query(
        "UPDATE tasks SET status = 'completed', fsm_state = 'COMPLETED', outcome = 'done',
                outcome_note = $2, updated_at = now()
         WHERE id = $1",
    )
    .bind(task_id)
    .bind(note)
    .execute(pool)
    .await?;
    Ok(true)
}

/// A recent job: its title, outcome, the outcome's note and its bot.
type JobRow = (String, Option<String>, Option<String>, Option<String>);

/// What the Architect reviews: each bot's character, what the owner
/// corrected and how the bots' jobs ended lately.
async fn review_brief(pool: &PgPool, office: Uuid, chat: Uuid, architect: Uuid) -> String {
    let team = super::group::roster(pool, chat, architect)
        .await
        .unwrap_or_default();
    let mut out = String::from(
        "Review how this office's team worked and propose improvements.\n\n## The team\n",
    );
    for t in &team {
        let character: Option<String> =
            sqlx::query_scalar("SELECT instructions FROM agents WHERE id = $1")
                .bind(t.id)
                .fetch_optional(pool)
                .await
                .ok()
                .flatten()
                .flatten();
        let character: String = character
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(400)
            .collect();
        out.push_str(&format!("- {} (@{}): {}\n", t.name, t.handle, character));
    }
    let lessons: Vec<(String, String)> = sqlx::query_as(
        "SELECT rule, source FROM workspace_lessons
         WHERE workspace_id = $1 AND deleted_at IS NULL
         ORDER BY created_at DESC LIMIT 20",
    )
    .bind(office)
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    out.push_str("\n## What the owner corrected\n");
    if lessons.is_empty() {
        out.push_str("(nothing yet)\n");
    }
    for (rule, source) in &lessons {
        let rule: String = rule.chars().take(240).collect();
        out.push_str(&format!("- {rule} ({})\n", source.replace('_', " ")));
    }
    let rejected: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT requested_action, reason FROM approvals
         WHERE workspace_id = $1 AND status = 'rejected' AND deleted_at IS NULL
           AND decided_at > now() - interval '30 days'
         ORDER BY decided_at DESC LIMIT 10",
    )
    .bind(office)
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    if !rejected.is_empty() {
        out.push_str("\n## What the owner turned down\n");
        for (what, why) in &rejected {
            let what: String = what.chars().take(200).collect();
            match why.as_deref().filter(|w| !w.trim().is_empty()) {
                Some(why) => out.push_str(&format!(
                    "- {what}: \"{}\"\n",
                    why.chars().take(200).collect::<String>()
                )),
                None => out.push_str(&format!("- {what}\n")),
            }
        }
    }
    let jobs: Vec<JobRow> = sqlx::query_as(
        "SELECT t.title, t.outcome, t.outcome_note, a.name FROM tasks t
         LEFT JOIN agents a ON a.id = t.assigned_agent_id
         WHERE t.workspace_id = $1 AND t.deleted_at IS NULL AND t.outcome IS NOT NULL
           AND t.created_at > now() - interval '30 days'
         ORDER BY t.created_at DESC LIMIT 15",
    )
    .bind(office)
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    if !jobs.is_empty() {
        out.push_str("\n## How recent jobs ended\n");
        for (title, outcome, note, bot) in &jobs {
            out.push_str(&format!(
                "- {}: {} — {}{}\n",
                bot.as_deref().unwrap_or("A bot"),
                title.chars().take(120).collect::<String>(),
                outcome.as_deref().unwrap_or("").replace('_', " "),
                note.as_deref()
                    .map(|n| format!(" ({})", n.chars().take(120).collect::<String>()))
                    .unwrap_or_default()
            ));
        }
    }
    out.push_str(&format!(
        "\n## What to write\nPropose at most {MAX_PROPOSALS} improvements, only where the notes above show a real, \
         repeated problem or a correction from the owner. Each is one short rule to add to one bot's character, \
         on its own line, exactly:\nIMPROVE @handle: <the rule, as an instruction to the bot> — because <the evidence above>\n\
         Each waits for the owner's OK. If nothing needs changing, say so in one short line and propose nothing."
    ));
    out
}

#[derive(Debug, Default, Deserialize)]
pub struct ImproveRequest {
    pub idempotency_key: Option<String>,
}

/// POST /api/offices/:id/improve -- the Architect reviews the office's
/// team in its group chat and proposes improvements, each waiting for the
/// owner's OK. Returns the chat it answers in.
pub async fn improve(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path(office): Path<Uuid>,
    body: Option<Json<ImproveRequest>>,
) -> Result<Json<Value>, AppError> {
    let body = body.map(|Json(b)| b).unwrap_or_default();
    crate::idempotency::key(&headers, body.idempotency_key.as_deref())?;
    let Caller::User(user) = &caller else {
        return Err(AppError::Forbidden);
    };
    let ws = crate::handlers::offices::owned_office(&state.pool, user.id, office).await?;
    let chat = super::group::ensure_office_chat(&state.pool, user.id, ws.id).await?;
    let architect = super::group::architect_bot(&state.pool, user.id).await?;
    let brief = review_brief(&state.pool, ws.id, chat, architect).await;
    crate::handlers::threads::spawn_agent_reply(
        state.clone(),
        chat,
        architect,
        user.id,
        crate::handlers::threads::ReplyMode::task(super::group::ARCHITECT_NAME, &brief),
    );
    Ok(Json(json!({ "status": "started", "thread_id": chat })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn improve_lines_name_a_bot_a_rule_and_why() {
        let (h, rule, why) = parse_line(
            "IMPROVE @sales-lead: Always give the deal value in a follow-up — because the owner corrected it twice",
        )
        .unwrap();
        assert_eq!(h, "sales-lead");
        assert_eq!(rule, "Always give the deal value in a follow-up");
        assert_eq!(why, "the owner corrected it twice");
        let (_, rule, why) =
            parse_line("- **IMPROVE @studio: Keep posts under 80 words**").unwrap();
        assert_eq!(rule, "Keep posts under 80 words");
        assert!(why.is_empty());
        assert!(parse_line("Improve @studio: lowercase is not a proposal").is_none());
        assert!(parse_line("IMPROVE @studio:   ").is_none());
    }
}
