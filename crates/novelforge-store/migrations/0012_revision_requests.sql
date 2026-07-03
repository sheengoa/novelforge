-- V2 引用修改与返修队列
CREATE TABLE IF NOT EXISTS revision_requests (
    id TEXT PRIMARY KEY NOT NULL,
    job_id TEXT NOT NULL,
    chapter_id TEXT NOT NULL,
    status TEXT NOT NULL,
    decision TEXT NOT NULL,
    revision_hunk_id TEXT,
    instruction TEXT NOT NULL,
    quote_text TEXT NOT NULL,
    quote_start_char INTEGER NOT NULL,
    quote_end_char INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_revision_requests_job_created
    ON revision_requests (job_id, created_at, id);

CREATE INDEX IF NOT EXISTS idx_revision_requests_chapter_status
    ON revision_requests (chapter_id, status);
