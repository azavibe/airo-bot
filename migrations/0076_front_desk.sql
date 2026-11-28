-- 0076_front_desk.sql
-- The front desk (docs/plans/front-desk.md): people who aren't signed in
-- talk to Airo, a sales bot in the platform owner's office, answered with
-- the platform's AI key. A visitor is a browser (a cookie whose secret is
-- kept only as an argon2 hash); their messages are theirs alone; events
-- feed the admin's funnel. The settings live in app_settings
-- (front_desk_*), like onboarding_mode.
--
-- After 90 days a message's text is removed (body emptied, deleted_at set),
-- and so are what Airo learned about the visitor and where they came from.
-- Events hold no message text and stay, so the funnel stays right.

CREATE TABLE IF NOT EXISTS visitors (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    token_hash TEXT NOT NULL,
    office_id UUID REFERENCES workspaces (id),
    user_id UUID REFERENCES users (id),
    linked_at TIMESTAMPTZ,
    -- A keyed hash of the IP address (crypto::visitor_ip_hash), never the
    -- address itself; only for the per-address daily limit.
    ip_hash TEXT,
    referrer_host TEXT,
    utm_source TEXT,
    utm_medium TEXT,
    utm_campaign TEXT,
    landing_path TEXT,
    -- What Airo learned: business, needs, name, email (PROFILE lines).
    profile JSONB NOT NULL DEFAULT '{}'::jsonb,
    -- Handed to the visitor's account once, after sign-up.
    handed_off_at TIMESTAMPTZ,
    last_seen_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    deleted_at TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS visitors_user_idx ON visitors (user_id) WHERE user_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS visitors_last_seen_idx ON visitors (last_seen_at);

CREATE TABLE IF NOT EXISTS visitor_messages (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    visitor_id UUID NOT NULL REFERENCES visitors (id),
    sent_by TEXT NOT NULL CHECK (sent_by IN ('visitor', 'airo', 'person')),
    body TEXT NOT NULL,
    rating SMALLINT CHECK (rating IS NULL OR rating IN (-1, 1)),
    -- The visitor's idempotency key for the message they sent.
    idempotency_key TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    deleted_at TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS visitor_messages_visitor_idx
    ON visitor_messages (visitor_id, created_at);
CREATE INDEX IF NOT EXISTS visitor_messages_created_idx
    ON visitor_messages (created_at) WHERE deleted_at IS NULL;
CREATE UNIQUE INDEX IF NOT EXISTS visitor_messages_idempotency_idx
    ON visitor_messages (visitor_id, idempotency_key)
    WHERE idempotency_key IS NOT NULL AND sent_by = 'visitor';

CREATE TABLE IF NOT EXISTS visitor_events (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    visitor_id UUID NOT NULL REFERENCES visitors (id),
    kind TEXT NOT NULL CHECK (kind IN (
        'visit', 'chat_started', 'cta_shown', 'cta_clicked', 'signed_up',
        'handover', 'limit_hit', 'survey_answer'
    )),
    data JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS visitor_events_kind_idx ON visitor_events (kind, created_at);
CREATE INDEX IF NOT EXISTS visitor_events_visitor_idx ON visitor_events (visitor_id, kind);
