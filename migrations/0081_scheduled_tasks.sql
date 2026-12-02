-- The office's Schedule: besides jobs that repeat, a task for one date
-- and hour ("on 12 March at 10, send the quote reminders"), which its bot
-- picks up then, like a recurring job's slot, and which is done after.
ALTER TABLE recurring_jobs ADD COLUMN IF NOT EXISTS run_on DATE;

ALTER TABLE recurring_jobs DROP CONSTRAINT IF EXISTS recurring_jobs_every_check;
ALTER TABLE recurring_jobs ADD CONSTRAINT recurring_jobs_every_check
    CHECK (every IN ('day', 'week', 'month', 'once'));

ALTER TABLE recurring_jobs DROP CONSTRAINT IF EXISTS recurring_jobs_status_check;
ALTER TABLE recurring_jobs ADD CONSTRAINT recurring_jobs_status_check
    CHECK (status IN ('proposed', 'active', 'stopped', 'done'));

ALTER TABLE recurring_jobs DROP CONSTRAINT IF EXISTS recurring_jobs_once_check;
ALTER TABLE recurring_jobs ADD CONSTRAINT recurring_jobs_once_check
    CHECK ((every = 'once') = (run_on IS NOT NULL));

CREATE INDEX IF NOT EXISTS recurring_jobs_office_idx
    ON recurring_jobs (workspace_id, created_at)
    WHERE deleted_at IS NULL;
