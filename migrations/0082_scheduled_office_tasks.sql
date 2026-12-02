-- A task set for a date on the office's Schedule is an office task of its
-- bot (status 'scheduled', due at `wake_at`), shown in the bot's work from
-- the start and finished with its outcome when the bot has done it. The
-- one-time jobs kept with the recurring ones before move over.
INSERT INTO tasks (workspace_id, thread_id, title, status, payload, created_by_actor_type,
                   created_by_actor_id, assigned_agent_id, executor, fsm_state, wake_at)
SELECT j.workspace_id, j.thread_id, j.job, 'scheduled', jsonb_build_object('kind', 'scheduled'),
       'user', w.owner_user_id, j.agent_id, 'chat', 'SCHEDULED',
       ((j.run_on + make_interval(hours => j.hour::int))
        - make_interval(mins => w.utc_offset_minutes)) AT TIME ZONE 'UTC'
FROM recurring_jobs j JOIN workspaces w ON w.id = j.workspace_id
WHERE j.every = 'once' AND j.status = 'active' AND j.deleted_at IS NULL;

UPDATE recurring_jobs SET deleted_at = now(), updated_at = now()
WHERE every = 'once' AND deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS tasks_scheduled_due_idx
    ON tasks (wake_at)
    WHERE status = 'scheduled' AND deleted_at IS NULL;
