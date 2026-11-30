//! Guests: people trying Airobot before they sign up (migration 0077).
//!
//! The first time someone who isn't signed in makes something (an office,
//! a bot, an app, a contact, a playbook), the app asks for a guest account
//! ([`start`]): a real user with a placeholder address that is never
//! written to and a session cookie like anyone else's. Everything they make
//! is theirs and works as it would after signing up, with three limits:
//!
//! - no AI credits: bots tell them they start working once the account is
//!   created (Airo, the front desk, still answers them);
//! - no outside connections, channels, invites, sync, own AI keys or admin
//!   ([`guard`]): those need a real person behind an address;
//! - 30 days: an unclaimed guest is removed ([`forget_expired`]).
//!
//! Signing up claims the guest ([`claim`]): the sign-in link remembers who
//! asked for it, so the claim works even when the link opens in another
//! browser. A new address turns the guest into the account; an address that
//! already has one becomes an owner of the guest's offices.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use axum_extra::extract::cookie::CookieJar;
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::{self, secret, OptionalCaller, SESSION_COOKIE};
use crate::error::AppError;
use crate::models::User;
use crate::state::AppState;

/// How long an unclaimed guest is kept.
pub const GUEST_DAYS: i64 = 30;
/// Guests one address may start a day.
const GUESTS_PER_ADDRESS_A_DAY: i64 = 5;
/// The placeholder addresses guests get; nothing is ever sent to them.
pub(crate) const GUEST_DOMAIN: &str = "guest.invalid";

/// A guest's placeholder address: no mail goes there.
pub fn is_guest_address(email: &str) -> bool {
    email.ends_with(&format!("@{GUEST_DOMAIN}"))
}

/// The signed-in person behind these headers' session cookie, if any.
async fn session_user(pool: &PgPool, headers: &HeaderMap) -> Option<User> {
    let jar = CookieJar::from_headers(headers);
    let raw = jar.get(SESSION_COOKIE)?.value().to_string();
    auth::user_of_session(pool, &raw).await
}

/// The guest whose session these headers carry (not a real account).
pub async fn guest_of_request(pool: &PgPool, headers: &HeaderMap) -> Option<Uuid> {
    session_user(pool, headers)
        .await
        .filter(User::is_guest)
        .map(|u| u.id)
}

#[derive(Debug, Default, Deserialize)]
pub struct StartRequest {
    #[serde(default)]
    pub idempotency_key: Option<String>,
}

/// POST /api/guest -- a guest account for this browser, made the first
/// time something is created. Signed in already (guest or not): nothing
/// new.
pub async fn start(
    State(state): State<AppState>,
    OptionalCaller(caller): OptionalCaller,
    jar: CookieJar,
    headers: HeaderMap,
    body: Option<Json<StartRequest>>,
) -> Result<Response, AppError> {
    let key = body.as_ref().and_then(|b| b.idempotency_key.clone());
    crate::idempotency::key(&headers, key.as_deref())?;
    if let Some(auth::Caller::User(user)) = caller {
        return Ok(Json(json!({ "guest": user.is_guest(), "created": false })).into_response());
    }
    if caller.is_some() {
        return Err(AppError::Forbidden);
    }
    if state.config.local.is_some() {
        // The desktop app has one owner and no sign-up.
        return Err(AppError::BadRequest("the desktop app has no guests".into()));
    }
    let ip_hash =
        crate::handlers::auth::client_ip(&headers).map(|ip| crate::crypto::visitor_ip_hash(&ip));
    if let Some(hash) = &ip_hash {
        let today: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM users WHERE guest_ip_hash = $1 AND created_at > now() - interval '1 day'",
        )
        .bind(hash)
        .fetch_one(&state.pool)
        .await?;
        if today >= GUESTS_PER_ADDRESS_A_DAY {
            return Err(AppError::Conflict(
                "Too many guest offices from here today. Create an account to keep going.".into(),
            ));
        }
    }

    let id = Uuid::new_v4();
    let short = &id.simple().to_string()[..10];
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO users (id, email, handle, display_name, guest_until, guest_ip_hash)
         VALUES ($1, $2, $3, 'Guest', now() + make_interval(days => $4), $5)",
    )
    .bind(id)
    .bind(format!("guest-{}@{GUEST_DOMAIN}", id.simple()))
    .bind(format!("guest_{short}"))
    .bind(GUEST_DAYS as i32)
    .bind(&ip_hash)
    .execute(&mut *tx)
    .await?;
    let user_agent = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|v| v.to_str().ok());
    let raw_session = auth::create_session(&mut *tx, id, user_agent, None).await?;
    tx.commit().await?;

    // The guest's first office, with no AI credits until they sign up.
    let office = crate::handlers::airo::get_or_create_default_workspace(&state.pool, id).await?;
    sqlx::query(
        "INSERT INTO workspace_wallets (workspace_id, credit_balance) VALUES ($1, 0)
         ON CONFLICT (workspace_id) DO UPDATE SET credit_balance = 0",
    )
    .bind(office.id)
    .execute(&state.pool)
    .await?;
    crate::office::ensure_starter_bots_logged(&state.pool, id).await;

    let secure = state.config.app_base_url.starts_with("https");
    let jar = jar.add(auth::build_session_cookie(raw_session, secure));
    Ok((
        StatusCode::CREATED,
        jar,
        Json(json!({ "guest": true, "created": true, "keep_days": GUEST_DAYS })),
    )
        .into_response())
}

/// What signing in did with a guest.
#[derive(Debug, PartialEq, Eq)]
pub enum Claimed {
    /// No guest to claim.
    Nothing,
    /// The guest became the account (a new address).
    Became,
    /// An existing account now also owns the guest's offices.
    Joined,
}

/// Claims `guest` for `email` inside the sign-in transaction, before the
/// account is looked up. A new address: the guest becomes the account
/// (its handle is cleared, so sign-up asks for one, and its wallet is
/// reset so the usual starting credits apply). An existing account: it
/// becomes an owner of every office the guest made, and the guest can no
/// longer be used.
pub async fn claim(
    tx: &mut sqlx::PgConnection,
    guest: Uuid,
    email: &str,
) -> Result<Claimed, sqlx::Error> {
    let live: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM users
                       WHERE id = $1 AND guest_until IS NOT NULL AND claimed_by IS NULL
                         AND deleted_at IS NULL)",
    )
    .bind(guest)
    .fetch_one(&mut *tx)
    .await?;
    if !live {
        return Ok(Claimed::Nothing);
    }
    let existing: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM users WHERE email = $1 AND deleted_at IS NULL")
            .bind(email)
            .fetch_optional(&mut *tx)
            .await?;
    match existing {
        None => {
            sqlx::query(
                "UPDATE users
                 SET email = $2, handle = NULL, display_name = NULL, guest_until = NULL,
                     guest_ip_hash = NULL, updated_at = now()
                 WHERE id = $1",
            )
            .bind(guest)
            .bind(email)
            .execute(&mut *tx)
            .await?;
            // The usual starting credits, now that a person signed up.
            sqlx::query(
                "UPDATE workspace_wallets SET credit_balance = DEFAULT, updated_at = now()
                 WHERE workspace_id IN (SELECT id FROM workspaces WHERE owner_user_id = $1)
                   AND credit_balance = 0",
            )
            .bind(guest)
            .execute(&mut *tx)
            .await?;
            Ok(Claimed::Became)
        }
        Some(owner) => {
            // TODO(air): the guest's offices are shared with the existing
            // account rather than moved into it: moving means rewriting
            // ownership in thirty-odd tables (bots, rooms, playbooks...).
            // Sharing keeps everything working with one row per office.
            sqlx::query(
                "INSERT INTO workspace_members (id, workspace_id, user_id, role, created_at, updated_at)
                 SELECT gen_random_uuid(), w.id, $2, 'owner', now(), now()
                 FROM workspaces w
                 WHERE w.owner_user_id = $1 AND w.deleted_at IS NULL
                   AND NOT EXISTS (SELECT 1 FROM workspace_members m
                                   WHERE m.workspace_id = w.id AND m.user_id = $2
                                     AND m.deleted_at IS NULL)",
            )
            .bind(guest)
            .bind(owner)
            .execute(&mut *tx)
            .await?;
            sqlx::query("UPDATE users SET claimed_by = $2, updated_at = now() WHERE id = $1")
                .bind(guest)
                .bind(owner)
                .execute(&mut *tx)
                .await?;
            sqlx::query(
                "UPDATE sessions SET revoked_at = now(), updated_at = now()
                 WHERE user_id = $1 AND revoked_at IS NULL",
            )
            .bind(guest)
            .execute(&mut *tx)
            .await?;
            Ok(Claimed::Joined)
        }
    }
}

/// Paths a guest may not change: anything that reaches outside the app
/// (connections, channels, invites, sync, own AI keys), and admin.
fn guest_may_not(method: &Method, path: &str) -> bool {
    if path.starts_with("/admin") || path.starts_with("/api/admin") {
        return true;
    }
    if *method == Method::GET || *method == Method::HEAD {
        return false;
    }
    const NEVER: [&str; 8] = [
        "/api/connections",
        "/api/sync",
        "/api/invites",
        "/api/auth/qr-link",
        "/device/approve",
        "/connect/openrouter",
        "/settings/agents/openrouter",
        "/settings/connections",
    ];
    if NEVER.iter().any(|p| path.starts_with(p)) {
        return true;
    }
    // Playbooks: running one (AI) and anything others see (publishing,
    // comments, sending) wait for the account; writing and editing don't.
    for prefix in ["/procedures/", "/workflows/"] {
        if let Some(rest) = path.strip_prefix(prefix) {
            let mut parts = rest.split('/');
            let _playbook = parts.next();
            if let Some(action) = parts.next() {
                if matches!(action, "runs" | "publish" | "comments" | "send") {
                    return true;
                }
            }
        }
    }
    // Per office: channels and sharing.
    if let Some(rest) = path.strip_prefix("/api/offices/") {
        let mut parts = rest.split('/');
        let _office = parts.next();
        if let Some(section) = parts.next() {
            return matches!(
                section,
                "whatsapp" | "telegram" | "slack" | "phone" | "invites" | "members" | "team"
            );
        }
    }
    false
}

/// Refuses what a guest may not do, with what to do instead. Runs before
/// the handlers; only paths on the list look the session up.
pub async fn guard(State(state): State<AppState>, req: Request, next: Next) -> Response {
    if !guest_may_not(req.method(), req.uri().path()) {
        return next.run(req).await;
    }
    if guest_of_request(&state.pool, req.headers()).await.is_some() {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": "Create your account to do this. Everything you've made so far comes with you.",
                "guest": true,
            })),
        )
            .into_response();
    }
    next.run(req).await
}

/// Removes guests nobody claimed within [`GUEST_DAYS`]: the account, its
/// sessions and its offices are soft-deleted. Cheap enough for every tick
/// of the daily loop.
pub async fn forget_expired(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let gone: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE users SET deleted_at = now(), updated_at = now()
         WHERE guest_until < now() AND claimed_by IS NULL AND deleted_at IS NULL
         RETURNING id",
    )
    .fetch_all(&mut *tx)
    .await?;
    if !gone.is_empty() {
        sqlx::query(
            "UPDATE sessions SET revoked_at = now(), updated_at = now()
             WHERE user_id = ANY($1) AND revoked_at IS NULL",
        )
        .bind(&gone)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE workspaces SET deleted_at = now(), updated_at = now()
             WHERE owner_user_id = ANY($1) AND deleted_at IS NULL",
        )
        .bind(&gone)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE agents SET deleted_at = now(), updated_at = now()
             WHERE user_id = ANY($1) AND deleted_at IS NULL",
        )
        .bind(&gone)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(gone.len() as u64)
}

/// A one-time sign-in link for `email`, for the person running the server
/// when mail isn't set up yet (`airobot sign-in-link <email>`). Same token
/// as an emailed link: argon2-hashed, single use, 3 hours.
pub async fn sign_in_link(pool: &PgPool, base_url: &str, email: &str) -> Result<String, String> {
    let email = email.trim().to_lowercase();
    if email.is_empty() || !email.contains('@') || email.len() > 254 || is_guest_address(&email) {
        return Err("give a real email address".into());
    }
    let id = Uuid::new_v4();
    let raw_secret = secret::random_hex_token(32);
    let token_hash = secret::hash_secret(&raw_secret).map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO email_tokens (id, email, token_hash, purpose, expires_at)
         VALUES ($1, $2, $3, 'login', now() + interval '3 hours')",
    )
    .bind(id)
    .bind(&email)
    .bind(&token_hash)
    .execute(pool)
    .await
    .map_err(|e| e.to_string())?;
    let raw_token = secret::encode_keyed_secret("", id, &raw_secret);
    Ok(format!("{base_url}/auth/callback?token={raw_token}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guests_may_not_reach_outside_or_admin() {
        let post = Method::POST;
        for path in [
            "/api/connections/key/stripe",
            "/api/offices/1/whatsapp",
            "/api/offices/1/invites",
            "/api/offices/1/members/2/remove",
            "/api/sync/link",
            "/connect/openrouter",
            "/api/admin/front-desk",
            "/procedures/1/runs",
            "/workflows/1/runs",
            "/procedures/1/publish",
            "/procedures/1/comments",
        ] {
            assert!(guest_may_not(&post, path), "{path}");
        }
        assert!(guest_may_not(&Method::GET, "/api/admin/front-desk/stats"));
        for path in [
            "/api/offices",
            "/api/offices/1/apps",
            "/api/office/onboard",
            "/threads/1/notes",
            "/api/procedures",
            "/procedures",
            "/procedures/1",
            "/procedures/1/fork",
            "/api/playbook-templates/follow-up-a-new-lead/use",
        ] {
            assert!(!guest_may_not(&post, path), "{path}");
        }
        assert!(!guest_may_not(&Method::GET, "/api/connections"));
        assert!(is_guest_address("guest-abc@guest.invalid"));
        assert!(!is_guest_address("ana@example.com"));
    }
}
