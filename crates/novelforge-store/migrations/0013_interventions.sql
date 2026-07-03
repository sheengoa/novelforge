-- V2 人工介入审批记录
CREATE TABLE IF NOT EXISTS interventions (
    id TEXT PRIMARY KEY NOT NULL,
    novel_id TEXT NOT NULL,
    chapter_id TEXT,
    point TEXT NOT NULL,
    label TEXT NOT NULL,
    description TEXT NOT NULL,
    actions_json TEXT NOT NULL,
    status TEXT NOT NULL,
    decision TEXT,
    decision_note TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    resolved_at TEXT
);

CREATE INDEX IF NOT EXISTS idx_interventions_novel_status_created
    ON interventions (novel_id, status, created_at, id);

CREATE INDEX IF NOT EXISTS idx_interventions_chapter_status
    ON interventions (chapter_id, status);
