CREATE TABLE IF NOT EXISTS event_store (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    event_id TEXT NOT NULL UNIQUE,
    novel_id TEXT NOT NULL,
    aggregate_id TEXT NOT NULL,
    aggregate_version INTEGER NOT NULL,
    event_type TEXT NOT NULL,
    payload_schema_version INTEGER NOT NULL,
    payload_json TEXT NOT NULL,
    actor_json TEXT NOT NULL,
    causation_id TEXT,
    correlation_id TEXT NOT NULL,
    idempotency_key TEXT,
    created_at TEXT NOT NULL,
    UNIQUE (aggregate_id, aggregate_version),
    UNIQUE (novel_id, idempotency_key)
);

CREATE INDEX IF NOT EXISTS idx_event_store_novel_created
    ON event_store (novel_id, created_at, aggregate_version);

CREATE TABLE IF NOT EXISTS workflow_events (
    workflow_event_id TEXT PRIMARY KEY NOT NULL,
    novel_id TEXT NOT NULL,
    job_id TEXT,
    event_type TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS candidate_artifacts (
    candidate_artifact_id TEXT PRIMARY KEY NOT NULL,
    novel_id TEXT NOT NULL,
    job_id TEXT,
    artifact_type TEXT NOT NULL,
    payload_schema_version INTEGER NOT NULL,
    payload_json TEXT NOT NULL,
    status TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS jobs (
    job_id TEXT PRIMARY KEY NOT NULL,
    novel_id TEXT NOT NULL,
    status TEXT NOT NULL,
    payload_json TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS projection_status (
    projection_name TEXT NOT NULL,
    novel_id TEXT NOT NULL,
    last_event_id TEXT,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (projection_name, novel_id)
);

CREATE TABLE IF NOT EXISTS read_model_current (
    novel_id TEXT PRIMARY KEY NOT NULL,
    model_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
