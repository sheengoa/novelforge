-- PERF-04: idempotency-key lookups via generated columns + indexes.
-- jobs 表（find_completed_submitted_job_by_idempotency_key）与 job_queue 表
-- （legacy_write_series 幂等检查）原先分别做 completed 全表扫描 /
-- json_extract 无索引过滤，每次写章热路径都要逐行解析 payload。
-- 生成列把 json_extract(payload_json, '$.idempotency_key') 物化为可索引列。

ALTER TABLE jobs ADD COLUMN idempotency_key TEXT
    GENERATED ALWAYS AS (json_extract(payload_json, '$.idempotency_key')) VIRTUAL;

ALTER TABLE job_queue ADD COLUMN idempotency_key TEXT
    GENERATED ALWAYS AS (json_extract(payload_json, '$.idempotency_key')) VIRTUAL;

-- 数据形态（决定不用 UNIQUE）：
-- - jobs：team 主写作路径在任务 running/failed 期间重复提交同一幂等键会
--   再建一行（去重检查只拦截 completed），同 novel 同键多行真实存在；
--   demo novel 为所有未指定 novel_id 的提交共享，跨 novel 同键亦常见。
-- - job_queue：仅 write_series payload 携带幂等键，正常路径同键仅一行，
--   但查询本身取最新一行（LIMIT 1），唯一约束无收益且可能阻塞历史库升级。
-- 因此只建普通索引，配合等值查询完成去重，唯一性由应用层语义保证。

CREATE INDEX IF NOT EXISTS idx_jobs_novel_idempotency_key
    ON jobs (novel_id, idempotency_key);

CREATE INDEX IF NOT EXISTS idx_job_queue_novel_kind_idempotency_key
    ON job_queue (novel_id, job_kind, idempotency_key);
