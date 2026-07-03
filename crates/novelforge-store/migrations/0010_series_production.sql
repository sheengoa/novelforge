-- 多章正文存储(连载地基)
CREATE TABLE IF NOT EXISTS chapters (
    chapter_id TEXT PRIMARY KEY NOT NULL,
    novel_id TEXT NOT NULL,
    chapter_index INTEGER NOT NULL,
    title TEXT NOT NULL,
    status TEXT NOT NULL,
    draft TEXT,
    content TEXT,
    annotations_json TEXT NOT NULL DEFAULT '[]',
    word_count INTEGER NOT NULL DEFAULT 0,
    length_target_min INTEGER,
    length_target_max INTEGER,
    plan_json TEXT,
    body_json TEXT,
    final_verdict TEXT,
    published_at TEXT,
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

CREATE TABLE IF NOT EXISTS chapter_snapshots (
    id TEXT PRIMARY KEY NOT NULL,
    chapter_id TEXT NOT NULL,
    snapshot_type TEXT NOT NULL,
    content TEXT NOT NULL,
    created_at TEXT NOT NULL,
    FOREIGN KEY(chapter_id) REFERENCES chapters(chapter_id)
);

CREATE INDEX IF NOT EXISTS idx_chapter_snapshots_chapter_created
    ON chapter_snapshots (chapter_id, created_at);
