-- 0078_front_desk_flow.sql
-- Airo talks first: most of a visitor's conversation is a guided flow of
-- questions with quick replies (front_desk/flow.json), answered without any
-- AI call; only free text the flow can't place is answered by AI.
--
-- - visitor_messages.ai: this reply was written by AI. Only those count
--   toward the visitor, address and daily limits and the daily cap.
-- - visitors.flow_at: the step the visitor is at, so a typed answer to a
--   question that expects one (the business, an email) lands there.
-- - contacts.source 'website': someone who left their email with Airo,
--   added to the front desk office's Contacts.
-- - visitor_events 'office_ready': a visitor had Airo set up a (guest)
--   office in the chat, a step of the funnel.

ALTER TABLE visitor_messages
    ADD COLUMN IF NOT EXISTS ai BOOLEAN NOT NULL DEFAULT false;

CREATE INDEX IF NOT EXISTS visitor_messages_ai_idx
    ON visitor_messages (created_at) WHERE ai;

ALTER TABLE visitors
    ADD COLUMN IF NOT EXISTS flow_at TEXT;

ALTER TABLE contacts DROP CONSTRAINT IF EXISTS contacts_source_check;
ALTER TABLE contacts ADD CONSTRAINT contacts_source_check
    CHECK (source IN ('owner', 'bot', 'stripe', 'shopify', 'google', 'import', 'whatsapp', 'website'));

ALTER TABLE visitor_events DROP CONSTRAINT IF EXISTS visitor_events_kind_check;
ALTER TABLE visitor_events ADD CONSTRAINT visitor_events_kind_check CHECK (kind IN (
    'visit', 'chat_started', 'cta_shown', 'cta_clicked', 'signed_up',
    'handover', 'limit_hit', 'survey_answer', 'office_ready'
));
