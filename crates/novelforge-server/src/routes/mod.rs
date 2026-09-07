//! HTTP 路由层，按领域拆分为子模块。
//!
//! 模块划分约定：
//! - `shared`：跨领域共享的私有辅助（错误响应、时间、provider 构造、导出辅助等）。
//! - `health`：health/ready/runtime-config/diagnostics/operations/recovery。
//! - `settings`：provider 设置。
//! - `novels`：小说、章节、场景草稿 CRUD。
//! - `review`：读模型、审阅、质量报告、导出。
//! - `workbench`：工作台快照、引导设置、世界圣经、角色。
//! - `outline`：总纲（master outline）及其快照、分支、差异、世界规则绑定。
//! - `interventions`：干预列表、裁决与偏差修复。
//! - `jobs`：队列任务与预览生成。
//! - `write`：v2 写章执行管线。
//! - `legacy` / `legacy_write`：legacy 兼容边界（会话/上下文 与 写作/内容/任务）。
//!
//! 新增 handler 时按其路由语义放入对应子模块；新增 handler 依赖的私有辅助
//! 若仅被本模块使用则留在本文件，被多个子模块使用时上移到 `shared` 并在
//! 本文件 `pub(crate) use` 转发。所有 pub 端点由本文件重导出，外部一律经
//! `crate::routes::` 访问。

mod health;
mod interventions;
mod jobs;
mod legacy;
mod legacy_write;
mod novels;
mod outline;
mod review;
mod settings;
mod shared;
mod workbench;
mod write;

// 供 app.rs 与测试使用的处理器与类型：全部 pub 项重导出。
pub use health::{
    diagnostics, diagnostics_export, health, operations, readiness, recover_backup_restore,
    recover_draft_conflict, recover_provider_config, runtime_config,
};
pub use interventions::{list_interventions, resolve_intervention};
pub use jobs::{
    cancel_queue_job, create_queue_job, create_revision_repair_job, generate_preview,
    get_queue_job, retry_queue_job,
};
pub use legacy::{
    legacy_agent_chat, legacy_agent_flow, legacy_agent_runs, legacy_context_details,
    legacy_context_overview, legacy_director_command, legacy_runtime_activity,
    legacy_workbench_snapshot, LegacyDecisionActionRequest, LegacyExportRequest,
    LegacyImportRequest, LegacyInterventionResolveRequest, LegacyPaginationQuery,
    LegacyPlanRequest, LegacyQuoteRevisionRequest, LegacyRevisionBatchRequest,
    LegacyRevisionDecisionRequest, LegacySetupRequest, LegacyWriteChapterRequest,
    LegacyWriteSeriesRequest, LegacyWritingFlowUpdateRequest,
};
// crate 内部供 legacy_write 复用的导入校验，不对外暴露。
pub(crate) use legacy::validate_legacy_import_request;
pub use legacy_write::{
    legacy_cancel_job, legacy_chapter_annotations, legacy_confirm_import, legacy_create_chapter,
    legacy_create_character, legacy_create_plotline, legacy_decision_action, legacy_export,
    legacy_get_job, legacy_get_outline, legacy_get_world_bible, legacy_guided_setup,
    legacy_import_material, legacy_list_chapters, legacy_list_characters,
    legacy_list_interventions, legacy_list_plotlines, legacy_list_revision_hunks,
    legacy_plan_next_chapter, legacy_quote_revision, legacy_reset_project,
    legacy_resolve_intervention, legacy_revision_hunk_batch, legacy_revision_hunk_decision,
    legacy_submit_series_job, legacy_upsert_outline, legacy_upsert_world_bible,
    legacy_write_chapter, legacy_write_series, legacy_writing_flow,
};
pub use novels::{
    apply_revision_hunk, create_chapter, create_novel, delete_chapter, get_chapter,
    get_novel_settings, get_scene_draft, list_chapter_snapshots, list_chapters, list_novels,
    publish_chapter, save_scene_draft, update_chapter, upsert_novel_settings,
};
pub use outline::{
    abandon_master_outline_branch, create_master_outline_branch, get_master_outline,
    list_master_outline_branches, list_master_outline_snapshots, merge_master_outline_branch,
    merge_master_outline_branch_selected, restore_master_outline_snapshot, upsert_master_outline,
};
pub use review::{
    confirm_current_quality_report, confirm_novel_quality_report, current_quality_report,
    current_read_model, current_review, export_novel, novel_quality_report, novel_read_model,
    novel_review,
};
pub use settings::{provider_health, save_provider_settings, settings};
pub use shared::ErrorResponse;
pub use workbench::{
    complete_guided_setup, create_character, defer_guided_setup_cross_validation,
    get_guided_setup_draft, get_world_bible, list_characters, novel_workbench_snapshot,
    produce_next_chapter_plan, upsert_guided_setup_draft, upsert_world_bible,
};
pub use write::{write_chapter, write_v2_chapter};

// 跨子模块使用的私有辅助：经本文件 pub(crate) 转发。
pub(crate) use interventions::{
    intervention_action_str, intervention_point_from_str, intervention_point_str,
    intervention_response,
};
pub(crate) use legacy::{
    append_legacy_agent_message_with_key, legacy_agent_message_json, load_legacy_activity,
    load_legacy_agent_messages, load_legacy_snapshot, persist_legacy_flow_choice_messages,
};
pub(crate) use legacy_write::legacy_queue_job_json;
pub(crate) use novels::create_chapter_internal;
pub(crate) use outline::{
    auto_bind_world_rules_to_outline, master_outline_request_from_snapshot_json,
    restore_master_outline_from_snapshot, save_master_outline,
};
pub(crate) use shared::{
    annotation_to_dto, bad_request, broadcast_pending_intervention, build_provider_from_settings,
    chapter_response, default_legacy_dossier_with_premise, default_provider_settings,
    internal_error, not_found, now_rfc3339, parse_novel_chapter_ids, parse_stored_json,
    settings_response, validation_error, CoreErrorResponse,
};
pub(crate) use workbench::{
    load_workbench_snapshot, workbench_error, workbench_messages_from_events,
    world_bible_row_from_request,
};

#[cfg(test)]
mod intervention_notification_tests {
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
    };

    use tokio::sync::broadcast;

    use super::novels::{broadcast_revision_hunk, persist_character_change_interventions};
    use super::*;
    use crate::app::{AppState, JobWsTicket};
    use crate::ws::V2WsFrame;
    use axum::extract::{Json as ExtractJson, Path, State};
    use axum::http::StatusCode;
    use novelforge_core::api::{DeferGuidedSetupCrossValidationRequest, ProduceNextChapterRequest};
    use novelforge_core::ids::{ChapterId, JobId, NovelId};
    use uuid::Uuid;

    #[tokio::test]
    async fn pending_intervention_notification_is_broadcast() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let (sender, mut receiver) = broadcast::channel(8);
        let state = AppState {
            pool,
            session_token: "local-dev-token".to_owned(),
            ws_tickets: Arc::new(Mutex::new(HashMap::<String, JobWsTicket>::new())),
            intervention_events: sender,
            active_jobs: Arc::new(Mutex::new(HashMap::new())),
        };
        let row = novelforge_store::interventions::InterventionRow {
            id: Uuid::now_v7(),
            novel_id: NovelId::new(),
            chapter_id: None,
            point: "pacing_allocation".to_owned(),
            label: "节奏分配".to_owned(),
            description: "审阅本章节奏。".to_owned(),
            actions_json: r#"["approve"]"#.to_owned(),
            status: "pending".to_owned(),
            decision: None,
            decision_note: None,
            created_at: "2026-07-01T12:00:00Z".to_owned(),
            updated_at: "2026-07-01T12:00:00Z".to_owned(),
            resolved_at: None,
        };

        broadcast_pending_intervention(&state, &row);

        assert_eq!(
            receiver.recv().await.unwrap(),
            V2WsFrame::InterventionCreated {
                intervention_id: row.id.to_string(),
                novel_id: row.novel_id.0.to_string(),
                chapter_id: None,
                point: "pacing_allocation".to_owned(),
                label: "节奏分配".to_owned(),
                status: "pending".to_owned(),
            }
        );
    }

    #[tokio::test]
    async fn next_chapter_plan_broadcasts_created_intervention() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let (sender, mut receiver) = broadcast::channel(8);
        let state = AppState {
            pool,
            session_token: "local-dev-token".to_owned(),
            ws_tickets: Arc::new(Mutex::new(HashMap::<String, JobWsTicket>::new())),
            intervention_events: sender,
            active_jobs: Arc::new(Mutex::new(HashMap::new())),
        };
        let novel_id = NovelId::new();

        let response = produce_next_chapter_plan(
            State(state),
            Path(novel_id.0.to_string()),
            ExtractJson(ProduceNextChapterRequest {
                human_intervention_required: true,
                intervention_point: Some("pacing_allocation".to_owned()),
            }),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);

        let frame = tokio::time::timeout(std::time::Duration::from_millis(100), receiver.recv())
            .await
            .expect("intervention notification should be broadcast")
            .expect("broadcast frame should be readable");

        assert!(matches!(
            frame,
            V2WsFrame::InterventionCreated {
                novel_id: broadcast_novel_id,
                point,
                label,
                status,
                ..
            } if broadcast_novel_id == novel_id.0.to_string()
                && point == "pacing_allocation"
                && label == "节奏分配"
                && status == "pending"
        ));
    }

    #[tokio::test]
    async fn guided_setup_cross_validation_deferral_is_broadcast() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let (sender, mut receiver) = broadcast::channel(8);
        let state = AppState {
            pool,
            session_token: "local-dev-token".to_owned(),
            ws_tickets: Arc::new(Mutex::new(HashMap::<String, JobWsTicket>::new())),
            intervention_events: sender,
            active_jobs: Arc::new(Mutex::new(HashMap::new())),
        };
        let novel_id = NovelId::new();

        let response = defer_guided_setup_cross_validation(
            State(state),
            Path(novel_id.0.to_string()),
            ExtractJson(DeferGuidedSetupCrossValidationRequest {
                severity: "fatal".to_owned(),
                category: "BeatMissed".to_owned(),
                message: "缺少必须发生事件：护法者见证传承".to_owned(),
            }),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CREATED);

        let frame = tokio::time::timeout(std::time::Duration::from_millis(100), receiver.recv())
            .await
            .expect("guided setup intervention notification should be broadcast")
            .expect("broadcast frame should be readable");

        assert!(matches!(
            frame,
            V2WsFrame::InterventionCreated {
                novel_id: broadcast_novel_id,
                point,
                label,
                status,
                ..
            } if broadcast_novel_id == novel_id.0.to_string()
                && point == "cross_entity_validation"
                && label == "初始交叉校验"
                && status == "pending"
        ));
    }

    #[tokio::test]
    async fn character_change_interventions_are_broadcast() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let (sender, mut receiver) = broadcast::channel(8);
        let state = AppState {
            pool,
            session_token: "local-dev-token".to_owned(),
            ws_tickets: Arc::new(Mutex::new(HashMap::<String, JobWsTicket>::new())),
            intervention_events: sender,
            active_jobs: Arc::new(Mutex::new(HashMap::new())),
        };
        let novel_id = NovelId::new();
        let chapter = novelforge_engine::series::chapter::Chapter {
            id: ChapterId::new(),
            novel_id,
            index: 1,
            title: "第一章".to_owned(),
            draft: None,
            content: Some("林越沉默地望向苏瑶。苏瑶冷静地说：必须去雷劫峰。".to_owned()),
            annotations: vec![],
            word_count: 0,
            length_target_min: None,
            length_target_max: None,
            body: None,
            final_verdict: None,
            status: novelforge_engine::series::chapter::ChapterStatus::Published,
            published_at: None,
        };

        persist_character_change_interventions(&state, &chapter, "2026-07-01T12:00:00Z")
            .await
            .unwrap();

        let frame = receiver.recv().await.unwrap();
        assert!(matches!(
            frame,
            V2WsFrame::InterventionCreated {
                novel_id: broadcast_novel_id,
                chapter_id: Some(broadcast_chapter_id),
                point,
                label,
                status,
                ..
            } if broadcast_novel_id == novel_id.0.to_string()
                && broadcast_chapter_id == chapter.id.0.to_string()
                && point == "character_change"
                && label == "人物变更"
                && status == "pending"
        ));
    }

    #[tokio::test]
    async fn revision_arbitration_intervention_is_broadcast() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let (sender, mut receiver) = broadcast::channel(8);
        let state = AppState {
            pool,
            session_token: "local-dev-token".to_owned(),
            ws_tickets: Arc::new(Mutex::new(HashMap::<String, JobWsTicket>::new())),
            intervention_events: sender,
            active_jobs: Arc::new(Mutex::new(HashMap::new())),
        };
        let novel_id = NovelId::new();
        let chapter_id = ChapterId::new();
        let job_id = JobId::new();
        novelforge_store::chapters::upsert_chapter(
            &state.pool,
            &novelforge_store::chapters::ChapterRow {
                chapter_id,
                novel_id,
                chapter_index: 1,
                title: "第一章".to_owned(),
                status: "published".to_owned(),
                plan_json: None,
                body_json: None,
                final_verdict: None,
                draft: None,
                content: Some("夜色如墨，林越盘膝坐于山巅。".to_owned()),
                annotations_json: "[]".to_owned(),
                word_count: 16,
                length_target_min: None,
                length_target_max: None,
                published_at: Some("2026-07-01T12:00:00Z".to_owned()),
            },
        )
        .await
        .unwrap();
        novelforge_store::revision_requests::insert_revision_request_with_event(
            &state.pool,
            novel_id,
            &novelforge_store::revision_requests::RevisionRequestRow {
                id: Uuid::now_v7(),
                job_id,
                chapter_id,
                status: "queued".to_owned(),
                decision: "queue".to_owned(),
                revision_hunk_id: None,
                instruction: "这段改得更克制".to_owned(),
                quote_text: "夜色如墨".to_owned(),
                quote_start_char: 0,
                quote_end_char: 4,
                created_at: "2026-07-01T12:00:00Z".to_owned(),
                updated_at: "2026-07-01T12:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();

        let pool = state.pool.clone();
        let response = create_revision_repair_job(State(state), Path(job_id.0.to_string())).await;
        assert_eq!(response.status(), StatusCode::CREATED);

        let frame = receiver.recv().await.unwrap();
        assert!(matches!(
            frame,
            V2WsFrame::InterventionCreated {
                novel_id: broadcast_novel_id,
                chapter_id: Some(broadcast_chapter_id),
                point,
                label,
                status,
                ..
            } if broadcast_novel_id == novel_id.0.to_string()
                && broadcast_chapter_id == chapter_id.0.to_string()
                && point == "revision_arbitration"
                && label == "返修裁定"
                && status == "pending"
        ));
        let events = novelforge_store::EventStore::new(pool)
            .load_all(novel_id)
            .await
            .unwrap();
        assert!(events.iter().any(|event| {
            event.event_type == novelforge_core::events::DomainEventType::RevisionRequestUpserted
                && event.payload_json["status"] == "processing"
        }));
    }

    #[tokio::test]
    async fn revision_hunk_notification_is_broadcast() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let (sender, mut receiver) = broadcast::channel(8);
        let state = AppState {
            pool,
            session_token: "local-dev-token".to_owned(),
            ws_tickets: Arc::new(Mutex::new(HashMap::<String, JobWsTicket>::new())),
            intervention_events: sender,
            active_jobs: Arc::new(Mutex::new(HashMap::new())),
        };
        let chapter_id = ChapterId::new();

        broadcast_revision_hunk(
            &state,
            chapter_id,
            "hunk-1",
            "自己还有退路",
            "自己已经没有退路",
            "applied",
            Some("accept"),
        );

        assert_eq!(
            receiver.recv().await.unwrap(),
            V2WsFrame::RevisionHunk {
                chapter_id,
                hunk_id: "hunk-1".to_owned(),
                before: "自己还有退路".to_owned(),
                after: "自己已经没有退路".to_owned(),
                status: "applied".to_owned(),
                action: Some("accept".to_owned()),
            }
        );
    }
}
