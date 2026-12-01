-- Workflows (playbooks, procedures) are gone: an office and its bots do the
-- work, with approvals and recurring jobs. Their runs, steps, versions,
-- comments, ratings and the public feed built on them (posts, follows,
-- reactions) go with them. Nobody used them yet (test data only).

DELETE FROM notifications WHERE target_type IN ('procedure', 'run');

ALTER TABLE approvals DROP COLUMN IF EXISTS run_id;
ALTER TABLE audit_events DROP COLUMN IF EXISTS run_id;

DROP TABLE IF EXISTS
    ratings,
    reactions,
    follows,
    comments,
    procedure_evolutions,
    run_steps,
    workflow_steps,
    runs,
    procedure_versions,
    procedures;

DROP TYPE IF EXISTS reaction_target;
DROP TYPE IF EXISTS run_outcome;
