//! Telling the owner when something needs them (src/notify.rs): a pending
//! approval, from wherever it was made, and a bot's question become
//! notifications with their own words and links, once each and only for
//! that office's owner; notification email can be turned off; and the
//! Android app's asset links. Real router and database.

mod common;

use std::sync::Arc;

use airobot::auth::secret;
use airobot::config::AndroidApp;
use axum::http::StatusCode;
use chrono::{Duration, Utc};
use common::{
    authed_json_request, form_request, get_request, send, send_with_state, session_cookie, state,
};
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

/// The person's office (made with their first task) and that task.
async fn office_and_task(pool: &PgPool, cookie: &str, key: &str) -> (Uuid, Uuid, String) {
    let res = send(
        pool.clone(),
        authed_json_request(
            "POST",
            "/tasks",
            json!({ "title": "Follow up with leads", "idempotency_key": key }),
            Some(cookie),
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED);
    let task: Uuid = res.body["task"]["id"].as_str().unwrap().parse().unwrap();
    let (office, name): (Uuid, String) = sqlx::query_as(
        "SELECT w.id, w.name FROM tasks t JOIN workspaces w ON w.id = t.workspace_id WHERE t.id = $1",
    )
    .bind(task)
    .fetch_one(pool)
    .await
    .unwrap();
    (office, task, name)
}

async fn approval(pool: &PgPool, office: Uuid, task: Uuid, what: &str, status: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO approvals (workspace_id, task_id, requested_action, requested_by, status)
         VALUES ($1, $2, $3, 'Sales_Lead', $4) RETURNING id",
    )
    .bind(office)
    .bind(task)
    .bind(what)
    .bind(status)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn notices(pool: &PgPool, email: &str) -> Vec<(String, String, String, String)> {
    sqlx::query_as(
        "SELECT n.kind, n.title, n.body, n.href FROM notifications n JOIN users u ON u.id = n.user_id
         WHERE u.email = $1 AND n.deleted_at IS NULL ORDER BY n.created_at",
    )
    .bind(email)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test]
async fn approvals_and_questions_reach_the_owner(pool: PgPool) {
    let alice = sign_in(&pool, "alice@example.com", "alice").await;
    let bob = sign_in(&pool, "bob@example.com", "bob").await;
    let (office, task, name) = office_and_task(&pool, &alice, "alice-task").await;
    let (bob_office, bob_task, _) = office_and_task(&pool, &bob, "bob-task").await;

    approval(&pool, office, task, "Move Rosa's Cafe to Won", "pending").await;
    approval(&pool, office, task, "Already decided", "approved").await;
    approval(&pool, bob_office, bob_task, "Bob's change", "pending").await;
    let state = state(pool.clone());
    airobot::notify::tick(&state).await;
    // A second round tells nobody twice.
    airobot::notify::tick(&state).await;

    let alices = notices(&pool, "alice@example.com").await;
    assert_eq!(
        alices,
        vec![(
            "approval".to_string(),
            format!("Sales Lead needs your OK · {name}"),
            "Move Rosa's Cafe to Won".to_string(),
            "/approvals".to_string(),
        )]
    );
    let bobs = notices(&pool, "bob@example.com").await;
    assert_eq!(bobs.len(), 1);
    assert_eq!(bobs[0].2, "Bob's change");

    // The app's list shows it with its title and link.
    let list = send(pool.clone(), get_request("/notifs", Some(&alice))).await;
    assert_eq!(list.status, StatusCode::OK);
    assert_eq!(list.body["notifications"][0]["href"], "/approvals");
    assert_eq!(
        list.body["notifications"][0]["message"],
        "Move Rosa's Cafe to Won"
    );

    // A bot's question in a chat links to that chat.
    let owner: Uuid = sqlx::query_scalar("SELECT owner_user_id FROM workspaces WHERE id = $1")
        .bind(office)
        .fetch_one(&pool)
        .await
        .unwrap();
    let thread: Uuid = sqlx::query_scalar(
        "INSERT INTO threads (user_id, title, slug, workspace_id) VALUES ($1, 'Sales', 'sales', $2) RETURNING id",
    )
    .bind(owner)
    .bind(office)
    .fetch_one(&pool)
    .await
    .unwrap();
    let question =
        airobot::notify::question_in("Drafted it.\n\nQuestion: Send it to all 12 leads?").unwrap();
    airobot::notify::bot_needs_owner(
        &pool,
        thread,
        None,
        "note-1",
        "Sales Lead",
        "bot_question",
        &question,
    )
    .await;
    airobot::notify::bot_needs_owner(
        &pool,
        thread,
        None,
        "note-1",
        "Sales Lead",
        "bot_question",
        &question,
    )
    .await;
    let alices = notices(&pool, "alice@example.com").await;
    assert_eq!(alices.len(), 2);
    assert_eq!(
        alices[1],
        (
            "bot_question".to_string(),
            format!("Sales Lead asks · {name}"),
            "Send it to all 12 leads?".to_string(),
            format!("/chat?room={thread}"),
        )
    );
    assert_eq!(notices(&pool, "bob@example.com").await.len(), 1);
}

#[sqlx::test]
async fn notification_email_turns_off_and_on(pool: PgPool) {
    let cookie = sign_in(&pool, "carol@example.com", "carol").await;
    let get = send(
        pool.clone(),
        get_request("/api/me/notifications", Some(&cookie)),
    )
    .await;
    assert_eq!(get.status, StatusCode::OK);
    assert_eq!(get.body["email"], true);
    // This test server has neither mail nor push set up.
    assert_eq!(get.body["email_available"], false);
    assert_eq!(get.body["push_available"], false);

    let off = send(
        pool.clone(),
        authed_json_request(
            "PUT",
            "/api/me/notifications",
            json!({ "email": false, "idempotency_key": "notify-off" }),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(off.status, StatusCode::OK);
    assert_eq!(off.body["email"], false);
    let get = send(
        pool.clone(),
        get_request("/api/me/notifications", Some(&cookie)),
    )
    .await;
    assert_eq!(get.body["email"], false);
    let saved: bool =
        sqlx::query_scalar("SELECT notify_email FROM users WHERE email = 'carol@example.com'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!saved);

    let anonymous = send(pool.clone(), get_request("/api/me/notifications", None)).await;
    assert_ne!(anonymous.status, StatusCode::OK);
    let anonymous = send(
        pool.clone(),
        authed_json_request(
            "PUT",
            "/api/me/notifications",
            json!({ "email": false }),
            None,
        ),
    )
    .await;
    assert_ne!(anonymous.status, StatusCode::OK);
}

#[sqlx::test]
async fn android_asset_links_list_the_app_when_set(pool: PgPool) {
    let none = send(
        pool.clone(),
        get_request("/.well-known/assetlinks.json", None),
    )
    .await;
    assert_eq!(none.status, StatusCode::NOT_FOUND);

    let fingerprint = vec!["0A"; 32].join(":");
    let mut with_app = state(pool.clone());
    let mut config = (*with_app.config).clone();
    config.android_app = Some(AndroidApp {
        package: "com.airobot.app".to_string(),
        cert_sha256: vec![fingerprint.clone()],
    });
    with_app.config = Arc::new(config);
    let links = send_with_state(with_app, get_request("/.well-known/assetlinks.json", None)).await;
    assert_eq!(links.status, StatusCode::OK);
    assert_eq!(
        links.body[0]["relation"][0],
        "delegate_permission/common.handle_all_urls"
    );
    assert_eq!(links.body[0]["target"]["namespace"], "android_app");
    assert_eq!(links.body[0]["target"]["package_name"], "com.airobot.app");
    assert_eq!(
        links.body[0]["target"]["sha256_cert_fingerprints"][0],
        fingerprint
    );
}

#[sqlx::test]
async fn open_notifications_are_emailed_after_a_few_minutes(pool: PgPool) {
    let alice = sign_in(&pool, "alice@example.com", "alice").await;
    let carol = sign_in(&pool, "carol@example.com", "carol").await;
    let (office, task, _) = office_and_task(&pool, &alice, "alice-task").await;
    let (carol_office, carol_task, _) = office_and_task(&pool, &carol, "carol-task").await;
    approval(&pool, office, task, "Send the quote", "pending").await;
    approval(&pool, carol_office, carol_task, "Carol's change", "pending").await;
    let off = send(
        pool.clone(),
        authed_json_request(
            "PUT",
            "/api/me/notifications",
            json!({ "email": false, "idempotency_key": "carol-off" }),
            Some(&carol),
        ),
    )
    .await;
    assert_eq!(off.status, StatusCode::OK);

    // Mail goes to a server that isn't there: nothing is marked emailed,
    // but who was due is.
    let mut mailing = state(pool.clone());
    mailing.mailer = Arc::new(airobot::email::Mailer::new(Some(
        &airobot::config::SmtpConfig {
            host: "127.0.0.1".into(),
            port: 1,
            username: "test".into(),
            password: "test".into(),
            from: "Airobot <auth@example.com>".into(),
            notify_from: Some("Airobot <notify@example.com>".into()),
        },
    )));
    let emailed = |email: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, bool>(
                "SELECT last_notify_email_at IS NOT NULL FROM users WHERE email = $1",
            )
            .bind(email)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };

    // Just made: not yet.
    airobot::notify::tick(&mailing).await;
    assert!(!emailed("alice@example.com").await);

    // A few minutes on, still waiting: Alice is due; Carol turned it off.
    sqlx::query("UPDATE notifications SET created_at = now() - interval '5 minutes'")
        .execute(&pool)
        .await
        .unwrap();
    airobot::notify::tick(&mailing).await;
    assert!(emailed("alice@example.com").await);
    assert!(!emailed("carol@example.com").await);
    let sent: i64 =
        sqlx::query_scalar("SELECT count(*) FROM notifications WHERE emailed_at IS NOT NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(sent, 0);

    // Decided in the meantime: not emailed.
    sqlx::query("UPDATE users SET last_notify_email_at = NULL")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE approvals SET status = 'approved' WHERE workspace_id = $1")
        .bind(office)
        .execute(&pool)
        .await
        .unwrap();
    airobot::notify::tick(&mailing).await;
    assert!(!emailed("alice@example.com").await);
}
