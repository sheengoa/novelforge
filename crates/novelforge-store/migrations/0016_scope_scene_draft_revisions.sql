CREATE TABLE scene_draft_revisions_scoped (
    revision_id TEXT PRIMARY KEY NOT NULL,
    novel_id TEXT NOT NULL,
    scene_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    draft_text TEXT NOT NULL,
    base_revision INTEGER,
    source TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE (novel_id, scene_id, revision)
);

INSERT INTO scene_draft_revisions_scoped (
    revision_id,
    novel_id,
    scene_id,
    revision,
    draft_text,
    base_revision,
    source,
    created_at
)
SELECT revision_id, novel_id, scene_id, revision, draft_text, base_revision, source, created_at
FROM scene_draft_revisions;

DROP TABLE scene_draft_revisions;
ALTER TABLE scene_draft_revisions_scoped RENAME TO scene_draft_revisions;

CREATE INDEX idx_scene_draft_revisions_scene
    ON scene_draft_revisions (novel_id, scene_id, revision DESC);
