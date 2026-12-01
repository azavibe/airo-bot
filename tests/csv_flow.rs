//! CSV in and out: an app's records and an office's contacts export as a
//! spreadsheet and import from another CRM's file, with its columns mapped
//! onto the app's fields and nothing added twice. Also how apps look (icon
//! and colour) on the Apps page. Real router, real database.

mod common;

use airobot::auth::secret;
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

async fn call(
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

/// An office set up for sales; returns its id and its pipeline app's slug.
async fn office(pool: &PgPool, cookie: &str) -> (String, String) {
    let (status, made) = call(
        pool,
        "POST",
        "/api/offices",
        json!({ "name": "Roofing" }),
        cookie,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{made:?}");
    let office = made["office"]["id"].as_str().expect("id").to_string();
    let (status, body) = call(
        pool,
        "POST",
        "/api/office/onboard",
        json!({
            "business_type": "Roofing",
            "replaced_saas": [],
            "goals": "",
            "workspace_id": office,
            "teams": ["sales"],
        }),
        cookie,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let slug: String = sqlx::query_scalar(
        "SELECT slug FROM office_apps WHERE workspace_id = $1::uuid AND deleted_at IS NULL
         ORDER BY created_at LIMIT 1",
    )
    .bind(&office)
    .fetch_one(pool)
    .await
    .expect("an app");
    (office, slug)
}

#[sqlx::test]
async fn an_apps_records_import_from_another_crm_and_export_again(pool: PgPool) {
    let cookie = sign_in(&pool, "csv@example.com", "csver").await;
    let (office, slug) = office(&pool, &cookie).await;
    let import = format!("/api/office/apps/{slug}/import?office={office}");
    let file = "First Name,Last Name,Email,Deal Amount,Lead Source\n\
                Ana,Silva,ana@example.com,\"$1,200\",Website\n\
                Bo,Chen,bo@example.com,300,Referral\n";

    let (status, body) = call(
        &pool,
        "POST",
        &import,
        json!({ "csv": file, "idempotency_key": "import-1" }),
        &cookie,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(body["added"], 2);
    assert_eq!(body["skipped"], 0);

    // The same file again adds nothing; the same key is recognised.
    let (_, again) = call(&pool, "POST", &import, json!({ "csv": file }), &cookie).await;
    assert_eq!(again["added"], 0);
    assert_eq!(again["skipped"], 2);
    let (_, repeat) = call(
        &pool,
        "POST",
        &import,
        json!({ "csv": file, "idempotency_key": "import-1" }),
        &cookie,
    )
    .await;
    assert_eq!(repeat["repeated"], true);

    let (data, status): (Value, String) = sqlx::query_as(
        "SELECT r.data, r.status FROM office_records r JOIN office_apps a ON a.id = r.app_id
         WHERE a.slug = $1 AND r.workspace_id = $2::uuid AND r.data->>'email' = 'ana@example.com'",
    )
    .bind(&slug)
    .bind(&office)
    .fetch_one(&pool)
    .await
    .expect("imported record");
    assert_eq!(data["name"], "Ana Silva");
    assert_eq!(data["estimated_value"], 1200.0);
    assert_eq!(data["lead_source"], "Website");
    assert!(!status.is_empty());
    // The people became contacts.
    let contacts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM contacts WHERE workspace_id = $1::uuid AND deleted_at IS NULL",
    )
    .bind(&office)
    .fetch_one(&pool)
    .await
    .expect("contacts");
    assert_eq!(contacts, 2);

    let res = send(
        pool.clone(),
        get_request(
            &format!("/api/office/apps/{slug}/export?office={office}"),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK);
    assert!(res.headers["content-type"]
        .to_str()
        .unwrap()
        .starts_with("text/csv"));
    assert!(res.headers["content-disposition"]
        .to_str()
        .unwrap()
        .contains(&format!("{slug}.csv")));
    assert!(res.text.contains("Ana Silva"));
    assert!(res.text.contains("lead_source"));

    // Someone else's office: neither way.
    let other = sign_in(&pool, "other@example.com", "otherone").await;
    let (status, _) = call(&pool, "POST", &import, json!({ "csv": file }), &other).await;
    assert!(matches!(
        status,
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
    ));
    let res = send(
        pool.clone(),
        get_request(
            &format!("/api/office/apps/{slug}/export?office={office}"),
            Some(&other),
        ),
    )
    .await;
    assert!(matches!(
        res.status,
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
    ));

    // A file that isn't a table says so.
    let (status, _) = call(&pool, "POST", &import, json!({ "csv": "" }), &cookie).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[sqlx::test]
async fn contacts_import_from_a_csv_without_duplicates_and_export(pool: PgPool) {
    let cookie = sign_in(&pool, "people@example.com", "peopler").await;
    let (office, _) = office(&pool, &cookie).await;
    let uri = format!("/api/offices/{office}/contacts/import-csv");
    let file = "Full Name;E-mail;Mobile;Company Name;Tags\n\
                Ana Silva;ANA@example.com;+1 555 0100;Acme;vip, roof\n\
                ;;;;\n\
                Bo Chen;bo@example.com;;;\n";
    let (status, body) = call(
        &pool,
        "POST",
        &uri,
        json!({ "csv": file, "idempotency_key": "people-1" }),
        &cookie,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(body["added"], 2);
    let (_, again) = call(&pool, "POST", &uri, json!({ "csv": file }), &cookie).await;
    assert_eq!(again["added"], 0);
    assert_eq!(again["matched"], 2);

    let (phone, company, tags): (Option<String>, Option<String>, Vec<String>) = sqlx::query_as(
        "SELECT phone, company, tags FROM contacts
         WHERE workspace_id = $1::uuid AND email = 'ana@example.com'",
    )
    .bind(&office)
    .fetch_one(&pool)
    .await
    .expect("ana");
    assert!(phone.is_some());
    assert_eq!(company.as_deref(), Some("Acme"));
    assert_eq!(tags, ["vip", "roof"]);

    let res = send(
        pool.clone(),
        get_request(
            &format!("/api/offices/{office}/contacts/export"),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK);
    assert!(res
        .text
        .contains("name,email,phone,company,tags,notes,created_at"));
    assert!(res.text.contains("Bo Chen,bo@example.com"));

    let other = sign_in(&pool, "nosy@example.com", "nosyone").await;
    let (status, _) = call(&pool, "POST", &uri, json!({ "csv": file }), &other).await;
    assert!(matches!(
        status,
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
    ));
}

#[sqlx::test]
async fn an_apps_icon_and_colour_are_kept_per_office(pool: PgPool) {
    let cookie = sign_in(&pool, "looks@example.com", "looker").await;
    let (office, slug) = office(&pool, &cookie).await;
    let uri = format!("/api/offices/{office}/app-look");

    let (status, body) = call(
        &pool,
        "POST",
        &uri,
        json!({ "app": slug, "icon": "rocket", "color": "teal", "idempotency_key": "look-1" }),
        &cookie,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(body["app_looks"][&slug]["icon"], "rocket");
    let (status, body) = call(
        &pool,
        "POST",
        &uri,
        json!({ "app": "contacts", "icon": "🏠" }),
        &cookie,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(body["app_looks"]["contacts"]["icon"], "🏠");

    // The offices list carries them.
    let (_, offices) = call(&pool, "GET", "/api/offices", json!({}), &cookie).await;
    let mine = offices["offices"]
        .as_array()
        .expect("offices")
        .iter()
        .find(|o| o["id"] == office.as_str())
        .expect("the office");
    assert_eq!(mine["app_looks"][&slug]["color"], "teal");

    // Empty brings back the default.
    let (_, body) = call(&pool, "POST", &uri, json!({ "app": slug }), &cookie).await;
    assert!(body["app_looks"].get(&slug).is_none());

    for bad in [
        json!({ "app": slug, "icon": "<script>" }),
        json!({ "app": slug, "color": "neon" }),
    ] {
        let (status, _) = call(&pool, "POST", &uri, bad, &cookie).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, _) = call(
        &pool,
        "POST",
        &uri,
        json!({ "app": "no-such-app" }),
        &cookie,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let other = sign_in(&pool, "stranger@example.com", "stranger").await;
    let (status, _) = call(
        &pool,
        "POST",
        &uri,
        json!({ "app": slug, "icon": "star" }),
        &other,
    )
    .await;
    assert!(matches!(
        status,
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
    ));
}
