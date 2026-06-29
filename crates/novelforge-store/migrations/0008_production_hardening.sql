-- Production hardening: add missing indexes for query performance.
-- CHECK constraints are deferred to a future migration that properly
-- handles foreign-key dependencies during table rebuilds.

-- Index for interrupted job detection query (was full table scan)
CREATE INDEX IF NOT EXISTS idx_job_queue_status_updated
    ON job_queue (status, updated_at);

-- Index for completed job lookup by novel
CREATE INDEX IF NOT EXISTS idx_jobs_novel_status
    ON jobs (novel_id, status);

-- Index for workflow event lookup by job
CREATE INDEX IF NOT EXISTS idx_workflow_events_job_created
    ON workflow_events (job_id, created_at);

-- Index for operation history listing (most-recent-first)
CREATE INDEX IF NOT EXISTS idx_operation_history_created
    ON operation_history (created_at DESC);
