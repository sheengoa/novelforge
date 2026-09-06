//! Team pipeline 的 server 接入层（feature flag 控制）。
//!
//! `NOVELFORGE_TEAM_PIPELINE` 支持三种模式：
//! - off：server 走原 `persist_submitted_write_chapter_command`。
//! - shadow：旧流程仍是用户可见结果来源，Agent Team 旁路补充 stage history 和 telemetry。
//! - primary：Agent Team `PublishArtifact` 写回 `read_model_current`，成为用户可见写章结果来源（默认）。

use anyhow::{Context, Result};
use novelforge_core::api::CurrentReadModel;
use novelforge_core::events::{Actor, DomainEventType, EventEnvelope, WorkflowEventType};
use novelforge_core::ids::{AggregateId, CorrelationId, EventId, JobId, NovelId};
use novelforge_core::models::{FinalVerdict, SceneStatus};
use novelforge_llm::provider::LlmProvider;
use novelforge_store::event_store::EventStore;
use novelforge_store::jobs::{
    create_job_if_absent, find_completed_submitted_job_by_idempotency_key,
    record_workflow_event_if_absent, save_candidate_artifact_if_absent,
    update_job_status_and_payload, JobStatus,
};
use novelforge_store::projections::{
    record_projection_status, save_current_read_model, READ_MODEL_PROJECTION,
};
use serde_json::json;
use sqlx::SqlitePool;
use std::collections::HashMap;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::demo_runtime::{
    demo_novel_id, ensure_demo_domain_events, load_or_rebuild_demo_read_model,
};
use crate::team::context::{SubmittedSceneDraft as TeamSceneDraft, DEFAULT_MAX_ROUNDS};
use crate::team::pipelines::write_chapter::{
    build_team_context, run_write_chapter_persisted, run_write_chapter_persisted_shadow,
};
use crate::team::router::RouterMode;
use crate::workflow::{build_demo_read_model, SubmittedWorkflowResult};
use crate::write_command::{persist_submitted_write_chapter_command, SubmittedWriteChapterCommand};

/// 环境变量名：
/// - 未设置：默认 `primary`。
/// - `off` / `0` / `false`：关闭 Team pipeline。
/// - `shadow` / `1` / `true` / `on` / `yes`：旧流程为主，Team pipeline 旁路记录。
/// - `primary`：Team pipeline 成为用户可见写章结果来源。
pub const TEAM_PIPELINE_FLAG: &str = "NOVELFORGE_TEAM_PIPELINE";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamPipelineMode {
    Off,
    Shadow,
    Primary,
}

impl TeamPipelineMode {
    pub fn enabled(self) -> bool {
        !matches!(self, Self::Off)
    }
}

/// 读取环境变量判断 Team pipeline 运行模式。
pub fn team_pipeline_mode() -> TeamPipelineMode {
    std::env::var(TEAM_PIPELINE_FLAG)
        .map(|value| {
            let value = value.trim().to_ascii_lowercase();
            match value.as_str() {
                "primary" => TeamPipelineMode::Primary,
                "shadow" | "1" | "true" | "on" | "yes" => TeamPipelineMode::Shadow,
                _ => TeamPipelineMode::Off,
            }
        })
        .unwrap_or(TeamPipelineMode::Primary)
}

/// 兼容旧调用点：非 off 即启用。
pub fn team_pipeline_enabled() -> bool {
    team_pipeline_mode().enabled()
}

/// 在 Team pipeline shadow mode 启用时运行写章命令。
///
/// 先用现有 `persist_submitted_write_chapter_command` 完成 job/事件/投影（保证对外
/// 兼容），随后基于结果 read model 运行 Agent Team pipeline，把 stage 历史与
/// Agent telemetry（`auditor:`、`continuity:`、`director:` 等 operation 前缀）写入。
pub async fn persist_team_write_chapter_command(
    pool: &SqlitePool,
    provider: &dyn LlmProvider,
    provider_kind: &str,
    target_chars: u32,
    command: SubmittedWriteChapterCommand,
) -> Result<SubmittedWorkflowResult> {
    let team_drafts: Vec<TeamSceneDraft> = command
        .submissions
        .iter()
        .map(|draft| TeamSceneDraft {
            scene_id: draft.scene_id,
            text: draft.text.clone(),
        })
        .collect();
    let context_facts = command.context_facts.clone();

    // 1) 复用旧命令完成兼容的 job/事件/投影。
    let result = persist_submitted_write_chapter_command(pool, command).await?;

    // 2) 运行 Agent Team pipeline，补充 stage 历史与 Agent telemetry。
    let mut ctx = build_team_context(
        &result.read_model,
        Some(result.job_id),
        team_drafts,
        DEFAULT_MAX_ROUNDS,
    );
    ctx.known_facts.extend(context_facts);
    // pipeline 失败不应破坏已成功的兼容写章结果，记录后忽略。
    if let Err(error) = run_write_chapter_persisted_shadow(
        pool,
        provider,
        provider_kind,
        ctx,
        target_chars,
        RouterMode::default(),
    )
    .await
    {
        tracing::warn!(error = %error, "team pipeline 写章阶段失败，已回退到兼容结果");
    }

    Ok(result)
}

/// Team pipeline primary mode：Team `PublishArtifact` 是用户可见写章结果来源。
///
/// 此模式仍复用现有 jobs/workflow_events/read_model_current 表，但不先运行旧写章命令。
pub async fn persist_team_write_chapter_primary_command(
    pool: &SqlitePool,
    provider: &dyn LlmProvider,
    provider_kind: &str,
    target_chars: u32,
    command: SubmittedWriteChapterCommand,
) -> Result<SubmittedWorkflowResult> {
    let novel_id = command.novel_id.unwrap_or_else(demo_novel_id);
    let is_demo_novel = command.novel_id.is_none();
    let idempotency_key = command
        .idempotency_key
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(str::to_owned);
    if is_demo_novel {
        ensure_demo_domain_events(pool).await?;
    }
    let base_read_model = if is_demo_novel {
        load_or_rebuild_demo_read_model(pool)
            .await?
            .unwrap_or_else(build_demo_read_model)
    } else {
        crate::product_runtime::load_read_model(pool, novel_id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("team primary missing read model for novel"))?
    };

    if let Some(key) = idempotency_key.as_deref() {
        if let Some((job_id, payload)) =
            find_completed_submitted_job_by_idempotency_key(pool, novel_id, key).await?
        {
            let read_model = if is_demo_novel {
                load_or_rebuild_demo_read_model(pool).await?
            } else {
                crate::product_runtime::load_read_model(pool, novel_id).await?
            }
            .ok_or_else(|| anyhow::anyhow!("team primary duplicate missing read model"))?;
            return Ok(SubmittedWorkflowResult {
                job_id,
                accepted_scene_count: payload["accepted_scene_count"].as_u64().unwrap_or(0)
                    as usize,
                blocked_scene_count: payload["blocked_scene_count"].as_u64().unwrap_or(0) as usize,
                read_model,
            });
        }
    }

    let job_id = novelforge_core::ids::JobId::new();
    let team_drafts: Vec<TeamSceneDraft> = command
        .submissions
        .iter()
        .map(|draft| TeamSceneDraft {
            scene_id: draft.scene_id,
            text: draft.text.clone(),
        })
        .collect();
    let context_facts = command.context_facts.clone();
    let submitted_scene_count = team_drafts.len();

    create_job_if_absent(
        pool,
        job_id,
        novel_id,
        JobStatus::Running,
        &json!({
            "workflow": "agent_team_primary_write_chapter",
            "engine": "agent_team_primary_write_chapter",
            "idempotency_key": idempotency_key,
            "submitted_scene_count": submitted_scene_count
        }),
    )
    .await?;
    record_workflow_event_if_absent(
        pool,
        &format!("team-primary-job-started-{job_id}", job_id = job_id.0),
        novel_id,
        job_id,
        WorkflowEventType::JobStarted,
        &json!({ "job_id": job_id, "step": "team_primary_started" }),
    )
    .await?;

    let mut ctx = build_team_context(
        &base_read_model,
        Some(job_id),
        team_drafts,
        DEFAULT_MAX_ROUNDS,
    );
    ctx.known_facts.extend(context_facts);
    let outcome = match run_write_chapter_persisted(
        pool,
        provider,
        provider_kind,
        ctx,
        target_chars,
        RouterMode::default(),
    )
    .await
    {
        Ok(outcome) => outcome,
        Err(error) => {
            update_job_status_and_payload(
                pool,
                job_id,
                JobStatus::Failed,
                &json!({
                    "workflow": "agent_team_primary_write_chapter",
                    "engine": "agent_team_primary_write_chapter",
                    "idempotency_key": idempotency_key,
                    "submitted_scene_count": submitted_scene_count,
                    "error": error.to_string()
                }),
            )
            .await?;
            return Err(error);
        }
    };
    let read_model = outcome.publish.read_model;
    let accepted_scene_count = read_model
        .scenes
        .iter()
        .filter(|scene| matches!(scene.status, SceneStatus::Accepted | SceneStatus::Drafted))
        .count();
    let blocked_scene_count = read_model
        .latest_verdict
        .as_ref()
        .map(|verdict| {
            verdict
                .accepted_findings
                .iter()
                .filter(|finding| finding.blocking)
                .count()
        })
        .unwrap_or(0);

    save_candidate_artifact_if_absent(
        pool,
        novelforge_core::ids::CandidateArtifactId::new(),
        novel_id,
        job_id,
        "TeamPublish",
        &serde_json::to_value(&read_model)?,
        if matches!(outcome.publish.final_verdict, FinalVerdict::Pass) {
            "accepted"
        } else {
            "rejected"
        },
    )
    .await?;
    append_team_primary_domain_events(pool, job_id, &read_model).await?;
    save_current_read_model(pool, novel_id, &read_model).await?;
    update_job_status_and_payload(
        pool,
        job_id,
        JobStatus::Completed,
        &json!({
            "workflow": "agent_team_primary_write_chapter",
            "engine": "agent_team_primary_write_chapter",
            "idempotency_key": idempotency_key,
            "submitted_scene_count": submitted_scene_count,
            "accepted_scene_count": accepted_scene_count,
            "blocked_scene_count": blocked_scene_count
        }),
    )
    .await?;
    record_workflow_event_if_absent(
        pool,
        &format!(
            "team-primary-projection-updated-{job_id}",
            job_id = job_id.0
        ),
        novel_id,
        job_id,
        WorkflowEventType::ProjectionUpdated,
        &json!({ "projection": READ_MODEL_PROJECTION }),
    )
    .await?;
    record_workflow_event_if_absent(
        pool,
        &format!("team-primary-job-completed-{job_id}", job_id = job_id.0),
        novel_id,
        job_id,
        WorkflowEventType::JobCompleted,
        &json!({ "job_id": job_id }),
    )
    .await?;
    record_team_primary_projection_status(pool, novel_id).await?;

    Ok(SubmittedWorkflowResult {
        job_id,
        accepted_scene_count,
        blocked_scene_count,
        read_model,
    })
}

async fn record_team_primary_projection_status(pool: &SqlitePool, novel_id: NovelId) -> Result<()> {
    let events = EventStore::new(pool.clone()).load_all(novel_id).await?;
    let last_event_id = events.last().map(|event| event.event_id.0.to_string());

    record_projection_status(
        pool,
        READ_MODEL_PROJECTION,
        novel_id,
        last_event_id.as_deref(),
    )
    .await
}

async fn append_team_primary_domain_events(
    pool: &SqlitePool,
    job_id: JobId,
    read_model: &CurrentReadModel,
) -> Result<()> {
    let event_store = EventStore::new(pool.clone());
    let stored_events = event_store.load_all(read_model.novel.id).await?;
    let mut aggregate_versions = aggregate_versions(&stored_events);
    let chapter_id = read_model.chapter_promise.chapter_id;
    let mut events = Vec::new();

    for (index, scene) in read_model
        .scenes
        .iter()
        .filter(|scene| scene.chapter_id == chapter_id)
        .enumerate()
    {
        let event_type = if matches!(scene.status, SceneStatus::Audited) {
            DomainEventType::SceneAudited
        } else {
            DomainEventType::SceneDrafted
        };
        events.push(next_team_primary_event(
            TeamPrimaryDomainEvent {
                job_id,
                event_offset: 0x8000 + index as u128,
                novel_id: read_model.novel.id,
                aggregate_id: AggregateId(scene.id.0),
                event_type,
                payload_json: json!({ "scene": scene }),
                idempotency_key: format!("team-primary:{}:scene-{}-published", job_id.0, index),
            },
            &mut aggregate_versions,
        ));
    }

    if let Some(verdict) = read_model.latest_verdict.as_ref() {
        events.push(next_team_primary_event(
            TeamPrimaryDomainEvent {
                job_id,
                event_offset: 0x8100,
                novel_id: read_model.novel.id,
                aggregate_id: AggregateId(verdict.id.0),
                event_type: DomainEventType::AuditVerdictIssued,
                payload_json: json!({ "verdict": verdict }),
                idempotency_key: format!("team-primary:{}:audit-verdict-issued", job_id.0),
            },
            &mut aggregate_versions,
        ));
    }

    if let Some(risk) = read_model.latest_risk.as_ref() {
        events.push(next_team_primary_event(
            TeamPrimaryDomainEvent {
                job_id,
                event_offset: 0x8200,
                novel_id: read_model.novel.id,
                aggregate_id: AggregateId(job_id.0),
                event_type: DomainEventType::RiskScoreCalculated,
                payload_json: json!({ "risk": risk }),
                idempotency_key: format!("team-primary:{}:risk-score-calculated", job_id.0),
            },
            &mut aggregate_versions,
        ));
    }

    for (event, expected_version) in events {
        event_store
            .append(&event, expected_version)
            .await
            .with_context(|| {
                format!(
                    "append team primary {} with idempotency key {}",
                    event.event_id.0, event.idempotency_key
                )
            })?;
    }

    Ok(())
}

fn aggregate_versions(events: &[EventEnvelope]) -> HashMap<AggregateId, u64> {
    let mut versions: HashMap<AggregateId, u64> = HashMap::new();

    for event in events {
        versions
            .entry(event.aggregate_id)
            .and_modify(|version| *version = (*version).max(event.aggregate_version))
            .or_insert(event.aggregate_version);
    }

    versions
}

struct TeamPrimaryDomainEvent {
    job_id: JobId,
    event_offset: u128,
    novel_id: NovelId,
    aggregate_id: AggregateId,
    event_type: DomainEventType,
    payload_json: serde_json::Value,
    idempotency_key: String,
}

fn next_team_primary_event(
    event: TeamPrimaryDomainEvent,
    aggregate_versions: &mut HashMap<AggregateId, u64>,
) -> (EventEnvelope, u64) {
    let expected_version = *aggregate_versions.get(&event.aggregate_id).unwrap_or(&0);
    let aggregate_version = expected_version + 1;
    aggregate_versions.insert(event.aggregate_id, aggregate_version);

    (
        EventEnvelope {
            event_id: EventId(Uuid::from_u128(
                event.job_id.0.as_u128().wrapping_add(event.event_offset),
            )),
            novel_id: event.novel_id,
            aggregate_id: event.aggregate_id,
            aggregate_version,
            event_type: event.event_type,
            payload_schema_version: 1,
            payload_json: event.payload_json,
            actor: Actor::System,
            causation_id: None,
            correlation_id: CorrelationId(event.job_id.0),
            idempotency_key: event.idempotency_key,
            created_at: OffsetDateTime::now_utc(),
        },
        expected_version,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team::context::KnowledgeFact;
    use novelforge_llm::mock::MockProvider;
    use novelforge_llm::provider::{LlmCallStatus, LlmRequest, LlmResponse, LlmUsage};
    use std::sync::{Arc, Mutex};

    struct FailingProvider;

    #[async_trait::async_trait]
    impl LlmProvider for FailingProvider {
        async fn complete(&self, _request: LlmRequest) -> anyhow::Result<LlmResponse> {
            anyhow::bail!("provider failed")
        }
    }

    struct CapturingProvider {
        prompts: Arc<Mutex<Vec<String>>>,
    }

    #[async_trait::async_trait]
    impl LlmProvider for CapturingProvider {
        async fn complete(&self, request: LlmRequest) -> anyhow::Result<LlmResponse> {
            let operation = request.operation.clone();
            self.prompts.lock().unwrap().push(request.prompt);
            let text = if operation == "draft_scenes" {
                serde_json::json!({
                    "scene_1": "林辰在雨夜压住火种，火纹没有显形，他继续观察试炼台边的暗流。",
                    "scene_2": "沈秋步步紧逼，他以退为进，让对手的后手暴露在众人视线里。",
                    "scene_3": "玄铁令在袖中发烫，守阁老人留下的线索把黑莲堂危险推到眼前。"
                })
                .to_string()
            } else {
                serde_json::json!({ "continuation": "补写试炼压力，保持火纹规则不变。" })
                    .to_string()
            };
            Ok(LlmResponse {
                text,
                usage: LlmUsage {
                    prompt_tokens: 10,
                    completion_tokens: 20,
                    total_tokens: 30,
                },
                finish_reason: "stop".to_owned(),
                latency_ms: 1,
                retry_count: 0,
                status: LlmCallStatus::Ok,
                provider_error_kind: None,
            })
        }
    }

    #[test]
    fn flag_parsing_accepts_truthy_values() {
        std::env::set_var(TEAM_PIPELINE_FLAG, "1");
        assert!(team_pipeline_enabled());
        assert_eq!(team_pipeline_mode(), TeamPipelineMode::Shadow);
        std::env::set_var(TEAM_PIPELINE_FLAG, "true");
        assert!(team_pipeline_enabled());
        assert_eq!(team_pipeline_mode(), TeamPipelineMode::Shadow);
        std::env::set_var(TEAM_PIPELINE_FLAG, "shadow");
        assert!(team_pipeline_enabled());
        assert_eq!(team_pipeline_mode(), TeamPipelineMode::Shadow);
        std::env::set_var(TEAM_PIPELINE_FLAG, "primary");
        assert!(team_pipeline_enabled());
        assert_eq!(team_pipeline_mode(), TeamPipelineMode::Primary);
        std::env::set_var(TEAM_PIPELINE_FLAG, "0");
        assert!(!team_pipeline_enabled());
        assert_eq!(team_pipeline_mode(), TeamPipelineMode::Off);
        std::env::remove_var(TEAM_PIPELINE_FLAG);
        assert!(team_pipeline_enabled());
        assert_eq!(team_pipeline_mode(), TeamPipelineMode::Primary);
    }

    #[tokio::test]
    async fn team_shadow_command_returns_legacy_result_and_stage_history() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let command = SubmittedWriteChapterCommand {
            novel_id: None,
            idempotency_key: Some("team-cmd-1".to_owned()),
            submissions: vec![crate::workflow::SubmittedSceneDraft {
                scene_id: None,
                text: "主角在试炼台前隐忍，未暴露火种。".to_owned(),
            }],
            context_facts: Vec::new(),
        };

        let result =
            persist_team_write_chapter_command(&pool, &MockProvider, "mock", 7_000, command)
                .await
                .unwrap();

        // 对外结果与旧命令兼容：read model 非空。
        assert!(!result.read_model.scenes.is_empty());

        // Team pipeline 写入了 stage 历史。
        let snapshot = crate::team::persistence::load_stage_history(&pool, result.job_id)
            .await
            .unwrap();
        assert!(snapshot.progress.iter().any(|p| p.stage == "plan"));
        assert!(snapshot.progress.iter().any(|p| p.stage == "publish"));
    }

    #[tokio::test]
    async fn team_primary_command_persists_team_publish_as_current_read_model() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let command = SubmittedWriteChapterCommand {
            novel_id: None,
            idempotency_key: Some("team-primary-1".to_owned()),
            submissions: vec![crate::workflow::SubmittedSceneDraft {
                scene_id: None,
                text: "主角在试炼台前隐忍，未暴露火种。".to_owned(),
            }],
            context_facts: Vec::new(),
        };

        let result = persist_team_write_chapter_primary_command(
            &pool,
            &MockProvider,
            "mock",
            7_000,
            command,
        )
        .await
        .unwrap();

        let stored = novelforge_store::projections::load_current_read_model(
            &pool,
            result.read_model.novel.id,
        )
        .await
        .unwrap()
        .expect("primary mode must persist current read model");
        assert_eq!(
            serde_json::to_value(stored.latest_verdict.as_ref().map(|v| &v.final_verdict)).unwrap(),
            serde_json::to_value(
                result
                    .read_model
                    .latest_verdict
                    .as_ref()
                    .map(|v| &v.final_verdict)
            )
            .unwrap()
        );

        let snapshot = crate::team::persistence::load_stage_history(&pool, result.job_id)
            .await
            .unwrap();
        assert!(snapshot.is_published());
        let events = novelforge_store::jobs::load_workflow_events_for_job(&pool, result.job_id)
            .await
            .unwrap();
        assert!(events
            .iter()
            .any(|event| event.event_type == WorkflowEventType::JobCompleted));
    }

    #[tokio::test]
    async fn team_primary_command_passes_context_facts_to_writer_prompt() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let prompts = Arc::new(Mutex::new(Vec::new()));
        let provider = CapturingProvider {
            prompts: Arc::clone(&prompts),
        };

        persist_team_write_chapter_primary_command(
            &pool,
            &provider,
            "mock",
            7_000,
            SubmittedWriteChapterCommand {
                novel_id: None,
                idempotency_key: Some("team-primary-context-facts".to_owned()),
                submissions: vec![crate::workflow::SubmittedSceneDraft {
                    scene_id: None,
                    text: "主角在试炼台前隐忍，未暴露火种。".to_owned(),
                }],
                context_facts: vec![KnowledgeFact {
                    key: "world_rule.ember_scar".to_owned(),
                    value: "火纹禁制只会在雨夜显形".to_owned(),
                    source: "world_bible".to_owned(),
                }],
            },
        )
        .await
        .unwrap();

        let prompts = prompts.lock().unwrap();
        assert!(prompts.iter().any(|prompt| {
            prompt.contains("world_rule.ember_scar") && prompt.contains("火纹禁制只会在雨夜显形")
        }));
    }

    #[tokio::test]
    async fn team_primary_command_rejects_explicit_novel_without_read_model() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let missing_novel_id = novelforge_core::ids::NovelId::new();

        let err = persist_team_write_chapter_primary_command(
            &pool,
            &MockProvider,
            "mock",
            7_000,
            SubmittedWriteChapterCommand {
                novel_id: Some(missing_novel_id),
                idempotency_key: Some("team-primary-missing-read-model".to_owned()),
                submissions: vec![crate::workflow::SubmittedSceneDraft {
                    scene_id: None,
                    text: "主角在试炼台前隐忍，未暴露火种。".to_owned(),
                }],
                context_facts: Vec::new(),
            },
        )
        .await
        .expect_err("explicit novel_id without read model must not fall back to demo");

        assert!(err.to_string().contains("missing read model"));
    }

    #[tokio::test]
    async fn team_primary_command_reuses_duplicate_idempotency_key() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let first = persist_team_write_chapter_primary_command(
            &pool,
            &MockProvider,
            "mock",
            7_000,
            SubmittedWriteChapterCommand {
                novel_id: None,
                idempotency_key: Some("team-primary-repeat".to_owned()),
                submissions: vec![crate::workflow::SubmittedSceneDraft {
                    scene_id: None,
                    text: "主角在试炼台前隐忍，未暴露火种。".to_owned(),
                }],
                context_facts: Vec::new(),
            },
        )
        .await
        .unwrap();

        let second = persist_team_write_chapter_primary_command(
            &pool,
            &MockProvider,
            "mock",
            7_000,
            SubmittedWriteChapterCommand {
                novel_id: None,
                idempotency_key: Some("team-primary-repeat".to_owned()),
                submissions: vec![crate::workflow::SubmittedSceneDraft {
                    scene_id: None,
                    text: "这次文本不同，但幂等键相同，不能创建新 job。".to_owned(),
                }],
                context_facts: Vec::new(),
            },
        )
        .await
        .unwrap();

        assert_eq!(second.job_id, first.job_id);
        assert_eq!(second.accepted_scene_count, first.accepted_scene_count);

        let job_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM jobs WHERE json_extract(payload_json, '$.workflow') = 'agent_team_primary_write_chapter'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(job_count, 1);
    }

    #[tokio::test]
    async fn team_primary_command_records_projection_status_for_last_domain_event() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let result = persist_team_write_chapter_primary_command(
            &pool,
            &MockProvider,
            "mock",
            7_000,
            SubmittedWriteChapterCommand {
                novel_id: None,
                idempotency_key: Some("team-primary-projection-status".to_owned()),
                submissions: vec![crate::workflow::SubmittedSceneDraft {
                    scene_id: None,
                    text: "主角在试炼台前隐忍，未暴露火种。".to_owned(),
                }],
                context_facts: Vec::new(),
            },
        )
        .await
        .unwrap();

        let last_event_id: String = sqlx::query_scalar(
            r#"
            SELECT event_id
            FROM event_store
            WHERE novel_id = ?
            ORDER BY sequence DESC
            LIMIT 1
            "#,
        )
        .bind(result.read_model.novel.id.0.to_string())
        .fetch_one(&pool)
        .await
        .unwrap();
        let projection_last_event_id: Option<String> = sqlx::query_scalar(
            r#"
            SELECT last_event_id
            FROM projection_status
            WHERE novel_id = ? AND projection_name = ?
            "#,
        )
        .bind(result.read_model.novel.id.0.to_string())
        .bind(READ_MODEL_PROJECTION)
        .fetch_optional(&pool)
        .await
        .unwrap();

        assert_eq!(
            projection_last_event_id.as_deref(),
            Some(last_event_id.as_str())
        );
    }

    #[tokio::test]
    async fn team_primary_command_rebuilds_projection_from_domain_events() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        crate::demo_runtime::seed_demo(&pool).await.unwrap();
        let result = persist_team_write_chapter_primary_command(
            &pool,
            &MockProvider,
            "mock",
            7_000,
            SubmittedWriteChapterCommand {
                novel_id: None,
                idempotency_key: Some("team-primary-rebuild".to_owned()),
                submissions: vec![crate::workflow::SubmittedSceneDraft {
                    scene_id: None,
                    text: "主角在试炼台前隐忍，未暴露火种。".to_owned(),
                }],
                context_facts: Vec::new(),
            },
        )
        .await
        .unwrap();

        sqlx::query("DELETE FROM read_model_current WHERE novel_id = ?")
            .bind(result.read_model.novel.id.0.to_string())
            .execute(&pool)
            .await
            .unwrap();

        let rebuilt = crate::demo_runtime::load_or_rebuild_demo_read_model(&pool)
            .await
            .unwrap()
            .expect("team primary domain events should rebuild read model");

        assert_eq!(
            serde_json::to_value(rebuilt.latest_verdict.as_ref().map(|v| &v.final_verdict))
                .unwrap(),
            serde_json::to_value(
                result
                    .read_model
                    .latest_verdict
                    .as_ref()
                    .map(|v| &v.final_verdict)
            )
            .unwrap()
        );

        let domain_events = novelforge_store::EventStore::new(pool.clone())
            .load_all(result.read_model.novel.id)
            .await
            .unwrap();
        assert!(domain_events.iter().any(|event| event.event_type
            == novelforge_core::events::DomainEventType::AuditVerdictIssued
            && event.idempotency_key.starts_with("team-primary:")));
    }

    #[tokio::test]
    async fn team_primary_duplicate_rebuilds_missing_read_model_from_events() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        crate::demo_runtime::seed_demo(&pool).await.unwrap();
        let first = persist_team_write_chapter_primary_command(
            &pool,
            &MockProvider,
            "mock",
            7_000,
            SubmittedWriteChapterCommand {
                novel_id: None,
                idempotency_key: Some("team-primary-duplicate-rebuild".to_owned()),
                submissions: vec![crate::workflow::SubmittedSceneDraft {
                    scene_id: None,
                    text: "主角在试炼台前隐忍，未暴露火种。".to_owned(),
                }],
                context_facts: Vec::new(),
            },
        )
        .await
        .unwrap();

        sqlx::query("DELETE FROM read_model_current WHERE novel_id = ?")
            .bind(first.read_model.novel.id.0.to_string())
            .execute(&pool)
            .await
            .unwrap();

        let second = persist_team_write_chapter_primary_command(
            &pool,
            &MockProvider,
            "mock",
            7_000,
            SubmittedWriteChapterCommand {
                novel_id: None,
                idempotency_key: Some("team-primary-duplicate-rebuild".to_owned()),
                submissions: vec![crate::workflow::SubmittedSceneDraft {
                    scene_id: None,
                    text: "重复提交文本不同，但应复用已完成 job 和事件重建投影。".to_owned(),
                }],
                context_facts: Vec::new(),
            },
        )
        .await
        .unwrap();

        assert_eq!(second.job_id, first.job_id);
        assert_eq!(second.accepted_scene_count, first.accepted_scene_count);
    }

    #[tokio::test]
    async fn team_primary_duplicate_rebuilds_stale_created_novel_read_model_from_events() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let created = crate::product_runtime::create_novel(
            &pool,
            novelforge_core::api::CreateNovelRequest {
                title: "Ash Crown".to_owned(),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap();
        let first = persist_team_write_chapter_primary_command(
            &pool,
            &MockProvider,
            "mock",
            7_000,
            SubmittedWriteChapterCommand {
                novel_id: Some(created.novel_id),
                idempotency_key: Some("team-primary-created-stale-duplicate".to_owned()),
                submissions: vec![crate::workflow::SubmittedSceneDraft {
                    scene_id: None,
                    text: "主角在试炼台前隐忍，未暴露火种。".to_owned(),
                }],
                context_facts: Vec::new(),
            },
        )
        .await
        .unwrap();
        let mut drafted_scene = first.read_model.scenes[0].clone();
        drafted_scene.draft = Some("林辰在雨夜藏起火种线索。".to_owned());

        let event_store = EventStore::new(pool.clone());
        let expected_version = event_store
            .aggregate_version(AggregateId(created.novel_id.0))
            .await
            .unwrap();
        event_store
            .append(
                &EventEnvelope {
                    event_id: EventId::new(),
                    novel_id: created.novel_id,
                    aggregate_id: AggregateId(created.novel_id.0),
                    aggregate_version: expected_version + 1,
                    event_type: DomainEventType::SceneDrafted,
                    payload_schema_version: 1,
                    payload_json: json!({ "scene": drafted_scene }),
                    actor: Actor::Agent("writer".to_owned()),
                    causation_id: None,
                    correlation_id: CorrelationId::new(),
                    idempotency_key: "test-team-primary-created-stale-duplicate".to_owned(),
                    created_at: OffsetDateTime::now_utc(),
                },
                expected_version,
            )
            .await
            .unwrap();

        let second = persist_team_write_chapter_primary_command(
            &pool,
            &MockProvider,
            "mock",
            7_000,
            SubmittedWriteChapterCommand {
                novel_id: Some(created.novel_id),
                idempotency_key: Some("team-primary-created-stale-duplicate".to_owned()),
                submissions: vec![crate::workflow::SubmittedSceneDraft {
                    scene_id: None,
                    text: "重复提交文本不同，但应复用已完成 job 和重放后的投影。".to_owned(),
                }],
                context_facts: Vec::new(),
            },
        )
        .await
        .unwrap();

        assert_eq!(second.job_id, first.job_id);
        assert!(second.read_model.scenes.iter().any(|scene| {
            scene
                .draft
                .as_deref()
                .is_some_and(|draft| draft.contains("火种线索"))
        }));
    }

    #[tokio::test]
    async fn team_primary_command_can_continue_created_novel_with_domain_events() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let created = crate::product_runtime::create_novel(
            &pool,
            novelforge_core::api::CreateNovelRequest {
                title: "Ash Crown".to_owned(),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap();

        for chapter_index in 1..=10 {
            let result = persist_team_write_chapter_primary_command(
                &pool,
                &MockProvider,
                "mock",
                7_000,
                SubmittedWriteChapterCommand {
                    novel_id: Some(created.novel_id),
                    idempotency_key: Some(format!("created-primary-{chapter_index}")),
                    submissions: vec![crate::workflow::SubmittedSceneDraft {
                        scene_id: None,
                        text: "主角在试炼台前隐忍，未暴露火种。".to_owned(),
                    }],
                    context_facts: Vec::new(),
                },
            )
            .await
            .unwrap();
            assert_eq!(result.accepted_scene_count, 3);
            assert_eq!(result.blocked_scene_count, 0);
        }

        let event_count = novelforge_store::EventStore::new(pool.clone())
            .count_events(created.novel_id)
            .await
            .unwrap();
        assert!(event_count > 0);
    }

    #[tokio::test]
    async fn team_primary_risk_events_do_not_collide_across_created_novels() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        for index in 1..=2 {
            let created = crate::product_runtime::create_novel(
                &pool,
                novelforge_core::api::CreateNovelRequest {
                    title: format!("Ash Crown {index}"),
                    target_reader: "Progression readers".to_owned(),
                    long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
                },
            )
            .await
            .unwrap();

            let result = persist_team_write_chapter_primary_command(
                &pool,
                &MockProvider,
                "mock",
                7_000,
                SubmittedWriteChapterCommand {
                    novel_id: Some(created.novel_id),
                    idempotency_key: Some(format!("cross-novel-primary-{index}")),
                    submissions: vec![crate::workflow::SubmittedSceneDraft {
                        scene_id: None,
                        text: "主角在试炼台前隐忍，未暴露火种。".to_owned(),
                    }],
                    context_facts: Vec::new(),
                },
            )
            .await
            .unwrap();

            assert_eq!(result.accepted_scene_count, 3);
            assert_eq!(result.blocked_scene_count, 0);
        }
    }

    #[tokio::test]
    async fn team_primary_command_marks_job_failed_when_pipeline_errors() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let result = persist_team_write_chapter_primary_command(
            &pool,
            &FailingProvider,
            "openai-compatible",
            7_000,
            SubmittedWriteChapterCommand {
                novel_id: None,
                idempotency_key: Some("team-primary-fails".to_owned()),
                submissions: vec![crate::workflow::SubmittedSceneDraft {
                    scene_id: None,
                    text: "主角在试炼台前隐忍，未暴露火种。".to_owned(),
                }],
                context_facts: Vec::new(),
            },
        )
        .await;

        assert!(result.is_err());
        let status: Option<String> = sqlx::query_scalar(
            "SELECT status FROM jobs WHERE json_extract(payload_json, '$.idempotency_key') = 'team-primary-fails'",
        )
        .fetch_optional(&pool)
        .await
        .unwrap();
        assert_eq!(status.as_deref(), Some("failed"));
    }
}
