-- Sessions: a room's messages grouped by the task they belong to. A bot's
-- task, a scheduled run, an approval and a chat (a `tasks` row with
-- executor 'chat') are each one session; the office chat lists them.

-- Which session a message belongs to.
ALTER TABLE notes ADD COLUMN task_id UUID NULL REFERENCES tasks(id);
CREATE INDEX notes_task_id_seq_idx ON notes (task_id, seq)
    WHERE task_id IS NOT NULL AND deleted_at IS NULL;

-- Counters kept with each message written (in the same transaction), so a
-- list of sessions never counts messages. `needs_reply`: a bot waits on a
-- person (a question, a job that needs an OK or is blocked) until one writes.
ALTER TABLE tasks
    ADD COLUMN note_count INT NOT NULL DEFAULT 0,
    ADD COLUMN last_note_at TIMESTAMPTZ NULL,
    ADD COLUMN last_note_seq BIGINT NULL,
    ADD COLUMN needs_reply BOOLEAN NOT NULL DEFAULT false;
-- A room's sessions, most recently active first.
CREATE INDEX tasks_thread_activity_idx
    ON tasks (thread_id, (COALESCE(last_note_at, created_at)) DESC, id DESC)
    WHERE thread_id IS NOT NULL AND deleted_at IS NULL;

-- How far each person has read each session.
CREATE TABLE session_reads (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id UUID NOT NULL REFERENCES users(id),
    task_id UUID NOT NULL REFERENCES tasks(id),
    last_read_seq BIGINT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX session_reads_user_task_idx ON session_reads (user_id, task_id);

-- When each person last looked at an office ("While you were away").
ALTER TABLE workspace_members ADD COLUMN last_visit_at TIMESTAMPTZ NULL;

-- Each room's messages so far become one finished session, "Earlier
-- messages"; old history is not split. A room whose owner has no office
-- yet keeps its messages outside any session.
INSERT INTO tasks (
    workspace_id, thread_id, title, status, fsm_state, executor, payload,
    created_by_actor_type, created_by_actor_id, assigned_agent_id, created_at, updated_at
)
SELECT ws.id, t.id, 'Earlier messages', 'completed', 'COMPLETED', 'chat',
       '{"kind": "earlier"}'::jsonb, 'user', t.user_id,
       (SELECT min(ta.agent_id::text)::uuid FROM thread_agents ta WHERE ta.thread_id = t.id
        HAVING count(*) = 1),
       first.created_at, now()
FROM threads t
JOIN LATERAL (
    SELECT n.created_at FROM notes n
    WHERE n.thread_id = t.id AND n.task_id IS NULL AND n.deleted_at IS NULL
    ORDER BY n.seq ASC LIMIT 1
) first ON true
JOIN LATERAL (
    SELECT w.id FROM workspaces w
    WHERE w.id = t.workspace_id
       OR (t.workspace_id IS NULL AND w.owner_user_id = t.user_id AND w.deleted_at IS NULL)
    ORDER BY (w.id = t.workspace_id) DESC, w.created_at ASC
    LIMIT 1
) ws ON true;

UPDATE notes n SET task_id = s.id
FROM tasks s
WHERE s.thread_id = n.thread_id AND s.payload->>'kind' = 'earlier' AND s.note_count = 0
  AND n.task_id IS NULL;

UPDATE tasks s SET note_count = c.n, last_note_at = c.last_at, last_note_seq = c.last_seq
FROM (
    SELECT task_id,
           count(*) FILTER (WHERE deleted_at IS NULL) AS n,
           max(created_at) FILTER (WHERE deleted_at IS NULL) AS last_at,
           max(seq) FILTER (WHERE deleted_at IS NULL) AS last_seq
    FROM notes WHERE task_id IS NOT NULL
    GROUP BY task_id
) c
WHERE c.task_id = s.id AND s.payload->>'kind' = 'earlier';

-- Nobody has anything new in them: the room's owner and the office's
-- people have read them.
INSERT INTO session_reads (user_id, task_id, last_read_seq)
SELECT DISTINCT p.user_id, s.id, COALESCE(s.last_note_seq, 0)
FROM tasks s
JOIN threads t ON t.id = s.thread_id
JOIN LATERAL (
    SELECT t.user_id
    UNION
    SELECT m.user_id FROM workspace_members m
    WHERE m.workspace_id = s.workspace_id AND m.deleted_at IS NULL
) p ON true
WHERE s.payload->>'kind' = 'earlier'
ON CONFLICT (user_id, task_id) DO NOTHING;
