// Guests (migration 0077, src/guest.rs): someone who isn't signed in gets a
// guest account the first time they make something; it works like any
// account but can't reach outside the app, admin, or AI credits; signing
// up claims it, in place for a new address (even from another browser) or
// as a shared office for an address that already has an account; an
// unclaimed guest is removed after 30 days; and the server can print a
// sign-in link when mail isn't set up.
mod common;

use airobot::auth::secret;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use chrono::{Duration, Utc};
use common::{authed_json_request, form_request, get_request, send, session_cookie};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

fn from(ip: &str, method: &str, uri: &str, body: Value, cookie: Option<&str>) -> Request<Body> {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .header("x-forwarded-for", ip);
    if let Some(c) = cookie {
        b = b.header("cookie", c);
    }
    b.body(Body::from(body.to_string())).expect("request")
}

/// A guest account for a browser at `ip`: its session cookie.
async fn start_guest(pool: &PgPool, ip: &str) -> String {
    let res = send(
        pool.clone(),
        from(ip, "POST", "/api/guest", json!({}), None),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.text);
    assert_eq!(res.body["guest"], true);
    session_cookie(&res.headers).expect("guest session")
}

async fn api(
    pool: &PgPool,
    method: &str,
    uri: &str,
    body: Value,
    cookie: &str,
) -> (StatusCode, Value) {
    let res = send(
        pool.clone(),
        authed_json_request(method, uri, body, Some(cookie)),
    )
    .await;
    (res.status, res.body)
}

/// A sign-in link's token for `email`, as if mailed, optionally asked for
/// by a guest.
async fn link_token(pool: &PgPool, email: &str, guest: Option<Uuid>) -> String {
    let id = Uuid::new_v4();
    let raw_secret = secret::random_hex_token(32);
    let token_hash = secret::hash_secret(&raw_secret).expect("hash");
    sqlx::query(
        "INSERT INTO email_tokens (id, email, token_hash, purpose, expires_at, guest_user_id)
         VALUES ($1, $2, $3, 'login', $4, $5)",
    )
    .bind(id)
    .bind(email)
    .bind(&token_hash)
    .bind(Utc::now() + Duration::minutes(15))
    .bind(guest)
    .execute(pool)
    .await
    .expect("token");
    secret::encode_keyed_secret("", id, &raw_secret)
}

/// Opens a sign-in link (in a browser with `cookie`, if any): the new session.
async fn open_link(pool: &PgPool, token: &str, cookie: Option<&str>) -> (StatusCode, String) {
    let res = send(
        pool.clone(),
        get_request(&format!("/auth/callback?token={token}"), cookie),
    )
    .await;
    (res.status, session_cookie(&res.headers).unwrap_or_default())
}

async fn me(pool: &PgPool, cookie: &str) -> Value {
    api(pool, "GET", "/api/me", json!({}), cookie).await.1
}

async fn sign_up(pool: &PgPool, email: &str, handle: &str) -> String {
    let token = link_token(pool, email, None).await;
    let (_, cookie) = open_link(pool, &token, None).await;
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

#[sqlx::test]
async fn a_guest_makes_things_but_cannot_reach_outside(pool: PgPool) {
    // Made first, but never the platform's admin.
    let guest = start_guest(&pool, "203.0.113.5").await;
    let who = me(&pool, &guest).await;
    assert_eq!(who["authenticated"], true);
    assert_eq!(who["guest"], true);
    assert_eq!(who["is_admin"], false);
    let guest_id: Uuid = who["id"].as_str().and_then(|s| s.parse().ok()).expect("id");

    // Asking again from the same browser makes nothing new.
    let again = send(
        pool.clone(),
        from("203.0.113.5", "POST", "/api/guest", json!({}), Some(&guest)),
    )
    .await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.body["created"], false);

    // It works like any account: an office, an app, a contact.
    let (status, body) = api(
        &pool,
        "POST",
        "/api/offices",
        json!({ "name": "Corner Bakery" }),
        &guest,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let office = body["office"]["id"].as_str().expect("office").to_string();
    let (status, body) = api(
        &pool,
        "POST",
        &format!("/api/office/apps/install?office={office}"),
        json!({ "kind": "crm" }),
        &guest,
    )
    .await;
    assert!(status.is_success(), "{status} {body}");

    // ...with no AI credits.
    let balance: i64 = sqlx::query_scalar(
        "SELECT w.credit_balance FROM workspace_wallets w
         JOIN workspaces o ON o.id = w.workspace_id WHERE o.owner_user_id = $1",
    )
    .bind(guest_id)
    .fetch_one(&pool)
    .await
    .expect("wallet");
    assert_eq!(balance, 0);

    // Nothing outside the app, and no admin.
    for (method, uri, body) in [
        (
            "POST",
            "/api/connections/key/stripe".to_string(),
            json!({ "key": "sk_test_x" }),
        ),
        (
            "POST",
            format!("/api/offices/{office}/invites"),
            json!({ "email": "a@example.com", "role": "member" }),
        ),
        ("POST", format!("/api/offices/{office}/whatsapp"), json!({})),
        ("POST", "/api/sync/link".to_string(), json!({})),
        ("GET", "/api/admin/front-desk".to_string(), json!({})),
    ] {
        let (status, body) = api(&pool, method, &uri, body, &guest).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
        assert_eq!(body["guest"], true, "{uri}");
    }

    // The first real account is the admin, not the guest made before it.
    let owner = sign_up(&pool, "owner@example.com", "owner").await;
    let (status, _) = api(&pool, "GET", "/api/admin/front-desk", json!({}), &owner).await;
    assert_eq!(status, StatusCode::OK);

    // A few guests a day per address.
    for _ in 0..4 {
        start_guest(&pool, "198.51.100.7").await;
    }
    start_guest(&pool, "198.51.100.7").await;
    let sixth = send(
        pool.clone(),
        from("198.51.100.7", "POST", "/api/guest", json!({}), None),
    )
    .await;
    assert_eq!(sixth.status, StatusCode::CONFLICT);
}

#[sqlx::test]
async fn signing_up_keeps_what_the_guest_made(pool: PgPool) {
    let guest = start_guest(&pool, "203.0.113.5").await;
    let guest_id: Uuid = me(&pool, &guest).await["id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .expect("id");
    let (status, _) = api(
        &pool,
        "POST",
        "/api/offices",
        json!({ "name": "Corner Bakery" }),
        &guest,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Asking for the link remembers the guest...
    let asked = send(
        pool.clone(),
        form_request(
            "POST",
            "/signin",
            &[("email", "ana@example.com")],
            Some(&guest),
        ),
    )
    .await;
    assert!(asked.status.is_success(), "{}", asked.text);
    let remembered: Option<Uuid> = sqlx::query_scalar(
        "SELECT guest_user_id FROM email_tokens WHERE email = 'ana@example.com'",
    )
    .fetch_one(&pool)
    .await
    .expect("token");
    assert_eq!(remembered, Some(guest_id));

    // ...so the link claims it even opened in another browser (no cookie).
    let token = link_token(&pool, "ana@example.com", Some(guest_id)).await;
    let (status, ana) = open_link(&pool, &token, None).await;
    assert!(status.is_redirection() || status.is_success(), "{status}");
    let who = me(&pool, &ana).await;
    assert_eq!(who["id"].as_str(), Some(guest_id.to_string().as_str()));
    assert_eq!(who["guest"], false);
    assert_eq!(who["email"], "ana@example.com");
    // A new account picks its handle.
    assert!(who["handle"].is_null());
    let (_, offices) = api(&pool, "GET", "/api/offices", json!({}), &ana).await;
    let names: Vec<String> = offices["offices"]
        .as_array()
        .map(|o| {
            o.iter()
                .filter_map(|x| x["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    assert!(names.contains(&"Corner Bakery".to_string()), "{names:?}");
    // The usual starting credits, now that a person signed up.
    let balance: i64 = sqlx::query_scalar(
        "SELECT w.credit_balance FROM workspace_wallets w
         JOIN workspaces o ON o.id = w.workspace_id WHERE o.owner_user_id = $1 LIMIT 1",
    )
    .bind(guest_id)
    .fetch_one(&pool)
    .await
    .expect("wallet");
    assert!(balance > 0);
    // A guest address can't be signed in to.
    let bad = send(
        pool.clone(),
        form_request(
            "POST",
            "/signin",
            &[("email", "guest-x@guest.invalid")],
            None,
        ),
    )
    .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
}

#[sqlx::test]
async fn an_existing_account_gets_the_guests_office(pool: PgPool) {
    let ben = sign_up(&pool, "ben@example.com", "ben").await;
    let guest = start_guest(&pool, "203.0.113.5").await;
    let guest_id: Uuid = me(&pool, &guest).await["id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .expect("id");
    let (status, _) = api(
        &pool,
        "POST",
        "/api/offices",
        json!({ "name": "Weekend Stall" }),
        &guest,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Ben, signed out, tried things as a guest, then signs in in that browser.
    let token = link_token(&pool, "ben@example.com", None).await;
    let (_, ben_again) = open_link(&pool, &token, Some(&guest)).await;
    let who = me(&pool, &ben_again).await;
    assert_eq!(who["handle"], "ben");
    let (_, offices) = api(&pool, "GET", "/api/offices", json!({}), &ben).await;
    let stall = offices["offices"]
        .as_array()
        .and_then(|o| o.iter().find(|x| x["name"] == "Weekend Stall").cloned())
        .expect("the guest's office is Ben's too");
    assert_eq!(stall["role"], "owner");
    // The guest session is over.
    assert_eq!(me(&pool, &guest).await["authenticated"], false);
    let claimed_by: Option<Uuid> = sqlx::query_scalar("SELECT claimed_by FROM users WHERE id = $1")
        .bind(guest_id)
        .fetch_one(&pool)
        .await
        .expect("guest");
    assert!(claimed_by.is_some());

    // It stays in the guest's name, but it is Ben's to run: pause, rename
    // and delete (each was refused with 403 before).
    let stall_id = stall["id"].as_str().expect("id").to_string();
    let (status, body) = api(
        &pool,
        "PATCH",
        &format!("/api/offices/{stall_id}"),
        json!({ "paused": true }),
        &ben,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["paused"], true);
    // Nobody else gets it that way.
    let carol = sign_up(&pool, "carol@example.com", "carol").await;
    let (status, _) = api(
        &pool,
        "POST",
        &format!("/api/offices/{stall_id}/delete"),
        json!({}),
        &carol,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, body) = api(
        &pool,
        "POST",
        &format!("/api/offices/{stall_id}/delete"),
        json!({}),
        &ben,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "deleted");
}

#[sqlx::test]
async fn unclaimed_guests_are_removed_and_the_server_can_print_a_link(pool: PgPool) {
    let guest = start_guest(&pool, "203.0.113.5").await;
    let guest_id: Uuid = me(&pool, &guest).await["id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .expect("id");
    sqlx::query("UPDATE users SET guest_until = now() - interval '1 day' WHERE id = $1")
        .bind(guest_id)
        .execute(&pool)
        .await
        .expect("expire");
    assert_eq!(
        airobot::guest::forget_expired(&pool).await.expect("forget"),
        1
    );
    assert_eq!(me(&pool, &guest).await["authenticated"], false);
    let offices_left: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM workspaces WHERE owner_user_id = $1 AND deleted_at IS NULL",
    )
    .bind(guest_id)
    .fetch_one(&pool)
    .await
    .expect("offices");
    assert_eq!(offices_left, 0);

    // No mail yet: the server prints a link that signs its owner in.
    let link = airobot::guest::sign_in_link(&pool, "https://office.example", "Owner@Example.com")
        .await
        .expect("link");
    let token = link.rsplit("token=").next().expect("token");
    let (_, cookie) = open_link(&pool, token, None).await;
    assert_eq!(me(&pool, &cookie).await["email"], "owner@example.com");
    assert!(
        airobot::guest::sign_in_link(&pool, "https://x", "not-an-email")
            .await
            .is_err()
    );
}

#[sqlx::test]
async fn a_guest_office_is_set_up_from_the_chat(pool: PgPool) {
    // What the front desk hands the page after "Set it up".
    let guest = start_guest(&pool, "203.0.113.5").await;
    let (status, list) = api(&pool, "GET", "/api/offices", json!({}), &guest).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let office = list["offices"]
        .as_array()
        .and_then(|o| o.iter().find(|o| o["primary"] == true))
        .and_then(|o| o["id"].as_str())
        .expect("a first office")
        .to_string();
    let (status, body) = api(
        &pool,
        "POST",
        "/api/office/onboard",
        json!({
            "business_type": "salon, spa or clinic",
            "replaced_saas": [],
            "teams": ["sales"],
            "goals": "following up on leads",
            "workspace_id": office,
            "idempotency_key": "chat-setup-1",
        }),
        &guest,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // The lead pipeline is there to look at, and the bots wait for the account.
    let (_, apps) = api(
        &pool,
        "GET",
        &format!("/api/office/apps?office={office}"),
        json!({}),
        &guest,
    )
    .await;
    let slugs: Vec<&str> = apps
        .as_array()
        .map(|a| a.iter().filter_map(|a| a["slug"].as_str()).collect())
        .unwrap_or_default();
    assert_eq!(slugs, ["leads-pipeline"], "{apps}");
    let office: Uuid = office.parse().expect("office id");
    let spent: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM credit_ledger WHERE workspace_id = $1")
            .bind(office)
            .fetch_one(&pool)
            .await
            .expect("ledger");
    assert_eq!(spent, 0);
}
