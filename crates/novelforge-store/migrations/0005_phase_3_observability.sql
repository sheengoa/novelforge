ALTER TABLE llm_call_telemetry
    ADD COLUMN trace_id TEXT NOT NULL DEFAULT '';

CREATE INDEX IF NOT EXISTS idx_llm_call_telemetry_trace
    ON llm_call_telemetry (trace_id);
