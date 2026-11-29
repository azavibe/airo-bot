//! Playbook templates (src/playbook_templates.json): anyone can read them,
//! signed in or not; using one makes a private copy in the caller's
//! playbooks, and a guest's copy can be edited but not run, published or
//! shared until the account exists. Real router, real database.

mod common;

use airobot::auth::secret;
use axum::body::Body;
use axum::http::{Request, StatusCode};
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

async fn guest(pool: &PgPool) -> String {
    let req = Request::builder()
        .method("POST")
        .uri("/api/guest")
        .header("content-type", "application/json")
        .header("x-forwarded-for", "203.0.113.9")
        .body(Body::from("{}"))
        .expect("request");
    let res = send(pool.clone(), req).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.text);
    session_cookie(&res.headers).expect("guest session")
}

async fn api(
    pool: &PgPool,
    method: &str,
    uri: &str,
    body: Value,
    cookie: Option<&str>,
) -> (StatusCode, Value) {
    let res = send(pool.clone(), authed_json_request(method, uri, body, cookie)).await;
    (res.status, res.body)
}

#[sqlx::test]
async fn anyone_reads_templates_and_a_guest_uses_one(pool: PgPool) {
    // Anyone can read them, signed in or not.
    let res = send(pool.clone(), get_request("/api/playbook-templates", None)).await;
    assert_eq!(res.status, StatusCode::OK);
    let all = res.body["templates"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(all.len() >= 5, "{}", res.text);
    let lead = all
        .iter()
        .find(|t| t["slug"] == "follow-up-a-new-lead")
        .expect("the lead template");
    assert_eq!(lead["team"], "sales");
    assert!(lead["body"].as_str().unwrap_or("").starts_with("1. "));

    // Using one needs an account of some kind.
    let (status, _) = api(
        &pool,
        "POST",
        "/api/playbook-templates/follow-up-a-new-lead/use",
        json!({}),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // A guest gets a private copy, once per key.
    let ana = guest(&pool).await;
    let (status, copy) = api(
        &pool,
        "POST",
        "/api/playbook-templates/follow-up-a-new-lead/use",
        json!({ "idempotency_key": "use-1" }),
        Some(&ana),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{copy}");
    assert_eq!(copy["title"], "Follow up a new lead");
    assert_eq!(copy["visibility"], "private");
    let id = copy["id"].as_str().expect("id").to_string();
    let (status, again) = api(
        &pool,
        "POST",
        "/api/playbook-templates/follow-up-a-new-lead/use",
        json!({ "idempotency_key": "use-1" }),
        Some(&ana),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again["id"], copy["id"]);
    let (status, _) = api(
        &pool,
        "POST",
        "/api/playbook-templates/no-such-template/use",
        json!({}),
        Some(&ana),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // It's theirs to edit, but running and sharing wait for the account.
    let (status, edited) = api(
        &pool,
        "PATCH",
        &format!("/procedures/{id}"),
        json!({
            "body": copy["body"],
            "summary": "Reply fast to salon leads.",
            "changelog": "Made it ours",
        }),
        Some(&ana),
    )
    .await;
    assert!(status.is_success(), "{edited}");
    for (uri, body) in [
        (format!("/procedures/{id}/runs"), json!({})),
        (
            format!("/procedures/{id}/publish"),
            json!({ "visibility": "public" }),
        ),
        (
            format!("/procedures/{id}/comments"),
            json!({ "body": "Nice" }),
        ),
    ] {
        let (status, refused) = api(&pool, "POST", &uri, body, Some(&ana)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}: {refused}");
        assert_eq!(refused["guest"], true);
    }
    let (status, refused) = api(
        &pool,
        "POST",
        "/procedures",
        json!({
            "title": "Spam", "summary": "s", "body": "1. x", "check_description": "c",
            "visibility": "public",
        }),
        Some(&ana),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(refused["error"]
        .as_str()
        .unwrap_or("")
        .starts_with("Create your account to share"));
    let public: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM procedures WHERE visibility <> 'private'")
            .fetch_one(&pool)
            .await
            .expect("count");
    assert_eq!(public, 0);
}

#[sqlx::test]
async fn an_account_uses_a_template_and_runs_it(pool: PgPool) {
    let owner = sign_in(&pool, "owner@example.com", "owner").await;
    let (status, copy) = api(
        &pool,
        "POST",
        "/api/playbook-templates/chase-an-unpaid-invoice/use",
        json!({ "idempotency_key": "use-chase" }),
        Some(&owner),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{copy}");
    let id = copy["id"].as_str().expect("id").to_string();
    // It's in their own list, private.
    let (_, mine) = api(&pool, "GET", "/procedures", json!({}), Some(&owner)).await;
    let listed = mine["procedures"]
        .as_array()
        .map(|p| p.iter().any(|p| p["id"] == copy["id"]))
        .unwrap_or(false);
    assert!(listed, "{mine}");
    // And it runs: its numbered lines become the run's steps.
    let (status, run) = api(
        &pool,
        "POST",
        &format!("/procedures/{id}/runs"),
        json!({}),
        Some(&owner),
    )
    .await;
    assert!(status.is_success(), "{status}: {run}");
    let playbook = Uuid::parse_str(&id).expect("uuid");
    let steps: Vec<String> = sqlx::query_scalar(
        "SELECT title FROM workflow_steps WHERE procedure_id = $1 ORDER BY step_order",
    )
    .bind(playbook)
    .fetch_all(&pool)
    .await
    .expect("steps");
    assert_eq!(steps.len(), 5, "{steps:?}");
    assert_eq!(steps[0], "List the invoices past their due date");
    // A second run uses the same steps.
    let (status, _) = api(
        &pool,
        "POST",
        &format!("/procedures/{id}/runs"),
        json!({}),
        Some(&owner),
    )
    .await;
    assert!(status.is_success());
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM workflow_steps WHERE procedure_id = $1")
            .bind(playbook)
            .fetch_one(&pool)
            .await
            .expect("count");
    assert_eq!(count, 5);
}
