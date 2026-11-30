//! The platform's owner (`OWNER_EMAILS`, in the server's environment): an
//! admin even when they weren't the first to sign up, and never limited by
//! credits; charges are still recorded. Everyone else keeps their limits.
//! Its own test binary: it sets the environment before anything reads it.

mod common;

use airobot::auth::secret;
use airobot::office::budget_gate::{self, ActionProposal};
use axum::http::StatusCode;
use chrono::{Duration, Utc};
use common::{authed_json_request, form_request, get_request, send, session_cookie};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

async fn sign_in(pool: &PgPool, email: &str, handle: &str) -> String {
    let id = Uuid::new_v4();
    let raw_secret = secret::random_hex_token(32);
    let token_hash = secret::hash_secret(&raw_secret).expect("hash");
    sqlx::query(
        "INSERT INTO email_tokens (id, email, token_hash, purpose, expires_at)
         VALUES ($1, $2, $3, 'login', $4)",
    )
    .bind(id)
    .bind(email)
    .bind(&token_hash)
    .bind(Utc::now() + Duration::minutes(15))
    .execute(pool)
    .await
    .expect("insert email token");
    let raw_token = secret::encode_keyed_secret("", id, &raw_secret);
    let res = send(
        pool.clone(),
        get_request(&format!("/auth/callback?token={raw_token}"), None),
    )
    .await;
    let cookie = session_cookie(&res.headers).expect("session cookie");
    let set = send(
        pool.clone(),
        form_request(
            "POST",
            "/onboarding/handle",
            &[("handle", handle)],
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(set.status, StatusCode::OK);
    cookie
}

async fn get(pool: &PgPool, uri: &str, cookie: &str) -> Value {
    let res = send(
        pool.clone(),
        authed_json_request("GET", uri, json!({}), Some(cookie)),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{uri}: {}", res.text);
    res.body
}

fn call() -> ActionProposal {
    ActionProposal {
        provider: "openrouter".into(),
        model_or_tool: "test/model".into(),
        estimated_credits: budget_gate::FLAT_CALL_CREDITS,
        raw_cost_micros: 100,
        requires_manual_approval: false,
        action_type: "chat_reply".into(),
    }
}

#[sqlx::test]
async fn the_owner_runs_the_platform_without_limits(pool: PgPool) {
    std::env::set_var(
        "OWNER_EMAILS",
        "someone-else@example.com, Owner@Example.com",
    );

    // Someone signed up first; the owner is still the admin, and they aren't.
    let first = sign_in(&pool, "first@example.com", "first").await;
    let owner = sign_in(&pool, "owner@example.com", "owner").await;
    assert_eq!(get(&pool, "/api/me", &owner).await["is_admin"], true);
    assert_eq!(get(&pool, "/api/me", &first).await["is_admin"], false);

    // Their wallet says so, and an empty one with today's cap used up
    // still lets the call through, recording what it cost.
    let wallet = get(&pool, "/api/office/wallet", &owner).await;
    assert_eq!(wallet["unlimited"], true);
    assert!(wallet["limit_reached"].is_null());
    let office: Uuid = wallet["workspace_id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .expect("office");
    sqlx::query(
        "UPDATE workspace_wallets SET credit_balance = 0, credits_burned_today = max_daily_credit_burn
         WHERE workspace_id = $1",
    )
    .bind(office)
    .execute(&pool)
    .await
    .expect("empty the wallet");
    let gate =
        budget_gate::check_and_deduct(&pool, office, &call(), None, false, Default::default())
            .await
            .expect("gate");
    assert!(gate.passed, "{gate:?}");
    let balance: i64 =
        sqlx::query_scalar("SELECT credit_balance FROM workspace_wallets WHERE workspace_id = $1")
            .bind(office)
            .fetch_one(&pool)
            .await
            .expect("balance");
    assert_eq!(balance, 0, "an owner's balance isn't spent");
    let charged: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(credits_charged), 0)::bigint FROM credit_ledger WHERE workspace_id = $1",
    )
    .bind(office)
    .fetch_one(&pool)
    .await
    .expect("ledger");
    assert_eq!(charged, budget_gate::FLAT_CALL_CREDITS);

    // Everyone else keeps their limits.
    let wallet = get(&pool, "/api/office/wallet", &first).await;
    assert_eq!(wallet["unlimited"], false);
    let theirs: Uuid = wallet["workspace_id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .expect("office");
    sqlx::query("UPDATE workspace_wallets SET credit_balance = 0 WHERE workspace_id = $1")
        .bind(theirs)
        .execute(&pool)
        .await
        .expect("empty the wallet");
    let gate =
        budget_gate::check_and_deduct(&pool, theirs, &call(), None, false, Default::default())
            .await
            .expect("gate");
    assert!(!gate.passed);
    assert_eq!(
        get(&pool, "/api/office/wallet", &first).await["limit_reached"],
        "balance"
    );
}
