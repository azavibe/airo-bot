// The front desk (docs/plans/front-desk.md): the admin picks the office
// whose bot, Airo, answers visitors; a visitor chats (Airo's control lines
// are stripped and recorded), rates replies and clicks Get started; another
// visitor never sees the first one's conversation; signing up links the
// visitor and hands what Airo learned to office setup, once; the admin sees
// the funnel and the transcripts. Then the limits (per visitor, per
// address, the daily cap) and the 90-day cleanup.
mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use airobot::auth::secret;
use airobot::state::AppState;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use chrono::{Duration, Utc};
use common::{authed_json_request, form_request, get_request, send_with_state, session_cookie};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

/// Signs in through the email link, with any extra cookies the browser
/// already has (a visitor's), and picks a handle.
async fn sign_in(state: &AppState, email: &str, handle: &str, cookies: Option<&str>) -> String {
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
    .execute(&state.pool)
    .await
    .expect("insert email token");
    let raw_token = secret::encode_keyed_secret("", id, &raw_secret);
    let res = send_with_state(
        state.clone(),
        get_request(&format!("/auth/callback?token={raw_token}"), cookies),
    )
    .await;
    let cookie = session_cookie(&res.headers).expect("session cookie");
    let set = send_with_state(
        state.clone(),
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

/// Airo's answers, scripted by the visitor's last message. Counts calls.
fn scripted_ai(calls: Arc<AtomicUsize>) -> airobot::local::LocalAi {
    Arc::new(move |req: airobot::local::LocalAiRequest| {
        let calls = calls.clone();
        Box::pin(async move {
            calls.fetch_add(1, Ordering::SeqCst);
            // The morning digest's summary.
            if req.system.contains("You read what website visitors wrote") {
                assert!(req.prompt.contains("bakery"));
                return Ok(
                    "Asked for: WhatsApp replies (1)\nHeld back by: nothing stood out".to_string(),
                );
            }
            assert!(req
                .system
                .contains("You are Airo, the AI front desk of Airobot HQ"));
            assert!(req.system.contains("We sell Airobot, an AI back office."));
            // The second visitor's conversation never holds the first one's.
            if req.prompt.contains("second visitor") {
                assert!(!req.prompt.contains("bakery"));
            }
            let last = req
                .prompt
                .rsplit("Visitor: ")
                .next()
                .unwrap_or("")
                .to_string();
            Ok(if last.contains("bakery") {
                "A bakery is a great fit: I can answer your WhatsApp messages.\nPROFILE {\"business\": \"bakery\", \"needs\": [\"WhatsApp replies\"]}".to_string()
            } else if last.contains("start") {
                "You can try it on your own business in a minute.\nSIGNUP".to_string()
            } else if last.contains("person") {
                "Of course, someone from the team will follow up.\nTRANSFER".to_string()
            } else {
                "Thanks! What does your business do?".to_string()
            })
        }) as airobot::local::LocalAiFuture
    })
}

fn desk_state(pool: PgPool, calls: Arc<AtomicUsize>) -> AppState {
    let mut s = common::state(pool);
    s.local_ai = Some(scripted_ai(calls));
    s
}

/// A JSON request from a visitor's browser: their cookie (if any) and an
/// address.
fn visitor_request(
    method: &str,
    uri: &str,
    body: Value,
    cookie: Option<&str>,
    ip: &str,
) -> Request<Body> {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .header("x-forwarded-for", ip);
    if let Some(cookie) = cookie {
        builder = builder.header("cookie", cookie);
    }
    builder
        .body(Body::from(body.to_string()))
        .expect("build request")
}

/// The `airo_visitor=...` pair a response set.
fn visitor_cookie(headers: &axum::http::HeaderMap) -> Option<String> {
    headers
        .get_all(axum::http::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.starts_with("airo_visitor="))
        .and_then(|v| v.split(';').next())
        .map(str::to_string)
}

async fn api(
    state: &AppState,
    method: &str,
    uri: &str,
    body: Value,
    cookie: &str,
) -> (StatusCode, Value) {
    let res = send_with_state(
        state.clone(),
        authed_json_request(method, uri, body, Some(cookie)),
    )
    .await;
    (res.status, res.body)
}

/// The admin (the first account), the HQ office with its profile, and the
/// front desk switched on there.
async fn open_desk(state: &AppState, settings: Value) -> (String, Uuid, Uuid) {
    let admin = sign_in(state, "owner@example.com", "owner", None).await;
    let (status, body) = api(
        state,
        "POST",
        "/api/offices",
        json!({ "name": "Airobot HQ" }),
        &admin,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let office: Uuid = body["office"]["id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .expect("office id");
    sqlx::query(
        "UPDATE workspaces SET about = 'We sell Airobot, an AI back office.' WHERE id = $1",
    )
    .bind(office)
    .execute(&state.pool)
    .await
    .expect("profile");
    let mut patch = settings;
    patch["office_id"] = json!(office);
    patch["enabled"] = json!(true);
    let (status, body) = api(state, "POST", "/api/admin/front-desk", patch, &admin).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["settings"]["enabled"], true);
    let room: Uuid = body["settings"]["room_id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .expect("room");
    (admin, office, room)
}

async fn say(state: &AppState, cookie: &str, ip: &str, text: &str) -> Value {
    let res = send_with_state(
        state.clone(),
        visitor_request(
            "POST",
            "/api/front-desk/messages",
            json!({ "text": text }),
            Some(cookie),
            ip,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    res.body
}

/// A new visitor: their cookie, from a page load.
async fn arrive(state: &AppState, ip: &str) -> String {
    let res = send_with_state(
        state.clone(),
        visitor_request(
            "POST",
            "/api/front-desk/visit",
            json!({ "referrer": "https://news.example.com/post?id=1", "utm_source": "launch", "path": "/" }),
            None,
            ip,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    visitor_cookie(&res.headers).expect("visitor cookie")
}

#[sqlx::test]
async fn airo_answers_visitors_and_the_admin_sees_the_funnel(pool: PgPool) {
    let calls = Arc::new(AtomicUsize::new(0));
    let state = desk_state(pool.clone(), calls.clone());

    // On from the start (the guided flow needs no office), opening with
    // quick replies.
    let res = send_with_state(state.clone(), get_request("/api/front-desk", None)).await;
    assert_eq!(res.body["enabled"], true);
    assert!(res.body["chips"].as_array().is_some_and(|c| c.len() >= 4));
    let (_admin, office, room) = open_desk(&state, json!({})).await;
    let res = send_with_state(state.clone(), get_request("/api/front-desk", None)).await;
    assert_eq!(res.body["enabled"], true);
    assert_eq!(res.body["name"], "Airo");

    // Someone else can't change it, or read it.
    let other = sign_in(&state, "someone@example.com", "someone", None).await;
    let (status, _) = api(
        &state,
        "POST",
        "/api/admin/front-desk",
        json!({ "enabled": false }),
        &other,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = api(
        &state,
        "GET",
        "/api/admin/front-desk/stats",
        json!({}),
        &other,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // A signed-in person writes in their office, not to Airo.
    let (status, _) = api(
        &state,
        "POST",
        "/api/front-desk/messages",
        json!({ "text": "hi" }),
        &other,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // A visitor chats.
    let ana = arrive(&state, "203.0.113.5").await;
    let first = say(
        &state,
        &ana,
        "203.0.113.5",
        "We run a bakery and miss WhatsApp messages",
    )
    .await;
    assert_eq!(
        first["reply"],
        "A bakery is a great fit: I can answer your WhatsApp messages."
    );
    assert_eq!(first["cta"], false);
    let second = say(&state, &ana, "203.0.113.5", "How do I start?").await;
    assert_eq!(
        second["reply"],
        "You can try it on your own business in a minute."
    );
    assert_eq!(second["cta"], true);
    let third = say(&state, &ana, "203.0.113.5", "Can I talk to a person?").await;
    assert!(!third["reply"].as_str().unwrap_or("").contains("TRANSFER"));
    assert_eq!(calls.load(Ordering::SeqCst), 3);

    // The same message again (a retry) gets the same answer, without a new AI call.
    let retry = |text: &str| {
        visitor_request(
            "POST",
            "/api/front-desk/messages",
            json!({ "text": text, "idempotency_key": "retry-1" }),
            Some(&ana),
            "203.0.113.5",
        )
    };
    let once = send_with_state(state.clone(), retry("Hello there")).await;
    let again = send_with_state(state.clone(), retry("Hello there")).await;
    assert_eq!(again.body["repeated"], true);
    assert_eq!(again.body["reply"], once.body["reply"]);
    assert_eq!(calls.load(Ordering::SeqCst), 4);

    // Their conversation, for a reload: their messages and Airo's.
    let res = send_with_state(
        state.clone(),
        visitor_request(
            "GET",
            "/api/front-desk/messages",
            json!({}),
            Some(&ana),
            "203.0.113.5",
        ),
    )
    .await;
    let messages = res.body["messages"].as_array().cloned().unwrap_or_default();
    assert_eq!(messages.len(), 8);
    let airo_reply = messages
        .iter()
        .find(|m| m["from"] == "airo")
        .and_then(|m| m["id"].as_str())
        .expect("a reply")
        .to_string();
    let own = messages
        .iter()
        .find(|m| m["from"] == "visitor")
        .and_then(|m| m["id"].as_str())
        .expect("a message")
        .to_string();

    // The Website room shows every exchange; the office chat hears about the handover.
    let room_notes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notes WHERE thread_id = $1")
        .bind(room)
        .fetch_one(&pool)
        .await
        .expect("room notes");
    assert_eq!(room_notes, 4);
    let handover: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM notes n JOIN threads t ON t.id = n.thread_id
                       WHERE t.workspace_id = $1 AND n.body LIKE 'A website visitor would like a person%')",
    )
    .bind(office)
    .fetch_one(&pool)
    .await
    .expect("handover note");
    assert!(handover);

    // A second visitor: their own conversation only, and they can't rate Ana's replies.
    let ben = arrive(&state, "198.51.100.7").await;
    say(&state, &ben, "198.51.100.7", "I'm the second visitor").await;
    let res = send_with_state(
        state.clone(),
        visitor_request(
            "GET",
            "/api/front-desk/messages",
            json!({}),
            Some(&ben),
            "198.51.100.7",
        ),
    )
    .await;
    assert_eq!(res.body["messages"].as_array().map(Vec::len), Some(2));
    let rate = |id: &str, cookie: &str, rating: i64| {
        visitor_request(
            "POST",
            &format!("/api/front-desk/messages/{id}/rating"),
            json!({ "rating": rating }),
            Some(cookie),
            "203.0.113.5",
        )
    };
    assert_eq!(
        send_with_state(state.clone(), rate(&airo_reply, &ben, 1))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send_with_state(state.clone(), rate(&own, &ana, 1))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send_with_state(state.clone(), rate(&airo_reply, &ana, 5))
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send_with_state(state.clone(), rate(&airo_reply, &ana, 1))
            .await
            .status,
        StatusCode::OK
    );

    // The page records a click on Get started; it can't record a sign-up.
    let event = |kind: &str| {
        visitor_request(
            "POST",
            "/api/front-desk/events",
            json!({ "kind": kind, "data": { "where": "card" } }),
            Some(&ana),
            "203.0.113.5",
        )
    };
    assert_eq!(
        send_with_state(state.clone(), event("cta_clicked"))
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        send_with_state(state.clone(), event("signed_up"))
            .await
            .status,
        StatusCode::BAD_REQUEST
    );

    // Ana signs up in the same browser: linked, and what Airo learned is handed over once.
    let ana_session = sign_in(&state, "ana@example.com", "ana_bakes", Some(&ana)).await;
    let (status, body) = api(
        &state,
        "GET",
        "/api/front-desk/handoff",
        json!({}),
        &ana_session,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["profile"]["business"], "bakery");
    assert_eq!(body["profile"]["needs"][0], "WhatsApp replies");
    let (_, body) = api(
        &state,
        "GET",
        "/api/front-desk/handoff",
        json!({}),
        &ana_session,
    )
    .await;
    assert!(body["profile"].is_null());

    // The admin's view.
    let admin = sign_in(&state, "owner@example.com", "owner", None).await;
    let (status, stats) = api(
        &state,
        "GET",
        "/api/admin/front-desk/stats?days=7",
        json!({}),
        &admin,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{stats}");
    let step = |name: &str| {
        stats["funnel"]
            .as_array()
            .and_then(|f| f.iter().find(|s| s["step"] == name))
            .and_then(|s| s["count"].as_i64())
            .unwrap_or(-1)
    };
    assert_eq!(step("visits"), 2);
    assert_eq!(step("chatted"), 2);
    assert_eq!(step("three_messages"), 1);
    assert_eq!(step("saw_get_started"), 1);
    assert_eq!(step("clicked_get_started"), 1);
    assert_eq!(step("signed_up"), 1);
    let (_, list) = api(
        &state,
        "GET",
        "/api/admin/front-desk/conversations",
        json!({}),
        &admin,
    )
    .await;
    let list = list["conversations"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(list.len(), 2);
    let ana_row = list
        .iter()
        .find(|c| c["outcome"] == "signed_up")
        .expect("Ana's conversation");
    assert_eq!(ana_row["thumbs_up"], 1);
    assert_eq!(ana_row["referrer"], "news.example.com");
    let id = ana_row["visitor_id"].as_str().expect("id");
    let (_, transcript) = api(
        &state,
        "GET",
        &format!("/api/admin/front-desk/conversations/{id}"),
        json!({}),
        &admin,
    )
    .await;
    assert_eq!(transcript["messages"].as_array().map(Vec::len), Some(8));
    assert_eq!(transcript["utm_source"], "launch");
    let (_, only) = api(
        &state,
        "GET",
        "/api/admin/front-desk/conversations?outcome=handed_over",
        json!({}),
        &admin,
    )
    .await;
    assert_eq!(only["conversations"].as_array().map(Vec::len), Some(0));

    // The admin may only choose an office they own.
    let (status, body) = api(
        &state,
        "POST",
        "/api/offices",
        json!({ "name": "Not yours" }),
        &other,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let theirs = body["office"]["id"].as_str().expect("id").to_string();
    let (status, _) = api(
        &state,
        "POST",
        "/api/admin/front-desk",
        json!({ "office_id": theirs }),
        &admin,
    )
    .await;
    assert!(
        status == StatusCode::FORBIDDEN || status == StatusCode::NOT_FOUND,
        "{status}"
    );
}

#[sqlx::test]
async fn limits_come_before_any_ai_call(pool: PgPool) {
    let calls = Arc::new(AtomicUsize::new(0));
    let state = desk_state(pool.clone(), calls.clone());
    let (admin, office, _) = open_desk(&state, json!({ "visitor_daily_messages": 1 })).await;

    // One AI answer a day per visitor; then the guided flow carries on, at
    // no cost.
    let ana = arrive(&state, "203.0.113.5").await;
    let first = say(&state, &ana, "203.0.113.5", "hello").await;
    assert_eq!(first["ai"], true);
    let over = say(&state, &ana, "203.0.113.5", "hello again").await;
    assert_eq!(over["limited"], false);
    assert_eq!(over["ai"], false);
    assert!(
        over["chips"].as_array().is_some_and(|c| !c.is_empty()),
        "{over}"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // An address gets three visitors' worth: new cookies don't get around it.
    for _ in 0..2 {
        let next = arrive(&state, "203.0.113.5").await;
        assert_eq!(say(&state, &next, "203.0.113.5", "hi").await["ai"], true);
    }
    let fourth = arrive(&state, "203.0.113.5").await;
    assert_eq!(say(&state, &fourth, "203.0.113.5", "hi").await["ai"], false);
    let elsewhere = arrive(&state, "198.51.100.7").await;
    assert_eq!(
        say(&state, &elsewhere, "198.51.100.7", "hi").await["ai"],
        true
    );
    assert_eq!(calls.load(Ordering::SeqCst), 4);

    // The daily cap stops AI answers (4 so far, 8 credits each); the guided
    // flow still works.
    let (status, _) = api(
        &state,
        "POST",
        "/api/admin/front-desk",
        json!({ "daily_cap_credits": 32 }),
        &admin,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let res = send_with_state(state.clone(), get_request("/api/front-desk", None)).await;
    assert_eq!(res.body["enabled"], true);
    assert_eq!(res.body["ai"], false);
    let late = arrive(&state, "192.0.2.9").await;
    let guided = say(&state, &late, "192.0.2.9", "hi").await;
    assert_eq!(guided["ai"], false);
    assert_eq!(guided["limited"], false);
    assert_eq!(calls.load(Ordering::SeqCst), 4);
    let (_, desk) = api(&state, "GET", "/api/admin/front-desk", json!({}), &admin).await;
    assert_eq!(desk["settings"]["spent_today"], 32);

    // Switched off: visitors get sign-up instead.
    let (status, _) = api(
        &state,
        "POST",
        "/api/admin/front-desk",
        json!({ "enabled": false }),
        &admin,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let closed = say(&state, &late, "192.0.2.9", "anyone there?").await;
    assert_eq!(closed["limited"], true);
    assert_eq!(closed["why"], "closed");
    let _ = office;

    // Settings out of range are refused.
    let (status, _) = api(
        &state,
        "POST",
        "/api/admin/front-desk",
        json!({ "daily_cap_credits": 1 }),
        &admin,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = api(
        &state,
        "POST",
        "/api/admin/front-desk",
        json!({ "model": "has spaces" }),
        &admin,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[sqlx::test]
async fn visitor_text_is_forgotten_after_90_days(pool: PgPool) {
    let visitor: Uuid = sqlx::query_scalar(
        "INSERT INTO visitors (token_hash, profile, referrer_host, last_seen_at)
         VALUES ('x', '{\"business\": \"bakery\"}', 'news.example.com', now() - interval '91 days')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("visitor");
    let recent: Uuid =
        sqlx::query_scalar("INSERT INTO visitors (token_hash) VALUES ('y') RETURNING id")
            .fetch_one(&pool)
            .await
            .expect("visitor");
    for (who, age) in [(visitor, "91 days"), (recent, "1 day")] {
        sqlx::query(&format!(
            "INSERT INTO visitor_messages (visitor_id, sent_by, body, created_at)
             VALUES ($1, 'visitor', 'my phone is 555 0100', now() - interval '{age}')"
        ))
        .bind(who)
        .execute(&pool)
        .await
        .expect("message");
    }
    sqlx::query("INSERT INTO visitor_events (visitor_id, kind) VALUES ($1, 'chat_started')")
        .bind(visitor)
        .execute(&pool)
        .await
        .expect("event");

    airobot::front_desk::forget_old(&pool)
        .await
        .expect("forget");

    let old: (String, bool) = sqlx::query_as(
        "SELECT body, deleted_at IS NOT NULL FROM visitor_messages WHERE visitor_id = $1",
    )
    .bind(visitor)
    .fetch_one(&pool)
    .await
    .expect("old message");
    assert_eq!(old, (String::new(), true));
    let kept: String =
        sqlx::query_scalar("SELECT body FROM visitor_messages WHERE visitor_id = $1")
            .bind(recent)
            .fetch_one(&pool)
            .await
            .expect("recent message");
    assert_eq!(kept, "my phone is 555 0100");
    let (profile, referrer): (Value, Option<String>) =
        sqlx::query_as("SELECT profile, referrer_host FROM visitors WHERE id = $1")
            .bind(visitor)
            .fetch_one(&pool)
            .await
            .expect("visitor");
    assert_eq!(profile, json!({}));
    assert_eq!(referrer, None);
    // The funnel keeps its count.
    let events: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM visitor_events WHERE visitor_id = $1")
            .bind(visitor)
            .fetch_one(&pool)
            .await
            .expect("events");
    assert_eq!(events, 1);
}

#[sqlx::test]
async fn the_morning_digest_reports_the_day_once(pool: PgPool) {
    let calls = Arc::new(AtomicUsize::new(0));
    let state = desk_state(pool.clone(), calls.clone());
    let (_admin, office, _) = open_desk(&state, json!({})).await;

    // Nothing to report on a quiet day.
    assert!(!airobot::front_desk::run_digest(&state, true)
        .await
        .expect("digest"));
    sqlx::query("DELETE FROM app_settings WHERE key = 'front_desk_digest_on'")
        .execute(&pool)
        .await
        .expect("reset");

    let ana = arrive(&state, "203.0.113.5").await;
    let first = say(
        &state,
        &ana,
        "203.0.113.5",
        "We run a bakery and miss WhatsApp messages",
    )
    .await;
    say(
        &state,
        &ana,
        "203.0.113.5",
        "Do you work with my till? Let me talk to a person",
    )
    .await;
    let id = first["reply_id"].as_str().expect("reply id");
    let res = send_with_state(
        state.clone(),
        visitor_request(
            "POST",
            &format!("/api/front-desk/messages/{id}/rating"),
            json!({ "rating": -1 }),
            Some(&ana),
            "203.0.113.5",
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK);

    assert!(airobot::front_desk::run_digest(&state, true)
        .await
        .expect("digest"));
    let digest: String = sqlx::query_scalar(
        "SELECT n.body FROM notes n JOIN threads t ON t.id = n.thread_id
         WHERE t.workspace_id = $1 AND n.body LIKE '**The front desk, last 24 hours:**%'",
    )
    .bind(office)
    .fetch_one(&pool)
    .await
    .expect("the digest note");
    assert!(
        digest.contains("1 visitors, 1 started a chat, 0 signed up, 1 asked for a person"),
        "{digest}"
    );
    assert!(digest.contains("Asked for: WhatsApp replies (1)"));
    assert!(digest.contains("Airo couldn't answer:"));
    assert!(digest.contains("\"We run a bakery and miss WhatsApp messages\""));
    assert!(digest.contains("\"Do you work with my till? Let me talk to a person\""));

    // Once a day.
    assert!(!airobot::front_desk::run_digest(&state, true)
        .await
        .expect("digest"));
}

async fn tap(state: &AppState, cookie: &str, chip: &str) -> Value {
    let res = send_with_state(
        state.clone(),
        visitor_request(
            "POST",
            "/api/front-desk/messages",
            json!({ "chip": chip }),
            Some(cookie),
            "203.0.113.5",
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{chip}: {}", res.text);
    res.body
}

fn chip_ids(answer: &Value) -> Vec<String> {
    answer["chips"]
        .as_array()
        .map(|c| {
            c.iter()
                .filter_map(|x| x["id"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[sqlx::test]
async fn the_guided_flow_needs_no_ai_and_sets_up_an_office(pool: PgPool) {
    let calls = Arc::new(AtomicUsize::new(0));
    let state = desk_state(pool.clone(), calls.clone());
    let (_admin, office, _) = open_desk(&state, json!({})).await;
    let ana = arrive(&state, "203.0.113.5").await;

    // Quick replies all the way to the offer, without one AI call.
    let business = tap(&state, &ana, "start.leads").await;
    assert_eq!(
        business["reply"],
        "Got it, following up on leads. What kind of business is it?"
    );
    assert!(chip_ids(&business).contains(&"business.salon".to_string()));
    let volume = tap(&state, &ana, "business.salon").await;
    assert!(chip_ids(&volume).contains(&"volume.small".to_string()));
    let offer = tap(&state, &ana, "volume.small").await;
    assert!(offer["reply"].as_str().unwrap_or("").starts_with("For a salon, spa or clinic, I’d start you with a Sales Lead, working in a lead pipeline"), "{offer}");
    // Setting it up is the page's job: what to set up comes with the answer.
    let setup = tap(&state, &ana, "offer.setup").await;
    assert_eq!(setup["step"], "setting_up");
    assert_eq!(setup["action"]["kind"], "setup");
    assert_eq!(setup["action"]["teams"], json!(["sales"]));
    assert_eq!(setup["action"]["business_type"], "salon, spa or clinic");
    assert_eq!(setup["action"]["company_name"], "My salon");
    // ...and tells Airo when it's done, which isn't shown as a message.
    let done = tap(&state, &ana, "system.done").await;
    assert_eq!(done["step"], "done");
    assert!(chip_ids(&done).contains(&"done.account".to_string()));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    // A reload shows the same quick replies; the page's own step isn't a message.
    let res = send_with_state(
        state.clone(),
        visitor_request(
            "GET",
            "/api/front-desk/messages",
            json!({}),
            Some(&ana),
            "203.0.113.5",
        ),
    )
    .await;
    assert_eq!(res.body["step"], "done");
    assert_eq!(chip_ids(&res.body), chip_ids(&done));
    let shown: Vec<&str> = res.body["messages"]
        .as_array()
        .map(|m| {
            m.iter()
                .filter(|m| m["from"] == "visitor")
                .filter_map(|m| m["text"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        shown,
        [
            "Following up on leads",
            "Salon, spa or clinic",
            "Under 20",
            "Set it up"
        ]
    );
    // A choice that isn't offered is refused.
    let bad = send_with_state(
        state.clone(),
        visitor_request(
            "POST",
            "/api/front-desk/messages",
            json!({ "chip": "offer.nope" }),
            Some(&ana),
            "203.0.113.5",
        ),
    )
    .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);

    // A typed answer the flow expects lands in the flow, also without AI.
    let ben = arrive(&state, "198.51.100.7").await;
    tap(&state, &ben, "start.customers").await;
    let other = tap(&state, &ben, "business.other").await;
    assert_eq!(other["step"], "business_other");
    let typed = say(&state, &ben, "198.51.100.7", "dog grooming").await;
    assert_eq!(typed["step"], "volume");
    tap(&state, &ben, "volume.medium").await;
    // Asking for a person: the email is checked, then they become a lead.
    let person = tap(&state, &ben, "offer.person").await;
    assert_eq!(person["step"], "person");
    let wrong = say(&state, &ben, "198.51.100.7", "not an email").await;
    assert_eq!(wrong["step"], "bad_email");
    let right = say(&state, &ben, "198.51.100.7", "ben@groomers.example").await;
    assert_eq!(right["step"], "person_done");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let contact: (String, String) = sqlx::query_as(
        "SELECT email, source FROM contacts WHERE workspace_id = $1 AND email = 'ben@groomers.example'",
    )
    .bind(office)
    .fetch_one(&pool)
    .await
    .expect("a lead in the front desk office");
    assert_eq!(contact.1, "website");
    let profile: Value = sqlx::query_scalar(
        "SELECT v.profile FROM visitors v JOIN visitor_messages m ON m.visitor_id = v.id
         WHERE m.body = 'dog grooming'",
    )
    .fetch_one(&pool)
    .await
    .expect("profile");
    assert_eq!(profile["business"], "dog grooming");
    assert_eq!(profile["team"], "support");
    assert_eq!(profile["email"], "ben@groomers.example");

    // The funnel counts the office set up in the chat.
    let admin = sign_in(&state, "owner@example.com", "owner", None).await;
    let (_, stats) = api(
        &state,
        "GET",
        "/api/admin/front-desk/stats?days=7",
        json!({}),
        &admin,
    )
    .await;
    let in_chat = stats["funnel"]
        .as_array()
        .and_then(|f| f.iter().find(|s| s["step"] == "office_in_chat"))
        .and_then(|s| s["count"].as_i64());
    assert_eq!(in_chat, Some(1));
}

#[sqlx::test]
async fn without_an_office_airo_uses_the_built_in_facts(pool: PgPool) {
    // No front desk office chosen: AI answers from the starter facts.
    let mut with_ai = common::state(pool.clone());
    with_ai.local_ai = Some(Arc::new(|req: airobot::local::LocalAiRequest| {
        Box::pin(async move {
            assert!(req
                .system
                .contains("You are Airo, the AI front desk of Airobot."));
            assert!(req
                .system
                .contains("Airobot is a virtual office of AI bots"));
            Ok("It runs your sales, bookings and support in one chat.".to_string())
        }) as airobot::local::LocalAiFuture
    }));
    let ana = arrive(&with_ai, "203.0.113.5").await;
    let answer = say(&with_ai, &ana, "203.0.113.5", "What is this exactly?").await;
    assert_eq!(answer["ai"], true);
    assert_eq!(
        answer["reply"],
        "It runs your sales, bookings and support in one chat."
    );
    // The flow's next question follows as quick replies.
    assert_eq!(answer["step"], "start");

    // No AI at all: the flow keeps what was said and carries on.
    let plain = common::state(pool.clone());
    let res = send_with_state(plain.clone(), get_request("/api/front-desk", None)).await;
    assert_eq!(res.body["enabled"], true);
    assert_eq!(res.body["ai"], false);
    let ben = arrive(&plain, "198.51.100.7").await;
    let guided = say(&plain, &ben, "198.51.100.7", "I run a bakery").await;
    assert_eq!(guided["ai"], false);
    assert_eq!(guided["step"], "noted_need");
    assert!(chip_ids(&guided).contains(&"start.customers".to_string()));
    // Once the flow knows everything, a question it can't answer goes to a person.
    tap(&plain, &ben, "start.customers").await;
    say(&plain, &ben, "198.51.100.7", "Bakery").await;
    tap(&plain, &ben, "volume.small").await;
    let unknown = say(
        &plain,
        &ben,
        "198.51.100.7",
        "Do you integrate with my till?",
    )
    .await;
    assert_eq!(unknown["step"], "unanswered");
    assert!(chip_ids(&unknown).contains(&"unanswered.person".to_string()));
    // What they typed names the office, with a capital.
    let setup = tap(&plain, &ben, "offer.setup").await;
    assert_eq!(setup["action"]["company_name"], "Bakery");
    tap(&plain, &ben, "system.done").await;
    // After the office is set up, leaving an email offers nothing more to set up.
    let again = say(&plain, &ben, "198.51.100.7", "Can a person call me?").await;
    assert_eq!(again["step"], "unanswered");
    tap(&plain, &ben, "unanswered.person").await;
    let thanks = say(&plain, &ben, "198.51.100.7", "ben@bakery.example").await;
    assert_eq!(thanks["step"], "person_done_office");
    assert_eq!(
        chip_ids(&thanks),
        ["person_done_office.account", "person_done_office.apps"]
    );
}
