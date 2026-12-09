-- Sessions travel with desktop and cloud sync (src/sync.rs): a room's tasks
-- get the change stamp the other synced tables have (0075_sync.sql).
ALTER TABLE tasks ADD COLUMN IF NOT EXISTS changed_at TIMESTAMPTZ NOT NULL DEFAULT now();
CREATE INDEX IF NOT EXISTS tasks_changed_at_idx ON tasks (changed_at, id);
DROP TRIGGER IF EXISTS sync_touch ON tasks;
CREATE TRIGGER sync_touch BEFORE INSERT OR UPDATE ON tasks
    FOR EACH ROW EXECUTE FUNCTION sync_touch();

-- Messages written since sessions began are sent once more, now with their
-- session, so the other side can place the ones it got without one.
UPDATE notes n SET task_id = n.task_id
WHERE n.task_id IN (
    SELECT s.id FROM tasks s WHERE COALESCE(s.payload->>'kind', '') <> 'earlier'
);
