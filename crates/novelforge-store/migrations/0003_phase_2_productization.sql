CREATE TABLE IF NOT EXISTS local_users (
    user_id TEXT PRIMARY KEY NOT NULL,
    display_name TEXT NOT NULL,
    role TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS novels (
    novel_id TEXT PRIMARY KEY NOT NULL,
    owner_id TEXT NOT NULL,
    title TEXT NOT NULL,
    genre TEXT NOT NULL,
    status TEXT NOT NULL,
    target_reader TEXT NOT NULL,
    long_term_promise TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    FOREIGN KEY (owner_id) REFERENCES local_users(user_id)
);

CREATE INDEX IF NOT EXISTS idx_novels_owner_updated
    ON novels (owner_id, updated_at DESC);

CREATE TABLE IF NOT EXISTS provider_configs (
    provider_id TEXT PRIMARY KEY NOT NULL,
    owner_id TEXT NOT NULL,
    provider_kind TEXT NOT NULL,
    base_url TEXT,
    model TEXT NOT NULL,
    api_key_env TEXT,
    enabled INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    FOREIGN KEY (owner_id) REFERENCES local_users(user_id)
);

CREATE TABLE IF NOT EXISTS provider_routes (
    route_id TEXT PRIMARY KEY NOT NULL,
    owner_id TEXT NOT NULL,
    agent_kind TEXT NOT NULL,
    provider_id TEXT NOT NULL,
    model TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE (owner_id, agent_kind),
    FOREIGN KEY (owner_id) REFERENCES local_users(user_id),
    FOREIGN KEY (provider_id) REFERENCES provider_configs(provider_id)
);

CREATE TABLE IF NOT EXISTS scene_draft_revisions (
    revision_id TEXT PRIMARY KEY NOT NULL,
    novel_id TEXT NOT NULL,
    scene_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    draft_text TEXT NOT NULL,
    base_revision INTEGER,
    source TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE (scene_id, revision)
);

CREATE INDEX IF NOT EXISTS idx_scene_draft_revisions_scene
    ON scene_draft_revisions (scene_id, revision DESC);

CREATE TABLE IF NOT EXISTS llm_call_telemetry (
    call_id TEXT PRIMARY KEY NOT NULL,
    novel_id TEXT,
    job_id TEXT,
    provider_kind TEXT NOT NULL,
    model TEXT NOT NULL,
    operation TEXT NOT NULL,
    prompt_tokens INTEGER NOT NULL,
    completion_tokens INTEGER NOT NULL,
    total_tokens INTEGER NOT NULL,
    latency_ms INTEGER NOT NULL,
    retry_count INTEGER NOT NULL,
    status TEXT NOT NULL,
    error_kind TEXT,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_llm_call_telemetry_novel_created
    ON llm_call_telemetry (novel_id, created_at);

CREATE TABLE IF NOT EXISTS export_manifests (
    export_id TEXT PRIMARY KEY NOT NULL,
    novel_id TEXT NOT NULL,
    export_kind TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);
