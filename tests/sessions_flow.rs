// Sessions in the office chat: every message lands in one (a bot's task, an
// approval, a scheduled run, or a chat that closes after three quiet
// hours), the list filters them with a count per filter, each person has
// their own unread counts, sessions and their messages page without gaps
// or repeats, and only the office's people can see any of it.
mod common;
use airobot::auth::secret;
use axum::http::StatusCode;
use chrono::{Duration, Utc};
use common::{
    authed_json_request, bearer_json_request, form_request, get_request, post_request, send,
    session_cookie,
};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::collections::HashSet;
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

async fn call(
    pool: &PgPool,
    method: &str,
    uri: &str,
    body: Value,
    cookie: Option<&str>,
) -> (StatusCode, Value) {
    let res = send(pool.clone(), authed_json_request(method, uri, body, cookie)).await;
    (res.status, res.body)
}

async fn get(pool: &PgPool, uri: &str, cookie: Option<&str>) -> (StatusCode, Value) {
    let mut req = get_request(uri, cookie);
    req.headers_mut()
        .insert("accept", "application/json".parse().expect("header"));
    let res = send(pool.clone(), req).await;
    (res.status, res.body)
}

async fn new_office(pool: &PgPool, cookie: &str, name: &str) -> Uuid {
    let (status, body) = call(
        pool,
        "POST",
        "/api/offices",
        json!({ "name": name }),
        Some(cookie),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body:?}");
    body["office"]["id"]
        .as_str()
        .expect("id")
        .parse()
        .expect("uuid")
}

/// A room in the office with no bot in it, so nothing answers on its own.
async fn quiet_room(pool: &PgPool, cookie: &str, office: Uuid, title: &str) -> Uuid {
    let (status, body) = call(
        pool,
        "POST",
        "/threads",
        json!({ "title": title, "workspace_id": office }),
        Some(cookie),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body:?}");
    body["id"].as_str().expect("id").parse().expect("uuid")
}

async fn invite_and_join(
    pool: &PgPool,
    owner: &str,
    office: Uuid,
    email: &str,
    handle: &str,
    role: &str,
) -> String {
    let (status, body) = call(
        pool,
        "POST",
        &format!("/api/offices/{office}/invites"),
        json!({ "email": email, "role": role }),
        Some(owner),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body:?}");
    let token = body["link"]
        .as_str()
        .and_then(|l| l.split("invite=").nth(1))
        .expect("token")
        .to_string();
    let person = sign_in(pool, email, handle).await;
    let (status, body) = call(
        pool,
        "POST",
        "/api/invites/accept",
        json!({ "token": token }),
        Some(person.as_str()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    person
}

/// Full device flow: a bot key belonging to whoever `cookie` signs in as.
async fn create_agent(pool: &PgPool, cookie: &str, name: &str) -> (String, Uuid) {
    let code_res = send(pool.clone(), post_request("/device/code", None)).await;
    let code = code_res.body["code"].as_str().expect("code").to_string();
    let device_code = code_res.body["device_code"]
        .as_str()
        .expect("device code")
        .to_string();
    let approve = send(
        pool.clone(),
        form_request(
            "POST",
            "/device/approve",
            &[("code", &code), ("agent_name", name)],
            Some(cookie),
        ),
    )
    .await;
    assert_eq!(approve.status, StatusCode::OK);
    let poll = send(
        pool.clone(),
        common::json_request(
            "POST",
            "/device/token",
            json!({ "device_code": device_code }),
        ),
    )
    .await;
    let key = poll.body["agent_key"]
        .as_str()
        .expect("agent_key")
        .to_string();
    let id: Uuid = sqlx::query_scalar(
        "SELECT id FROM agents WHERE name = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("agent id");
    (key, id)
}

/// Posts a message; returns the session it landed in.
async fn post(pool: &PgPool, cookie: &str, room: Uuid, body: Value) -> (StatusCode, Value) {
    call(
        pool,
        "POST",
        &format!("/threads/{room}/notes"),
        body,
        Some(cookie),
    )
    .await
}

fn task_of(note: &Value) -> Uuid {
    note["task_id"]
        .as_str()
        .expect("note has a session")
        .parse()
        .expect("uuid")
}

/// A task in `room`, as the office's other parts make them.
#[allow(clippy::too_many_arguments)]
async fn seed_task(
    pool: &PgPool,
    room: Uuid,
    title: &str,
    status: &str,
    kind: &str,
    bot: Option<Uuid>,
    outcome: Option<&str>,
    needs_reply: bool,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO tasks (workspace_id, thread_id, title, status, executor, payload,
                            assigned_agent_id, outcome, needs_reply)
         SELECT t.workspace_id, t.id, $2, $3, 'chat', jsonb_build_object('kind', $4::text),
                $5, $6, $7
         FROM threads t WHERE t.id = $1
         RETURNING id",
    )
    .bind(room)
    .bind(title)
    .bind(status)
    .bind(kind)
    .bind(bot)
    .bind(outcome)
    .bind(needs_reply)
    .fetch_one(pool)
    .await
    .expect("seed task")
}

/// Bot messages in a session, written the way the app writes them: with
/// the session's counters moved in the same statement.
async fn seed_bot_notes(pool: &PgPool, task: Uuid, bot: Uuid, n: i32) {
    sqlx::query(
        "WITH added AS (
             INSERT INTO notes (thread_id, author_agent_id, body, kind, task_id)
             SELECT t.thread_id, $2, 'step ' || i, 'status'::note_kind, t.id
             FROM tasks t, generate_series(1, $3) AS i
             WHERE t.id = $1
             ORDER BY i
             RETURNING seq, created_at
         )
         UPDATE tasks SET note_count = note_count + (SELECT count(*) FROM added),
                          last_note_seq = (SELECT max(seq) FROM added),
                          last_note_at = (SELECT max(created_at) FROM added)
         WHERE id = $1",
    )
    .bind(task)
    .bind(bot)
    .bind(n)
    .execute(pool)
    .await
    .expect("seed notes");
}

fn ids(list: &Value) -> Vec<Uuid> {
    list["sessions"]
        .as_array()
        .expect("sessions")
        .iter()
        .map(|s| s["id"].as_str().expect("id").parse().expect("uuid"))
        .collect()
}

#[sqlx::test]
async fn messages_land_in_the_right_session(pool: PgPool) {
    let owner = sign_in(&pool, "owner@example.com", "owner").await;
    let office = new_office(&pool, &owner, "Bright Smiles").await;
    let room = quiet_room(&pool, &owner, office, "Leads").await;
    let other_room = quiet_room(&pool, &owner, office, "Invoices").await;

    // The first message starts a chat session named after it; the next
    // one joins it while it is still going.
    let (status, first) = post(
        &pool,
        &owner,
        room,
        json!({ "body": "**Find 5 leads** in Lyon\nthanks", "kind": "status" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{first:?}");
    let chat = task_of(&first);
    let (_, second) = post(
        &pool,
        &owner,
        room,
        json!({ "body": "and Paris", "kind": "status" }),
    )
    .await;
    assert_eq!(task_of(&second), chat);
    let (title, executor, kind, count, last_seq): (String, String, String, i32, i64) =
        sqlx::query_as(
            "SELECT title, executor, payload->>'kind', note_count, last_note_seq FROM tasks WHERE id = $1",
        )
        .bind(chat)
        .fetch_one(&pool)
        .await
        .expect("chat session");
    assert_eq!(title, "Find 5 leads in Lyon");
    assert_eq!((executor.as_str(), kind.as_str()), ("chat", "chat"));
    assert_eq!(count, 2);
    assert_eq!(Some(last_seq), second["seq"].as_i64());

    // Sent from the list: a new session. Sent in a session: that one.
    let (_, fresh) = post(
        &pool,
        &owner,
        room,
        json!({ "body": "New topic", "kind": "status", "new_session": true }),
    )
    .await;
    let topic = task_of(&fresh);
    assert_ne!(topic, chat);
    let (_, back) = post(
        &pool,
        &owner,
        room,
        json!({ "body": "one more for leads", "kind": "status", "task_id": chat }),
    )
    .await;
    assert_eq!(task_of(&back), chat);

    // A session of another room, or none at all, is not found.
    let (_, elsewhere) = post(
        &pool,
        &owner,
        other_room,
        json!({ "body": "hi", "kind": "status" }),
    )
    .await;
    let foreign = task_of(&elsewhere);
    for task in [foreign, Uuid::new_v4()] {
        let (status, _) = post(
            &pool,
            &owner,
            room,
            json!({ "body": "x", "kind": "status", "task_id": task }),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    // A bot posting while it works a task in the room writes into that
    // task's session; its question there means the session needs the
    // person until they answer.
    let (key, bot) = create_agent(&pool, &owner, "Ada").await;
    let job = seed_task(
        &pool,
        room,
        "Monthly invoices",
        "running",
        "chat_job",
        Some(bot),
        None,
        false,
    )
    .await;
    let res = send(
        pool.clone(),
        bearer_json_request(
            "POST",
            &format!("/threads/{room}/notes"),
            json!({ "body": "Drafted 3 invoices.\nShall I send them?", "kind": "status" }),
            &key,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.text);
    assert_eq!(task_of(&res.body), job);
    // Posting joined it to the room; it leaves again so nothing answers
    // the person on its own while this test runs.
    sqlx::query("DELETE FROM thread_agents WHERE thread_id = $1")
        .bind(room)
        .execute(&pool)
        .await
        .expect("leave");
    let (_, list) = get(
        &pool,
        &format!("/threads/{room}/sessions?show=needs_you"),
        Some(owner.as_str()),
    )
    .await;
    assert_eq!(ids(&list), vec![job]);
    let (_, answer) = post(
        &pool,
        &owner,
        room,
        json!({ "body": "Yes, send them", "kind": "status", "task_id": job }),
    )
    .await;
    assert_eq!(task_of(&answer), job);
    let (_, list) = get(
        &pool,
        &format!("/threads/{room}/sessions?show=needs_you"),
        Some(owner.as_str()),
    )
    .await;
    assert!(ids(&list).is_empty(), "answered: {list:?}");

    // After three quiet hours the chat is over: the next message starts a
    // new one and the old one is done.
    sqlx::query(
        "UPDATE tasks SET last_note_at = now() - interval '4 hours',
                          created_at = now() - interval '5 hours'
         WHERE thread_id = $1 AND payload->>'kind' = 'chat'",
    )
    .bind(room)
    .execute(&pool)
    .await
    .expect("age the chats");
    let (_, later) = post(
        &pool,
        &owner,
        room,
        json!({ "body": "Morning!", "kind": "status" }),
    )
    .await;
    let morning = task_of(&later);
    assert!(morning != chat && morning != topic);
    let done: Vec<String> =
        sqlx::query_scalar("SELECT status FROM tasks WHERE id = ANY($1) ORDER BY status")
            .bind(vec![chat, topic])
            .fetch_all(&pool)
            .await
            .expect("old chats");
    assert_eq!(done, vec!["completed", "completed"]);

    // Deleting a message takes it out of its session's count.
    let note_id = later["id"].as_str().expect("note id");
    let (status, _) = call(
        &pool,
        "POST",
        &format!("/notes/{note_id}/delete"),
        json!({}),
        Some(owner.as_str()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let count: i32 = sqlx::query_scalar("SELECT note_count FROM tasks WHERE id = $1")
        .bind(morning)
        .fetch_one(&pool)
        .await
        .expect("count");
    assert_eq!(count, 0);
}

#[sqlx::test]
async fn the_list_counts_each_filter_and_filters_by_bot(pool: PgPool) {
    let owner = sign_in(&pool, "owner@example.com", "owner").await;
    let office = new_office(&pool, &owner, "Bright Smiles").await;
    let room = quiet_room(&pool, &owner, office, "Work").await;
    let (_, ada) = create_agent(&pool, &owner, "Ada").await;
    let (_, leo) = create_agent(&pool, &owner, "Leo").await;

    let approval = seed_task(
        &pool,
        room,
        "Approve price list",
        "waiting_approval",
        "record_change",
        Some(ada),
        None,
        false,
    )
    .await;
    let asked = seed_task(
        &pool,
        room,
        "Which supplier?",
        "running",
        "chat_job",
        Some(ada),
        None,
        true,
    )
    .await;
    let needs_ok = seed_task(
        &pool,
        room,
        "Send quotes",
        "completed",
        "chat_job",
        Some(leo),
        Some("needs_ok"),
        true,
    )
    .await;
    let working = seed_task(
        &pool,
        room,
        "Find leads",
        "running",
        "chat_job",
        Some(leo),
        None,
        false,
    )
    .await;
    let queued = seed_task(
        &pool,
        room,
        "Tidy contacts",
        "queued",
        "chat_job",
        Some(ada),
        None,
        false,
    )
    .await;
    let failed = seed_task(
        &pool,
        room,
        "Post on Instagram",
        "failed",
        "chat_job",
        Some(leo),
        Some("failed"),
        false,
    )
    .await;
    let cancelled = seed_task(
        &pool,
        room,
        "Old job",
        "cancelled",
        "chat_job",
        None,
        None,
        false,
    )
    .await;
    let done = seed_task(
        &pool,
        room,
        "Monthly invoices",
        "completed",
        "chat_job",
        Some(ada),
        Some("done"),
        false,
    )
    .await;
    let nothing = seed_task(
        &pool,
        room,
        "Check reviews",
        "running",
        "chat_job",
        Some(leo),
        Some("nothing_to_do"),
        false,
    )
    .await;
    let quiet_chat = seed_task(&pool, room, "hello", "running", "chat", None, None, false).await;
    sqlx::query("UPDATE tasks SET last_note_at = now() - interval '4 hours' WHERE id = $1")
        .bind(quiet_chat)
        .execute(&pool)
        .await
        .expect("quiet chat");
    // Not sessions: a run that has not started and a desktop bot's request.
    seed_task(
        &pool,
        room,
        "Later",
        "scheduled",
        "scheduled",
        Some(ada),
        None,
        false,
    )
    .await;
    seed_task(
        &pool,
        room,
        "relay",
        "queued",
        "chat_reply",
        Some(ada),
        None,
        false,
    )
    .await;

    let (status, list) = get(
        &pool,
        &format!("/threads/{room}/sessions"),
        Some(owner.as_str()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list:?}");
    assert_eq!(list["show"], "open");
    assert_eq!(
        list["counts"],
        json!({ "open": 7, "needs_you": 3, "working": 2, "failed": 2, "done": 3, "all": 10 })
    );
    let open: HashSet<Uuid> = ids(&list).into_iter().collect();
    let expected: HashSet<Uuid> = [
        approval, asked, needs_ok, working, queued, failed, cancelled,
    ]
    .into();
    assert_eq!(open, expected);

    let (_, list) = get(
        &pool,
        &format!("/threads/{room}/sessions?show=done"),
        Some(owner.as_str()),
    )
    .await;
    let got: HashSet<Uuid> = ids(&list).into_iter().collect();
    assert_eq!(got, [done, nothing, quiet_chat].into());
    let states: HashSet<String> = list["sessions"]
        .as_array()
        .expect("sessions")
        .iter()
        .map(|s| s["state"].as_str().expect("state").to_string())
        .collect();
    assert_eq!(states, ["done".to_string()].into());

    // One bot: its sessions only, and the counts follow.
    let (_, list) = get(
        &pool,
        &format!("/threads/{room}/sessions?show=all&bot={ada}"),
        Some(owner.as_str()),
    )
    .await;
    let got: HashSet<Uuid> = ids(&list).into_iter().collect();
    assert_eq!(got, [approval, asked, queued, done].into());
    assert_eq!(
        list["counts"],
        json!({ "open": 3, "needs_you": 2, "working": 1, "failed": 0, "done": 1, "all": 4 })
    );
    let first = &list["sessions"][0];
    assert_eq!(first["bot_name"], "Ada");

    let (status, _) = get(
        &pool,
        &format!("/threads/{room}/sessions?show=closed"),
        Some(owner.as_str()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = get(
        &pool,
        &format!("/threads/{room}/sessions?cursor=nope"),
        Some(owner.as_str()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[sqlx::test]
async fn sessions_page_without_gaps_or_repeats(pool: PgPool) {
    let owner = sign_in(&pool, "owner@example.com", "owner").await;
    let office = new_office(&pool, &owner, "Bright Smiles").await;
    let room = quiet_room(&pool, &owner, office, "Busy").await;
    // 70 sessions; groups of five share the same last activity, so the
    // order needs its id tiebreak.
    sqlx::query(
        "INSERT INTO tasks (workspace_id, thread_id, title, status, executor, payload, last_note_at)
         SELECT t.workspace_id, t.id, 'job ' || i, 'completed', 'chat', '{\"kind\": \"chat_job\"}',
                now() - make_interval(mins => i / 5)
         FROM threads t, generate_series(1, 70) AS i WHERE t.id = $1",
    )
    .bind(room)
    .execute(&pool)
    .await
    .expect("seed sessions");

    let mut seen = Vec::new();
    let mut uri = format!("/threads/{room}/sessions?show=all");
    let mut pages = 0;
    loop {
        let (status, page) = get(&pool, &uri, Some(owner.as_str())).await;
        assert_eq!(status, StatusCode::OK, "{page:?}");
        pages += 1;
        let rows = page["sessions"].as_array().expect("sessions").clone();
        assert!(rows.len() <= 30);
        for row in &rows {
            seen.push((
                row["activity_at"].as_str().expect("at").to_string(),
                row["id"].as_str().expect("id").to_string(),
            ));
        }
        match page["next_cursor"].as_str() {
            Some(cursor) => uri = format!("/threads/{room}/sessions?show=all&cursor={cursor}"),
            None => break,
        }
    }
    assert_eq!(pages, 3);
    assert_eq!(seen.len(), 70);
    let unique: HashSet<&String> = seen.iter().map(|(_, id)| id).collect();
    assert_eq!(unique.len(), 70, "no session twice");
    let times: Vec<chrono::DateTime<Utc>> = seen
        .iter()
        .map(|(at, _)| at.parse().expect("time"))
        .collect();
    assert!(times.windows(2).all(|w| w[0] >= w[1]), "newest first");
}

#[sqlx::test]
async fn each_person_has_their_own_unread_count(pool: PgPool) {
    let owner = sign_in(&pool, "owner@example.com", "owner").await;
    let office = new_office(&pool, &owner, "Bright Smiles").await;
    let member = invite_and_join(&pool, &owner, office, "mia@example.com", "mia", "member").await;
    let room = quiet_room(&pool, &owner, office, "Work").await;
    let (key, ada) = create_agent(&pool, &owner, "Ada").await;
    let job = seed_task(
        &pool,
        room,
        "Monthly invoices",
        "running",
        "chat_job",
        Some(ada),
        None,
        false,
    )
    .await;
    seed_bot_notes(&pool, job, ada, 3).await;
    // The person's own message is never unread to them.
    let (_, mine) = post(
        &pool,
        &owner,
        room,
        json!({ "body": "thanks", "kind": "status", "task_id": job }),
    )
    .await;
    assert_eq!(task_of(&mine), job);

    let unread = |list: &Value| list["sessions"][0]["unread"].as_i64();
    let (_, list) = get(
        &pool,
        &format!("/threads/{room}/sessions"),
        Some(owner.as_str()),
    )
    .await;
    assert_eq!(unread(&list), Some(3));
    assert_eq!(list["sessions"][0]["note_count"], 4);
    assert_eq!(list["sessions"][0]["preview"], "thanks");
    let (_, list) = get(
        &pool,
        &format!("/threads/{room}/sessions"),
        Some(member.as_str()),
    )
    .await;
    assert_eq!(
        unread(&list),
        Some(4),
        "the owner's message is new to the member"
    );

    // Reading up to the second step leaves one; reading back changes
    // nothing; reading past the end stops at the newest message.
    let (_, page) = get(
        &pool,
        &format!("/sessions/{job}/notes"),
        Some(owner.as_str()),
    )
    .await;
    let seqs: Vec<i64> = page["notes"]
        .as_array()
        .expect("notes")
        .iter()
        .map(|n| n["seq"].as_i64().expect("seq"))
        .collect();
    assert_eq!(seqs.len(), 4);
    assert_eq!(page["last_read_seq"], 0);
    let (status, read) = call(
        &pool,
        "POST",
        &format!("/sessions/{job}/read"),
        json!({ "seq": seqs[1] }),
        Some(owner.as_str()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{read:?}");
    assert_eq!(read["unread"], 1);
    let (_, read) = call(
        &pool,
        "POST",
        &format!("/sessions/{job}/read"),
        json!({ "seq": seqs[0], "idempotency_key": "r1" }),
        Some(owner.as_str()),
    )
    .await;
    assert_eq!(read["last_read_seq"], seqs[1]);
    let (_, list) = get(
        &pool,
        &format!("/threads/{room}/sessions"),
        Some(owner.as_str()),
    )
    .await;
    assert_eq!(unread(&list), Some(1));
    let (_, read) = call(
        &pool,
        "POST",
        &format!("/sessions/{job}/read"),
        json!({ "seq": i64::MAX }),
        Some(owner.as_str()),
    )
    .await;
    assert_eq!(read["last_read_seq"], seqs[3]);
    assert_eq!(read["unread"], 0);
    let (_, page) = get(
        &pool,
        &format!("/sessions/{job}/notes"),
        Some(owner.as_str()),
    )
    .await;
    assert_eq!(page["last_read_seq"], seqs[3]);

    // The member's count did not move; a bot can't move anyone's.
    let (_, list) = get(
        &pool,
        &format!("/threads/{room}/sessions"),
        Some(member.as_str()),
    )
    .await;
    assert_eq!(unread(&list), Some(4));
    let res = send(
        pool.clone(),
        bearer_json_request(
            "POST",
            &format!("/sessions/{job}/read"),
            json!({ "seq": 1 }),
            &key,
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);
}

#[sqlx::test]
async fn a_session_pages_back_through_its_messages_without_gaps_or_repeats(pool: PgPool) {
    let owner = sign_in(&pool, "owner@example.com", "owner").await;
    let office = new_office(&pool, &owner, "Bright Smiles").await;
    let room = quiet_room(&pool, &owner, office, "Long").await;
    let (_, ada) = create_agent(&pool, &owner, "Ada").await;
    let job = seed_task(
        &pool,
        room,
        "Big job",
        "running",
        "chat_job",
        Some(ada),
        None,
        false,
    )
    .await;
    let other = seed_task(
        &pool,
        room,
        "Other job",
        "running",
        "chat_job",
        Some(ada),
        None,
        false,
    )
    .await;
    seed_bot_notes(&pool, job, ada, 60).await;
    seed_bot_notes(&pool, other, ada, 5).await;
    seed_bot_notes(&pool, job, ada, 60).await;
    // A deleted message takes no place in any page.
    sqlx::query(
        "UPDATE notes SET deleted_at = now()
         WHERE id = (SELECT id FROM notes WHERE task_id = $1 ORDER BY seq LIMIT 1 OFFSET 59)",
    )
    .bind(job)
    .execute(&pool)
    .await
    .expect("delete one");
    sqlx::query("UPDATE tasks SET note_count = note_count - 1 WHERE id = $1")
        .bind(job)
        .execute(&pool)
        .await
        .expect("uncount");

    let (status, first) = get(
        &pool,
        &format!("/sessions/{job}/notes"),
        Some(owner.as_str()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first:?}");
    assert_eq!(first["session"]["title"], "Big job");
    assert_eq!(first["thread_id"], room.to_string());
    assert_eq!(first["has_more"], true);
    assert_eq!(first["earlier"], 69);
    let mut seqs: Vec<i64> = Vec::new();
    let mut page = first;
    loop {
        let notes = page["notes"].as_array().expect("notes").clone();
        assert!(notes.len() <= 50);
        let these: Vec<i64> = notes
            .iter()
            .map(|n| n["seq"].as_i64().expect("seq"))
            .collect();
        assert!(
            these.windows(2).all(|w| w[0] < w[1]),
            "oldest first in a page"
        );
        for n in &notes {
            assert_eq!(n["task_id"], job.to_string());
            assert_eq!(n["author_name"], "Ada");
        }
        seqs.splice(0..0, these);
        if page["has_more"] != true {
            break;
        }
        let before = seqs[0];
        let (status, next) = get(
            &pool,
            &format!("/sessions/{job}/notes?before_seq={before}"),
            Some(owner.as_str()),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        page = next;
    }
    assert_eq!(seqs.len(), 119);
    assert_eq!(seqs.iter().collect::<HashSet<_>>().len(), 119);
    assert!(seqs.windows(2).all(|w| w[0] < w[1]));

    // A smaller page, a capped page, and a search in the session.
    let (_, small) = get(
        &pool,
        &format!("/sessions/{job}/notes?limit=7"),
        Some(owner.as_str()),
    )
    .await;
    assert_eq!(small["notes"].as_array().map(Vec::len), Some(7));
    let (_, big) = get(
        &pool,
        &format!("/sessions/{job}/notes?limit=100000"),
        Some(owner.as_str()),
    )
    .await;
    assert_eq!(big["notes"].as_array().map(Vec::len), Some(119));
    let (_, found) = get(
        &pool,
        &format!("/sessions/{job}/notes?q=step%2042"),
        Some(owner.as_str()),
    )
    .await;
    let bodies: Vec<&str> = found["notes"]
        .as_array()
        .expect("notes")
        .iter()
        .map(|n| n["body"].as_str().expect("body"))
        .collect();
    assert_eq!(bodies, vec!["step 42", "step 42"]);
    let (_, none) = get(
        &pool,
        &format!("/sessions/{job}/notes?q=%25"),
        Some(owner.as_str()),
    )
    .await;
    assert_eq!(
        none["notes"].as_array().map(Vec::len),
        Some(0),
        "% is a literal"
    );
}

#[sqlx::test]
async fn while_you_were_away_counts_what_changed_since_the_last_visit(pool: PgPool) {
    let owner = sign_in(&pool, "owner@example.com", "owner").await;
    let office = new_office(&pool, &owner, "Bright Smiles").await;
    let room = quiet_room(&pool, &owner, office, "Work").await;

    // The first look starts the count.
    let (status, away) = get(
        &pool,
        &format!("/threads/{room}/away"),
        Some(owner.as_str()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{away:?}");
    assert_eq!(
        (
            away["need_you"].as_i64(),
            away["finished"].as_i64(),
            away["failed"].as_i64()
        ),
        (Some(0), Some(0), Some(0))
    );

    seed_task(
        &pool,
        room,
        "Approve",
        "waiting_approval",
        "record_change",
        None,
        None,
        false,
    )
    .await;
    seed_task(
        &pool, room, "Asked", "running", "chat_job", None, None, true,
    )
    .await;
    seed_task(
        &pool,
        room,
        "Invoices",
        "completed",
        "chat_job",
        None,
        Some("done"),
        false,
    )
    .await;
    seed_task(
        &pool,
        room,
        "Leads",
        "completed",
        "chat_job",
        None,
        Some("done"),
        false,
    )
    .await;
    seed_task(
        &pool,
        room,
        "Instagram",
        "failed",
        "chat_job",
        None,
        None,
        false,
    )
    .await;
    // A chat that ended is not "finished" work.
    seed_task(&pool, room, "hello", "completed", "chat", None, None, false).await;

    let (_, away) = get(
        &pool,
        &format!("/threads/{room}/away"),
        Some(owner.as_str()),
    )
    .await;
    assert!(away["since"].is_string(), "{away:?}");
    assert_eq!(away["need_you"], 2);
    assert_eq!(away["finished"], 2);
    assert_eq!(away["failed"], 1);

    let (status, _) = call(
        &pool,
        "POST",
        &format!("/threads/{room}/away/seen"),
        json!({}),
        Some(owner.as_str()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, away) = get(
        &pool,
        &format!("/threads/{room}/away"),
        Some(owner.as_str()),
    )
    .await;
    assert_eq!(
        (
            away["need_you"].as_i64(),
            away["finished"].as_i64(),
            away["failed"].as_i64()
        ),
        (Some(0), Some(0), Some(0))
    );
}

#[sqlx::test]
async fn only_the_offices_people_see_its_sessions(pool: PgPool) {
    let owner = sign_in(&pool, "owner@example.com", "owner").await;
    let office = new_office(&pool, &owner, "Bright Smiles").await;
    let viewer = invite_and_join(&pool, &owner, office, "vic@example.com", "vic", "viewer").await;
    let stranger = sign_in(&pool, "stranger@example.com", "stranger").await;
    let room = quiet_room(&pool, &owner, office, "Work").await;
    let (_, note) = post(
        &pool,
        &owner,
        room,
        json!({ "body": "hello", "kind": "status" }),
    )
    .await;
    let session = task_of(&note);

    let reads = [
        format!("/threads/{room}/sessions"),
        format!("/threads/{room}/away"),
        format!("/sessions/{session}/notes"),
    ];
    for uri in &reads {
        let (status, _) = get(&pool, uri, Some(owner.as_str())).await;
        assert_eq!(status, StatusCode::OK, "owner {uri}");
        let (status, _) = get(&pool, uri, Some(viewer.as_str())).await;
        assert_eq!(status, StatusCode::OK, "viewer {uri}");
        let (status, _) = get(&pool, uri, Some(stranger.as_str())).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "stranger {uri}");
        let (status, _) = get(&pool, uri, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "signed out {uri}");
    }
    let writes = [
        (format!("/sessions/{session}/read"), json!({ "seq": 1 })),
        (format!("/threads/{room}/away/seen"), json!({})),
    ];
    for (uri, body) in &writes {
        let (status, _) = call(&pool, "POST", uri, body.clone(), Some(stranger.as_str())).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "stranger {uri}");
        let (status, _) = call(&pool, "POST", uri, body.clone(), Some(viewer.as_str())).await;
        assert_eq!(status, StatusCode::OK, "viewer {uri}");
    }

    // Nothing there: not found.
    let missing = Uuid::new_v4();
    for uri in [
        format!("/threads/{missing}/sessions"),
        format!("/threads/{missing}/away"),
        format!("/sessions/{missing}/notes"),
    ] {
        let (status, _) = get(&pool, &uri, Some(owner.as_str())).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
    }
    let (status, _) = call(
        &pool,
        "POST",
        &format!("/sessions/{missing}/read"),
        json!({ "seq": 1 }),
        Some(owner.as_str()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A browser is sent to the chat, on the session.
    let mut req = get_request(&format!("/sessions/{session}/notes"), Some(owner.as_str()));
    req.headers_mut()
        .insert("accept", "text/html".parse().expect("header"));
    let res = send(pool.clone(), req).await;
    assert_eq!(res.status, StatusCode::SEE_OTHER);
    assert_eq!(
        res.headers.get("location").and_then(|v| v.to_str().ok()),
        Some(format!("/chat?room={room}&session={session}").as_str())
    );
}

#[sqlx::test]
async fn the_live_stream_says_which_session_changed(pool: PgPool) {
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    let state = common::state(pool.clone());
    let owner = sign_in(&pool, "owner@example.com", "owner").await;
    let office = new_office(&pool, &owner, "Bright Smiles").await;
    let room = quiet_room(&pool, &owner, office, "Live").await;
    let sse = airobot::app(state.clone())
        .oneshot(get_request(
            &format!("/threads/{room}/events"),
            Some(owner.as_str()),
        ))
        .await
        .expect("sse");
    assert_eq!(sse.status(), StatusCode::OK);
    let mut body = sse.into_body();
    let posted = airobot::app(state.clone())
        .oneshot(authed_json_request(
            "POST",
            &format!("/threads/{room}/notes"),
            json!({ "body": "live one", "kind": "status" }),
            Some(owner.as_str()),
        ))
        .await
        .expect("post");
    assert_eq!(posted.status(), StatusCode::CREATED);

    let mut text = String::new();
    while !(text.contains("event: note") && text.contains("event: session_updated")) {
        let frame = tokio::time::timeout(std::time::Duration::from_secs(2), body.frame())
            .await
            .expect("timeout")
            .expect("frame")
            .expect("valid frame");
        if let Ok(data) = frame.into_data() {
            text.push_str(&String::from_utf8_lossy(&data));
        }
    }
    let session: Uuid = sqlx::query_scalar("SELECT task_id FROM notes WHERE body = 'live one'")
        .fetch_one(&pool)
        .await
        .expect("session");
    assert!(
        text.contains(&format!("\"task_id\":\"{session}\"")),
        "{text}"
    );
}

#[sqlx::test]
async fn earlier_history_becomes_one_finished_session(pool: PgPool) {
    let owner = sign_in(&pool, "owner@example.com", "owner").await;
    let office = new_office(&pool, &owner, "Bright Smiles").await;
    let member = invite_and_join(&pool, &owner, office, "mia@example.com", "mia", "member").await;
    let room = quiet_room(&pool, &owner, office, "Old room").await;
    let (_, ada) = create_agent(&pool, &owner, "Ada").await;
    // Messages from before sessions: no session, as they were.
    sqlx::query(
        "INSERT INTO notes (thread_id, author_agent_id, body, kind)
         SELECT $1, $2, 'old ' || i, 'status'::note_kind FROM generate_series(1, 12) AS i",
    )
    .bind(room)
    .bind(ada)
    .execute(&pool)
    .await
    .expect("old notes");
    sqlx::query("INSERT INTO thread_agents (thread_id, agent_id) VALUES ($1, $2)")
        .bind(room)
        .bind(ada)
        .execute(&pool)
        .await
        .expect("join");

    // The migration's backfill, run again on these rooms.
    let migration = std::fs::read_to_string("migrations/0084_sessions.sql").expect("migration");
    let backfill = migration
        .split("-- Each room's messages so far")
        .nth(1)
        .and_then(|part| part.split_once('\n'))
        .map(|(_, sql)| sql)
        .expect("backfill part");
    sqlx::raw_sql(backfill)
        .execute(&pool)
        .await
        .expect("backfill");

    let (_, list) = get(
        &pool,
        &format!("/threads/{room}/sessions?show=all"),
        Some(owner.as_str()),
    )
    .await;
    let rows = list["sessions"].as_array().expect("sessions");
    assert_eq!(rows.len(), 1, "{list:?}");
    let earlier = &rows[0];
    assert_eq!(earlier["title"], "Earlier messages");
    assert_eq!(earlier["state"], "done");
    assert_eq!(earlier["kind"], "earlier");
    assert_eq!(earlier["note_count"], 12);
    assert_eq!(earlier["bot_name"], "Ada");
    assert_eq!(earlier["unread"], 0, "nothing new to the owner");
    let (_, list) = get(
        &pool,
        &format!("/threads/{room}/sessions?show=all"),
        Some(member.as_str()),
    )
    .await;
    assert_eq!(
        list["sessions"][0]["unread"], 0,
        "nor to the office's people"
    );
    let untagged: i64 =
        sqlx::query_scalar("SELECT count(*) FROM notes WHERE thread_id = $1 AND task_id IS NULL")
            .bind(room)
            .fetch_one(&pool)
            .await
            .expect("untagged");
    assert_eq!(untagged, 0);
    // History is not split, and the Tasks page doesn't list it.
    let (_, tasks) = call(
        &pool,
        "GET",
        &format!("/tasks?workspace_id={office}"),
        json!({}),
        Some(owner.as_str()),
    )
    .await;
    assert!(
        tasks.to_string().contains("tasks") || tasks.is_array(),
        "{tasks}"
    );
    assert!(!tasks.to_string().contains("Earlier messages"), "{tasks}");
}
