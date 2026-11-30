//! Settings → Account's "AI model (OpenRouter)" form: the person's own key
//! for all their bots. It sends no bot name, so it must save (it used to
//! answer "invalid form body"), keep the key encrypted, and replace it on
//! the next save instead of adding another record. A bot connected with a
//! name is still its own record.

mod common;

use airobot::auth::secret;
use axum::http::StatusCode;
use chrono::{Duration, Utc};
use common::{authed_json_request, form_request, get_request, send, session_cookie};
use serde_json::json;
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

async fn keyed_agents(pool: &PgPool, email: &str) -> Vec<(String, Option<String>, String)> {
    sqlx::query_as(
        "SELECT a.name, a.provider_model, a.provider_api_key FROM agents a
         JOIN users u ON u.id = a.user_id
         WHERE u.email = $1 AND a.provider_type = 'openrouter' AND a.deleted_at IS NULL
         ORDER BY a.created_at",
    )
    .bind(email)
    .fetch_all(pool)
    .await
    .expect("agents")
}

#[sqlx::test]
async fn the_account_key_saves_without_a_bot_name_and_is_replaced(pool: PgPool) {
    let cookie = sign_in(&pool, "key@example.com", "keyed").await;

    // Exactly what the Settings form sends: form-encoded, JSON wanted.
    let save = |key: &'static str, model: &'static str| {
        let pool = pool.clone();
        let cookie = cookie.clone();
        async move {
            let mut req = form_request(
                "POST",
                "/connect/openrouter",
                &[("api_key", key), ("model", model)],
                Some(&cookie),
            );
            req.headers_mut()
                .insert("accept", "application/json".parse().expect("header"));
            send(pool, req).await
        }
    };

    let first = save("sk-or-v1-first", "deepseek/deepseek-v4.1-flash-1017").await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.text);
    let rows = keyed_agents(&pool, "key@example.com").await;
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].1.as_deref(),
        Some("deepseek/deepseek-v4.1-flash-1017")
    );
    assert!(!rows[0].2.contains("sk-or-v1-first"), "stored encrypted");

    // Again: replaced, still one record, and the new model.
    let second = save("sk-or-v1-second", "anthropic/claude-3.5-haiku").await;
    assert_eq!(second.status, StatusCode::OK, "{}", second.text);
    let rows = keyed_agents(&pool, "key@example.com").await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1.as_deref(), Some("anthropic/claude-3.5-haiku"));
    assert_eq!(
        airobot::crypto::decrypt(&rows[0].2).as_deref(),
        Some("sk-or-v1-second")
    );

    // A key with an empty value is refused, and a named bot is its own record.
    let empty = save("  ", "x/y").await;
    assert_eq!(empty.status, StatusCode::BAD_REQUEST);
    let named = send(
        pool.clone(),
        authed_json_request(
            "POST",
            "/settings/agents/openrouter",
            json!({ "name": "Cactus", "api_key": "sk-or-v1-cactus" }),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(named.status, StatusCode::OK, "{}", named.text);
    assert_eq!(keyed_agents(&pool, "key@example.com").await.len(), 2);
}
