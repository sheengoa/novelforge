-- 多章正文存储(连载地基)
CREATE TABLE IF NOT EXISTS chapters (
    chapter_id TEXT PRIMARY KEY NOT NULL,
    novel_id TEXT NOT NULL,
    chapter_index INTEGER NOT NULL,
    title TEXT NOT NULL,
    status TEXT NOT NULL,
    plan_json TEXT,
    body_json TEXT,
    final_verdict TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(novel_id, chapter_index)
);

CREATE INDEX IF NOT EXISTS idx_chapters_novel_index
    ON chapters (novel_id, chapter_index);

-- 系列故事状态投影(后续阶段使用,本阶段先建表)
CREATE TABLE IF NOT EXISTS series_state (
    novel_id TEXT PRIMARY KEY NOT NULL,
    state_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
