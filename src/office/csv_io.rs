//! Moving an office's data in and out as CSV: an app's records and the
//! office's contacts. Export downloads a spreadsheet; import takes a file
//! from another CRM (or a spreadsheet) and maps its columns onto the app's
//! fields by name ("Full name" → name, "Deal value" → value), keeping
//! columns it doesn't know under their own names. Rows already there (same
//! content, or a contact with the same email) are skipped, so importing a
//! file twice adds nothing.
//!
//! Also here: how each app looks on the Apps page (its icon and colour).

use std::collections::BTreeSet;

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::auth::Caller;
use crate::error::AppError;
use crate::office::architect::OfficeQuery;
use crate::office::context::AppInfo;
use crate::office::team::Role;
use crate::state::AppState;

/// Rows one import may add.
const MAX_IMPORT_ROWS: usize = 2000;
/// Columns one import may have.
const MAX_COLUMNS: usize = 60;
/// Characters kept from one cell.
const MAX_CELL_CHARS: usize = 4000;

// ---------- CSV ----------

/// The cells of a CSV text (RFC 4180: quoted cells may hold the separator,
/// quotes and line breaks). The separator is a comma, semicolon or tab,
/// whichever the first line has most of; a byte-order mark is ignored.
pub fn parse(text: &str) -> Vec<Vec<String>> {
    let text = text.trim_start_matches('\u{feff}');
    let first = text.lines().next().unwrap_or("");
    let sep = [',', ';', '\t']
        .into_iter()
        .max_by_key(|c| first.matches(*c).count())
        .unwrap_or(',');
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    cell.push('"');
                }
                '"' => quoted = false,
                _ => cell.push(c),
            }
            continue;
        }
        match c {
            '"' if cell.is_empty() => quoted = true,
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c if c == sep => row.push(std::mem::take(&mut cell)),
            _ => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
    rows
}

/// One CSV line. A text cell starting with `=`, `+`, `-` or `@` gets a `'`
/// first, so a spreadsheet shows it instead of running it as a formula.
fn line(cells: &[String]) -> String {
    let mut out = cells
        .iter()
        .map(|c| {
            let c = if c.starts_with(['=', '+', '-', '@', '\t', '\r']) {
                format!("'{c}")
            } else {
                c.clone()
            };
            if c.contains([',', '"', '\n', '\r']) {
                format!("\"{}\"", c.replace('"', "\"\""))
            } else {
                c
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    out.push_str("\r\n");
    out
}

/// A downloaded CSV file, with a byte-order mark so spreadsheets read UTF-8.
fn csv_file(name: &str, rows: &[Vec<String>]) -> Response {
    let mut body = String::from("\u{feff}");
    for row in rows {
        body.push_str(&line(row));
    }
    let name: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    (
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}.csv\""),
            ),
        ],
        body,
    )
        .into_response()
}

/// A JSON value as one cell.
fn cell_of(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Array(items) if items.iter().all(Value::is_string) => items
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("; "),
        other => other.to_string(),
    }
}

// ---------- Column names ----------

/// Letters and digits only, lowercase: "E-mail Address" → "emailaddress".
fn squashed(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// A column name as a field key: "Lead Source" → "lead_source".
fn snake(s: &str) -> String {
    let mut out = String::new();
    for c in s.trim().chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    let out = out
        .trim_end_matches('_')
        .chars()
        .take(40)
        .collect::<String>();
    if out.is_empty() {
        "column".to_string()
    } else {
        out
    }
}

/// Other CRMs' names for the same field.
const SYNONYMS: &[(&str, &[&str])] = &[
    (
        "name",
        &[
            "fullname",
            "contact",
            "contactname",
            "customer",
            "customername",
            "client",
            "clientname",
            "lead",
            "leadname",
            "title",
        ],
    ),
    ("email", &["emailaddress", "mail", "workemail"]),
    (
        "phone",
        &[
            "phonenumber",
            "mobile",
            "mobilephone",
            "mobilenumber",
            "telephone",
            "tel",
            "cell",
            "workphone",
        ],
    ),
    (
        "company",
        &[
            "companyname",
            "organization",
            "organisation",
            "business",
            "account",
            "accountname",
        ],
    ),
    (
        "value",
        &[
            "amount",
            "dealvalue",
            "dealamount",
            "price",
            "total",
            "budget",
        ],
    ),
    (
        "stage",
        &[
            "status",
            "dealstage",
            "leadstatus",
            "pipelinestage",
            "lifecyclestage",
        ],
    ),
    ("notes", &["note", "description", "comments", "comment"]),
    ("tags", &["tag", "labels", "label"]),
];

/// The field a column goes to: one of `fields` by name or by another CRM's
/// name for it, else the column's own name. `None` for a first or last
/// name column (joined into "name").
fn field_for(column: &str, fields: &[String]) -> Option<String> {
    let s = squashed(column);
    if matches!(
        s.as_str(),
        "firstname" | "givenname" | "lastname" | "surname" | "familyname"
    ) {
        return None;
    }
    if let Some(f) = fields.iter().find(|f| squashed(f) == s) {
        return Some(f.clone());
    }
    for (target, names) in SYNONYMS {
        if *target == s || names.contains(&s.as_str()) {
            // The field itself, else one named for it ("estimated_value",
            // "client_name").
            let found = fields
                .iter()
                .find(|f| squashed(f) == *target)
                .or_else(|| fields.iter().find(|f| squashed(f).ends_with(target)));
            if let Some(f) = found {
                return Some(f.clone());
            }
            // The board's stage is the record's status.
            if *target == "stage" {
                return Some("stage".to_string());
            }
        }
    }
    Some(snake(column))
}

/// A row's "name" from separate first and last name columns.
fn joined_name(header: &[String], row: &[String]) -> Option<String> {
    let pick = |names: &[&str]| {
        header
            .iter()
            .position(|h| names.contains(&squashed(h).as_str()))
            .and_then(|i| row.get(i))
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    let first = pick(&["firstname", "givenname"]);
    let last = pick(&["lastname", "surname", "familyname"]);
    match (first, last) {
        (Some(f), Some(l)) => Some(format!("{f} {l}")),
        (Some(n), None) | (None, Some(n)) => Some(n),
        _ => None,
    }
}

/// A cell for a money field as a number when it is one ("$1,200" → 1200).
fn typed(field: &str, value: &str) -> Value {
    let money = ["value", "amount", "price", "total", "budget"]
        .iter()
        .any(|m| field.contains(m));
    if money {
        let digits: String = value
            .chars()
            .filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
            .collect();
        if let Ok(n) = digits.parse::<f64>() {
            if digits.chars().any(|c| c.is_ascii_digit()) {
                return json!(n);
            }
        }
    }
    json!(value)
}

/// An import's rows as field → value objects, and (column, field) pairs.
type Imported = (Vec<Map<String, Value>>, Vec<(String, String)>);

/// The rows of an import as field → value objects, and which field each
/// column went to.
fn rows_as_records(table: &[Vec<String>], fields: &[String]) -> Result<Imported, AppError> {
    let Some((header, body)) = table.split_first() else {
        return Err(AppError::BadRequest("the file is empty".into()));
    };
    if header.len() > MAX_COLUMNS {
        return Err(AppError::BadRequest(format!(
            "the file has more than {MAX_COLUMNS} columns"
        )));
    }
    if body.len() > MAX_IMPORT_ROWS {
        return Err(AppError::BadRequest(format!(
            "the file has more than {MAX_IMPORT_ROWS} rows; split it into smaller files"
        )));
    }
    let targets: Vec<Option<String>> = header.iter().map(|h| field_for(h, fields)).collect();
    let has_name = targets.iter().any(|t| t.as_deref() == Some("name"));
    let mut mapping: Vec<(String, String)> = header
        .iter()
        .zip(&targets)
        .filter_map(|(h, t)| t.as_ref().map(|t| (h.trim().to_string(), t.clone())))
        .collect();
    let joins_name = !has_name && joined_name(header, &vec!["x".into(); header.len()]).is_some();
    if joins_name {
        mapping.push(("First and last name".into(), "name".into()));
    }
    let mut out = Vec::new();
    for row in body {
        let mut data = Map::new();
        for (i, target) in targets.iter().enumerate() {
            let (Some(target), Some(cell)) = (target, row.get(i)) else {
                continue;
            };
            let cell = cell.trim();
            if cell.is_empty() || data.contains_key(target) {
                continue;
            }
            let cell: String = cell.chars().take(MAX_CELL_CHARS).collect();
            data.insert(target.clone(), typed(target, &cell));
        }
        if joins_name {
            if let Some(name) = joined_name(header, row) {
                data.insert("name".into(), json!(name));
            }
        }
        if !data.is_empty() {
            out.push(data);
        }
    }
    Ok((out, mapping))
}

#[derive(Deserialize)]
pub struct ImportRequest {
    /// The CSV file's text.
    pub csv: String,
    #[serde(default)]
    pub idempotency_key: Option<String>,
}

// ---------- An app's records ----------

/// GET /api/office/apps/{slug}/export -- the app's records as a CSV file:
/// stage, the app's fields, any other fields its records have, and when
/// each was added.
pub async fn export_app(
    State(state): State<AppState>,
    caller: Caller,
    Query(office): Query<OfficeQuery>,
    Path(slug): Path<String>,
) -> Result<Response, AppError> {
    let workspace_id =
        super::architect::app_workspace_as(&state, &caller, office.office, Role::Viewer).await?;
    let (app_id, title, schema): (Uuid, String, Value) = sqlx::query_as(
        "SELECT id, title, ui_schema FROM office_apps
         WHERE workspace_id = $1 AND slug = $2 AND deleted_at IS NULL",
    )
    .bind(workspace_id)
    .bind(&slug)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(AppError::NotFound)?;
    let fields = AppInfo::from_schema(app_id, slug.clone(), title, &schema)
        .map(|a| a.fields)
        .unwrap_or_default();
    let records: Vec<(String, Value, chrono::DateTime<chrono::Utc>)> = sqlx::query_as(
        "SELECT status, data, created_at FROM office_records
         WHERE app_id = $1 AND workspace_id = $2 AND deleted_at IS NULL
         ORDER BY created_at ASC LIMIT 10000",
    )
    .bind(app_id)
    .bind(workspace_id)
    .fetch_all(&state.pool)
    .await?;
    // The app's fields first, then any others its records have.
    let mut columns: Vec<String> = fields.into_iter().filter(|f| f != "stage").collect();
    let extra: BTreeSet<String> = records
        .iter()
        .filter_map(|(_, data, _)| data.as_object())
        .flat_map(|o| o.keys().cloned())
        .filter(|k| k != "stage" && !columns.contains(k))
        .collect();
    columns.extend(extra);
    let mut rows = vec![std::iter::once("stage".to_string())
        .chain(columns.iter().cloned())
        .chain(std::iter::once("created_at".to_string()))
        .collect::<Vec<_>>()];
    for (status, data, created_at) in &records {
        let mut row = vec![status.clone()];
        row.extend(columns.iter().map(|c| cell_of(&data[c.as_str()])));
        row.push(created_at.to_rfc3339());
        rows.push(row);
    }
    Ok(csv_file(&slug, &rows))
}

/// POST /api/office/apps/{slug}/import -- adds a CSV file's rows to the app
/// as records. Returns how many were added and skipped (already there),
/// and which field each column went to.
pub async fn import_app(
    State(state): State<AppState>,
    caller: Caller,
    Query(office): Query<OfficeQuery>,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Json(input): Json<ImportRequest>,
) -> Result<Json<Value>, AppError> {
    let key = crate::idempotency::key(&headers, input.idempotency_key.as_deref())?;
    let workspace_id =
        super::architect::app_workspace_as(&state, &caller, office.office, Role::Member).await?;
    let (app_id, title, schema): (Uuid, String, Value) = sqlx::query_as(
        "SELECT id, title, ui_schema FROM office_apps
         WHERE workspace_id = $1 AND slug = $2 AND deleted_at IS NULL",
    )
    .bind(workspace_id)
    .bind(&slug)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(AppError::NotFound)?;
    let app = AppInfo::from_schema(app_id, slug.clone(), title, &schema).ok_or_else(|| {
        AppError::BadRequest("this app doesn't hold records that can be imported".into())
    })?;
    if let Some(key) = key {
        let seen: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM office_records
             WHERE workspace_id = $1 AND idempotency_key = $2)",
        )
        .bind(workspace_id)
        .bind(key)
        .fetch_one(&state.pool)
        .await?;
        if seen {
            return Ok(Json(json!({ "added": 0, "skipped": 0, "repeated": true })));
        }
    }
    let (rows, mapping) = rows_as_records(&parse(&input.csv), &app.fields)?;
    let mut added = Vec::new();
    let mut skipped = 0usize;
    let mut tx = state.pool.begin().await?;
    for mut data in rows {
        let status = app.status_for(&data);
        if !app.stages.is_empty() {
            data.insert("stage".into(), json!(status));
        }
        let data = Value::Object(data);
        let hash = super::architect::calculate_content_hash(&data);
        let inserted: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO office_records
                (workspace_id, app_id, record_type, status, data, content_hash, idempotency_key)
             SELECT $1, $2, $3, $4, $5, $6, $7
             WHERE NOT EXISTS (
                 SELECT 1 FROM office_records
                 WHERE app_id = $2 AND content_hash = $6 AND deleted_at IS NULL)
             RETURNING id",
        )
        .bind(workspace_id)
        .bind(app.id)
        .bind(&app.record_type)
        .bind(&status)
        .bind(&data)
        .bind(hash)
        // The key goes on the first record, so a repeat is recognised.
        .bind(if added.is_empty() { key } else { None })
        .fetch_optional(&mut *tx)
        .await?;
        match inserted {
            Some(id) => added.push((id, data)),
            None => skipped += 1,
        }
    }
    tx.commit().await?;
    // The people the records name become (or join) contacts.
    for (id, data) in &added {
        super::contacts::link_record(
            &state.pool,
            workspace_id,
            *id,
            &app.record_type,
            data,
            "owner",
            None,
        )
        .await;
    }
    if let Some((id, _)) = added.last() {
        super::records::emit(&state, workspace_id, *id, &slug, "created");
    }
    Ok(Json(json!({
        "added": added.len(),
        "skipped": skipped,
        "columns": mapping
            .into_iter()
            .map(|(column, field)| json!({ "column": column, "field": field }))
            .collect::<Vec<_>>(),
    })))
}

// ---------- Contacts ----------

/// The office, if the caller owns it (contacts are the owner's).
async fn owned(state: &AppState, caller: &Caller, office: Uuid) -> Result<(), AppError> {
    let Caller::User(user) = caller else {
        return Err(AppError::Forbidden);
    };
    crate::handlers::offices::owned_office(&state.pool, user.id, office).await?;
    Ok(())
}

/// GET /api/offices/{id}/contacts/export -- the office's contacts as a CSV
/// file.
pub async fn export_contacts(
    State(state): State<AppState>,
    caller: Caller,
    Path(office): Path<Uuid>,
) -> Result<Response, AppError> {
    owned(&state, &caller, office).await?;
    type Row = (
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Vec<String>,
        Option<String>,
        chrono::DateTime<chrono::Utc>,
    );
    let contacts: Vec<Row> = sqlx::query_as(
        "SELECT name, email::text, phone, company, tags, notes, created_at FROM contacts
         WHERE workspace_id = $1 AND deleted_at IS NULL
         ORDER BY created_at ASC LIMIT 20000",
    )
    .bind(office)
    .fetch_all(&state.pool)
    .await?;
    let mut rows = vec![[
        "name",
        "email",
        "phone",
        "company",
        "tags",
        "notes",
        "created_at",
    ]
    .map(String::from)
    .to_vec()];
    for (name, email, phone, company, tags, notes, created_at) in contacts {
        rows.push(vec![
            name,
            email.unwrap_or_default(),
            phone.unwrap_or_default(),
            company.unwrap_or_default(),
            tags.join("; "),
            notes.unwrap_or_default(),
            created_at.to_rfc3339(),
        ]);
    }
    Ok(csv_file("contacts", &rows))
}

/// POST /api/offices/{id}/contacts/import-csv -- adds a CSV file's people
/// as contacts; one with an email already there is matched, not added.
pub async fn import_contacts(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path(office): Path<Uuid>,
    Json(input): Json<ImportRequest>,
) -> Result<Json<Value>, AppError> {
    crate::idempotency::key(&headers, input.idempotency_key.as_deref())?;
    owned(&state, &caller, office).await?;
    let fields: Vec<String> = ["name", "email", "phone", "company", "tags", "notes"]
        .map(String::from)
        .to_vec();
    let (rows, mapping) = rows_as_records(&parse(&input.csv), &fields)?;
    let (mut added, mut matched, mut skipped) = (0usize, 0usize, 0usize);
    for data in rows {
        let text = |k: &str| {
            data.get(k)
                .map(cell_of)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let email = text("email").and_then(|e| super::contacts::normalize_email(&e));
        let Some(name) = text("name").or_else(|| email.clone()) else {
            skipped += 1;
            continue;
        };
        let existed: bool = match &email {
            Some(e) => {
                sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM contacts
                 WHERE workspace_id = $1 AND email = $2 AND deleted_at IS NULL)",
                )
                .bind(office)
                .bind(e)
                .fetch_one(&state.pool)
                .await?
            }
            None => false,
        };
        let phone = text("phone").map(|p| p.chars().take(40).collect::<String>());
        let company = text("company").map(|c| c.chars().take(200).collect::<String>());
        let id = super::contacts::find_or_create(
            &state.pool,
            office,
            &name.chars().take(200).collect::<String>(),
            email.as_deref(),
            phone.as_deref(),
            company.as_deref(),
            "import",
            None,
        )
        .await;
        let Some(id) = id else {
            skipped += 1;
            continue;
        };
        if existed {
            matched += 1;
            continue;
        }
        added += 1;
        // Tags and notes, when the file has them, on a contact it added.
        let tags: Vec<String> = text("tags")
            .map(|t| {
                t.split([';', ','])
                    .map(|s| s.trim().chars().take(40).collect::<String>())
                    .filter(|s| !s.is_empty())
                    .take(20)
                    .collect()
            })
            .unwrap_or_default();
        let notes = text("notes").map(|n| n.chars().take(4000).collect::<String>());
        if !tags.is_empty() || notes.is_some() {
            sqlx::query(
                "UPDATE contacts
                 SET tags = CASE WHEN cardinality($2::text[]) > 0 THEN $2 ELSE tags END,
                     notes = COALESCE(notes, $3), updated_at = now()
                 WHERE id = $1",
            )
            .bind(id)
            .bind(&tags)
            .bind(notes)
            .execute(&state.pool)
            .await?;
        }
    }
    Ok(Json(json!({
        "added": added,
        "matched": matched,
        "skipped": skipped,
        "columns": mapping
            .into_iter()
            .map(|(column, field)| json!({ "column": column, "field": field }))
            .collect::<Vec<_>>(),
    })))
}

// ---------- How apps look ----------

/// The icons an app can have (names the web app draws).
pub const ICONS: &[&str] = &[
    "kanban",
    "users",
    "contact",
    "receipt",
    "wallet",
    "calendar",
    "inbox",
    "megaphone",
    "video",
    "camera",
    "folder",
    "clipboard",
    "file-text",
    "star",
    "shopping-cart",
    "package",
    "truck",
    "wrench",
    "hammer",
    "home",
    "building",
    "phone",
    "mail",
    "message",
    "heart",
    "briefcase",
    "chart",
    "target",
    "rocket",
    "sparkles",
    "book",
    "graduation",
    "utensils",
    "scissors",
    "car",
    "plane",
    "globe",
    "music",
    "palette",
    "leaf",
];

/// The colours an app's icon can have.
pub const COLORS: &[&str] = &[
    "slate", "red", "orange", "amber", "lime", "green", "teal", "sky", "blue", "indigo", "violet",
    "pink",
];

#[derive(Deserialize)]
pub struct AppLookRequest {
    /// The app's slug, or `contacts`.
    pub app: String,
    /// One of [`ICONS`], or an emoji; empty for the app's default.
    #[serde(default)]
    pub icon: Option<String>,
    /// One of [`COLORS`]; empty for the app's default.
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub idempotency_key: Option<String>,
}

/// An emoji (or a few joined ones), not text.
fn is_emoji(s: &str) -> bool {
    let n = s.chars().count();
    (1..=8).contains(&n) && !s.chars().any(|c| c.is_ascii() || c.is_alphanumeric())
}

/// POST /api/offices/{id}/app-look -- sets an app's icon and colour on the
/// office's Apps page. Setting the same values again changes nothing.
pub async fn set_app_look(
    State(state): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
    Path(office): Path<Uuid>,
    Json(input): Json<AppLookRequest>,
) -> Result<Json<Value>, AppError> {
    crate::idempotency::key(&headers, input.idempotency_key.as_deref())?;
    owned(&state, &caller, office).await?;
    let app = input.app.trim();
    if app != "contacts" {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM office_apps
             WHERE workspace_id = $1 AND slug = $2 AND deleted_at IS NULL)",
        )
        .bind(office)
        .bind(app)
        .fetch_one(&state.pool)
        .await?;
        if !exists {
            return Err(AppError::NotFound);
        }
    }
    let icon = input
        .icon
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if icon.is_some_and(|i| !ICONS.contains(&i) && !is_emoji(i)) {
        return Err(AppError::BadRequest(
            "icon must be one of the app icons or an emoji".into(),
        ));
    }
    let color = input
        .color
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if color.is_some_and(|c| !COLORS.contains(&c)) {
        return Err(AppError::BadRequest(format!(
            "color must be one of {}",
            COLORS.join(", ")
        )));
    }
    let mut look = Map::new();
    if let Some(icon) = icon {
        look.insert("icon".into(), json!(icon));
    }
    if let Some(color) = color {
        look.insert("color".into(), json!(color));
    }
    let looks: Value = sqlx::query_scalar(
        "UPDATE workspaces
         SET app_looks = CASE WHEN $3::jsonb = '{}'::jsonb THEN app_looks - $2
                              ELSE jsonb_set(app_looks, ARRAY[$2], $3) END,
             updated_at = now()
         WHERE id = $1
         RETURNING app_looks",
    )
    .bind(office)
    .bind(app)
    .bind(Value::Object(look))
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(json!({ "app_looks": looks })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_is_read_with_quotes_line_breaks_and_any_separator() {
        let rows =
            parse("\u{feff}Name,Notes\r\n\"Ana, Jr.\",\"said \"\"hi\"\"\nthen left\"\r\n\r\nBo,\n");
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1], ["Ana, Jr.", "said \"hi\"\nthen left"]);
        assert_eq!(rows[2], ["Bo", ""]);
        let semi = parse("name;email\nAna;ana@example.com");
        assert_eq!(semi[1], ["Ana", "ana@example.com"]);
    }

    #[test]
    fn written_csv_reads_back_and_never_starts_a_formula() {
        let cells = vec!["a,b".to_string(), "=SUM(A1)".into(), "say \"x\"".into()];
        let text = line(&cells);
        assert_eq!(parse(&text)[0], ["a,b", "'=SUM(A1)", "say \"x\""]);
    }

    #[test]
    fn columns_from_other_crms_land_on_the_apps_fields() {
        let fields: Vec<String> = ["name", "email", "estimated_value", "stage"]
            .map(String::from)
            .to_vec();
        let table = parse(
            "First Name,Last Name,E-mail,Deal Amount,Lead Status,Lead Source\n\
             Ana,Silva,ana@example.com,\"$1,200\",Qualified,Website\n",
        );
        let (rows, mapping) = rows_as_records(&table, &fields).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["name"], "Ana Silva");
        assert_eq!(rows[0]["email"], "ana@example.com");
        assert_eq!(rows[0]["estimated_value"], 1200.0);
        assert_eq!(rows[0]["stage"], "Qualified");
        assert_eq!(rows[0]["lead_source"], "Website");
        assert!(mapping
            .iter()
            .any(|(c, f)| c == "Deal Amount" && f == "estimated_value"));
    }

    #[test]
    fn app_icons_are_known_names_or_emoji() {
        assert!(is_emoji("🏠"));
        assert!(is_emoji("👩‍💼"));
        assert!(!is_emoji("home"));
        assert!(!is_emoji("<b>"));
        assert!(ICONS.contains(&"kanban"));
    }
}
