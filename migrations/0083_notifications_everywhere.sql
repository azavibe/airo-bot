-- Notifications for what needs the owner (an approval waiting, a bot's
-- question, a job that needs them or failed), on their phone (Web Push) and
-- by email. A notification carries its own words and link; email collects
-- the ones not seen in the app after a few minutes into one message.
ALTER TABLE notifications
    ADD COLUMN IF NOT EXISTS title TEXT CHECK (title IS NULL OR char_length(title) <= 120),
    ADD COLUMN IF NOT EXISTS body TEXT CHECK (body IS NULL OR char_length(body) <= 500),
    ADD COLUMN IF NOT EXISTS href TEXT CHECK (href IS NULL OR char_length(href) <= 300),
    ADD COLUMN IF NOT EXISTS emailed_at TIMESTAMPTZ;

CREATE INDEX IF NOT EXISTS notifications_to_email_idx
    ON notifications (user_id, created_at)
    WHERE emailed_at IS NULL AND read_at IS NULL AND deleted_at IS NULL;

-- Email for what needs you: on unless the person turns it off.
ALTER TABLE users
    ADD COLUMN IF NOT EXISTS notify_email BOOLEAN NOT NULL DEFAULT true,
    ADD COLUMN IF NOT EXISTS last_notify_email_at TIMESTAMPTZ;
