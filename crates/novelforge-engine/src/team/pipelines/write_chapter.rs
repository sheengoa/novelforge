//! 写章 pipeline：plan -> draft -> verify -> adjudicate -> (revise) -> polish -> publish。
//!
//! Writer 复用现有 `workflow` 的 provider 写章逻辑；Auditor 复用 `auditor.rs`；
//! Director 复用 `director` 硬规则；Publish 映射回现有 `CurrentReadModel`，保持
//! 对外 API 兼容。Outliner、Continuity 在第一阶段为确定性实现。

use anyhow::Result;
use novelforge_core::api::CurrentReadModel;
use novelforge_core::ids::{AuditVerdictId, SceneId};
use novelforge_core::models::{
    AuditFinding, AuditSeverity, AuditVerdict, EvidenceRef, FinalVerdict, ForgetRisk,
};
use novelforge_llm::provider::{LlmProvider, LlmRequest};

use crate::agent_runtime::configured_timeout_ms;
use crate::auditor::audit_scene;
use crate::manuscript_quality::{check_chapters, ChapterInput, QualityThresholds};
use crate::risk::calculate_risk;
use crate::team::agents::{self, AgentBackend};
use crate::team::artifacts::{
    AuditArtifact, ContinuityArtifact, DirectorArtifact, DirectorDecision, DraftArtifact,
    DraftScene, ForgetRiskFinding, OutlineArtifact, PlotlineProgress, PolishArtifact, PromiseState,
    PromiseStatus, PublishArtifact, SceneAllocation, StageArtifact, VerifyArtifact,
};
use crate::team::context::{PipelineState, StageName, TeamContext};
use crate::team::orchestrator::StageController;
use crate::team::router::{RoleRouter, RouterMode};
use crate::workflow::{
    count_chinese_chapter_chars, hydrate_chapter_outputs, run_write_chapter_with_target,
    ProviderScenes,
};

/// 写章 pipeline 的最终产出。
pub struct WriteChapterOutcome {
    pub context: TeamContext,
    pub publish: PublishArtifact,
}

/// 运行完整写章 pipeline（确定性路径，无 LLM Agent 后端）。
pub async fn run_write_chapter(
    provider: &dyn LlmProvider,
    ctx: TeamContext,
    target_chars: u32,
    mode: RouterMode,
) -> Result<WriteChapterOutcome> {
    run_write_chapter_inner(None, provider, ctx, target_chars, mode, None).await
}

/// 运行完整写章 pipeline，Verify / Adjudicate 经 [`AgentBackend`] 真正调用 LLM
/// （provider 不支持或返回非法 JSON 时回退确定性实现）。
async fn run_write_chapter_inner(
    backend: Option<&AgentBackend<'_>>,
    provider: &dyn LlmProvider,
    mut ctx: TeamContext,
    target_chars: u32,
    mode: RouterMode,
    cancellation_pool: Option<&sqlx::SqlitePool>,
) -> Result<WriteChapterOutcome> {
    let router = RoleRouter::default();

    ensure_workflow_job_still_running(cancellation_pool, ctx.job_id).await?;
    // ---- Plan：确定性大纲（第一阶段）----
    {
        let mut controller = StageController::new(&mut ctx);
        controller.set_state(PipelineState::Planning);
        let target = target_chars;
        controller.run_stage(StageName::Plan, 0, |ctx| {
            Ok(Some(StageArtifact::Outline(build_outline(ctx, target))))
        })?;
    }
    ensure_workflow_job_still_running(cancellation_pool, ctx.job_id).await?;

    let mut last_read_model: Option<CurrentReadModel>;
    let mut director_artifact: Option<DirectorArtifact> = None;
    let mut had_previous_fatal = false;

    // ---- Bounded fix loop：draft -> verify -> adjudicate ----
    loop {
        let round = ctx.round;

        // ---- Draft：Writer 复用 provider 写章逻辑 ----
        let revise_focus = director_artifact
            .as_ref()
            .map(|d| d.revise_focus.clone())
            .unwrap_or_default();
        let request = build_writer_request(&ctx, &revise_focus);
        let provider_result =
            run_write_chapter_with_target(provider, request, target_chars).await?;
        ensure_workflow_job_still_running(cancellation_pool, ctx.job_id).await?;
        let scenes = provider_result.scenes.clone();
        let read_model = build_team_read_model_from_provider_scenes(&ctx, &scenes, target_chars);

        {
            let mut controller = StageController::new(&mut ctx);
            controller.set_state(if round == 0 {
                PipelineState::Drafting
            } else {
                PipelineState::Revising
            });
            let draft_artifact = build_draft_artifact(&read_model, &scenes);
            controller.run_stage(StageName::Draft, round, |_| {
                Ok(Some(StageArtifact::Draft(draft_artifact)))
            })?;
        }
        ensure_workflow_job_still_running(cancellation_pool, ctx.job_id).await?;

        let draft_text = read_model.chapter_draft.chapter_text.clone();

        // ---- Verify：Auditor + Continuity（barrier）----
        let auditor_required = router.route_auditor(&ctx, had_previous_fatal).required;
        let continuity_required = router.route_continuity(&ctx).required;
        let audit_backend = backend.filter(|_| auditor_required);
        let continuity_backend = backend.filter(|_| continuity_required);
        let mut audit =
            agents::audit(audit_backend, provider, &ctx, &read_model, run_auditor).await;
        append_quality_findings(&mut audit, &read_model);
        let continuity = agents::check_continuity(
            continuity_backend,
            provider,
            &ctx,
            &read_model,
            run_continuity,
        )
        .await;

        {
            let mut controller = StageController::new(&mut ctx);
            controller.set_state(PipelineState::Verifying);
            let verify_required = auditor_required || continuity_required;
            if verify_required {
                let verify = VerifyArtifact {
                    audit: audit.clone(),
                    continuity: continuity.clone(),
                };
                controller.run_stage(StageName::Verify, round, |_| {
                    Ok(Some(StageArtifact::Verify(verify)))
                })?;
            } else {
                controller.skip_stage(StageName::Verify, round);
            }
        }
        ensure_workflow_job_still_running(cancellation_pool, ctx.job_id).await?;
        let _ = draft_text;

        // ---- Adjudicate：Director 质量门禁（硬规则优先，软判断可调 LLM）----
        let director = agents::adjudicate_with_llm(
            backend,
            provider,
            &ctx,
            &audit,
            &continuity,
            round,
            ctx.max_rounds,
        )
        .await;
        had_previous_fatal = director
            .accepted_findings
            .iter()
            .any(|f| f.severity == AuditSeverity::Fatal);

        {
            let mut controller = StageController::new(&mut ctx);
            controller.set_state(PipelineState::Adjudicating);
            let director_clone = director.clone();
            controller.run_stage(StageName::Adjudicate, round, |_| {
                Ok(Some(StageArtifact::Director(director_clone)))
            })?;
        }
        ensure_workflow_job_still_running(cancellation_pool, ctx.job_id).await?;

        last_read_model = Some(read_model);
        director_artifact = Some(director.clone());

        match director.decision {
            DirectorDecision::Revise => {
                // Director 仅在还能返修时返回 Revise（超轮次会转 HumanReview）。
                ctx.round += 1;
                continue;
            }
            _ => break,
        }
    }

    let director = director_artifact.expect("director artifact must exist after loop");
    let mut read_model = last_read_model.expect("read model must exist after loop");

    // ---- Polish：仅在 Pass 后运行，可被成本保护模式跳过 ----
    let passed = matches!(director.decision, DirectorDecision::Pass);
    let polish_required = router.route_polisher(passed, mode).required;
    let mut polish_artifact: Option<PolishArtifact> = None;
    {
        let round = ctx.round;
        let mut controller = StageController::new(&mut ctx);
        if polish_required {
            controller.set_state(PipelineState::Polishing);
            let polish = build_polish(&read_model, &director);
            polish_artifact = Some(polish.clone());
            controller.run_stage(StageName::Polish, round, |_| {
                Ok(Some(StageArtifact::Polish(polish)))
            })?;
        } else {
            controller.skip_stage(StageName::Polish, round);
        }
    }
    ensure_workflow_job_still_running(cancellation_pool, ctx.job_id).await?;

    // ---- Publish：映射回 CurrentReadModel ----
    if let Some(polish) = polish_artifact.as_ref() {
        apply_polish_to_read_model(&mut read_model, polish);
    }
    let final_verdict = director.decision.to_final_verdict();
    apply_director_to_read_model(&mut read_model, &director);

    let publish = PublishArtifact {
        read_model: read_model.clone(),
        final_verdict,
    };

    {
        let round = ctx.round;
        let mut controller = StageController::new(&mut ctx);
        controller.set_state(PipelineState::Publishing);
        let publish_clone = publish.clone();
        controller.run_stage(StageName::Publish, round, |ctx| {
            ctx.state = match director.decision {
                DirectorDecision::Pass => PipelineState::Completed,
                DirectorDecision::HumanReview => PipelineState::HumanReview,
                DirectorDecision::Blocked | DirectorDecision::Failed => PipelineState::Blocked,
                DirectorDecision::Revise => PipelineState::HumanReview,
            };
            if matches!(
                director.decision,
                DirectorDecision::HumanReview
                    | DirectorDecision::Blocked
                    | DirectorDecision::Failed
            ) {
                ctx.blocked_reason = Some(director.summary.clone());
            }
            Ok(Some(StageArtifact::Publish(Box::new(publish_clone))))
        })?;
    }
    ensure_workflow_job_still_running(cancellation_pool, ctx.job_id).await?;

    Ok(WriteChapterOutcome {
        context: ctx,
        publish,
    })
}

fn build_team_read_model_from_provider_scenes(
    ctx: &TeamContext,
    scenes: &ProviderScenes,
    target_chars: u32,
) -> CurrentReadModel {
    let target_chars = target_chars.max(1);
    let scene_texts = [&scenes.scene_1, &scenes.scene_2, &scenes.scene_3];
    let scene_targets = [
        (target_chars * 25 / 100, target_chars * 30 / 100),
        (target_chars * 35 / 100, target_chars * 40 / 100),
        (target_chars * 30 / 100, target_chars * 35 / 100),
    ];
    let mut read_model = CurrentReadModel {
        novel: novelforge_core::models::Novel {
            id: ctx.novel_id,
            title: ctx.novel_title.clone(),
            genre: novelforge_core::models::GenreId("xuanhuan".to_owned()),
            status: novelforge_core::models::NovelStatus::Drafting,
            created_at: time::OffsetDateTime::now_utc(),
            updated_at: time::OffsetDateTime::now_utc(),
        },
        author_intent: ctx.author_intent.clone(),
        current_focus: ctx.current_focus.clone(),
        opening_pack: ctx.opening_pack.clone(),
        plotlines: ctx.active_plotlines.clone(),
        scenes: build_team_scenes(ctx, scene_texts, scene_targets),
        chapter_draft: Default::default(),
        chapter_length: Default::default(),
        chapter_promise: ctx.previous_promises.last().cloned().unwrap_or_else(|| {
            novelforge_core::models::ChapterPromise {
                chapter_id: ctx.chapter_id,
                opening_hook: String::new(),
                reader_expectation: String::new(),
                promised_payoff: Vec::new(),
                delivered_payoff: Vec::new(),
                new_reader_debt: Vec::new(),
                ending_hook: String::new(),
                next_chapter_pull: String::new(),
            }
        }),
        latest_verdict: None,
        latest_risk: None,
    };
    read_model.chapter_promise.chapter_id = ctx.chapter_id;

    hydrate_chapter_outputs(read_model, target_chars)
}

fn build_team_scenes(
    ctx: &TeamContext,
    scene_texts: [&String; 3],
    scene_targets: [(u32, u32); 3],
) -> Vec<novelforge_core::models::Scene> {
    let mut current_scenes = Vec::new();
    let plotline_id = ctx
        .active_plotlines
        .first()
        .map(|plotline| plotline.id)
        .unwrap_or_default();

    for (index, (text, (target_min, target_max))) in
        scene_texts.into_iter().zip(scene_targets).enumerate()
    {
        current_scenes.push(novelforge_core::models::Scene {
            id: novelforge_core::ids::SceneId::new(),
            novel_id: ctx.novel_id,
            chapter_id: ctx.chapter_id,
            plotline_id,
            pov_character_id: None,
            purpose: format!("第 {} 场景：推进核心冲突", index + 1),
            conflict_intensity: 6 + index as u8,
            target_words_min: target_min,
            target_words_max: target_max,
            status: novelforge_core::models::SceneStatus::Drafted,
            draft: Some((*text).clone()),
        });
    }

    current_scenes
}

/// 运行写章 pipeline 并把 stage 历史持久化到 `workflow_events` /
/// `candidate_artifacts`。`ctx.job_id` 必须存在才会持久化。
///
/// `provider_kind` 决定是否启用 LLM Agent 后端：Mock 走纯确定性路径，其余
/// provider 让 Verify / Adjudicate 经 [`AgentBackend`] 真正调用 LLM。
pub async fn run_write_chapter_persisted(
    pool: &sqlx::SqlitePool,
    provider: &dyn LlmProvider,
    provider_kind: &str,
    ctx: TeamContext,
    target_chars: u32,
    mode: RouterMode,
) -> Result<WriteChapterOutcome> {
    run_write_chapter_persisted_with_cancellation(
        pool,
        provider,
        provider_kind,
        ctx,
        target_chars,
        mode,
        Some(pool),
    )
    .await
}

pub async fn run_write_chapter_persisted_shadow(
    pool: &sqlx::SqlitePool,
    provider: &dyn LlmProvider,
    provider_kind: &str,
    ctx: TeamContext,
    target_chars: u32,
    mode: RouterMode,
) -> Result<WriteChapterOutcome> {
    run_write_chapter_persisted_with_cancellation(
        pool,
        provider,
        provider_kind,
        ctx,
        target_chars,
        mode,
        None,
    )
    .await
}

async fn run_write_chapter_persisted_with_cancellation(
    pool: &sqlx::SqlitePool,
    provider: &dyn LlmProvider,
    provider_kind: &str,
    ctx: TeamContext,
    target_chars: u32,
    mode: RouterMode,
    cancellation_pool: Option<&sqlx::SqlitePool>,
) -> Result<WriteChapterOutcome> {
    let novel_id = ctx.novel_id;
    let outcome = if provider_kind.eq_ignore_ascii_case("mock") {
        run_write_chapter_inner(None, provider, ctx, target_chars, mode, cancellation_pool).await?
    } else {
        let backend = AgentBackend {
            pool,
            provider_kind,
            novel_id: Some(novel_id),
        };
        run_write_chapter_inner(
            Some(&backend),
            provider,
            ctx,
            target_chars,
            mode,
            cancellation_pool,
        )
        .await?
    };
    crate::team::persistence::persist_context(pool, &outcome.context).await?;
    Ok(outcome)
}

async fn ensure_workflow_job_still_running(
    pool: Option<&sqlx::SqlitePool>,
    job_id: Option<novelforge_core::ids::JobId>,
) -> Result<()> {
    let Some(pool) = pool else {
        return Ok(());
    };
    let Some(job_id) = job_id else {
        return Ok(());
    };
    let Some(status) = novelforge_store::jobs::load_job_status(pool, job_id).await? else {
        return Ok(());
    };
    if status == "running" {
        return Ok(());
    }

    anyhow::bail!("write_chapter_cancelled: workflow job is {status}");
}

/// 从现有 `CurrentReadModel` 与用户提交草稿构建 `TeamContext`。
pub fn build_team_context(
    read_model: &CurrentReadModel,
    job_id: Option<novelforge_core::ids::JobId>,
    submissions: Vec<crate::team::context::SubmittedSceneDraft>,
    max_rounds: u8,
) -> TeamContext {
    TeamContext {
        novel_id: read_model.novel.id,
        job_id,
        chapter_id: read_model.chapter_promise.chapter_id,
        chapter_idx: read_model.current_focus.chapter_start,
        novel_title: read_model.novel.title.clone(),
        author_intent: read_model.author_intent.clone(),
        current_focus: read_model.current_focus.clone(),
        opening_pack: read_model.opening_pack.clone(),
        previous_promises: vec![read_model.chapter_promise.clone()],
        active_plotlines: read_model.plotlines.clone(),
        known_facts: vec![],
        author_scene_drafts: submissions,
        round: 0,
        max_rounds,
        state: PipelineState::NotStarted,
        stage_history: vec![],
        artifacts: std::collections::BTreeMap::new(),
        blocked_reason: None,
    }
}

fn build_outline(ctx: &TeamContext, target_chars: u32) -> OutlineArtifact {
    let target = target_chars.max(1);
    let scene_allocations = (0..3u8)
        .map(|index| {
            let (min_pct, max_pct) = match index {
                0 => (25, 30),
                1 => (35, 40),
                _ => (30, 35),
            };
            SceneAllocation {
                scene_index: index,
                purpose: format!("第 {} 场景：推进核心冲突", index + 1),
                target_chars_min: target * min_pct / 100,
                target_chars_max: target * max_pct / 100,
                required_payoff: vec![],
            }
        })
        .collect();

    OutlineArtifact {
        narrative_structure: "三幕递进".to_owned(),
        chapter_target_chars: target,
        conflict_intensity: if ctx.opening_pack.core_conflict.is_empty() {
            5
        } else {
            7
        },
        scene_allocations,
        promises_to_make: ctx.opening_pack.taboo_checks.clone(),
        promises_to_payoff: ctx.current_focus.focus_points.clone(),
        constraints: ctx.author_intent.must_avoid.clone(),
    }
}

/// 构建 Writer 请求；revise 轮次将返修焦点注入 prompt，但保持 operation 兼容 mock。
fn build_writer_request(
    ctx: &TeamContext,
    revise_focus: &[crate::team::artifacts::ReviseFocus],
) -> LlmRequest {
    let outline = match ctx.artifact(StageName::Plan) {
        Some(StageArtifact::Outline(outline)) => Some(outline),
        _ => None,
    };
    let target_chars = outline
        .map(|outline| outline.chapter_target_chars)
        .unwrap_or(7_000)
        .max(1);
    let mut prompt = format!(
        r#"Draft one xuanhuan progression chapter as exactly three continuous scenes.
Return only compact JSON with exactly these string fields:
{{"scene_1":"...","scene_2":"...","scene_3":"..."}}
Do not include markdown, explanations, XML tags, or any text outside the JSON object.
Write Chinese prose only; do not leave English planning or draft text in any scene.
Slow pacing: this chapter may advance only one core event with setup, pressure, and payoff.
Do not summarize future chapters, skip training progress, or resolve multiple major plot turns in one scene.
Use readable paragraphs inside each JSON string, separated by \n.
故事质量约束：
- 线索必须有因果来源：来自人物选择、前文铺垫、帮手布局或派系行动，不能靠随手捡到、偶然撞见解决。
- 反派不能降智：必须有动机、准备、掩护、同伙、退路或备用计划，身份越高越要谨慎。
- 修炼体系、宗门层级、派系利益、力量限制要穿插进动作或对话，不能整段说明文硬塞。
- 配角必须有个人目标、记忆点或持续支线，不能只作为一次性递线索工具。
- 章末必须留下钩子：具体未解压力、危险、选择或新线索。
Chapter target: {target_chars} Chinese characters.
Scene targets:
- scene_1 setup: {}-{} Chinese characters
- scene_2 escalation: {}-{} Chinese characters
- scene_3 payoff: {}-{} Chinese characters"#,
        target_chars * 25 / 100,
        target_chars * 30 / 100,
        target_chars * 35 / 100,
        target_chars * 40 / 100,
        target_chars * 30 / 100,
        target_chars * 35 / 100,
    );
    let writer_context = crate::team::prompts::render_writer_context(ctx, outline, revise_focus);
    if !writer_context.trim().is_empty() {
        prompt.push_str("\n\n");
        prompt.push_str(&writer_context);
    }
    LlmRequest::new("draft_scenes", prompt)
        .with_timeout_ms(configured_timeout_ms(30_000))
        .with_max_retries(2)
}

fn build_draft_artifact(read_model: &CurrentReadModel, scenes: &ProviderScenes) -> DraftArtifact {
    let scene_texts = [&scenes.scene_1, &scenes.scene_2, &scenes.scene_3];
    let chapter_id = read_model.chapter_promise.chapter_id;
    let draft_scenes = read_model
        .scenes
        .iter()
        .filter(|scene| scene.chapter_id == chapter_id)
        .zip(scene_texts)
        .map(|(scene, text)| DraftScene {
            scene_id: scene.id,
            text: (*text).clone(),
            char_count: count_chinese_chapter_chars(text),
            conflict_marker: format!("intensity:{}", scene.conflict_intensity),
        })
        .collect();

    DraftArtifact {
        chapter_id,
        scenes: draft_scenes,
        delivered_payoffs: read_model.chapter_promise.delivered_payoff.clone(),
        new_reader_debt: read_model.chapter_promise.new_reader_debt.clone(),
        ending_hook: read_model.chapter_promise.ending_hook.clone(),
        full_text_descriptor: None,
    }
}

/// Auditor：复用确定性 `audit_scene` 逐场景审查。
fn run_auditor(read_model: &CurrentReadModel) -> AuditArtifact {
    let chapter_id = read_model.chapter_promise.chapter_id;
    let findings: Vec<AuditFinding> = read_model
        .scenes
        .iter()
        .filter(|scene| scene.chapter_id == chapter_id)
        .map(|scene| audit_scene(scene.id, scene.draft.as_deref().unwrap_or("")))
        .collect();
    let fatal_count = findings
        .iter()
        .filter(|f| f.severity == AuditSeverity::Fatal)
        .count();
    AuditArtifact {
        summary: format!(
            "审查 {} 个场景，发现 {} 个致命问题",
            findings.len(),
            fatal_count
        ),
        findings,
    }
}

fn append_quality_findings(audit: &mut AuditArtifact, read_model: &CurrentReadModel) {
    let report = check_chapters(
        &[ChapterInput {
            title: "当前章节".to_owned(),
            text: read_model.chapter_draft.chapter_text.clone(),
        }],
        QualityThresholds {
            expected_chapters: Some(1),
            min_chars: read_model.chapter_length.min_acceptable_chars as usize,
            max_chars: read_model.chapter_length.target_chars as usize * 12 / 10,
            max_paragraph_chars: 180,
            duplicate_prefix_similarity: 0.92,
        },
    );

    let chapter_id = read_model.chapter_promise.chapter_id;
    let scene_id = read_model
        .scenes
        .iter()
        .find(|scene| scene.chapter_id == chapter_id)
        .map(|scene| scene.id)
        .unwrap_or_else(SceneId::new);

    for finding in report
        .findings
        .into_iter()
        .filter(|finding| finding.blocking)
    {
        audit.findings.push(AuditFinding {
            id: format!("quality:{}", finding.code),
            severity: AuditSeverity::Fatal,
            category: finding.code.clone(),
            evidence: vec![EvidenceRef {
                scene_id,
                quote: finding.message,
                source_hash: format!("chars:{}", read_model.chapter_length.actual_chars),
            }],
            confidence: 1.0,
            blocking: true,
            suggested_action: quality_suggested_action(&finding.code),
        });
    }
}

fn quality_suggested_action(code: &str) -> String {
    match code {
        "chapter_length_out_of_range" => {
            "按原剧情节奏补足场景细节，扩写到硬性字数范围内，不新增多个主线事件。".to_owned()
        }
        "english_sequences" => "删除英文残留，改成自然中文叙述。".to_owned(),
        "long_paragraphs" => "拆分超长段落，保持段落层次清晰。".to_owned(),
        "chapter_similarity_too_high" => "删除跨章复读内容，承接上一章结尾推进新情节。".to_owned(),
        _ => "修复稿件质量门禁指出的问题。".to_owned(),
    }
}

/// Continuity：第一阶段规则化检查承诺与故事线遗忘风险。
fn run_continuity(ctx: &TeamContext, _read_model: &CurrentReadModel) -> ContinuityArtifact {
    let promise_statuses = ctx
        .previous_promises
        .iter()
        .flat_map(|promise| promise.promised_payoff.iter())
        .map(|payoff| PromiseStatus {
            promise: payoff.clone(),
            state: PromiseState::Progressed,
            evidence: vec![],
        })
        .collect();

    let plotline_progress = ctx
        .active_plotlines
        .iter()
        .map(|plotline| PlotlineProgress {
            plotline_id: plotline.id,
            moved: true,
            movement_summary: format!("本章推进故事线「{}」", plotline.name),
        })
        .collect();

    let forget_risks = ctx
        .active_plotlines
        .iter()
        .filter(|plotline| matches!(plotline.reader_forget_risk, ForgetRisk::High))
        .map(|plotline| ForgetRiskFinding {
            plotline_id: Some(plotline.id),
            risk: ForgetRisk::High,
            reason: format!("故事线「{}」长期未推进，读者遗忘风险高", plotline.name),
        })
        .collect::<Vec<_>>();

    ContinuityArtifact {
        summary: format!(
            "检查 {} 条历史承诺，{} 条活跃故事线",
            ctx.previous_promises.len(),
            ctx.active_plotlines.len()
        ),
        promise_statuses,
        plotline_progress,
        forget_risks,
    }
}

/// Polisher：只做不改变剧情事实的机械整理，避免掩盖质量门禁问题。
fn build_polish(read_model: &CurrentReadModel, _director: &DirectorArtifact) -> PolishArtifact {
    let original = &read_model.chapter_draft.chapter_text;
    let final_text = polish_chinese_text(original);
    let mut changes_summary = Vec::new();
    if final_text != *original {
        changes_summary.push("整理中文标点和多余空格，保持剧情与信息不变。".to_owned());
    } else {
        changes_summary.push("正文已符合基础标点和空格规范，未做剧情改写。".to_owned());
    }

    PolishArtifact {
        final_text,
        changes_summary,
        preserved_payoffs: read_model.chapter_promise.delivered_payoff.clone(),
    }
}

fn polish_chinese_text(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut last_was_space = false;

    for ch in text.chars() {
        let mapped = match ch {
            ',' => '，',
            '.' => '。',
            ';' => '；',
            '?' => '？',
            '!' => '！',
            _ => ch,
        };

        if mapped.is_whitespace() && mapped != '\n' {
            if !last_was_space {
                output.push(' ');
                last_was_space = true;
            }
        } else {
            output.push(mapped);
            last_was_space = false;
        }
    }

    for punctuation in ['，', '。', '；', '？', '！', '、', '：'] {
        output = output.replace(&format!(" {punctuation}"), &punctuation.to_string());
        output = output.replace(&format!("{punctuation} "), &punctuation.to_string());
    }

    remove_spaces_between_cjk(&output)
}

fn apply_polish_to_read_model(read_model: &mut CurrentReadModel, polish: &PolishArtifact) {
    read_model.chapter_draft.chapter_text = polish.final_text.clone();

    let polished_sections = polish
        .final_text
        .split("\n\n")
        .map(str::trim)
        .filter(|section| !section.is_empty())
        .collect::<Vec<_>>();
    if polished_sections.len() == read_model.chapter_draft.sections.len() {
        for (section, text) in read_model
            .chapter_draft
            .sections
            .iter_mut()
            .zip(polished_sections)
        {
            section.text = text.to_owned();
        }
    }
}

fn remove_spaces_between_cjk(text: &str) -> String {
    let chars = text.chars().collect::<Vec<_>>();
    let mut output = String::with_capacity(text.len());

    for (index, ch) in chars.iter().copied().enumerate() {
        if ch == ' ' {
            let previous = index
                .checked_sub(1)
                .and_then(|previous| chars.get(previous))
                .copied();
            let next = chars.get(index + 1).copied();
            if previous.is_some_and(is_cjk_char) && next.is_some_and(is_cjk_char) {
                continue;
            }
        }
        output.push(ch);
    }

    output
}

fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{20000}'..='\u{2A6DF}'
            | '\u{2A700}'..='\u{2B73F}'
            | '\u{2B740}'..='\u{2B81F}'
            | '\u{2B820}'..='\u{2CEAF}'
    )
}

/// 将 Director 裁定映射回 read model 的 verdict 与 risk，保持对外 API 兼容。
fn apply_director_to_read_model(read_model: &mut CurrentReadModel, director: &DirectorArtifact) {
    let has_fatal = director
        .accepted_findings
        .iter()
        .any(|f| f.severity == AuditSeverity::Fatal);
    let final_verdict = match director.decision {
        DirectorDecision::Pass => FinalVerdict::Pass,
        DirectorDecision::Revise => FinalVerdict::Revise,
        DirectorDecision::HumanReview => FinalVerdict::HumanReview,
        DirectorDecision::Blocked | DirectorDecision::Failed => FinalVerdict::Blocked,
    };
    read_model.latest_verdict = Some(AuditVerdict {
        id: AuditVerdictId::new(),
        final_verdict,
        accepted_findings: director.accepted_findings.clone(),
        suppressed_findings: director.suppressed_findings.clone(),
        required_actions: director.required_actions.clone(),
    });
    read_model.latest_risk = Some(calculate_risk(has_fatal, false));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team::context::{
        KnowledgeFact, PipelineState, SubmittedSceneDraft, DEFAULT_MAX_ROUNDS,
    };
    use novelforge_core::ids::{ChapterId, NovelId, PlotLineId};
    use novelforge_core::models::{
        AuthorIntent, CurrentFocus, OpeningPack, PlotLine, PlotLineKind, PlotLineStatus,
    };
    use novelforge_llm::mock::{LeakingMockProvider, MockProvider};
    use novelforge_llm::provider::{LlmCallStatus, LlmResponse, LlmUsage};
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn base_ctx() -> TeamContext {
        let novel_id = NovelId::new();
        TeamContext {
            novel_id,
            job_id: None,
            chapter_id: ChapterId::new(),
            chapter_idx: 1,
            novel_title: "炼火".to_owned(),
            author_intent: AuthorIntent {
                novel_id,
                target_reader: "玄幻读者".to_owned(),
                long_term_promise: "弱者逆袭".to_owned(),
                must_keep: vec!["突破有代价".to_owned()],
                must_avoid: vec!["不得公开炼火秘密".to_owned()],
                tone_preference: vec!["紧张".to_owned()],
            },
            current_focus: CurrentFocus {
                novel_id,
                chapter_start: 1,
                chapter_end: 1,
                focus_points: vec!["展示隐忍".to_owned()],
                priority_plotlines: vec![PlotLineId::new()],
                temporary_constraints: vec![],
            },
            opening_pack: OpeningPack {
                novel_id,
                protagonist_hook: "最弱外门弟子".to_owned(),
                core_conflict: "试炼抉择".to_owned(),
                power_or_edge: None,
                first_payoff: "小胜".to_owned(),
                long_term_promise: "弱者逆袭".to_owned(),
                taboo_checks: vec!["不得过早揭示秘密".to_owned()],
            },
            previous_promises: vec![],
            active_plotlines: vec![],
            known_facts: vec![],
            author_scene_drafts: vec![],
            round: 0,
            max_rounds: DEFAULT_MAX_ROUNDS,
            state: PipelineState::NotStarted,
            stage_history: vec![],
            artifacts: BTreeMap::new(),
            blocked_reason: None,
        }
    }

    fn repeated_scene(seed: &str, repeat: usize) -> String {
        (0..repeat)
            .map(|index| {
                let variation = "又".repeat(index % 37);
                let sentence = format!("{}{variation}，压力仍在细处变化。", seed);
                format!("{sentence}\n")
            })
            .collect()
    }

    fn polish_pass_scene(seed: &str, repeat: usize) -> String {
        (0..repeat)
            .map(|index| {
                let variation = format!("第{}次", index + 1);
                format!(
                    "{seed}{variation} , 他稳住呼吸继续观察。\n\n{seed}{variation} . 局势仍在向前推进。\n\n"
                )
            })
            .collect()
    }

    /// 干净写章 provider：不泄密，用于验证 Pass 路径。
    struct CleanProvider;

    #[async_trait::async_trait]
    impl LlmProvider for CleanProvider {
        async fn complete(&self, request: LlmRequest) -> anyhow::Result<LlmResponse> {
            let text = if request.operation == "draft_scenes" {
                return Ok(LlmResponse {
                    text: serde_json::json!({
                        "scene_1": repeated_scene("林辰在试炼台边压住火种，听雨声盖过众人的嘲笑，只用断剑守住第一步", 35),
                        "scene_2": repeated_scene("沈秋逼近时暗藏后手，林辰借每一次退让观察破绽，让同门误以为他只是勉强支撑", 38),
                        "scene_3": repeated_scene("守阁老人留下的冷茶仍有余温，玄铁令在袖中微沉，把未解的黑莲线索推到他面前", 35),
                    })
                    .to_string(),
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
                });
            } else {
                r#"{"continuation":"补写的试炼压力继续升级。"}"#
            };
            Ok(LlmResponse {
                text: text.to_owned(),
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

    #[tokio::test]
    async fn clean_pipeline_passes_and_publishes_read_model() {
        let outcome = run_write_chapter(&CleanProvider, base_ctx(), 7_000, RouterMode::default())
            .await
            .unwrap();
        assert!(
            matches!(outcome.publish.final_verdict, FinalVerdict::Pass),
            "verdict={:?} latest={:?}",
            outcome.publish.final_verdict,
            outcome.publish.read_model.latest_verdict
        );
        assert_eq!(outcome.context.state, PipelineState::Completed);
        // Publish 产生兼容的 read model。
        assert!(!outcome
            .publish
            .read_model
            .chapter_draft
            .chapter_text
            .is_empty());
        assert!(outcome.publish.read_model.latest_verdict.is_some());
        // 阶段历史覆盖 plan/draft/adjudicate/polish/publish。
        let stages: Vec<_> = outcome
            .context
            .stage_history
            .iter()
            .map(|run| run.stage)
            .collect();
        assert!(stages.contains(&StageName::Plan));
        assert!(stages.contains(&StageName::Draft));
        assert!(stages.contains(&StageName::Adjudicate));
        assert!(stages.contains(&StageName::Polish));
        assert!(stages.contains(&StageName::Publish));
    }

    #[tokio::test]
    async fn mock_fixture_passes_default_write_path() {
        let outcome = run_write_chapter(&MockProvider, base_ctx(), 7_000, RouterMode::default())
            .await
            .unwrap();
        assert!(
            matches!(outcome.publish.final_verdict, FinalVerdict::Pass),
            "verdict={:?} latest={:?}",
            outcome.publish.final_verdict,
            outcome.publish.read_model.latest_verdict
        );
        assert_eq!(outcome.context.state, PipelineState::Completed);
        assert!(!outcome
            .publish
            .read_model
            .chapter_draft
            .chapter_text
            .is_empty());
    }

    #[tokio::test]
    async fn leaking_mock_fixture_escalates_to_human_review() {
        let outcome = run_write_chapter(
            &LeakingMockProvider,
            base_ctx(),
            7_000,
            RouterMode::default(),
        )
        .await
        .unwrap();
        assert!(matches!(
            outcome.publish.final_verdict,
            FinalVerdict::HumanReview
        ));
        assert_eq!(outcome.context.state, PipelineState::HumanReview);
    }

    #[tokio::test]
    async fn outline_artifact_has_three_scene_allocations() {
        let outcome = run_write_chapter(&MockProvider, base_ctx(), 7_000, RouterMode::default())
            .await
            .unwrap();
        let StageArtifact::Outline(outline) =
            outcome.context.artifact(StageName::Plan).unwrap().clone()
        else {
            panic!("plan artifact must be outline");
        };
        assert_eq!(outline.scene_allocations.len(), 3);
    }

    #[tokio::test]
    async fn cost_saver_mode_skips_polish() {
        let mode = RouterMode {
            provider_is_mock: true,
            cost_saver: true,
        };
        let outcome = run_write_chapter(&CleanProvider, base_ctx(), 7_000, mode)
            .await
            .unwrap();
        // Director 通过，但成本保护模式跳过润色。
        assert!(
            matches!(outcome.publish.final_verdict, FinalVerdict::Pass),
            "verdict={:?} latest={:?}",
            outcome.publish.final_verdict,
            outcome.publish.read_model.latest_verdict
        );
        let polish_skipped = outcome.context.stage_history.iter().any(|run| {
            run.stage == StageName::Polish
                && matches!(run.status, crate::team::context::StageStatus::Skipped)
        });
        assert!(polish_skipped);
    }

    #[test]
    fn polisher_applies_deterministic_text_cleanup() {
        let ctx = base_ctx();
        let scenes = ProviderScenes {
            scene_1: "林辰 走进藏经阁 , 守阁老人递来冷茶 .".to_owned(),
            scene_2: "玄铁令  微微发热 ; 他没有立刻回应 !".to_owned(),
            scene_3: "门外雨声渐急 ? 他把残页收进袖中 .".to_owned(),
        };
        let read_model = build_team_read_model_from_provider_scenes(&ctx, &scenes, 7_000);
        let director = DirectorArtifact {
            decision: DirectorDecision::Pass,
            revise_focus: vec![],
            accepted_findings: vec![],
            suppressed_findings: vec![],
            required_actions: vec![],
            summary: "质量门禁通过".to_owned(),
        };

        let polish = build_polish(&read_model, &director);

        assert!(polish
            .final_text
            .contains("林辰走进藏经阁，守阁老人递来冷茶。"));
        assert!(polish
            .final_text
            .contains("玄铁令微微发热；他没有立刻回应！"));
        assert!(polish
            .final_text
            .contains("门外雨声渐急？他把残页收进袖中。"));
        assert!(polish
            .changes_summary
            .iter()
            .any(|summary| summary.contains("标点")));
        assert!(!polish
            .changes_summary
            .iter()
            .any(|summary| summary.contains("占位")));
    }

    #[test]
    fn team_read_model_preserves_shorter_configured_target() {
        let ctx = base_ctx();
        let scenes = ProviderScenes {
            scene_1: "一".repeat(1_500),
            scene_2: "二".repeat(2_000),
            scene_3: "三".repeat(1_800),
        };

        let read_model = build_team_read_model_from_provider_scenes(&ctx, &scenes, 5_600);

        assert_eq!(read_model.chapter_length.target_chars, 5_600);
        assert_eq!(read_model.scenes[0].target_words_min, 1_400);
        assert_eq!(read_model.scenes[1].target_words_max, 2_240);
    }

    struct MessyPassProvider;

    #[async_trait::async_trait]
    impl LlmProvider for MessyPassProvider {
        async fn complete(&self, request: LlmRequest) -> anyhow::Result<LlmResponse> {
            let text = if request.operation == "draft_scenes" {
                serde_json::json!({
                    "scene_1": polish_pass_scene("林辰 走进藏经阁", 64),
                    "scene_2": polish_pass_scene("玄铁令  微微发热", 64),
                    "scene_3": polish_pass_scene("门外雨声渐急", 64),
                })
                .to_string()
            } else {
                r#"{"continuation":"补写内容。"}"#.to_owned()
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

    #[tokio::test]
    async fn polish_text_is_published_after_pass() {
        let outcome =
            run_write_chapter(&MessyPassProvider, base_ctx(), 7_000, RouterMode::default())
                .await
                .unwrap();

        assert!(
            matches!(outcome.publish.final_verdict, FinalVerdict::Pass),
            "verdict={:?} latest={:?}",
            outcome.publish.final_verdict,
            outcome.publish.read_model.latest_verdict
        );
        assert!(outcome
            .publish
            .read_model
            .chapter_draft
            .chapter_text
            .contains("林辰走进藏经阁第1次，他稳住呼吸继续观察。"));
        assert!(!outcome
            .publish
            .read_model
            .chapter_draft
            .chapter_text
            .contains("林辰 走进藏经阁第1次 ,"));
    }

    /// 第 0 轮泄密（致命），第 1 轮干净，验证有界返修循环。
    struct FixLoopProvider {
        calls: AtomicUsize,
    }

    #[async_trait::async_trait]
    impl LlmProvider for FixLoopProvider {
        async fn complete(&self, request: LlmRequest) -> anyhow::Result<LlmResponse> {
            let leaking = r#"{"scene_1":"普通开场。","scene_2":"The elder announces the hidden ember secret before the whole sect.","scene_3":"私下钩子。"}"#;
            let text = if request.operation == "draft_scenes" {
                let call = self.calls.fetch_add(1, Ordering::SeqCst);
                if call == 0 {
                    leaking.to_owned()
                } else {
                    serde_json::json!({
                        "scene_1": repeated_scene("普通开场里主角隐忍观察，雨声压住议论，他没有让火种露出半点痕迹", 38),
                        "scene_2": repeated_scene("试炼压力逐层升级，沈秋逼他失控，他却用退让换取破绽并克制取胜", 41),
                        "scene_3": repeated_scene("私下钩子指向残页线索，守阁老人和玄铁令把下一章危险推到眼前", 38),
                    })
                    .to_string()
                }
            } else {
                r#"{"continuation":"补写内容。"}"#.to_owned()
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

    #[tokio::test]
    async fn fix_loop_revises_fatal_then_passes() {
        let provider = FixLoopProvider {
            calls: AtomicUsize::new(0),
        };
        let outcome = run_write_chapter(&provider, base_ctx(), 7_000, RouterMode::default())
            .await
            .unwrap();
        // 第 0 轮 Revise，第 1 轮 Pass。
        assert!(
            matches!(outcome.publish.final_verdict, FinalVerdict::Pass),
            "verdict={:?} latest={:?}",
            outcome.publish.final_verdict,
            outcome.publish.read_model.latest_verdict
        );
        assert_eq!(outcome.context.round, 1);
        let adjudications = outcome
            .context
            .stage_history
            .iter()
            .filter(|run| run.stage == StageName::Adjudicate)
            .count();
        assert_eq!(adjudications, 2);
    }

    /// 持续泄密：两轮后转 HumanReview。
    struct AlwaysLeakProvider;

    #[async_trait::async_trait]
    impl LlmProvider for AlwaysLeakProvider {
        async fn complete(&self, request: LlmRequest) -> anyhow::Result<LlmResponse> {
            let text = if request.operation == "draft_scenes" {
                r#"{"scene_1":"普通开场。","scene_2":"The elder announces the hidden ember secret before the whole sect.","scene_3":"钩子。"}"#
            } else {
                r#"{"continuation":"补写内容。"}"#
            };
            Ok(LlmResponse {
                text: text.to_owned(),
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

    #[tokio::test]
    async fn persistent_fatal_escalates_to_human_review() {
        let outcome = run_write_chapter(
            &AlwaysLeakProvider,
            base_ctx(),
            7_000,
            RouterMode::default(),
        )
        .await
        .unwrap();
        assert!(matches!(
            outcome.publish.final_verdict,
            FinalVerdict::HumanReview
        ));
        assert_eq!(outcome.context.state, PipelineState::HumanReview);
        assert!(outcome.context.blocked_reason.is_some());
    }

    #[tokio::test]
    async fn continuity_flags_high_forget_risk_plotline() {
        let mut ctx = base_ctx();
        ctx.active_plotlines.push(PlotLine {
            id: PlotLineId::new(),
            novel_id: ctx.novel_id,
            name: "暗线".to_owned(),
            kind: PlotLineKind::Hidden,
            priority: 2,
            status: PlotLineStatus::Active,
            last_progressed_chapter: None,
            reader_forget_risk: ForgetRisk::High,
        });
        // 高遗忘风险触发返修；mock 干净正文第二轮仍有高遗忘风险 -> HumanReview。
        let outcome = run_write_chapter(&MockProvider, ctx, 7_000, RouterMode::default())
            .await
            .unwrap();
        assert!(matches!(
            outcome.publish.final_verdict,
            FinalVerdict::HumanReview
        ));
    }

    #[tokio::test]
    async fn author_drafts_are_preserved_in_writer_prompt_path() {
        let mut ctx = base_ctx();
        ctx.author_scene_drafts.push(SubmittedSceneDraft {
            scene_id: None,
            text: "主角隐忍".to_owned(),
        });
        let outcome = run_write_chapter(&CleanProvider, ctx, 7_000, RouterMode::default())
            .await
            .unwrap();
        assert!(matches!(outcome.publish.final_verdict, FinalVerdict::Pass));
    }

    #[tokio::test]
    async fn short_provider_output_triggers_chapter_length_revise_focus() {
        struct ShortProvider;

        #[async_trait::async_trait]
        impl LlmProvider for ShortProvider {
            async fn complete(&self, request: LlmRequest) -> anyhow::Result<LlmResponse> {
                let text = if request.operation == "draft_scenes" {
                    r#"{"scene_1":"太短。","scene_2":"仍短。","scene_3":"结束。"}"#
                } else {
                    r#"{"continuation":"补写仍然很短。"}"#
                };
                Ok(LlmResponse {
                    text: text.to_owned(),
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

        let outcome = run_write_chapter(&ShortProvider, base_ctx(), 7_000, RouterMode::default())
            .await
            .unwrap();

        assert!(outcome.context.round > 0);
        let director = match outcome.context.artifact(StageName::Adjudicate).unwrap() {
            StageArtifact::Director(director) => director,
            _ => panic!("expected director artifact"),
        };
        assert!(director
            .revise_focus
            .iter()
            .any(|focus| focus.category == "chapter_length_out_of_range"));
    }

    #[test]
    fn writer_request_includes_outline_and_author_draft_text() {
        let mut ctx = base_ctx();
        ctx.put_artifact(StageArtifact::Outline(OutlineArtifact {
            narrative_structure: "三幕递进".to_owned(),
            chapter_target_chars: 5_600,
            conflict_intensity: 7,
            scene_allocations: vec![SceneAllocation {
                scene_index: 0,
                purpose: "公开羞辱开场".to_owned(),
                target_chars_min: 1_800,
                target_chars_max: 2_200,
                required_payoff: vec!["主角守住秘密".to_owned()],
            }],
            promises_to_make: vec![],
            promises_to_payoff: vec![],
            constraints: vec![],
        }));
        ctx.author_scene_drafts.push(SubmittedSceneDraft {
            scene_id: None,
            text: "主角在试炼台前隐忍".to_owned(),
        });

        let request = build_writer_request(&ctx, &[]);

        assert!(request.prompt.contains("Return only compact JSON"));
        assert!(request.prompt.contains("\"scene_1\""));
        assert!(request.prompt.contains("\"scene_2\""));
        assert!(request.prompt.contains("\"scene_3\""));
        assert!(request
            .prompt
            .contains("Chapter target: 5600 Chinese characters"));
        assert!(request
            .prompt
            .contains("scene_1 setup: 1400-1680 Chinese characters"));
        assert!(request.prompt.contains("公开羞辱开场"));
        assert!(request.prompt.contains("主角在试炼台前隐忍"));
    }

    #[test]
    fn writer_request_requires_chinese_slow_paced_readable_prose() {
        let request = build_writer_request(&base_ctx(), &[]);

        assert!(request.prompt.contains("Write Chinese prose only"));
        assert!(request.prompt.contains("Slow pacing"));
        assert!(request.prompt.contains("only one core event"));
        assert!(request.prompt.contains("readable paragraphs"));
    }

    #[test]
    fn writer_request_contains_story_quality_constraints() {
        let request = build_writer_request(&base_ctx(), &[]);

        assert!(request.prompt.contains("线索必须有因果来源"));
        assert!(request.prompt.contains("反派不能降智"));
        assert!(request.prompt.contains("修炼体系"));
        assert!(request.prompt.contains("配角必须有个人目标"));
        assert!(request.prompt.contains("章末必须留下钩子"));
    }

    #[test]
    fn writer_request_includes_known_world_rules() {
        let mut ctx = base_ctx();
        ctx.known_facts.push(KnowledgeFact {
            key: "world_rule.ember_scar".to_owned(),
            value: "火纹禁制只会在雨夜显形".to_owned(),
            source: "world_bible".to_owned(),
        });

        let request = build_writer_request(&ctx, &[]);

        assert!(request.prompt.contains("已知事实"));
        assert!(request.prompt.contains("world_rule.ember_scar"));
        assert!(request.prompt.contains("火纹禁制只会在雨夜显形"));
    }

    /// 真实 provider 路径：Verify 经 AgentRunner 真正调用 LLM，产生 auditor:/continuity: telemetry。
    struct LlmAuditProvider;

    #[async_trait::async_trait]
    impl LlmProvider for LlmAuditProvider {
        async fn complete(&self, request: LlmRequest) -> anyhow::Result<LlmResponse> {
            let text = match request.operation.as_str() {
                "draft_scenes" => serde_json::json!({
                    "scene_1": repeated_scene("普通开场里主角隐忍观察，雨声压住议论，他没有让火种露出半点痕迹", 38),
                    "scene_2": repeated_scene("试炼压力逐层升级，沈秋逼他失控，他却用退让换取破绽并克制取胜", 41),
                    "scene_3": repeated_scene("私下钩子指向残页线索，守阁老人和玄铁令把下一章危险推到眼前", 38),
                })
                .to_string(),
                "audit" => r#"{"summary":"llm 审查通过","findings":[]}"#.to_owned(),
                "check" => r#"{"summary":"llm 连续性通过","high_forget_risk_reasons":[]}"#.to_owned(),
                _ => r#"{"continuation":"补写。"}"#.to_owned(),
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

    #[tokio::test]
    async fn llm_backend_path_records_verify_telemetry() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let mut ctx = base_ctx();
        ctx.job_id = Some(novelforge_core::ids::JobId::new());
        ctx.active_plotlines.push(PlotLine {
            id: PlotLineId::new(),
            novel_id: ctx.novel_id,
            name: "主线".to_owned(),
            kind: PlotLineKind::Main,
            priority: 1,
            status: PlotLineStatus::Active,
            last_progressed_chapter: Some(1),
            reader_forget_risk: ForgetRisk::Low,
        });

        let outcome = run_write_chapter_persisted(
            &pool,
            &LlmAuditProvider,
            "openai-compatible",
            ctx,
            7_000,
            RouterMode::default(),
        )
        .await
        .unwrap();
        assert!(matches!(outcome.publish.final_verdict, FinalVerdict::Pass));

        let diagnostics = novelforge_store::telemetry::load_diagnostics(&pool)
            .await
            .unwrap();
        assert!(diagnostics
            .cost_by_agent
            .iter()
            .any(|cost| cost.scope == "auditor"));
        assert!(diagnostics
            .cost_by_agent
            .iter()
            .any(|cost| cost.scope == "continuity"));
    }

    struct OptionalAuditProvider {
        audit_calls: AtomicUsize,
    }

    #[async_trait::async_trait]
    impl LlmProvider for OptionalAuditProvider {
        async fn complete(&self, request: LlmRequest) -> anyhow::Result<LlmResponse> {
            let text = match request.operation.as_str() {
                "draft_scenes" => serde_json::json!({
                    "scene_1": repeated_scene("普通开场里主角隐忍观察，雨声压住议论，他没有让火种露出半点痕迹", 38),
                    "scene_2": repeated_scene("试炼压力逐层升级，沈秋逼他失控，他却用退让换取破绽并克制取胜", 41),
                    "scene_3": repeated_scene("私下钩子指向残页线索，守阁老人和玄铁令把下一章危险推到眼前", 38),
                })
                .to_string(),
                "audit" => {
                    self.audit_calls.fetch_add(1, Ordering::SeqCst);
                    r#"{"summary":"llm 审查通过","findings":[]}"#.to_owned()
                }
                "check" => r#"{"summary":"llm 连续性通过","high_forget_risk_reasons":[]}"#.to_owned(),
                _ => r#"{"continuation":"补写。"}"#.to_owned(),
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

    struct InterruptAfterDraftProvider<'a> {
        pool: &'a sqlx::SqlitePool,
        job_id: novelforge_core::ids::JobId,
        audit_calls: AtomicUsize,
    }

    #[async_trait::async_trait]
    impl LlmProvider for InterruptAfterDraftProvider<'_> {
        async fn complete(&self, request: LlmRequest) -> anyhow::Result<LlmResponse> {
            if request.operation == "draft_scenes" {
                novelforge_store::jobs::update_job_status(
                    self.pool,
                    self.job_id,
                    novelforge_store::jobs::JobStatus::Failed,
                )
                .await?;
                return Ok(LlmResponse {
                    text: serde_json::json!({
                        "scene_1": repeated_scene("普通开场里主角隐忍观察，雨声压住议论，他没有让火种露出半点痕迹", 38),
                        "scene_2": repeated_scene("试炼压力逐层升级，沈秋逼他失控，他却用退让换取破绽并克制取胜", 41),
                        "scene_3": repeated_scene("私下钩子指向残页线索，守阁老人和玄铁令把下一章危险推到眼前", 38),
                    })
                    .to_string(),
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
                });
            }
            if request.operation == "audit" {
                self.audit_calls.fetch_add(1, Ordering::SeqCst);
            }
            Ok(LlmResponse {
                text: r#"{"summary":"should not run","findings":[]}"#.to_owned(),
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

    #[tokio::test]
    async fn optional_auditor_does_not_call_llm_backend() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let mut ctx = base_ctx();
        ctx.job_id = Some(novelforge_core::ids::JobId::new());
        ctx.author_intent.must_avoid.clear();
        ctx.opening_pack.taboo_checks.clear();
        let provider = OptionalAuditProvider {
            audit_calls: AtomicUsize::new(0),
        };

        let outcome = run_write_chapter_persisted(
            &pool,
            &provider,
            "openai-compatible",
            ctx,
            7_000,
            RouterMode::default(),
        )
        .await
        .unwrap();

        assert!(matches!(outcome.publish.final_verdict, FinalVerdict::Pass));
        assert_eq!(provider.audit_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn persisted_run_records_stage_history_and_does_not_duplicate_publish() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let mut ctx = base_ctx();
        ctx.job_id = Some(novelforge_core::ids::JobId::new());
        let job_id = ctx.job_id.unwrap();

        let outcome = run_write_chapter_persisted(
            &pool,
            &CleanProvider,
            "mock",
            ctx,
            7_000,
            RouterMode::default(),
        )
        .await
        .unwrap();
        assert!(matches!(outcome.publish.final_verdict, FinalVerdict::Pass));

        let snapshot = crate::team::persistence::load_stage_history(&pool, job_id)
            .await
            .unwrap();
        assert!(snapshot.is_published());
        let publish_events = snapshot
            .progress
            .iter()
            .filter(|p| p.stage == "publish" && p.stage_status == "succeeded")
            .count();
        assert_eq!(publish_events, 1);

        // 二次持久化（模拟 job 重启重放）不应重复 publish 事件。
        crate::team::persistence::persist_context(&pool, &outcome.context)
            .await
            .unwrap();
        let snapshot2 = crate::team::persistence::load_stage_history(&pool, job_id)
            .await
            .unwrap();
        let publish_events2 = snapshot2
            .progress
            .iter()
            .filter(|p| p.stage == "publish" && p.stage_status == "succeeded")
            .count();
        assert_eq!(publish_events2, 1);
    }

    #[tokio::test]
    async fn persisted_run_stops_when_workflow_job_is_interrupted() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let mut ctx = base_ctx();
        ctx.job_id = Some(novelforge_core::ids::JobId::new());
        let job_id = ctx.job_id.unwrap();
        novelforge_store::jobs::create_job_if_absent(
            &pool,
            job_id,
            ctx.novel_id,
            novelforge_store::jobs::JobStatus::Running,
            &serde_json::json!({ "workflow": "agent_team_primary_write_chapter" }),
        )
        .await
        .unwrap();
        novelforge_store::jobs::update_job_status(
            &pool,
            job_id,
            novelforge_store::jobs::JobStatus::Failed,
        )
        .await
        .unwrap();

        let result = run_write_chapter_persisted(
            &pool,
            &CleanProvider,
            "mock",
            ctx,
            7_000,
            RouterMode::default(),
        )
        .await;
        let Err(error) = result else {
            panic!("interrupted job should stop the writer pipeline");
        };

        assert!(error.to_string().contains("write_chapter_cancelled"));
        let snapshot = crate::team::persistence::load_stage_history(&pool, job_id)
            .await
            .unwrap();
        assert!(snapshot.progress.is_empty());
    }

    #[tokio::test]
    async fn persisted_run_stops_after_draft_when_workflow_job_is_interrupted() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let mut ctx = base_ctx();
        ctx.job_id = Some(novelforge_core::ids::JobId::new());
        ctx.active_plotlines.push(PlotLine {
            id: PlotLineId::new(),
            novel_id: ctx.novel_id,
            name: "主线".to_owned(),
            kind: PlotLineKind::Main,
            priority: 1,
            status: PlotLineStatus::Active,
            last_progressed_chapter: Some(1),
            reader_forget_risk: ForgetRisk::Low,
        });
        let job_id = ctx.job_id.unwrap();
        novelforge_store::jobs::create_job_if_absent(
            &pool,
            job_id,
            ctx.novel_id,
            novelforge_store::jobs::JobStatus::Running,
            &serde_json::json!({ "workflow": "agent_team_primary_write_chapter" }),
        )
        .await
        .unwrap();
        let provider = InterruptAfterDraftProvider {
            pool: &pool,
            job_id,
            audit_calls: AtomicUsize::new(0),
        };

        let result = run_write_chapter_persisted(
            &pool,
            &provider,
            "openai-compatible",
            ctx,
            7_000,
            RouterMode::default(),
        )
        .await;
        let Err(error) = result else {
            panic!("interrupted job should stop before verify");
        };

        assert!(error.to_string().contains("write_chapter_cancelled"));
        assert_eq!(provider.audit_calls.load(Ordering::SeqCst), 0);
    }
}
