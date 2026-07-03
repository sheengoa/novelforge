-- V2 全书总纲与章节锚定
CREATE TABLE IF NOT EXISTS master_outline (
    id TEXT PRIMARY KEY NOT NULL,
    novel_id TEXT NOT NULL,
    branch_id TEXT,
    version INTEGER NOT NULL,
    title TEXT NOT NULL,
    premise TEXT NOT NULL,
    ending_anchor TEXT NOT NULL,
    status TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_master_outline_novel_status
    ON master_outline (novel_id, status);

CREATE TABLE IF NOT EXISTS arcs (
    id TEXT PRIMARY KEY NOT NULL,
    outline_id TEXT NOT NULL,
    arc_index INTEGER NOT NULL,
    title TEXT NOT NULL,
    summary TEXT NOT NULL,
    chapter_range_start INTEGER,
    chapter_range_end INTEGER,
    status TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    FOREIGN KEY(outline_id) REFERENCES master_outline(id)
);

CREATE INDEX IF NOT EXISTS idx_arcs_outline_index
    ON arcs (outline_id, arc_index);

CREATE TABLE IF NOT EXISTS master_beats (
    id TEXT PRIMARY KEY NOT NULL,
    arc_id TEXT NOT NULL,
    beat_type TEXT NOT NULL,
    chapter_slot INTEGER,
    anchored INTEGER NOT NULL,
    intensity REAL NOT NULL,
    summary TEXT NOT NULL,
    constraints_json TEXT NOT NULL DEFAULT '[]',
    foreshadowing_json TEXT NOT NULL DEFAULT '[]',
    character_refs_json TEXT NOT NULL DEFAULT '[]',
    plotlines_json TEXT NOT NULL DEFAULT '[]',
    dependencies_json TEXT NOT NULL DEFAULT '[]',
    sort_order INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    FOREIGN KEY(arc_id) REFERENCES arcs(id)
);

CREATE INDEX IF NOT EXISTS idx_master_beats_arc_order
    ON master_beats (arc_id, sort_order);

CREATE INDEX IF NOT EXISTS idx_master_beats_chapter_slot
    ON master_beats (chapter_slot);

CREATE TABLE IF NOT EXISTS master_outline_snapshots (
    id TEXT PRIMARY KEY NOT NULL,
    outline_id TEXT NOT NULL,
    snapshot_type TEXT NOT NULL,
    triggered_by_chapter TEXT,
    outline_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    FOREIGN KEY(outline_id) REFERENCES master_outline(id),
    FOREIGN KEY(triggered_by_chapter) REFERENCES chapters(chapter_id)
);

CREATE INDEX IF NOT EXISTS idx_master_outline_snapshots_outline_created
    ON master_outline_snapshots (outline_id, created_at);

CREATE TABLE IF NOT EXISTS master_outline_branches (
    id TEXT PRIMARY KEY NOT NULL,
    parent_outline_id TEXT NOT NULL,
    label TEXT NOT NULL,
    status TEXT NOT NULL,
    merged_from_branch_id TEXT,
    created_at TEXT NOT NULL,
    FOREIGN KEY(parent_outline_id) REFERENCES master_outline(id),
    FOREIGN KEY(merged_from_branch_id) REFERENCES master_outline_branches(id)
);

CREATE INDEX IF NOT EXISTS idx_master_outline_branches_parent
    ON master_outline_branches (parent_outline_id);

CREATE TABLE IF NOT EXISTS chapter_anchor (
    id TEXT PRIMARY KEY NOT NULL,
    chapter_id TEXT NOT NULL,
    beat_id TEXT NOT NULL,
    constraints_json TEXT NOT NULL DEFAULT '[]',
    was_satisfied INTEGER,
    fidelity_score REAL,
    created_at TEXT NOT NULL,
    FOREIGN KEY(chapter_id) REFERENCES chapters(chapter_id),
    FOREIGN KEY(beat_id) REFERENCES master_beats(id)
);

CREATE INDEX IF NOT EXISTS idx_chapter_anchor_chapter
    ON chapter_anchor (chapter_id);

CREATE INDEX IF NOT EXISTS idx_chapter_anchor_beat
    ON chapter_anchor (beat_id);

CREATE TABLE IF NOT EXISTS world_bible (
    novel_id TEXT PRIMARY KEY NOT NULL,
    settings_json TEXT NOT NULL DEFAULT '[]',
    rules_json TEXT NOT NULL DEFAULT '[]',
    locations_json TEXT NOT NULL DEFAULT '[]',
    timeline_json TEXT NOT NULL DEFAULT '[]',
    version INTEGER NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS characters (
    id TEXT PRIMARY KEY NOT NULL,
    novel_id TEXT NOT NULL,
    name TEXT NOT NULL,
    aliases_json TEXT NOT NULL DEFAULT '[]',
    role TEXT NOT NULL,
    traits_json TEXT NOT NULL DEFAULT '[]',
    relationships_json TEXT NOT NULL DEFAULT '[]',
    arc_stage TEXT NOT NULL,
    arc_beats_json TEXT NOT NULL DEFAULT '[]',
    rule_bindings_json TEXT NOT NULL DEFAULT '[]',
    first_appearance_chapter INTEGER,
    status TEXT NOT NULL,
    died_in_chapter INTEGER,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_characters_novel_name
    ON characters (novel_id, name);

CREATE INDEX IF NOT EXISTS idx_characters_novel_role
    ON characters (novel_id, role);

CREATE TABLE IF NOT EXISTS plot_lines (
    id TEXT PRIMARY KEY NOT NULL,
    novel_id TEXT NOT NULL,
    name TEXT NOT NULL,
    type TEXT NOT NULL,
    priority INTEGER NOT NULL,
    status TEXT NOT NULL,
    last_chapter_progressed INTEGER,
    forget_risk_score REAL NOT NULL,
    notes_json TEXT NOT NULL DEFAULT '[]'
);

CREATE INDEX IF NOT EXISTS idx_plot_lines_novel_priority
    ON plot_lines (novel_id, priority);

CREATE TABLE IF NOT EXISTS deviation_log (
    id TEXT PRIMARY KEY NOT NULL,
    chapter_id TEXT NOT NULL,
    beat_id TEXT NOT NULL,
    severity TEXT NOT NULL,
    category TEXT NOT NULL,
    description TEXT NOT NULL,
    resolution TEXT NOT NULL,
    resolved_at TEXT,
    created_at TEXT NOT NULL,
    FOREIGN KEY(chapter_id) REFERENCES chapters(chapter_id),
    FOREIGN KEY(beat_id) REFERENCES master_beats(id)
);

CREATE INDEX IF NOT EXISTS idx_deviation_log_chapter
    ON deviation_log (chapter_id, created_at);

CREATE INDEX IF NOT EXISTS idx_deviation_log_beat
    ON deviation_log (beat_id);
