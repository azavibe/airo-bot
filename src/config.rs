/// SMTP settings for sending magic-link email. Optional in development,
/// where the link is logged; required when APP_ENV=production.
#[derive(Clone)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub from: String,
    /// The sender of notifications ("something needs you"), when it differs
    /// from sign-in mail's (`NOTIFY_FROM`); any address at a domain the mail
    /// service has verified works.
    pub notify_from: Option<String>,
}

#[derive(Clone)]
pub struct VapidConfig {
    pub private_key: String,
    pub subject: String,
}

impl SmtpConfig {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.host.trim().is_empty() || self.host.chars().any(char::is_whitespace) {
            return Err("SMTP_HOST must be a nonempty hostname");
        }
        if self.port == 0 {
            return Err("SMTP_PORT must be nonzero");
        }
        if self.username.trim().is_empty() {
            return Err("SMTP_USERNAME must be set");
        }
        if self.password.trim().is_empty() {
            return Err("SMTP_PASSWORD must be set");
        }
        if self.from.parse::<lettre::message::Mailbox>().is_err() {
            return Err("SMTP_FROM must be a valid sender");
        }
        if self
            .notify_from
            .as_deref()
            .is_some_and(|f| f.parse::<lettre::message::Mailbox>().is_err())
        {
            return Err("NOTIFY_FROM must be a valid sender");
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub port: u16,
    /// Used to build absolute links sent in email (magic links). No
    /// trailing slash.
    pub app_base_url: String,
    pub smtp: Option<SmtpConfig>,
    pub vapid: Option<VapidConfig>,
    /// `APP_ENV=production`.
    pub production: bool,
    /// One-click sign-in without email. Only when `AIR_DEV_LOGIN=1` is set
    /// explicitly and never in production: it signs in without proving
    /// control of an inbox.
    pub dev_login: bool,
    /// The platform's own OpenRouter key (`OPENROUTER_API_KEY`). Calls made
    /// with it are paid by us, so every one is metered against the
    /// workspace wallet; calls with a user's own key are not.
    pub openrouter_api_key: Option<String>,
    /// Where "Upgrade" sends people when they hit a credit limit
    /// (`UPGRADE_URL`). Unset: the limit message offers only "use your own
    /// OpenRouter key".
    pub upgrade_url: Option<String>,
    /// Set when Airobot runs inside the desktop app for one person
    /// (see `local.rs`); `None` for the hosted service.
    pub local: Option<crate::local::LocalMode>,
    /// The built web app (`web/dist`); the desktop points at its bundled copy.
    pub web_dist: std::path::PathBuf,
    /// OAuth apps for Google, Stripe and Shopify (`GOOGLE_CLIENT_ID`, ...).
    /// A provider without one is listed but cannot be connected.
    pub connectors: crate::connectors::ConnectorApps,
    /// Bots' web access and its daily allowance (`WEB_ACCESS`,
    /// `WEB_RUNS_PER_DAY`).
    pub web: crate::web::WebLimits,
    /// Where "Check for updates" reads the newest release (GitHub by
    /// default, `UPDATE_FEED_URL`); `None` turns checks off
    /// (`UPDATE_CHECK=off`).
    pub update_feed: Option<String>,
    /// The Android app (android/) that may open this site full screen:
    /// `ANDROID_CERT_SHA256` (its signing key's SHA-256 fingerprints,
    /// comma separated) and `ANDROID_APP_ID` (default `com.airobot.app`),
    /// served as /.well-known/assetlinks.json.
    pub android_app: Option<AndroidApp>,
}

/// The people who own this Airobot (`OWNER_EMAILS`, comma-separated, read
/// once): always its admins, and never limited by credits, since the
/// platform's AI costs are theirs anyway. Kept in the server's environment,
/// never in the repository. Lowercase.
pub fn owner_emails() -> &'static [String] {
    static OWNERS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    OWNERS.get_or_init(|| parse_owner_emails(&std::env::var("OWNER_EMAILS").unwrap_or_default()))
}

fn parse_owner_emails(raw: &str) -> Vec<String> {
    raw.split([',', ';', ' '])
        .map(|e| e.trim().to_lowercase())
        .filter(|e| e.contains('@') && !e.ends_with(&format!("@{}", crate::guest::GUEST_DOMAIN)))
        .collect()
}

/// Whether `email` is one of [`owner_emails`].
pub fn is_owner_email(email: &str) -> bool {
    let email = email.trim().to_lowercase();
    owner_emails().contains(&email)
}

/// The update feed from the environment (see `Config::update_feed`).
pub fn update_feed_from_env() -> Option<String> {
    if std::env::var("UPDATE_CHECK").is_ok_and(|v| v.eq_ignore_ascii_case("off")) {
        return None;
    }
    Some(
        std::env::var("UPDATE_FEED_URL")
            .ok()
            .map(|u| u.trim().to_string())
            .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
            .unwrap_or_else(|| crate::handlers::updates::DEFAULT_FEED.to_string()),
    )
}

impl Config {
    pub fn from_env() -> Self {
        let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set");
        let port: u16 = std::env::var("PORT")
            .ok()
            .and_then(|p| p.parse().ok())
            .unwrap_or(8080);
        let app_base_url = std::env::var("APP_BASE_URL")
            .unwrap_or_else(|_| format!("http://localhost:{port}"))
            .trim_end_matches('/')
            .to_string();

        let production = std::env::var("APP_ENV").is_ok_and(|value| value == "production");
        let smtp_host = std::env::var("SMTP_HOST").unwrap_or_default();
        let smtp = if smtp_host.trim().is_empty() {
            None
        } else {
            Some(SmtpConfig {
                host: smtp_host,
                port: std::env::var("SMTP_PORT")
                    .ok()
                    .filter(|p| !p.is_empty())
                    .map(|p| p.parse().expect("SMTP_PORT must be a valid port"))
                    .unwrap_or(587),
                username: std::env::var("SMTP_USERNAME").unwrap_or_default(),
                password: std::env::var("SMTP_PASSWORD").unwrap_or_default(),
                from: std::env::var("SMTP_FROM")
                    .unwrap_or_else(|_| "Air <noreply@airo-bot.com>".to_string()),
                notify_from: std::env::var("NOTIFY_FROM")
                    .ok()
                    .map(|f| f.trim().to_string())
                    .filter(|f| !f.is_empty()),
            })
        };

        if let Some(smtp) = &smtp {
            smtp.validate().expect("invalid SMTP configuration");
        }
        let vapid_private_key = std::env::var("VAPID_PRIVATE_KEY").unwrap_or_default();
        let vapid = if vapid_private_key.trim().is_empty() {
            None
        } else {
            Some(VapidConfig {
                private_key: vapid_private_key,
                subject: std::env::var("VAPID_SUBJECT")
                    .unwrap_or_else(|_| "mailto:noreply@airo-bot.com".to_string()),
            })
        };

        let dev_login = std::env::var("AIR_DEV_LOGIN").is_ok_and(|value| value == "1");
        if production {
            assert!(!dev_login, "AIR_DEV_LOGIN must not be set in production");
            assert!(
                std::env::var("PROVIDER_KEY_SECRET").is_ok_and(|v| v.trim().len() >= 32),
                "PROVIDER_KEY_SECRET (32+ characters) must be set in production"
            );
            assert!(smtp.is_some(), "SMTP_HOST must be set in production");
            assert!(
                vapid.is_some(),
                "VAPID_PRIVATE_KEY must be set in production"
            );
            assert!(
                app_base_url.starts_with("https://"),
                "APP_BASE_URL must use https in production"
            );
        }

        let openrouter_api_key = std::env::var("OPENROUTER_API_KEY")
            .ok()
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty());
        let upgrade_url = std::env::var("UPGRADE_URL")
            .ok()
            .map(|u| u.trim().to_string())
            .filter(|u| u.starts_with("https://") || (!production && u.starts_with("http://")));

        Config {
            database_url,
            port,
            app_base_url,
            smtp,
            vapid,
            production,
            dev_login,
            openrouter_api_key,
            upgrade_url,
            local: None,
            web_dist: std::path::PathBuf::from(
                std::env::var("WEB_DIST").unwrap_or_else(|_| "web/dist".to_string()),
            ),
            connectors: crate::connectors::ConnectorApps::from_env(),
            web: crate::web::WebLimits::from_env(false),
            update_feed: update_feed_from_env(),
            android_app: AndroidApp::from_env(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AndroidApp {
    pub package: String,
    pub cert_sha256: Vec<String>,
}

impl AndroidApp {
    pub fn from_env() -> Option<Self> {
        Self::parse(
            std::env::var("ANDROID_APP_ID").ok().as_deref(),
            std::env::var("ANDROID_CERT_SHA256").ok().as_deref(),
        )
    }

    /// Fingerprints look like `AB:CD:...` (32 bytes); others are skipped.
    fn parse(package: Option<&str>, certs: Option<&str>) -> Option<Self> {
        let package = package
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .unwrap_or("com.airobot.app");
        let valid_package = package.split('.').all(|part| {
            !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        });
        let cert_sha256: Vec<String> = certs
            .unwrap_or_default()
            .split(',')
            .map(|c| c.trim().to_ascii_uppercase())
            .filter(|c| {
                c.split(':').count() == 32
                    && c.split(':')
                        .all(|b| b.len() == 2 && b.chars().all(|ch| ch.is_ascii_hexdigit()))
            })
            .collect();
        (valid_package && !cert_sha256.is_empty()).then(|| Self {
            package: package.to_string(),
            cert_sha256,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn android_app_needs_a_real_fingerprint() {
        let fp = vec!["AB"; 32].join(":");
        let app = AndroidApp::parse(None, Some(&format!(" {} , nope", fp.to_lowercase()))).unwrap();
        assert_eq!(app.package, "com.airobot.app");
        assert_eq!(app.cert_sha256, vec![fp.clone()]);
        assert!(AndroidApp::parse(None, Some("AB:CD")).is_none());
        assert!(AndroidApp::parse(Some("bad id!"), Some(&fp)).is_none());
        assert!(AndroidApp::parse(None, None).is_none());
    }

    #[test]
    fn smtp_requires_credentials_and_valid_sender() {
        let mut cfg = SmtpConfig {
            host: "smtp.resend.com".into(),
            port: 587,
            username: "resend".into(),
            password: "test".into(),
            from: "Air <test@example.com>".into(),
            notify_from: None,
        };
        assert!(cfg.validate().is_ok());
        cfg.password.clear();
        assert!(cfg.validate().is_err());
        cfg.password = "test".into();
        cfg.from = "invalid".into();
        assert!(cfg.validate().is_err());
        cfg.from = "test@example.com".into();
        cfg.port = 0;
        assert!(cfg.validate().is_err());
    }
}

#[cfg(test)]
mod owner_tests {
    use super::parse_owner_emails;

    #[test]
    fn owner_emails_are_read_loosely_and_lowercased() {
        assert_eq!(
            parse_owner_emails(
                " Ana@Example.com, ben@example.com;not-an-email guest-1@guest.invalid "
            ),
            ["ana@example.com", "ben@example.com"]
        );
        assert!(parse_owner_emails("").is_empty());
    }
}
