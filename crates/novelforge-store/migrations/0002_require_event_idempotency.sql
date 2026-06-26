CREATE TABLE event_store_new (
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
    idempotency_key TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE (aggregate_id, aggregate_version),
    UNIQUE (novel_id, idempotency_key)
);

INSERT INTO event_store_new (
    sequence,
    event_id,
    novel_id,
    aggregate_id,
    aggregate_version,
    event_type,
    payload_schema_version,
    payload_json,
    actor_json,
    causation_id,
    correlation_id,
    idempotency_key,
    created_at
)
SELECT
    sequence,
    event_id,
    novel_id,
    aggregate_id,
    aggregate_version,
    event_type,
    payload_schema_version,
    payload_json,
    actor_json,
    causation_id,
    correlation_id,
    COALESCE(idempotency_key, 'legacy:' || event_id),
    created_at
FROM event_store;

DROP TABLE event_store;

ALTER TABLE event_store_new RENAME TO event_store;

CREATE INDEX IF NOT EXISTS idx_event_store_novel_created
    ON event_store (novel_id, created_at, aggregate_version);
