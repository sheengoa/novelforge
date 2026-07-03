-- V2 总纲引导访谈草稿
CREATE TABLE IF NOT EXISTS guided_setup_drafts (
    novel_id TEXT PRIMARY KEY NOT NULL,
    current_step TEXT,
    draft_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
