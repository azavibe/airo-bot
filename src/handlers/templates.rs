//! Playbook templates: ready-made playbooks anyone can read, signed in or
//! not. They're data (`src/playbook_templates.json`), not rows, so they
//! need no owner and change with a release. Using one copies it into the
//! caller's own playbooks (a guest account is enough); running the copy
//! needs a real account (see `guest.rs`).

use std::sync::OnceLock;

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::procedures::{create_procedure, CreateProcedureRequest};
use super::JsonOrForm;
use crate::auth::Caller;
use crate::error::AppError;
use crate::models::Visibility;
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybookTemplate {
    pub slug: String,
    /// The office team it fits: sales, finance, support, bookings, marketing.
    pub team: String,
    pub title: String,
    pub summary: String,
    pub body: String,
    pub check_description: String,
}

pub fn templates() -> &'static [PlaybookTemplate] {
    static ALL: OnceLock<Vec<PlaybookTemplate>> = OnceLock::new();
    ALL.get_or_init(|| {
        serde_json::from_str(include_str!("../playbook_templates.json")).unwrap_or_else(|e| {
            tracing::error!(error = %e, "playbook_templates.json doesn't parse");
            Vec::new()
        })
    })
}

/// GET /api/playbook-templates -- every template, for anyone.
pub async fn list() -> Response {
    Json(json!({ "templates": templates() })).into_response()
}

#[derive(Debug, Default, Deserialize)]
pub struct UseRequest {
    #[serde(default)]
    pub idempotency_key: Option<String>,
}

/// POST /api/playbook-templates/{slug}/use -- a private copy in the
/// caller's playbooks, to edit and run like their own.
pub async fn use_template(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path(slug): Path<String>,
    JsonOrForm(body): JsonOrForm<UseRequest>,
) -> Result<Response, AppError> {
    let template = templates()
        .iter()
        .find(|t| t.slug == slug)
        .ok_or(AppError::NotFound)?;
    create_procedure(
        State(state),
        caller,
        headers,
        JsonOrForm(CreateProcedureRequest {
            title: template.title.clone(),
            summary: template.summary.clone(),
            body: template.body.clone(),
            check_description: template.check_description.clone(),
            fork_of_id: None,
            board: None,
            visibility: Visibility::Private,
            confirmed: false,
            idempotency_key: body.idempotency_key,
        }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_is_a_valid_playbook() {
        let all = templates();
        assert!(all.len() >= 5);
        let mut slugs = std::collections::HashSet::new();
        for t in all {
            assert!(slugs.insert(t.slug.as_str()), "{} twice", t.slug);
            assert!(
                ["sales", "finance", "support", "bookings", "marketing"].contains(&t.team.as_str()),
                "{}",
                t.slug
            );
            assert!(!t.title.is_empty() && t.title.chars().count() <= 200);
            assert!(!t.summary.is_empty() && t.summary.chars().count() <= 1000);
            assert!(!t.check_description.is_empty());
            // Numbered steps, which the page counts and bots follow in order.
            assert!(t.body.starts_with("1. "), "{}", t.slug);
            assert!(!t.body.contains('\''), "{}: use ’", t.slug);
        }
    }
}
