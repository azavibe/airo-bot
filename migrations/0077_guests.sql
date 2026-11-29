-- 0077_guests.sql
-- Guests: people trying Airobot before they sign up. The first time a
-- visitor makes something (an office, a bot, an app, a contact, a
-- playbook), they get a guest account: a real user with a placeholder
-- address that is never written to, a session like anyone else's, and no
-- AI credits. Everything they make is theirs.
--
-- Signing up claims it. The sign-in link the guest asks for carries their
-- id (email_tokens.guest_user_id), so the claim works even when the link
-- opens in another browser:
-- - a new address: the guest account becomes the account (its address is
--   set, guest_until cleared), with everything in it;
-- - an address that already has an account: that account becomes an owner
--   of the guest's offices (claimed_by), so nothing is lost.
--
-- Unclaimed guests are soft-deleted when guest_until passes (30 days).

ALTER TABLE users
    ADD COLUMN IF NOT EXISTS guest_until TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS claimed_by UUID REFERENCES users (id),
    -- A keyed hash of the address the guest started from (never the
    -- address): at most a few guests a day per address.
    ADD COLUMN IF NOT EXISTS guest_ip_hash TEXT;

CREATE INDEX IF NOT EXISTS users_guest_until_idx ON users (guest_until)
    WHERE guest_until IS NOT NULL AND deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS users_guest_ip_idx ON users (guest_ip_hash, created_at)
    WHERE guest_ip_hash IS NOT NULL;

ALTER TABLE email_tokens
    ADD COLUMN IF NOT EXISTS guest_user_id UUID REFERENCES users (id);
