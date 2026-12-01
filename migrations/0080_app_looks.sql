-- How each app looks on an office's Apps page: an icon (one of the app's
-- icon names, or an emoji) and a colour, chosen by the owner, by app slug
-- (`contacts` for the office's contacts). Missing: the app's default look.
ALTER TABLE workspaces ADD COLUMN IF NOT EXISTS app_looks JSONB NOT NULL DEFAULT '{}'::jsonb;
