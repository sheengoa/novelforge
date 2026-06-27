CREATE TABLE IF NOT EXISTS quality_confirmations (
    confirmation_id TEXT PRIMARY KEY NOT NULL,
    novel_id TEXT NOT NULL,
    false_positive_state TEXT NOT NULL,
    human_confirmation_state TEXT NOT NULL,
    action TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_quality_confirmations_novel_created
    ON quality_confirmations (novel_id, created_at DESC);
