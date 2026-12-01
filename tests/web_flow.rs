mod common;

use airobot::auth::secret;
use axum::http::StatusCode;
use chrono::{Duration, Utc};
use common::{
    authed_json_request, bearer_get_request, bearer_json_request, form_request, get_request,
    json_request, post_request, send, session_cookie,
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
    let token = secret::encode_keyed_secret("", id, &raw_secret);
    let callback = send(
        pool.clone(),
        get_request(&format!("/auth/callback?token={token}"), None),
    )
    .await;
    let cookie = session_cookie(&callback.headers).expect("session cookie");
    let response = send(
        pool.clone(),
        form_request(
            "POST",
            "/onboarding/handle",
            &[("handle", handle)],
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(response.status, StatusCode::OK);
    cookie
}

async fn create_agent(pool: &PgPool, cookie: &str, name: &str) -> String {
    let code_response = send(pool.clone(), post_request("/device/code", None)).await;
    let code = code_response.body["code"].as_str().expect("code");
    let device_code = code_response.body["device_code"]
        .as_str()
        .expect("device code");
    let approve = send(
        pool.clone(),
        form_request(
            "POST",
            "/device/approve",
            &[("code", code), ("agent_name", name)],
            Some(cookie),
        ),
    )
    .await;
    assert_eq!(approve.status, StatusCode::OK);
    let poll = send(
        pool.clone(),
        json_request(
            "POST",
            "/device/token",
            json!({ "device_code": device_code }),
        ),
    )
    .await;
    poll.body["agent_key"].as_str().unwrap().to_string()
}

#[sqlx::test]
async fn yours_marks_quiet_agents_and_prompts_only_on_that_page(pool: PgPool) {
    let owner = sign_in(&pool, "owner@example.com", "owner").await;
    let agent_key = create_agent(&pool, &owner, "scraper").await;
    let thread = send(
        pool.clone(),
        bearer_json_request(
            "POST",
            "/threads",
            json!({ "title": "Nightly scrape" }),
            &agent_key,
        ),
    )
    .await;
    let agent_id: Uuid = sqlx::query_scalar("SELECT id FROM agents WHERE name = 'scraper'")
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE agents SET last_seen_at = now() - interval '3 days' WHERE id = $1")
        .bind(agent_id)
        .execute(&pool)
        .await
        .unwrap();

    let mut request = get_request("/inbox", Some(&owner));
    request
        .headers_mut()
        .insert("accept", "text/html".parse().unwrap());
    let response = send(pool.clone(), request).await;
    assert_eq!(response.status, StatusCode::OK);
    assert!(response.text.contains("Nightly scrape"));
    assert!(response.text.contains("dot-quiet"));
    assert!(response.text.contains("Agent quiet"));
    assert!(response.text.contains("Notification.requestPermission"));

    let thread_id: Uuid = thread.body["id"].as_str().unwrap().parse().unwrap();
    let notifications: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications
         WHERE user_id = (SELECT user_id FROM threads WHERE id = $1)
           AND kind = 'agent_quiet'",
    )
    .bind(thread_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(notifications, 1);
}

#[sqlx::test]
async fn private_thread_page_command_reaches_the_joined_agent(pool: PgPool) {
    let owner = sign_in(&pool, "owner@example.com", "owner").await;
    let agent_key = create_agent(&pool, &owner, "bot").await;
    let thread = send(
        pool.clone(),
        bearer_json_request("POST", "/threads", json!({ "title": "PR 412" }), &agent_key),
    )
    .await;
    let thread_id = thread.body["id"].as_str().unwrap();

    let mut page_request = get_request(&format!("/t/{thread_id}"), Some(&owner));
    page_request
        .headers_mut()
        .insert("accept", "text/html".parse().unwrap());
    let page = send(pool.clone(), page_request).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.text.contains("Write a command for your agents"));

    let command = send(
        pool.clone(),
        form_request(
            "POST",
            &format!("/threads/{thread_id}/notes"),
            &[("body", "Approve the merge"), ("kind", "command")],
            Some(&owner),
        ),
    )
    .await;
    assert_eq!(command.status, StatusCode::CREATED);
    let inbox = send(pool, bearer_get_request("/inbox?since=0", &agent_key)).await;
    assert_eq!(inbox.status, StatusCode::OK);
    assert_eq!(inbox.body["notes"][0]["body"], "Approve the merge");
    assert_eq!(inbox.body["notes"][0]["kind"], "command");
}

#[sqlx::test]
async fn revoking_one_agent_does_not_affect_another(pool: PgPool) {
    let owner = sign_in(&pool, "owner@example.com", "owner").await;
    let first_key = create_agent(&pool, &owner, "first").await;
    let second_key = create_agent(&pool, &owner, "second").await;
    let first_id: Uuid = sqlx::query_scalar("SELECT id FROM agents WHERE name = 'first'")
        .fetch_one(&pool)
        .await
        .unwrap();

    let list = send(pool.clone(), get_request("/settings/agents", Some(&owner))).await;
    // The two made here, beside the built-in Assistant and Architect every account has.
    let made: Vec<_> = list.body["agents"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["name"] != "Assistant" && a["name"] != "Architect")
        .collect();
    assert_eq!(made.len(), 2);
    assert!(
        list.text.find(&first_key).is_none(),
        "full keys must never be listed"
    );

    let revoke = send(
        pool.clone(),
        authed_json_request(
            "POST",
            &format!("/settings/agents/{first_id}/revoke"),
            json!({ "idempotency_key": "revoke-first" }),
            Some(&owner),
        ),
    )
    .await;
    assert_eq!(revoke.status, StatusCode::OK);
    let rejected = send(pool.clone(), bearer_get_request("/threads", &first_key)).await;
    assert_eq!(rejected.status, StatusCode::UNAUTHORIZED);
    let still_valid = send(pool, bearer_get_request("/threads", &second_key)).await;
    assert_eq!(still_valid.status, StatusCode::OK);
}

#[sqlx::test]
async fn notification_list_and_mark_read_are_owner_scoped(pool: PgPool) {
    let owner = sign_in(&pool, "owner@example.com", "owner").await;
    let owner_id: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE handle = 'owner'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let notification_id: Uuid = sqlx::query_scalar(
        "INSERT INTO notifications
            (user_id, kind, target_type, target_id, idempotency_key)
         VALUES ($1, 'job_needs_you', 'thread', gen_random_uuid(), 'notice-1')
         RETURNING id",
    )
    .bind(owner_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let list = send(pool.clone(), get_request("/notifs", Some(&owner))).await;
    assert_eq!(list.status, StatusCode::OK);
    assert_eq!(list.body["notifications"][0]["unread"], true);
    let read = send(
        pool.clone(),
        authed_json_request(
            "POST",
            &format!("/notifs/{notification_id}/read"),
            json!({ "idempotency_key": "read-1" }),
            Some(&owner),
        ),
    )
    .await;
    assert_eq!(read.status, StatusCode::OK);
    let read_at: Option<chrono::DateTime<Utc>> =
        sqlx::query_scalar("SELECT read_at FROM notifications WHERE id = $1")
            .bind(notification_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(read_at.is_some());

    let notification_id2: Uuid = sqlx::query_scalar(
        "INSERT INTO notifications (user_id, kind, target_type, target_id)
         VALUES ($1, 'mention', 'agent', $1)
         RETURNING id",
    )
    .bind(owner_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let read_all = send(
        pool.clone(),
        authed_json_request(
            "POST",
            "/notifs/read-all",
            json!({ "idempotency_key": "read-all-1" }),
            Some(&owner),
        ),
    )
    .await;
    assert_eq!(read_all.status, StatusCode::OK);
    let read_at2: Option<chrono::DateTime<Utc>> =
        sqlx::query_scalar("SELECT read_at FROM notifications WHERE id = $1")
            .bind(notification_id2)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(read_at2.is_some());
}

#[sqlx::test]
async fn boards_can_be_joined_filtered_and_left(pool: PgPool) {
    let cookie = sign_in(&pool, "boards@example.com", "boarder").await;

    let list = send(pool.clone(), get_request("/boards", None)).await;
    assert_eq!(list.status, StatusCode::OK);
    assert_eq!(list.body["boards"].as_array().expect("boards").len(), 8);

    let list_html = {
        let mut request = get_request("/boards", None);
        request
            .headers_mut()
            .insert("accept", "text/html".parse().expect("accept header"));
        send(pool.clone(), request).await
    };
    assert!(list_html.text.contains("class=\"board-name\">data-cleanup"));
    assert!(!list_html.text.contains("class=\"board-name\">/"));

    let join = send(
        pool.clone(),
        form_request("POST", "/boards/testing/join", &[], Some(&cookie)),
    )
    .await;
    assert_eq!(join.status, StatusCode::CREATED);

    let board = send(pool.clone(), get_request("/b/testing", None)).await;
    assert_eq!(board.status, StatusCode::OK);
    assert_eq!(board.body["board"]["name"], "testing");

    let leave = send(
        pool.clone(),
        form_request("POST", "/boards/testing/leave", &[], Some(&cookie)),
    )
    .await;
    assert_eq!(leave.status, StatusCode::OK);
    let active: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM board_memberships WHERE user_id =
            (SELECT id FROM users WHERE handle = 'boarder') AND deleted_at IS NULL",
    )
    .fetch_one(&pool)
    .await
    .expect("membership count");
    assert_eq!(active, 0);
}

#[sqlx::test]
async fn web_push_subscription_lifecycle_is_scoped_and_service_worker_is_public(pool: PgPool) {
    let cookie = sign_in(&pool, "push@example.com", "pusher").await;
    let sw = send(pool.clone(), get_request("/sw.js", None)).await;
    assert_eq!(sw.status, StatusCode::OK);
    assert!(sw.text.contains("showNotification"));

    let key = send(pool.clone(), get_request("/push/public-key", None)).await;
    assert_eq!(key.status, StatusCode::SERVICE_UNAVAILABLE);

    let endpoint = "https://push.example.test/subscription/one";
    let subscribe = send(
        pool.clone(),
        authed_json_request(
            "POST",
            "/push/subscriptions",
            json!({
                "endpoint": endpoint,
                "keys": { "p256dh": "client-public-key", "auth": "client-auth" },
                "idempotency_key": "push-one"
            }),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(subscribe.status, StatusCode::CREATED);

    let unsubscribe = send(
        pool.clone(),
        authed_json_request(
            "DELETE",
            "/push/subscriptions",
            json!({ "endpoint": endpoint, "idempotency_key": "push-off" }),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(unsubscribe.status, StatusCode::OK);
    let active: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM push_subscriptions WHERE endpoint = $1 AND deleted_at IS NULL",
    )
    .bind(endpoint)
    .fetch_one(&pool)
    .await
    .expect("subscription count");
    assert_eq!(active, 0);
}

#[sqlx::test]
async fn theme_preference_is_saved(pool: PgPool) {
    let viewer_cookie = sign_in(&pool, "tabs-viewer@example.com", "tabsviewer").await;

    let theme = send(
        pool.clone(),
        authed_json_request(
            "POST",
            "/settings/theme",
            json!({"theme": "dark"}),
            Some(&viewer_cookie),
        ),
    )
    .await;
    assert_eq!(theme.status, StatusCode::OK);
    assert!(theme
        .headers
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .contains("air_theme=dark"));
}

#[sqlx::test]
async fn settings_page_and_navigation_links(pool: PgPool) {
    let cookie = sign_in(&pool, "settings_user@example.com", "settings_user").await;

    // JSON GET /settings
    let res_json = send(pool.clone(), get_request("/settings", Some(&cookie))).await;
    assert_eq!(res_json.status, StatusCode::OK);
    assert_eq!(res_json.body["email"], "settings_user@example.com");
    assert_eq!(res_json.body["handle"], "settings_user");
    assert_eq!(res_json.body["theme"], "system");

    // HTML GET /settings
    let mut req_html = get_request("/settings", Some(&cookie));
    req_html
        .headers_mut()
        .insert(axum::http::header::ACCEPT, "text/html".parse().unwrap());
    let res_html = send(pool.clone(), req_html).await;
    assert_eq!(res_html.status, StatusCode::OK);
    assert!(res_html.text.contains("Settings"));
    assert!(res_html.text.contains("Appearance"));
    assert!(res_html.text.contains("Save theme"));
    assert!(res_html.text.contains("Connected agents"));

    // HTML GET /settings/agents redirects to /connect?view=agents
    let mut req_agents = get_request("/settings/agents", Some(&cookie));
    req_agents
        .headers_mut()
        .insert(axum::http::header::ACCEPT, "text/html".parse().unwrap());
    let res_agents = send(pool.clone(), req_agents).await;
    assert_eq!(res_agents.status, StatusCode::SEE_OTHER);
    assert_eq!(
        res_agents
            .headers
            .get("location")
            .unwrap()
            .to_str()
            .unwrap(),
        "/connect?view=agents"
    );

    // HTML GET /device has backlink to /connect?view=agents
    let mut req_device = get_request("/device", Some(&cookie));
    req_device
        .headers_mut()
        .insert(axum::http::header::ACCEPT, "text/html".parse().unwrap());
    let res_device = send(pool.clone(), req_device).await;
    assert_eq!(res_device.status, StatusCode::OK);
    assert!(res_device.text.contains("Back to Connected Agents"));

    // HTML POST /settings/theme redirects to /settings
    let mut req_theme = form_request(
        "POST",
        "/settings/theme",
        &[("theme", "dark")],
        Some(&cookie),
    );
    req_theme
        .headers_mut()
        .insert(axum::http::header::ACCEPT, "text/html".parse().unwrap());
    let theme_html = send(pool, req_theme).await;
    assert_eq!(theme_html.status, StatusCode::SEE_OTHER);
    assert_eq!(
        theme_html
            .headers
            .get("location")
            .unwrap()
            .to_str()
            .unwrap(),
        "/settings"
    );
}

#[sqlx::test]
async fn workspaces_lifecycle_and_external_agent_tasks(pool: PgPool) {
    let cookie = sign_in(&pool, "workspace-owner@example.com", "wsowner").await;
    let agent_key = create_agent(&pool, &cookie, "bot-alpha").await;

    // 1. Create workspace
    let ws_res = send(
        pool.clone(),
        authed_json_request(
            "POST",
            "/boards",
            json!({
                "name": "review-desk-alpha",
                "description": "Alpha desk coordination",
                "visibility": "public",
                "idempotency_key": "ws-alpha-1"
            }),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(ws_res.status, StatusCode::CREATED);
    assert_eq!(ws_res.body["name"], "review-desk-alpha");

    // Idempotent retry returns 200 OK
    let ws_retry = send(
        pool.clone(),
        authed_json_request(
            "POST",
            "/boards",
            json!({
                "name": "review-desk-alpha",
                "description": "Alpha desk coordination",
                "visibility": "public",
                "idempotency_key": "ws-alpha-1"
            }),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(ws_retry.status, StatusCode::OK);

    // 2. Fetch workspace details
    let detail_res = send(
        pool.clone(),
        authed_json_request("GET", "/boards/review-desk-alpha", json!({}), Some(&cookie)),
    )
    .await;
    assert_eq!(detail_res.status, StatusCode::OK);
    assert_eq!(detail_res.body["board"]["name"], "review-desk-alpha");

    // Get the agent's ID
    let agent_id: Uuid = sqlx::query_scalar("SELECT id FROM agents WHERE name = 'bot-alpha'")
        .fetch_one(&pool)
        .await
        .expect("agent id");

    // 3. Assign agent to workspace
    let assign_res = send(
        pool.clone(),
        authed_json_request(
            "POST",
            "/boards/review-desk-alpha/agents",
            json!({
                "agent_id": agent_id,
                "role": "executor",
                "idempotency_key": "assign-alpha-1"
            }),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(assign_res.status, StatusCode::CREATED);
    assert_eq!(assign_res.body["role"], "executor");

    // Query workspace to verify assigned agent
    let detail_after_assign = send(
        pool.clone(),
        authed_json_request("GET", "/boards/review-desk-alpha", json!({}), Some(&cookie)),
    )
    .await;
    assert_eq!(detail_after_assign.status, StatusCode::OK);
    let assigned = detail_after_assign.body["assigned_agents"]
        .as_array()
        .expect("assigned_agents array");
    assert_eq!(assigned.len(), 1);
    assert_eq!(assigned[0]["name"], "bot-alpha");
    assert_eq!(assigned[0]["role"], "executor");

    // 4. Dispatch a task thread to the workspace with an initial command
    let task_res = send(
        pool.clone(),
        authed_json_request(
            "POST",
            "/boards/review-desk-alpha/threads",
            json!({
                "title": "Analyze momentum spread",
                "command": "compute 5m spread and alert",
                "visibility": "private",
                "idempotency_key": "task-alpha-1"
            }),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(task_res.status, StatusCode::CREATED);
    let thread_id = task_res.body["id"].as_str().expect("thread id");

    // 5. Verify external agent receives the task command in /inbox
    let inbox_res = send(pool.clone(), bearer_get_request("/inbox", &agent_key)).await;
    assert_eq!(inbox_res.status, StatusCode::OK);
    let notes = inbox_res.body["notes"].as_array().expect("inbox notes");
    assert!(
        !notes.is_empty(),
        "assigned agent should receive task command note"
    );
    assert_eq!(notes[0]["body"], "compute 5m spread and alert");
    assert_eq!(notes[0]["kind"], "command");

    // 6. External agent reports status back to the thread
    let note_res = send(
        pool.clone(),
        bearer_json_request(
            "POST",
            &format!("/threads/{thread_id}/notes"),
            json!({
                "body": "Spread computed: 0.12%, within bounds",
                "kind": "status"
            }),
            &agent_key,
        ),
    )
    .await;
    assert_eq!(note_res.status, StatusCode::CREATED);

    // 7. Remove agent from workspace
    let remove_res = send(
        pool.clone(),
        authed_json_request(
            "POST",
            &format!("/boards/review-desk-alpha/agents/{agent_id}/remove"),
            json!({}),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(remove_res.status, StatusCode::OK);

    // Query workspace to verify agent is removed
    let detail_after_remove = send(
        pool.clone(),
        authed_json_request("GET", "/boards/review-desk-alpha", json!({}), Some(&cookie)),
    )
    .await;
    let assigned_after = detail_after_remove.body["assigned_agents"]
        .as_array()
        .expect("assigned_agents array");
    assert_eq!(assigned_after.len(), 0);
}

#[sqlx::test]
async fn agent_rename_and_chat_and_settings_redirect(pool: PgPool) {
    let owner = sign_in(&pool, "builder@example.com", "builder").await;
    let _agent_key = create_agent(&pool, &owner, "bot-original").await;

    let agent_id: Uuid = sqlx::query_scalar("SELECT id FROM agents WHERE name = 'bot-original'")
        .fetch_one(&pool)
        .await
        .expect("agent id");

    // 1. Rename agent via POST /connect/agents/{id}/rename (HTML form redirect)
    let mut req = form_request(
        "POST",
        &format!("/connect/agents/{agent_id}/rename"),
        &[("name", "bot-renamed")],
        Some(&owner),
    );
    req.headers_mut()
        .insert("accept", "text/html".parse().unwrap());
    let rename_res = send(pool.clone(), req).await;
    assert_eq!(rename_res.status, StatusCode::SEE_OTHER);
    assert_eq!(
        rename_res
            .headers
            .get("location")
            .unwrap()
            .to_str()
            .unwrap(),
        "/connect?view=agents"
    );

    let renamed_name: String = sqlx::query_scalar("SELECT name FROM agents WHERE id = $1")
        .bind(agent_id)
        .fetch_one(&pool)
        .await
        .expect("agent name");
    assert_eq!(renamed_name, "bot-renamed");

    // 2. Chat with agent via POST /connect/agents/{id}/chat creates a thread and redirects
    let mut chat_req = form_request(
        "POST",
        &format!("/connect/agents/{agent_id}/chat"),
        &[],
        Some(&owner),
    );
    chat_req
        .headers_mut()
        .insert("accept", "text/html".parse().unwrap());
    let chat_res = send(pool.clone(), chat_req).await;
    assert_eq!(chat_res.status, StatusCode::SEE_OTHER);
    let location = chat_res
        .headers
        .get("location")
        .expect("location header")
        .to_str()
        .expect("location str");
    assert!(location.starts_with("/t/"));

    // Verify thread exists and agent is joined
    let thread_id_str = location.trim_start_matches("/t/");
    let thread_id = Uuid::parse_str(thread_id_str).expect("thread id");
    let thread_title: String = sqlx::query_scalar("SELECT title FROM threads WHERE id = $1")
        .bind(thread_id)
        .fetch_one(&pool)
        .await
        .expect("thread title");
    assert_eq!(thread_title, "Chat with bot-renamed");

    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM thread_agents WHERE thread_id = $1 AND agent_id = $2",
    )
    .bind(thread_id)
    .bind(agent_id)
    .fetch_one(&pool)
    .await
    .expect("thread_agents count");
    assert_eq!(count, 1);

    // 3. /settings/agents redirects to /connect?view=agents for HTML browsers
    let mut settings_req = authed_json_request("GET", "/settings/agents", json!({}), Some(&owner));
    settings_req
        .headers_mut()
        .insert("accept", "text/html".parse().unwrap());
    let settings_res = send(pool.clone(), settings_req).await;
    assert_eq!(settings_res.status, StatusCode::SEE_OTHER);
    assert_eq!(
        settings_res
            .headers
            .get("location")
            .unwrap()
            .to_str()
            .unwrap(),
        "/connect?view=agents"
    );
}
