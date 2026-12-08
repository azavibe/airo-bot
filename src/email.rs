use askama::Template;
use lettre::message::{Mailbox, MultiPart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use crate::config::SmtpConfig;

/// One email in Airobot's own layout. It is sent as HTML (logo, heading,
/// a button, small print and a footer) with a plain-text twin for mail
/// apps that show text only, both made from these fields.
#[derive(Debug, Clone, Default)]
pub struct Email {
    pub subject: String,
    /// The preview line inboxes show after the subject.
    pub preheader: String,
    pub heading: String,
    pub paragraphs: Vec<String>,
    /// A list of things, each with its own link (the notifications digest).
    pub items: Vec<EmailItem>,
    pub button: Option<EmailLink>,
    /// Smaller text under the button (how long a link works, and what to
    /// do if the email wasn't expected).
    pub fine_print: Vec<String>,
    /// Why this email came, and where to change that.
    pub footer: Option<EmailFooter>,
}

#[derive(Debug, Clone)]
pub struct EmailItem {
    pub title: String,
    pub body: String,
    pub url: String,
}

#[derive(Debug, Clone)]
pub struct EmailLink {
    pub label: String,
    pub url: String,
}

#[derive(Debug, Clone)]
pub struct EmailFooter {
    pub text: String,
    pub link: Option<EmailLink>,
}

#[derive(Template)]
#[template(path = "email.html")]
struct EmailHtml<'a> {
    email: &'a Email,
    /// The site's address without a trailing slash; empty when unknown
    /// (the logo is then left out).
    base_url: &'a str,
}

impl Email {
    /// The HTML version, every value escaped by the template.
    pub fn html(&self, base_url: &str) -> Result<String, String> {
        EmailHtml {
            email: self,
            base_url: base_url.trim_end_matches('/'),
        }
        .render()
        .map_err(|e| format!("failed to render email: {e}"))
    }

    /// The plain-text version: the same words, links written out.
    pub fn text(&self, base_url: &str) -> String {
        let mut out = String::new();
        out.push_str(&self.heading);
        out.push_str("\n\n");
        for p in &self.paragraphs {
            out.push_str(p);
            out.push_str("\n\n");
        }
        for item in &self.items {
            out.push_str(&format!("- {}\n", item.title));
            if !item.body.is_empty() {
                out.push_str(&format!("  {}\n", item.body));
            }
            out.push_str(&format!("  {}\n\n", item.url));
        }
        if let Some(button) = &self.button {
            out.push_str(&format!("{}:\n{}\n\n", button.label, button.url));
        }
        for p in &self.fine_print {
            out.push_str(p);
            out.push_str("\n\n");
        }
        out.push_str("--\nAirobot");
        let base = base_url.trim_end_matches('/');
        if !base.is_empty() {
            out.push_str(&format!(" · {base}"));
        }
        out.push('\n');
        if let Some(footer) = &self.footer {
            out.push_str(&footer.text);
            if let Some(link) = &footer.link {
                out.push_str(&format!("\n{}: {}", link.label, link.url));
            }
            out.push('\n');
        }
        out
    }
}

/// Sends email via SMTP when configured; otherwise logs the message so
/// local development works without mail setup. Production configuration
/// rejects a missing SMTP transport before the server starts.
pub struct Mailer {
    transport: Option<AsyncSmtpTransport<Tokio1Executor>>,
    from: String,
    /// Notifications' sender; sign-in mail's when unset.
    notify_from: Option<String>,
    /// The site's address, for the logo in emails.
    base_url: String,
}

impl Mailer {
    pub async fn check_connection(&self) -> Result<(), String> {
        let transport = self.transport.as_ref().ok_or("SMTP is not configured")?;
        match transport.test_connection().await {
            Ok(true) => Ok(()),
            Ok(false) => Err("SMTP connection check failed".into()),
            Err(err) => Err(format!("SMTP connection check failed: {err}")),
        }
    }
    pub fn new(smtp: Option<&SmtpConfig>) -> Self {
        match smtp {
            Some(cfg) => {
                let creds = Credentials::new(cfg.username.clone(), cfg.password.clone());
                // Submission ports require STARTTLS; SMTPS starts TLS immediately.
                let builder = if matches!(cfg.port, 465 | 2465) {
                    AsyncSmtpTransport::<Tokio1Executor>::relay(&cfg.host)
                } else {
                    AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&cfg.host)
                };
                let transport = builder
                    .expect("invalid SMTP_HOST")
                    .port(cfg.port)
                    .credentials(creds)
                    .timeout(Some(std::time::Duration::from_secs(15)))
                    .build();
                Mailer {
                    transport: Some(transport),
                    from: cfg.from.clone(),
                    notify_from: cfg.notify_from.clone(),
                    base_url: String::new(),
                }
            }
            None => Mailer {
                transport: None,
                from: "Airobot <noreply@airo-bot.com>".to_string(),
                notify_from: None,
                base_url: String::new(),
            },
        }
    }

    /// The site's address (`APP_BASE_URL`), so emails can show the logo.
    pub fn with_base_url(mut self, base_url: &str) -> Self {
        self.base_url = base_url.trim_end_matches('/').to_string();
        self
    }

    /// Whether mail can actually be sent (SMTP is set up).
    pub fn configured(&self) -> bool {
        self.transport.is_some()
    }

    /// Sends one email in Airobot's layout, HTML with its plain-text twin.
    async fn send(&self, from: &str, to_email: &str, email: &Email) -> Result<(), String> {
        let Some(transport) = &self.transport else {
            tracing::info!(
                email = to_email,
                subject = %email.subject,
                "SMTP not configured; email not sent"
            );
            return Ok(());
        };
        let to: Mailbox = to_email
            .parse()
            .map_err(|e| format!("invalid recipient address: {e}"))?;
        let from: Mailbox = from
            .parse()
            .map_err(|e| format!("invalid sender address {from:?}: {e}"))?;
        let message = Message::builder()
            .from(from)
            .to(to)
            .subject(&email.subject)
            .multipart(MultiPart::alternative_plain_html(
                email.text(&self.base_url),
                email.html(&self.base_url)?,
            ))
            .map_err(|e| format!("failed to build email: {e}"))?;
        transport
            .send(message)
            .await
            .map(|_| ())
            .map_err(|e| format!("failed to send email: {e}"))
    }

    /// A one-off notice (an invitation, a document that couldn't be
    /// updated), from the sign-in sender.
    pub async fn send_notice(&self, to_email: &str, email: &Email) -> Result<(), String> {
        // Guests' placeholder addresses never get mail.
        if crate::guest::is_guest_address(to_email) {
            return Ok(());
        }
        self.send(&self.from, to_email, email).await
    }

    /// A notification email (what needs the person), from `NOTIFY_FROM`
    /// when set.
    pub async fn send_notification(&self, to_email: &str, email: &Email) -> Result<(), String> {
        if crate::guest::is_guest_address(to_email) {
            return Ok(());
        }
        let from = self.notify_from.as_deref().unwrap_or(&self.from);
        self.send(from, to_email, email).await
    }

    pub async fn send_magic_link(&self, to_email: &str, link: &str) -> Result<(), String> {
        if crate::guest::is_guest_address(to_email) {
            return Err("that address can't get mail".into());
        }
        if self.transport.is_none() {
            tracing::info!(email = to_email, %link, "SMTP not configured; logging magic link instead of sending");
            return Ok(());
        }
        self.send(&self.from, to_email, &sign_in_email(to_email, link))
            .await
    }
}

/// The sign-in (and sign-up) email.
pub fn sign_in_email(to_email: &str, link: &str) -> Email {
    Email {
        subject: "Sign in to Airobot".into(),
        preheader: "Your sign-in link. It works once and expires in 3 hours.".into(),
        heading: "Sign in to Airobot".into(),
        paragraphs: vec![format!(
            "Use the button below to sign in as {to_email}. New to Airobot? The same link creates your account."
        )],
        button: Some(EmailLink {
            label: "Sign in".into(),
            url: link.into(),
        }),
        fine_print: vec![
            "The link works once and expires in 3 hours.".into(),
            "If you didn't ask to sign in, you can ignore this email. Nobody can sign in without the link.".into(),
        ],
        ..Email::default()
    }
}

impl EmailHtml<'_> {
    /// The site's address as people read it (airo-bot.com).
    fn site(&self) -> &str {
        self.base_url
            .trim_start_matches("https://")
            .trim_start_matches("http://")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};

    #[tokio::test]
    #[ignore = "requires configured SMTP credentials; connects without sending email"]
    async fn configured_smtp_connection() {
        dotenvy::dotenv().ok();
        let config = crate::config::Config::from_env();
        let mailer = Mailer::new(Some(config.smtp.as_ref().expect("SMTP configured")));
        assert!(mailer
            .transport
            .as_ref()
            .expect("transport")
            .test_connection()
            .await
            .expect("SMTP TLS and authentication"));
    }

    #[tokio::test]
    async fn submission_starts_with_smtp_and_refuses_missing_starttls() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("address").port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .expect("timeout");
            stream
                .write_all(b"220 localhost SMTP ready\r\n")
                .expect("greeting");
            let mut reader = BufReader::new(stream);
            let mut greeting = String::new();
            reader.read_line(&mut greeting).expect("EHLO");
            assert!(greeting.starts_with("EHLO "));
            reader
                .get_mut()
                .write_all(b"250 localhost\r\n")
                .expect("reply");
            let mut next = String::new();
            let _ = reader.read_line(&mut next);
            assert!(!next.starts_with("AUTH"));
            assert!(!next.starts_with("MAIL"));
        });
        let mailer = Mailer::new(Some(&SmtpConfig {
            host: "localhost".into(),
            port,
            username: "test".into(),
            password: "test".into(),
            from: "Air <test@example.com>".into(),
            notify_from: None,
        }));
        assert!(mailer
            .send_magic_link("test@example.com", "https://example.com/test")
            .await
            .is_err());
        server.join().expect("server");
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    fn sign_in_email_has_both_versions_and_escapes_values() {
        let mut email = sign_in_email(
            "ann@example.com",
            "https://example.com/auth/callback?token=a.b",
        );
        email
            .paragraphs
            .push("<script>alert(1)</script> & co".into());
        let html = email.html("https://example.com/").expect("html");
        assert!(html.contains("Sign in to Airobot"));
        assert!(html.contains("https://example.com/icons/icon-192.png"));
        assert!(html.contains("&lt;script&gt;"));
        assert!(!html.contains("<script>"));
        assert!(html.contains("Sign in</a>"));
        let text = email.text("https://example.com");
        assert!(text.contains("https://example.com/auth/callback?token=a.b"));
        assert!(text.contains("expires in 3 hours"));
        assert!(text.contains("Airobot · https://example.com"));
    }

    #[test]
    fn digest_lists_each_item_with_its_link() {
        let email = Email {
            subject: "2 things need you in Airobot".into(),
            heading: "2 things are waiting for you".into(),
            items: vec![
                EmailItem {
                    title: "Needs your OK".into(),
                    body: "Send the quote".into(),
                    url: "https://x.test/approvals?id=1".into(),
                },
                EmailItem {
                    title: "Sam asks".into(),
                    body: String::new(),
                    url: "https://x.test/chat?room=2".into(),
                },
            ],
            footer: Some(EmailFooter {
                text: "Why you get this.".into(),
                link: Some(EmailLink {
                    label: "Notification settings".into(),
                    url: "https://x.test/settings".into(),
                }),
            }),
            ..Default::default()
        };
        let html = email.html("").expect("html");
        assert!(
            !html.contains("icon-192.png"),
            "no logo without a site address"
        );
        assert_eq!(html.matches(">Open</a>").count(), 2);
        assert!(html.contains("Notification settings"));
        let text = email.text("");
        assert!(text.contains("- Needs your OK\n  Send the quote\n  https://x.test/approvals?id=1"));
        assert!(text.contains("Notification settings: https://x.test/settings"));
    }
}
