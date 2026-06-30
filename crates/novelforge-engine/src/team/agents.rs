//! LLM 驱动的 Verify / Adjudicate Agent，带确定性兜底。
//!
//! 真实 provider 下经 [`AgentRunner`] 调用 LLM 并记录 telemetry（产生
//! `auditor:audit`、`continuity:check`、`director:adjudicate` 等 operation 前缀）；
//! provider 不支持该操作或返回非法 JSON 时，回退到确定性实现，保证 Mock 路径稳定。

use novelforge_core::api::CurrentReadModel;
use novelforge_core::ids::NovelId;
use novelforge_core::models::{AuditFinding, AuditSeverity, EvidenceRef, ForgetRisk};
use novelforge_llm::provider::LlmProvider;
use serde::Deserialize;
use sqlx::SqlitePool;

use crate::agent_runtime::AgentKind;
use crate::team::artifacts::{
    AuditArtifact, ContinuityArtifact, DirectorArtifact, DirectorDecision, ForgetRiskFinding,
    ReviseFocus,
};
use crate::team::context::TeamContext;
use crate::team::director::{adjudicate, DirectorInput};
use crate::team::prompts;
use crate::team::registry::AgentRegistry;
use crate::team::runner::AgentRunner;

/// LLM Agent 调用所需的运行期上下文（数据库连接与 provider 类型）。
pub struct AgentBackend<'a> {
    pub pool: &'a SqlitePool,
    pub provider_kind: &'a str,
    pub novel_id: Option<NovelId>,
}

// ---------- Auditor ----------

#[derive(Debug, Deserialize)]
struct AuditorLlmFinding {
    severity: String,
    category: String,
    quote: String,
    #[serde(default)]
    confidence: f32,
    suggested_action: String,
}

#[derive(Debug, Deserialize)]
struct AuditorLlmOutput {
    findings: Vec<AuditorLlmFinding>,
    summary: String,
}

fn severity_from_str(value: &str) -> AuditSeverity {
    match value.trim().to_ascii_lowercase().as_str() {
        "fatal" => AuditSeverity::Fatal,
        "important" => AuditSeverity::Important,
        _ => AuditSeverity::Suggestion,
    }
}

/// 在章节场景中查找包含 `quote` 的场景，构造带 source_hash 的证据。
/// 找不到时返回空证据（Director 会据此 suppress 该 finding）。
fn evidence_for_quote(read_model: &CurrentReadModel, quote: &str) -> Vec<EvidenceRef> {
    if quote.trim().is_empty() {
        return vec![];
    }
    let chapter_id = read_model.chapter_promise.chapter_id;
    read_model
        .scenes
        .iter()
        .filter(|scene| scene.chapter_id == chapter_id)
        .find_map(|scene| {
            let text = scene.draft.as_deref().unwrap_or("");
            text.contains(quote).then(|| EvidenceRef {
                scene_id: scene.id,
                quote: quote.to_owned(),
                source_hash: format!("len:{}", text.len()),
            })
        })
        .map(|evidence| vec![evidence])
        .unwrap_or_default()
}

fn map_auditor_output(read_model: &CurrentReadModel, output: AuditorLlmOutput) -> AuditArtifact {
    let findings = output
        .findings
        .into_iter()
        .enumerate()
        .map(|(index, finding)| {
            let severity = severity_from_str(&finding.severity);
            let blocking = severity == AuditSeverity::Fatal;
            AuditFinding {
                id: format!("auditor:llm:{index}"),
                severity,
                category: finding.category,
                evidence: evidence_for_quote(read_model, &finding.quote),
                confidence: finding.confidence.clamp(0.0, 1.0),
                blocking,
                suggested_action: finding.suggested_action,
            }
        })
        .collect();
    AuditArtifact {
        findings,
        summary: output.summary,
    }
}

/// Auditor：LLM 优先，失败回退到确定性 `run_auditor`。
pub async fn audit(
    backend: Option<&AgentBackend<'_>>,
    provider: &dyn LlmProvider,
    ctx: &TeamContext,
    read_model: &CurrentReadModel,
    deterministic: impl Fn(&CurrentReadModel) -> AuditArtifact,
) -> AuditArtifact {
    if let Some(backend) = backend {
        let registry = AgentRegistry::default();
        if let Some(definition) = registry.definition(AgentKind::Auditor) {
            let draft_text = read_model.chapter_draft.chapter_text.clone();
            let prompt = format!(
                "{}\n\n{}",
                prompts::render_common_header(definition, ctx),
                prompts::render_auditor_context(ctx, &draft_text)
            );
            let runner = AgentRunner::new(Some(backend.pool), backend.novel_id);
            if let Ok(Ok(output)) = runner
                .run::<AuditorLlmOutput>(
                    provider,
                    AgentKind::Auditor,
                    "audit",
                    &prompt,
                    backend.provider_kind,
                )
                .await
            {
                return map_auditor_output(read_model, output.parsed);
            }
        }
    }
    deterministic(read_model)
}

// ---------- Continuity ----------

#[derive(Debug, Deserialize)]
struct ContinuityLlmOutput {
    summary: String,
    #[serde(default)]
    high_forget_risk_reasons: Vec<String>,
}

/// Continuity：LLM 优先，失败回退到确定性实现。
pub async fn check_continuity(
    backend: Option<&AgentBackend<'_>>,
    provider: &dyn LlmProvider,
    ctx: &TeamContext,
    read_model: &CurrentReadModel,
    deterministic: impl Fn(&TeamContext, &CurrentReadModel) -> ContinuityArtifact,
) -> ContinuityArtifact {
    if let Some(backend) = backend {
        let registry = AgentRegistry::default();
        if let Some(definition) = registry.definition(AgentKind::Continuity) {
            let draft_text = read_model.chapter_draft.chapter_text.clone();
            let prompt = format!(
                "{}\n\n{}",
                prompts::render_common_header(definition, ctx),
                prompts::render_continuity_context(ctx, &draft_text)
            );
            let runner = AgentRunner::new(Some(backend.pool), backend.novel_id);
            if let Ok(Ok(output)) = runner
                .run::<ContinuityLlmOutput>(
                    provider,
                    AgentKind::Continuity,
                    "check",
                    &prompt,
                    backend.provider_kind,
                )
                .await
            {
                // 以确定性结果为基底，叠加 LLM 标记的高遗忘风险，避免漏掉规则化检查。
                let mut artifact = deterministic(ctx, read_model);
                artifact.summary = output.parsed.summary;
                for reason in output.parsed.high_forget_risk_reasons {
                    let plotline_id = ctx.active_plotlines.first().map(|plotline| plotline.id);
                    artifact.forget_risks.push(ForgetRiskFinding {
                        plotline_id,
                        risk: ForgetRisk::High,
                        reason,
                    });
                }
                return artifact;
            }
        }
    }
    deterministic(ctx, read_model)
}

// ---------- Director ----------

#[derive(Debug, Deserialize)]
struct DirectorLlmDecision {
    decision: String,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    revise_instructions: Vec<String>,
}

/// Director：硬规则优先；仅当无硬阻塞但存在累积的 Important finding 时，调用 LLM
/// 做软判断（产生 `director:adjudicate` telemetry）。LLM 失败时沿用硬规则结果。
pub async fn adjudicate_with_llm(
    backend: Option<&AgentBackend<'_>>,
    provider: &dyn LlmProvider,
    ctx: &TeamContext,
    audit: &AuditArtifact,
    continuity: &ContinuityArtifact,
    round: u8,
    max_rounds: u8,
) -> DirectorArtifact {
    let hard = adjudicate(DirectorInput {
        audit,
        continuity: Some(continuity),
        round,
        max_rounds,
    });

    // 硬规则已裁定阻塞（Revise/HumanReview）时不消耗 LLM。
    if !matches!(hard.decision, DirectorDecision::Pass) {
        return hard;
    }

    // 软判断只在存在累积 Important finding 时触发。
    let important_count = hard
        .accepted_findings
        .iter()
        .filter(|finding| finding.severity == AuditSeverity::Important)
        .count();
    if important_count < 2 {
        return hard;
    }

    let Some(backend) = backend else {
        return hard;
    };
    let registry = AgentRegistry::default();
    let Some(definition) = registry.definition(AgentKind::Director) else {
        return hard;
    };
    let prompt = format!(
        "{}\n\n{}",
        prompts::render_common_header(definition, ctx),
        prompts::render_director_context(audit, Some(continuity), round, max_rounds)
    );
    let runner = AgentRunner::new(Some(backend.pool), backend.novel_id);
    let Ok(Ok(output)) = runner
        .run::<DirectorLlmDecision>(
            provider,
            AgentKind::Director,
            "adjudicate",
            &prompt,
            backend.provider_kind,
        )
        .await
    else {
        return hard;
    };

    if !output.parsed.decision.trim().eq_ignore_ascii_case("revise") {
        return hard;
    }

    // LLM 判定需要返修：在硬规则结果上补充软判断的返修焦点。
    let mut revised = hard;
    revised.decision = if round + 1 >= max_rounds {
        DirectorDecision::HumanReview
    } else {
        DirectorDecision::Revise
    };
    let instructions = if output.parsed.revise_instructions.is_empty() {
        vec![if output.parsed.reason.is_empty() {
            "综合多个重要问题，需定向返修。".to_owned()
        } else {
            output.parsed.reason.clone()
        }]
    } else {
        output.parsed.revise_instructions.clone()
    };
    for instruction in instructions {
        revised.revise_focus.push(ReviseFocus {
            category: "director_soft_judgement".to_owned(),
            instruction,
            evidence: vec![],
        });
    }
    if matches!(revised.decision, DirectorDecision::HumanReview) {
        revised
            .required_actions
            .push("超过最大返修轮次，转交人工复核。".to_owned());
        revised.summary = "软判断认定多个重要问题累积阻塞，且超过返修轮次。".to_owned();
    } else {
        revised.summary = "软判断认定多个重要问题累积成实质阻塞，生成返修焦点。".to_owned();
    }
    revised
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auditor::audit_scene;
    use crate::team::context::{PipelineState, DEFAULT_MAX_ROUNDS};
    use novelforge_core::ids::{ChapterId, NovelId, PlotLineId};
    use novelforge_core::models::{AuthorIntent, CurrentFocus, OpeningPack};
    use novelforge_llm::mock::MockProvider;
    use novelforge_llm::provider::{LlmCallStatus, LlmRequest, LlmResponse, LlmUsage};
    use std::collections::BTreeMap;

    fn ctx() -> TeamContext {
        let novel_id = NovelId::new();
        TeamContext {
            novel_id,
            job_id: None,
            chapter_id: ChapterId::new(),
            chapter_idx: 1,
            novel_title: "炼火".to_owned(),
            author_intent: AuthorIntent {
                novel_id,
                target_reader: "读者".to_owned(),
                long_term_promise: "承诺".to_owned(),
                must_keep: vec![],
                must_avoid: vec!["不得泄密".to_owned()],
                tone_preference: vec![],
            },
            current_focus: CurrentFocus {
                novel_id,
                chapter_start: 1,
                chapter_end: 1,
                focus_points: vec![],
                priority_plotlines: vec![PlotLineId::new()],
                temporary_constraints: vec![],
            },
            opening_pack: OpeningPack {
                novel_id,
                protagonist_hook: "钩子".to_owned(),
                core_conflict: "冲突".to_owned(),
                power_or_edge: None,
                first_payoff: "兑现".to_owned(),
                long_term_promise: "承诺".to_owned(),
                taboo_checks: vec![],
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

    fn read_model_with(text: &str) -> CurrentReadModel {
        let mut rm = crate::workflow::build_demo_read_model();
        let chapter_id = rm.chapter_promise.chapter_id;
        if let Some(scene) = rm
            .scenes
            .iter_mut()
            .find(|scene| scene.chapter_id == chapter_id)
        {
            scene.draft = Some(text.to_owned());
        }
        rm.chapter_draft = crate::workflow::build_chapter_draft(chapter_id, &rm.scenes);
        rm
    }

    fn det_audit(read_model: &CurrentReadModel) -> AuditArtifact {
        let chapter_id = read_model.chapter_promise.chapter_id;
        let findings: Vec<AuditFinding> = read_model
            .scenes
            .iter()
            .filter(|scene| scene.chapter_id == chapter_id)
            .map(|scene| audit_scene(scene.id, scene.draft.as_deref().unwrap_or("")))
            .collect();
        AuditArtifact {
            summary: "det".to_owned(),
            findings,
        }
    }

    struct CannedProvider {
        text: String,
    }

    #[async_trait::async_trait]
    impl LlmProvider for CannedProvider {
        async fn complete(&self, _request: LlmRequest) -> anyhow::Result<LlmResponse> {
            Ok(LlmResponse {
                text: self.text.clone(),
                usage: LlmUsage {
                    prompt_tokens: 3,
                    completion_tokens: 5,
                    total_tokens: 8,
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
    async fn auditor_falls_back_to_deterministic_under_mock() {
        let rm = read_model_with("普通正文，无泄密。");
        // 无 backend：纯确定性。
        let artifact = audit(None, &MockProvider, &ctx(), &rm, det_audit).await;
        assert_eq!(artifact.summary, "det");
    }

    #[tokio::test]
    async fn auditor_uses_llm_output_and_records_telemetry() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let leak = "the hidden ember secret is exposed";
        let rm = read_model_with(leak);
        let provider = CannedProvider {
            text: format!(
                r#"{{"summary":"llm 审查","findings":[{{"severity":"fatal","category":"secret_leak","quote":"{leak}","confidence":0.9,"suggested_action":"隐藏秘密"}}]}}"#
            ),
        };
        let backend = AgentBackend {
            pool: &pool,
            provider_kind: "openai-compatible",
            novel_id: None,
        };
        let artifact = audit(Some(&backend), &provider, &ctx(), &rm, det_audit).await;
        assert_eq!(artifact.summary, "llm 审查");
        assert_eq!(artifact.findings.len(), 1);
        assert_eq!(artifact.findings[0].severity, AuditSeverity::Fatal);
        // 证据被成功匹配到场景。
        assert!(!artifact.findings[0].evidence.is_empty());

        let diagnostics = novelforge_store::telemetry::load_diagnostics(&pool)
            .await
            .unwrap();
        assert!(diagnostics
            .cost_by_agent
            .iter()
            .any(|cost| cost.scope == "auditor"));
    }

    #[tokio::test]
    async fn auditor_falls_back_when_llm_returns_invalid_json() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let rm = read_model_with("普通正文。");
        let provider = CannedProvider {
            text: "not json".to_owned(),
        };
        let backend = AgentBackend {
            pool: &pool,
            provider_kind: "openai-compatible",
            novel_id: None,
        };
        let artifact = audit(Some(&backend), &provider, &ctx(), &rm, det_audit).await;
        assert_eq!(artifact.summary, "det");
    }

    #[tokio::test]
    async fn director_soft_judgement_revises_on_accumulated_important_findings() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        // 两个带证据的 Important finding：硬规则 Pass，触发软判断。
        let rm = read_model_with("important issue one and important issue two");
        let evidence = evidence_for_quote(&rm, "important issue one and important issue two");
        let important = |id: &str| AuditFinding {
            id: id.to_owned(),
            severity: AuditSeverity::Important,
            category: "craft".to_owned(),
            evidence: evidence.clone(),
            confidence: 0.8,
            blocking: false,
            suggested_action: "改进".to_owned(),
        };
        let audit_artifact = AuditArtifact {
            findings: vec![important("a"), important("b")],
            summary: "two important".to_owned(),
        };
        let continuity = ContinuityArtifact {
            promise_statuses: vec![],
            plotline_progress: vec![],
            forget_risks: vec![],
            summary: "".to_owned(),
        };
        let provider = CannedProvider {
            text: r#"{"decision":"revise","reason":"两个重要问题累积阻塞","revise_instructions":["合并修复重要问题"]}"#.to_owned(),
        };
        let backend = AgentBackend {
            pool: &pool,
            provider_kind: "openai-compatible",
            novel_id: None,
        };
        let director = adjudicate_with_llm(
            Some(&backend),
            &provider,
            &ctx(),
            &audit_artifact,
            &continuity,
            0,
            2,
        )
        .await;
        assert!(matches!(director.decision, DirectorDecision::Revise));
        assert!(!director.revise_focus.is_empty());

        let diagnostics = novelforge_store::telemetry::load_diagnostics(&pool)
            .await
            .unwrap();
        assert!(diagnostics
            .cost_by_agent
            .iter()
            .any(|cost| cost.scope == "director"));
    }

    #[tokio::test]
    async fn director_hard_rule_fatal_skips_llm() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();
        let rm = read_model_with("the hidden ember secret leaks");
        let evidence = evidence_for_quote(&rm, "the hidden ember secret leaks");
        let fatal = AuditFinding {
            id: "f".to_owned(),
            severity: AuditSeverity::Fatal,
            category: "secret_leak".to_owned(),
            evidence,
            confidence: 0.95,
            blocking: true,
            suggested_action: "隐藏".to_owned(),
        };
        let audit_artifact = AuditArtifact {
            findings: vec![fatal],
            summary: "fatal".to_owned(),
        };
        let continuity = ContinuityArtifact {
            promise_statuses: vec![],
            plotline_progress: vec![],
            forget_risks: vec![],
            summary: "".to_owned(),
        };
        // provider 返回 pass，但硬规则应直接 Revise，不消耗 LLM。
        let provider = CannedProvider {
            text: r#"{"decision":"pass"}"#.to_owned(),
        };
        let backend = AgentBackend {
            pool: &pool,
            provider_kind: "openai-compatible",
            novel_id: None,
        };
        let director = adjudicate_with_llm(
            Some(&backend),
            &provider,
            &ctx(),
            &audit_artifact,
            &continuity,
            0,
            2,
        )
        .await;
        assert!(matches!(director.decision, DirectorDecision::Revise));
        // 未调用 LLM：无 director telemetry。
        let diagnostics = novelforge_store::telemetry::load_diagnostics(&pool)
            .await
            .unwrap();
        assert!(!diagnostics
            .cost_by_agent
            .iter()
            .any(|cost| cost.scope == "director"));
    }
}
