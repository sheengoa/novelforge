//! Team pipeline 的 server 接入层（feature flag 控制）。
//!
//! 复用 `persist_submitted_write_chapter_command` 的 job/事件/投影机制保证 API 与
//! WebSocket 兼容，并额外运行 Agent Team 写章 pipeline，把 stage 历史与 Agent
//! telemetry 写入持久化层。flag 关闭时 server 走原 `persist_submitted_write_chapter_command`。

use anyhow::Result;
use novelforge_llm::provider::LlmProvider;
use sqlx::SqlitePool;

use crate::demo_runtime::{persist_submitted_write_chapter_command, SubmittedWriteChapterCommand};
use crate::team::context::{SubmittedSceneDraft as TeamSceneDraft, DEFAULT_MAX_ROUNDS};
use crate::team::pipelines::write_chapter::{build_team_context, run_write_chapter_persisted};
use crate::team::router::RouterMode;
use crate::workflow::SubmittedWorkflowResult;

/// 环境变量名：设为 `1` / `true` 启用 Team pipeline。
pub const TEAM_PIPELINE_FLAG: &str = "NOVELFORGE_TEAM_PIPELINE";

/// 读取环境变量判断是否启用 Team pipeline。
pub fn team_pipeline_enabled() -> bool {
    std::env::var(TEAM_PIPELINE_FLAG)
        .map(|value| {
            let value = value.trim().to_ascii_lowercase();
            value == "1" || value == "true" || value == "on" || value == "yes"
        })
        .unwrap_or(false)
}

/// 在 Team pipeline 启用时运行写章命令。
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

    // 1) 复用旧命令完成兼容的 job/事件/投影。
    let result = persist_submitted_write_chapter_command(pool, command).await?;

    // 2) 运行 Agent Team pipeline，补充 stage 历史与 Agent telemetry。
    let ctx = build_team_context(
        &result.read_model,
        Some(result.job_id),
        team_drafts,
        DEFAULT_MAX_ROUNDS,
    );
    // pipeline 失败不应破坏已成功的兼容写章结果，记录后忽略。
    if let Err(error) = run_write_chapter_persisted(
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

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_llm::mock::MockProvider;

    #[test]
    fn flag_parsing_accepts_truthy_values() {
        std::env::set_var(TEAM_PIPELINE_FLAG, "1");
        assert!(team_pipeline_enabled());
        std::env::set_var(TEAM_PIPELINE_FLAG, "true");
        assert!(team_pipeline_enabled());
        std::env::set_var(TEAM_PIPELINE_FLAG, "0");
        assert!(!team_pipeline_enabled());
        std::env::remove_var(TEAM_PIPELINE_FLAG);
        assert!(!team_pipeline_enabled());
    }

    #[tokio::test]
    async fn team_command_produces_compatible_result_and_stage_history() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let command = SubmittedWriteChapterCommand {
            novel_id: None,
            idempotency_key: Some("team-cmd-1".to_owned()),
            submissions: vec![crate::workflow::SubmittedSceneDraft {
                scene_id: None,
                text: "主角在试炼台前隐忍，未暴露火种。".to_owned(),
            }],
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
}
