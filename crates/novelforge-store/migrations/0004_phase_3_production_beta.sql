CREATE TABLE IF NOT EXISTS job_queue (
    queue_job_id TEXT PRIMARY KEY NOT NULL,
    novel_id TEXT,
    job_kind TEXT NOT NULL,
    status TEXT NOT NULL,
    progress_step TEXT NOT NULL,
    progress_percent INTEGER NOT NULL,
    payload_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS job_attempts (
    attempt_id TEXT PRIMARY KEY NOT NULL,
    queue_job_id TEXT NOT NULL,
    attempt_number INTEGER NOT NULL,
    status TEXT NOT NULL,
    error_kind TEXT,
    started_at TEXT NOT NULL,
    finished_at TEXT,
    FOREIGN KEY (queue_job_id) REFERENCES job_queue(queue_job_id)
);

CREATE TABLE IF NOT EXISTS operation_history (
    operation_id TEXT PRIMARY KEY NOT NULL,
    operation_kind TEXT NOT NULL,
    status TEXT NOT NULL,
    message TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);
