//! Improving the team: the Architect reviews the office (the owner's
//! corrections, rejected approvals, job outcomes, each bot's character) and
//! proposes rules for bots; each waits as an approval, and only an approved
//! one joins the bot's character. Real router and database; a scripted
//! local AI plays the Architect.

mod common;

use std::sync::Arc;

use airobot::config::Config;
use airobot::local::{LocalAi, LocalAiRequest, LocalMode};
use airobot::state::AppState;
use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use common::{send_with_state, session_cookie};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

const BASE: &str = "http://127.0.0.1:43136";
const HOST: &str = "127.0.0.1:43136";
const TOKEN: &str = "improve-test-token";

fn local_state(pool: PgPool) -> AppState {
    let ai: LocalAi = Arc::new(move |req: LocalAiRequest| {
        Box::pin(async move {
            // The Architect's review: two proposals for real bots, one for
            // a bot that isn't there.
            if req.prompt.contains("Review how this office's team worked") {
                assert!(req.prompt.contains("Ledger (@ledger)"), "{}", req.prompt);
                assert!(
                    req.prompt.contains("Always give the invoice total"),
                    "{}",
                    req.prompt
                );
                return Ok("Two things stood out.\n\
                    IMPROVE @ledger: Put the invoice total in the first line — because you corrected it twice\n\
                    IMPROVE @ledger: Sign every reminder with the shop's name\n\
                    IMPROVE @ghost: Do nothing\n\
                    OUTCOME: done — reviewed the team"
                    .to_string());
            }
            Ok("Hello.".to_string())
        })
    });
    let mut s = common::state(pool);
    let mut config: Config = (*s.config).clone();
    config.app_base_url = BASE.to_string();
    config.local = Some(LocalMode {
        token: TOKEN.to_string(),
    });
    s.config = Arc::new(config);
    s.local_ai = Some(ai);
    s
}

fn request(method: &str, uri: &str, cookie: Option<&str>, body: Option<Value>) -> Request<Body> {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, HOST)
        .header("x-forwarded-for", "127.0.0.1")
        .header(header::ACCEPT, "application/json");
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    match body {
        Some(v) => b
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(v.to_string()))
            .expect("request"),
        None => b.body(Body::empty()).expect("request"),
    }
}

async fn call(
    state: &AppState,
    method: &str,
    uri: &str,
    cookie: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let res = send_with_state(state.clone(), request(method, uri, Some(cookie), body)).await;
    (res.status, res.body)
}

async fn wait_for<T, F, Fut>(mut check: F) -> Option<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Option<T>>,
{
    for _ in 0..100 {
        if let Some(found) = check().await {
            return Some(found);
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    None
}

/// An office with one bot in its own room: (cookie, office, bot, room).
async fn setup(state: &AppState) -> (String, Uuid, Uuid, Uuid) {
    let res = send_with_state(
        state.clone(),
        request("GET", &format!("/local/enter?token={TOKEN}"), None, None),
    )
    .await;
    let cookie = session_cookie(&res.headers).expect("session");
    let (_, made) = call(
        state,
        "POST",
        "/api/offices",
        &cookie,
        Some(json!({ "name": "Shop" })),
    )
    .await;
    let office: Uuid = made["office"]["id"]
        .as_str()
        .expect("id")
        .parse()
        .expect("uuid");
    let (status, made) = call(
        state,
        "POST",
        "/agents",
        &cookie,
        Some(json!({ "name": "Ledger", "handle": "ledger", "instructions": "Keep the books.", "workspace_id": office })),
    )
    .await;
    assert!(status.is_success(), "{made:?}");
    let bot: Uuid = made["agent"]["id"]
        .as_str()
        .expect("bot")
        .parse()
        .expect("uuid");
    let room: Uuid = sqlx::query_scalar(
        "SELECT t.id FROM threads t JOIN thread_agents ta ON ta.thread_id = t.id
         WHERE ta.agent_id = $1 AND t.workspace_id = $2 AND t.kind = 'room'",
    )
    .bind(bot)
    .bind(office)
    .fetch_one(&state.pool)
    .await
    .expect("the bot's room");
    (cookie, office, bot, room)
}

#[sqlx::test]
async fn improvements_wait_for_the_owner_and_change_only_what_was_approved(pool: PgPool) {
    let state = local_state(pool.clone());
    let (cookie, office, bot, _room) = setup(&state).await;
    sqlx::query(
        "INSERT INTO workspace_lessons (workspace_id, rule, source, context)
         VALUES ($1, 'Always give the invoice total', 'user_correction', '{}')",
    )
    .bind(office)
    .execute(&pool)
    .await
    .expect("a lesson");

    let (status, body) = call(
        &state,
        "POST",
        &format!("/api/offices/{office}/improve"),
        &cookie,
        Some(json!({ "idempotency_key": "improve-1" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let chat: Uuid = body["thread_id"]
        .as_str()
        .expect("chat")
        .parse()
        .expect("uuid");

    // Two proposals for Ledger wait; the one for a bot that isn't here is dropped.
    let proposals: Vec<(Uuid, String)> = wait_for(|| async {
        let rows: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT id, requested_action FROM approvals
             WHERE workspace_id = $1 AND changes->>'kind' = 'improve' AND status = 'pending'
             ORDER BY created_at",
        )
        .bind(office)
        .fetch_all(&pool)
        .await
        .ok()?;
        (rows.len() >= 2).then_some(rows)
    })
    .await
    .expect("proposals");
    assert_eq!(proposals.len(), 2);
    assert!(proposals[0]
        .1
        .starts_with("Improve Ledger: add “Put the invoice total in the first line”"));
    assert!(proposals[0].1.contains("because you corrected it twice"));
    let said: String = wait_for(|| async {
        sqlx::query_scalar::<_, String>(
            "SELECT body FROM notes WHERE thread_id = $1 AND body LIKE '%wait for your OK%'",
        )
        .bind(chat)
        .fetch_optional(&pool)
        .await
        .ok()
        .flatten()
    })
    .await
    .expect("the Architect's note");
    assert!(said.contains("I proposed 2 improvements"), "{said}");
    assert!(!said.contains("IMPROVE "), "{said}");

    // Nothing changed yet.
    let character = |pool: PgPool| async move {
        sqlx::query_scalar::<_, Option<String>>("SELECT instructions FROM agents WHERE id = $1")
            .bind(bot)
            .fetch_one(&pool)
            .await
            .expect("character")
            .unwrap_or_default()
    };
    assert!(!character(pool.clone()).await.contains("invoice total"));

    // Approved: added. Rejected: not.
    let (status, _) = call(
        &state,
        "POST",
        &format!("/approvals/{}/decide", proposals[0].0),
        &cookie,
        Some(json!({ "decision": "approve" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &state,
        "POST",
        &format!("/approvals/{}/decide", proposals[1].0),
        &cookie,
        Some(json!({ "decision": "reject", "reason": "not needed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let now = character(pool.clone()).await;
    assert!(
        now.contains("- Put the invoice total in the first line"),
        "{now}"
    );
    assert!(!now.contains("Sign every reminder"), "{now}");
    let done: Vec<String> = sqlx::query_scalar(
        "SELECT t.status FROM tasks t JOIN approvals a ON a.task_id = t.id
         WHERE a.workspace_id = $1 AND a.changes->>'kind' = 'improve' ORDER BY a.created_at",
    )
    .bind(office)
    .fetch_all(&pool)
    .await
    .expect("jobs");
    assert_eq!(done, ["completed", "failed"]);
}

#[sqlx::test]
async fn only_the_owner_starts_a_review(pool: PgPool) {
    let state = local_state(pool.clone());
    let (cookie, _office, _bot, _room) = setup(&state).await;
    let (status, _) = call(
        &state,
        "POST",
        &format!("/api/offices/{}/improve", Uuid::new_v4()),
        &cookie,
        None,
    )
    .await;
    assert!(status.is_client_error());
}
