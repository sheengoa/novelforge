CREATE TABLE IF NOT EXISTS novel_settings (
    novel_id TEXT PRIMARY KEY NOT NULL,
    default_length_target_min INTEGER NOT NULL,
    default_length_target_max INTEGER NOT NULL,
    updated_at TEXT NOT NULL,
    FOREIGN KEY (novel_id) REFERENCES novels(novel_id) ON DELETE CASCADE
);
