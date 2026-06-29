-- Roadmap query indexes for replay, workflow polling, artifacts, and LLM telemetry.

CREATE INDEX IF NOT EXISTS idx_event_store_novel_sequence
    ON event_store (novel_id, sequence);

CREATE INDEX IF NOT EXISTS idx_workflow_events_job_created_id
    ON workflow_events (job_id, created_at, workflow_event_id);

CREATE INDEX IF NOT EXISTS idx_candidate_artifacts_job_type
    ON candidate_artifacts (job_id, artifact_type);

CREATE INDEX IF NOT EXISTS idx_llm_call_telemetry_created_provider_operation
    ON llm_call_telemetry (created_at, provider_kind, operation);
