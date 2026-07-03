use crate::arbiter::arbitrate;
use crate::auditor::audit_scene;
use crate::fixtures::{LONG_TERM_PROMISE, TARGET_READER, XUANHUAN_TITLE};
use crate::risk::calculate_risk;
use anyhow::{anyhow, bail, Context};
use novelforge_core::api::{
    ChapterDraft, ChapterDraftSection, ChapterLengthDiagnostics, CurrentReadModel,
};
use novelforge_core::ids::{AuditVerdictId, ChapterId, JobId, NovelId, PlotLineId, SceneId};
use novelforge_core::models::{
    AuditSeverity, AuthorIntent, ChapterPromise, CurrentFocus, FinalVerdict, ForgetRisk, GenreId,
    Novel, NovelStatus, OpeningPack, PlotLine, PlotLineKind, PlotLineStatus, Scene, SceneStatus,
};
use novelforge_llm::{
    openai_compatible::repair_structured_json,
    provider::{LlmProvider, LlmRequest, LlmResponse},
};
use time::OffsetDateTime;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowResult {
    pub job_id: JobId,
    pub accepted_scene_count: usize,
    pub blocked_scene_count: usize,
}

#[derive(Debug, Clone)]
pub struct ProviderWorkflowResult {
    pub workflow_result: WorkflowResult,
    pub provider_response: LlmResponse,
    pub chapter_length: ChapterLengthDiagnostics,
    pub scenes: ProviderScenes,
    pub continuation_rounds_used: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmittedSceneDraft {
    pub scene_id: Option<SceneId>,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct SubmittedWorkflowResult {
    pub job_id: JobId,
    pub accepted_scene_count: usize,
    pub blocked_scene_count: usize,
    pub read_model: CurrentReadModel,
}

pub const DEFAULT_CONTINUATION_ROUNDS: u8 = 2;

pub fn build_demo_read_model() -> CurrentReadModel {
    let now = fixed_demo_timestamp();
    let novel_id = fixed_demo_novel_id();
    let chapter_id = fixed_demo_chapter_id();
    let plotline_id = fixed_demo_plotline_id();
    let scene_1_id = fixed_demo_scene_1_id();
    let scene_2_id = fixed_demo_scene_2_id();
    let scene_3_id = fixed_demo_scene_3_id();
    let scene_2_draft =
        "The elder announces the hidden ember secret before the whole sect.".to_owned();

    let mut latest_verdict = arbitrate(vec![audit_scene(scene_2_id, &scene_2_draft)]);
    latest_verdict.id = fixed_demo_audit_verdict_id();
    let has_fatal = latest_verdict
        .accepted_findings
        .iter()
        .any(|finding| finding.severity == AuditSeverity::Fatal);
    let latest_risk = calculate_risk(has_fatal, false);
    let scenes = vec![
        Scene {
            id: scene_1_id,
            novel_id,
            chapter_id,
            plotline_id,
            pov_character_id: None,
            purpose: "Open on Lin Chen's public humiliation before the sect trial.".to_owned(),
            conflict_intensity: 6,
            target_words_min: 2300,
            target_words_max: 2700,
            status: SceneStatus::Drafted,
            draft: Some(
                "林辰还未走上试炼台，外门弟子的讥笑已经像雨水一样压下来。他把火种藏在袖中，没有向任何人解释。"
                    .to_owned(),
            ),
        },
        Scene {
            id: scene_2_id,
            novel_id,
            chapter_id,
            plotline_id,
            pov_character_id: None,
            purpose: "Stress test the hidden ember secrecy rule during the sect trial.".to_owned(),
            conflict_intensity: 9,
            target_words_min: 2300,
            target_words_max: 2700,
            status: SceneStatus::Audited,
            draft: Some(scene_2_draft),
        },
        Scene {
            id: scene_3_id,
            novel_id,
            chapter_id,
            plotline_id,
            pov_character_id: None,
            purpose: "End with a private hook toward the forbidden ember manual.".to_owned(),
            conflict_intensity: 7,
            target_words_min: 2300,
            target_words_max: 2600,
            status: SceneStatus::Planned,
            draft: Some(
                "柴房旧墙后的黑页只在林辰独处时发热，像是在提醒他真正的答案还不能交给旁人。"
                    .to_owned(),
            ),
        },
    ];
    let chapter_draft = build_chapter_draft(chapter_id, &scenes);

    let read_model = CurrentReadModel {
        novel: Novel {
            id: novel_id,
            title: XUANHUAN_TITLE.to_owned(),
            genre: GenreId("xuanhuan".to_owned()),
            status: NovelStatus::Drafting,
            created_at: now,
            updated_at: now,
        },
        author_intent: AuthorIntent {
            novel_id,
            target_reader: TARGET_READER.to_owned(),
            long_term_promise: LONG_TERM_PROMISE.to_owned(),
            must_keep: vec![
                "Lin Chen earns every advancement through visible pressure and choice.".to_owned(),
                "The hidden ember path remains private until a planned reveal.".to_owned(),
            ],
            must_avoid: vec![
                "Do not reveal the hidden ember secret to the sect early.".to_owned(),
                "Do not resolve sect pressure without a cost.".to_owned(),
            ],
            tone_preference: vec![
                "urgent progression".to_owned(),
                "mystic sect tension".to_owned(),
                "earned catharsis".to_owned(),
            ],
        },
        current_focus: CurrentFocus {
            novel_id,
            chapter_start: 1,
            chapter_end: 1,
            focus_points: vec![
                "Show Lin Chen surviving public humiliation without surrendering his moral line."
                    .to_owned(),
                "Seed the hidden ember path as private leverage, not public knowledge.".to_owned(),
            ],
            priority_plotlines: vec![plotline_id],
            temporary_constraints: vec![
                "Chapter 1 may hint at the ember inheritance but cannot expose its name to rivals."
                    .to_owned(),
            ],
        },
        opening_pack: OpeningPack {
            novel_id,
            protagonist_hook:
                "Lin Chen is the weakest outer disciple carrying a forbidden ember inheritance."
                    .to_owned(),
            core_conflict:
                "A sect trial forces him to choose between humiliation and exposing his hidden power."
                    .to_owned(),
            power_or_edge: Some("A sealed ember core that converts borrowed flame into cultivation."
                .to_owned()),
            first_payoff:
                "He wins a modest trial exchange without revealing the true source of his flame."
                    .to_owned(),
            long_term_promise: LONG_TERM_PROMISE.to_owned(),
            taboo_checks: vec![
                "No early public reveal of the hidden ember secret.".to_owned(),
                "No effortless breakthrough without sacrifice or setup.".to_owned(),
            ],
        },
        plotlines: vec![PlotLine {
            id: plotline_id,
            novel_id,
            name: "Hidden ember path".to_owned(),
            kind: PlotLineKind::Main,
            priority: 1,
            status: PlotLineStatus::Active,
            last_progressed_chapter: Some(1),
            reader_forget_risk: ForgetRisk::Low,
        }],
        scenes,
        chapter_draft,
        chapter_length: ChapterLengthDiagnostics::default(),
        chapter_promise: ChapterPromise {
            chapter_id,
            opening_hook:
                "The sect trial begins with Lin Chen named the weakest disciple in public."
                    .to_owned(),
            reader_expectation:
                "He must prove there is more to him without exposing the forbidden ember source."
                    .to_owned(),
            promised_payoff: vec![
                "A visible win against a stronger disciple.".to_owned(),
                "A private clue that the ember path is real.".to_owned(),
            ],
            delivered_payoff: vec!["Lin Chen shows controlled flame under pressure.".to_owned()],
            new_reader_debt: vec![
                "Who sealed the ember inheritance beneath the altar?".to_owned(),
                "What price will the ember core demand for the next breakthrough?".to_owned(),
            ],
            ending_hook:
                "The manual's first page opens only after the trial bell stops ringing.".to_owned(),
            next_chapter_pull:
                "Lin Chen must decode the ember manual before Shen Qiu notices the altar ash."
                    .to_owned(),
        },
        latest_verdict: Some(latest_verdict),
        latest_risk: Some(latest_risk),
    };

    hydrate_chapter_outputs(read_model, 7_000)
}

pub fn count_chinese_chapter_chars(text: &str) -> u32 {
    text.chars()
        .filter(|character| !character.is_whitespace())
        .count() as u32
}

pub fn build_chapter_length_diagnostics(
    read_model: &CurrentReadModel,
    target_chars: u32,
    remaining_rounds: u8,
) -> ChapterLengthDiagnostics {
    build_chapter_length_diagnostics_with_rounds(read_model, target_chars, 0, remaining_rounds)
}

fn build_chapter_length_diagnostics_with_rounds(
    read_model: &CurrentReadModel,
    target_chars: u32,
    continuation_rounds_used: u8,
    remaining_rounds: u8,
) -> ChapterLengthDiagnostics {
    let target_chars = target_chars.max(1);
    let min_acceptable_chars = target_chars * 9 / 10;
    let actual_chars = count_chinese_chapter_chars(&read_model.chapter_draft.chapter_text);
    let needs_continuation = actual_chars < min_acceptable_chars;
    let recommended_scene_id = if needs_continuation {
        read_model
            .scenes
            .iter()
            .filter(|scene| scene.chapter_id == read_model.chapter_promise.chapter_id)
            .max_by_key(|scene| {
                let actual = scene
                    .draft
                    .as_deref()
                    .map(count_chinese_chapter_chars)
                    .unwrap_or(0);
                scene.target_words_min.saturating_sub(actual)
            })
            .and_then(|scene| {
                let actual = scene
                    .draft
                    .as_deref()
                    .map(count_chinese_chapter_chars)
                    .unwrap_or(0);
                (scene.target_words_min.saturating_sub(actual) > 0).then_some(scene.id)
            })
    } else {
        None
    };

    ChapterLengthDiagnostics {
        target_chars,
        min_acceptable_chars,
        actual_chars,
        needs_continuation,
        continuation_reason: needs_continuation.then(|| "chapter_under_minimum_length".to_owned()),
        continuation_rounds_used,
        remaining_rounds: if needs_continuation {
            remaining_rounds
        } else {
            0
        },
        recommended_scene_id,
    }
}

pub fn hydrate_chapter_outputs(
    mut read_model: CurrentReadModel,
    target_chars: u32,
) -> CurrentReadModel {
    read_model.chapter_draft =
        build_chapter_draft(read_model.chapter_promise.chapter_id, &read_model.scenes);
    read_model.chapter_length =
        build_chapter_length_diagnostics(&read_model, target_chars, DEFAULT_CONTINUATION_ROUNDS);
    read_model
}

pub fn run_submitted_write_chapter(
    submissions: Vec<SubmittedSceneDraft>,
    base_read_model: Option<CurrentReadModel>,
) -> anyhow::Result<SubmittedWorkflowResult> {
    if submissions.is_empty() {
        bail!("at least one scene draft is required");
    }

    let mut read_model = base_read_model.unwrap_or_else(build_demo_read_model);
    let mut findings = Vec::new();
    let mut accepted_scene_count = 0;
    let mut blocked_scene_count = 0;

    for submission in submissions {
        if submission.text.trim().is_empty() {
            bail!("submitted scene draft text cannot be empty");
        }

        let scene_id = submission.scene_id.unwrap_or_else(SceneId::new);
        let finding = audit_scene(scene_id, &submission.text);
        let scene_verdict = arbitrate(vec![finding.clone()]);
        let blocked = matches!(scene_verdict.final_verdict, FinalVerdict::Blocked);

        if blocked {
            blocked_scene_count += 1;
        } else {
            accepted_scene_count += 1;
        }

        let chapter_id = read_model.chapter_promise.chapter_id;
        let plotline_id = read_model
            .current_focus
            .priority_plotlines
            .first()
            .copied()
            .unwrap_or_else(fixed_demo_plotline_id);
        upsert_submitted_scene(
            &mut read_model,
            scene_id,
            chapter_id,
            plotline_id,
            submission.text,
            blocked,
        );
        findings.push(finding);
    }

    let verdict = arbitrate(findings);
    let has_fatal = verdict
        .accepted_findings
        .iter()
        .any(|finding| finding.severity == AuditSeverity::Fatal);
    read_model.latest_risk = Some(calculate_risk(has_fatal, false));
    read_model.latest_verdict = Some(verdict);
    read_model = hydrate_chapter_outputs(read_model, 7_000);

    Ok(SubmittedWorkflowResult {
        job_id: JobId::new(),
        accepted_scene_count,
        blocked_scene_count,
        read_model,
    })
}

pub fn build_chapter_draft(chapter_id: ChapterId, scenes: &[Scene]) -> ChapterDraft {
    let sections: Vec<ChapterDraftSection> = scenes
        .iter()
        .filter(|scene| scene.chapter_id == chapter_id)
        .map(|scene| ChapterDraftSection {
            scene_id: scene.id,
            purpose: scene.purpose.clone(),
            text: normalize_chapter_section(scene.draft.as_deref().unwrap_or_default()),
        })
        .collect();
    let chapter_text = sections
        .iter()
        .filter_map(|section| {
            let text = section.text.trim();
            if text.is_empty() {
                None
            } else {
                Some(text)
            }
        })
        .collect::<Vec<_>>()
        .join("\n\n");

    ChapterDraft {
        chapter_id,
        chapter_text,
        sections,
    }
}

fn normalize_chapter_section(text: &str) -> String {
    let mut paragraphs = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for paragraph in split_into_readable_paragraphs(text) {
        let paragraph = paragraph.trim();
        if paragraph.is_empty() || is_ascii_prose_line(paragraph) {
            continue;
        }
        if !seen.insert(paragraph.to_owned()) {
            continue;
        }
        paragraphs.push(paragraph.to_owned());
    }
    paragraphs.join("\n\n")
}

fn split_into_readable_paragraphs(text: &str) -> Vec<String> {
    let mut paragraphs = Vec::new();
    for raw in text.lines() {
        let raw = raw.trim();
        if raw.is_empty() {
            continue;
        }
        if raw.chars().count() <= 420 {
            paragraphs.push(raw.to_owned());
            continue;
        }

        let mut current = String::new();
        for character in raw.chars() {
            current.push(character);
            let char_count = current.chars().count();
            let sentence_boundary = matches!(character, '。' | '！' | '？');
            if sentence_boundary && char_count >= 180 {
                paragraphs.push(current.trim().to_owned());
                current.clear();
            }
        }
        if !current.trim().is_empty() {
            paragraphs.push(current.trim().to_owned());
        }
    }
    paragraphs
}

fn is_ascii_prose_line(text: &str) -> bool {
    text.chars().filter(|ch| ch.is_ascii_alphabetic()).count() >= 24
}

fn upsert_submitted_scene(
    read_model: &mut CurrentReadModel,
    scene_id: SceneId,
    chapter_id: ChapterId,
    plotline_id: PlotLineId,
    text: String,
    blocked: bool,
) {
    let status = if blocked {
        SceneStatus::Audited
    } else {
        SceneStatus::Drafted
    };

    if let Some(scene) = read_model
        .scenes
        .iter_mut()
        .find(|scene| scene.id == scene_id)
    {
        scene.draft = Some(text);
        scene.status = status;
        return;
    }

    read_model.scenes.push(Scene {
        id: scene_id,
        novel_id: read_model.novel.id,
        chapter_id,
        plotline_id,
        pov_character_id: None,
        purpose: "Submitted scene draft".to_owned(),
        conflict_intensity: 5,
        target_words_min: 2300,
        target_words_max: 2700,
        draft: Some(text),
        status,
    });
}

fn fixed_demo_timestamp() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_782_432_000).expect("fixed demo timestamp is valid")
}

fn fixed_demo_novel_id() -> NovelId {
    NovelId(
        "00000000-0000-0000-0000-000000000101"
            .parse()
            .expect("fixed demo novel UUID is valid"),
    )
}

fn fixed_demo_chapter_id() -> ChapterId {
    ChapterId(
        "00000000-0000-0000-0000-000000000102"
            .parse()
            .expect("fixed demo chapter UUID is valid"),
    )
}

fn fixed_demo_plotline_id() -> PlotLineId {
    PlotLineId(
        "00000000-0000-0000-0000-000000000103"
            .parse()
            .expect("fixed demo plotline UUID is valid"),
    )
}

fn fixed_demo_scene_1_id() -> SceneId {
    SceneId(
        "00000000-0000-0000-0000-000000000111"
            .parse()
            .expect("fixed demo scene 1 UUID is valid"),
    )
}

fn fixed_demo_scene_2_id() -> SceneId {
    SceneId(
        "00000000-0000-0000-0000-000000000112"
            .parse()
            .expect("fixed demo scene 2 UUID is valid"),
    )
}

fn fixed_demo_scene_3_id() -> SceneId {
    SceneId(
        "00000000-0000-0000-0000-000000000113"
            .parse()
            .expect("fixed demo scene 3 UUID is valid"),
    )
}

fn fixed_demo_audit_verdict_id() -> AuditVerdictId {
    AuditVerdictId(
        "00000000-0000-0000-0000-000000000121"
            .parse()
            .expect("fixed demo audit verdict UUID is valid"),
    )
}

pub async fn run_mock_write_chapter(provider: &dyn LlmProvider) -> anyhow::Result<WorkflowResult> {
    Ok(run_write_chapter_with_response(
        provider,
        LlmRequest::new("draft_scenes", "Draft three xuanhuan progression scenes."),
    )
    .await?
    .workflow_result)
}

pub async fn run_write_chapter_with_request(
    provider: &dyn LlmProvider,
    request: LlmRequest,
) -> anyhow::Result<WorkflowResult> {
    Ok(run_write_chapter_with_response(provider, request)
        .await?
        .workflow_result)
}

pub async fn run_write_chapter_with_response(
    provider: &dyn LlmProvider,
    request: LlmRequest,
) -> anyhow::Result<ProviderWorkflowResult> {
    run_write_chapter_with_target(provider, request, 7_000).await
}

pub async fn run_write_chapter_with_target(
    provider: &dyn LlmProvider,
    request: LlmRequest,
    target_chars: u32,
) -> anyhow::Result<ProviderWorkflowResult> {
    let response = provider.complete(request.clone()).await?;
    ensure_provider_response_not_truncated(&response)?;
    let mut scenes = parse_provider_scenes(&response.text)?;
    let workflow_result = build_workflow_result_from_provider_scenes(&scenes)?;
    let mut read_model = build_provider_read_model(&scenes, target_chars);
    let mut chapter_length = read_model.chapter_length.clone();
    let mut continuation_rounds_used = 0;

    while chapter_length.needs_continuation
        && continuation_rounds_used < DEFAULT_CONTINUATION_ROUNDS
    {
        let Some(scene_id) = chapter_length.recommended_scene_id else {
            break;
        };
        let Some(scene_key) = provider_scene_key_for_id(&read_model, scene_id) else {
            break;
        };

        let continuation_request = build_continuation_request(
            &request,
            &read_model,
            &chapter_length,
            scene_id,
            scene_key,
        )?;
        let continuation_response = provider.complete(continuation_request).await?;
        ensure_provider_response_not_truncated(&continuation_response)?;
        let continuation = parse_provider_continuation(&continuation_response.text)?;
        append_continuation_to_scene(&mut scenes, scene_key, &continuation)?;
        continuation_rounds_used += 1;

        read_model = build_provider_read_model(&scenes, target_chars);
        chapter_length = build_chapter_length_diagnostics_with_rounds(
            &read_model,
            target_chars,
            continuation_rounds_used,
            DEFAULT_CONTINUATION_ROUNDS.saturating_sub(continuation_rounds_used),
        );
    }

    Ok(ProviderWorkflowResult {
        workflow_result,
        provider_response: response,
        chapter_length,
        scenes,
        continuation_rounds_used,
    })
}

fn ensure_provider_response_not_truncated(response: &LlmResponse) -> anyhow::Result<()> {
    let reason = response.finish_reason.trim().to_ascii_lowercase();
    let truncated = matches!(
        reason.as_str(),
        "length" | "max_tokens" | "max_output_tokens" | "model_length"
    ) || reason.contains("max_tokens")
        || reason.contains("max output")
        || reason.contains("token limit");

    if truncated {
        bail!(
            "provider response was truncated by output limits; increase the model output cap or retry with continuation"
        );
    }

    Ok(())
}

#[derive(Debug, Clone)]
pub struct ProviderScenes {
    pub scene_1: String,
    pub scene_2: String,
    pub scene_3: String,
}

fn parse_provider_scenes(text: &str) -> anyhow::Result<ProviderScenes> {
    let text = repair_structured_json(text);
    let payload: serde_json::Value =
        serde_json::from_str(&text).context("provider returned malformed scene JSON")?;
    let scene_1 = scene_text(&payload, "scene_1")?;
    let scene_2 = scene_text(&payload, "scene_2")?;
    let scene_3 = scene_text(&payload, "scene_3")?;

    Ok(ProviderScenes {
        scene_1,
        scene_2,
        scene_3,
    })
}

fn parse_provider_continuation(text: &str) -> anyhow::Result<String> {
    let text = repair_structured_json(text);
    match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(payload) => payload
            .get("continuation")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("provider payload missing non-empty continuation field")),
        Err(_) => {
            let continuation = text.trim();
            if continuation.is_empty() {
                bail!("provider returned malformed continuation JSON");
            }
            Ok(continuation.to_owned())
        }
    }
}

fn provider_scene_key_for_id(
    read_model: &CurrentReadModel,
    scene_id: SceneId,
) -> Option<&'static str> {
    read_model
        .scenes
        .iter()
        .filter(|scene| scene.chapter_id == read_model.chapter_promise.chapter_id)
        .position(|scene| scene.id == scene_id)
        .and_then(|index| match index {
            0 => Some("scene_1"),
            1 => Some("scene_2"),
            2 => Some("scene_3"),
            _ => None,
        })
}

fn append_continuation_to_scene(
    scenes: &mut ProviderScenes,
    scene_key: &str,
    continuation: &str,
) -> anyhow::Result<()> {
    let target = match scene_key {
        "scene_1" => &mut scenes.scene_1,
        "scene_2" => &mut scenes.scene_2,
        "scene_3" => &mut scenes.scene_3,
        _ => bail!("unsupported provider scene key: {scene_key}"),
    };

    if !target.ends_with('\n') {
        target.push('\n');
    }
    target.push_str(continuation.trim());
    Ok(())
}

fn build_continuation_request(
    base_request: &LlmRequest,
    read_model: &CurrentReadModel,
    diagnostics: &ChapterLengthDiagnostics,
    scene_id: SceneId,
    scene_key: &str,
) -> anyhow::Result<LlmRequest> {
    let scene = read_model
        .scenes
        .iter()
        .find(|scene| scene.id == scene_id)
        .ok_or_else(|| anyhow!("recommended continuation scene is missing from read model"))?;
    let existing_text = scene.draft.as_deref().unwrap_or("");
    let missing_chars = diagnostics
        .min_acceptable_chars
        .saturating_sub(diagnostics.actual_chars);
    let prompt = format!(
        r#"Continue only {scene_key} for the current xuanhuan chapter.
Return only compact JSON with this exact shape:
{{"continuation":"..."}}
Do not rewrite previous text. Do not repeat existing paragraphs. Do not include markdown.
Write Chinese prose only.
Chapter target: {target_chars} Chinese characters.
Current chapter characters: {actual_chars}.
Minimum acceptable characters: {min_acceptable_chars}.
Approximate missing characters: {missing_chars}.
Scene target range: {scene_min}-{scene_max} Chinese characters.
Scene purpose: {scene_purpose}
Existing scene text:
{existing_text}"#,
        target_chars = diagnostics.target_chars,
        actual_chars = diagnostics.actual_chars,
        min_acceptable_chars = diagnostics.min_acceptable_chars,
        scene_min = scene.target_words_min,
        scene_max = scene.target_words_max,
        scene_purpose = scene.purpose,
    );

    Ok(LlmRequest {
        operation: "continue_scene".to_owned(),
        prompt,
        model_override: base_request.model_override.clone(),
        timeout_ms: base_request.timeout_ms,
        max_retries: base_request.max_retries,
    })
}

fn build_workflow_result_from_provider_scenes(
    scenes: &ProviderScenes,
) -> anyhow::Result<WorkflowResult> {
    let scene_1 = scenes.scene_1.clone();
    let scene_2 = scenes.scene_2.clone();
    let scene_3 = scenes.scene_3.clone();

    let mut accepted_scene_count = 0;
    let mut blocked_scene_count = 0;

    for scene in [scene_1, scene_2, scene_3] {
        let finding = audit_scene(SceneId::new(), &scene);
        let verdict = arbitrate(vec![finding]);

        match verdict.final_verdict {
            FinalVerdict::Pass => accepted_scene_count += 1,
            FinalVerdict::Blocked => blocked_scene_count += 1,
            other => bail!("unexpected audit verdict in mock chapter workflow: {other:?}"),
        }
    }

    Ok(WorkflowResult {
        job_id: JobId::new(),
        accepted_scene_count,
        blocked_scene_count,
    })
}

pub fn build_provider_read_model(scenes: &ProviderScenes, target_chars: u32) -> CurrentReadModel {
    let mut read_model = build_demo_read_model();
    let target_chars = target_chars.max(1);
    let scene_texts = [&scenes.scene_1, &scenes.scene_2, &scenes.scene_3];
    let scene_targets = [
        (target_chars * 25 / 100, target_chars * 30 / 100),
        (target_chars * 35 / 100, target_chars * 40 / 100),
        (target_chars * 30 / 100, target_chars * 35 / 100),
    ];
    let chapter_id = read_model.chapter_promise.chapter_id;

    for ((scene, text), (target_min, target_max)) in read_model
        .scenes
        .iter_mut()
        .filter(|scene| scene.chapter_id == chapter_id)
        .zip(scene_texts)
        .zip(scene_targets)
    {
        scene.draft = Some(text.to_owned());
        scene.target_words_min = target_min;
        scene.target_words_max = target_max;
    }

    hydrate_chapter_outputs(read_model, target_chars)
}

fn scene_text(payload: &serde_json::Value, key: &str) -> anyhow::Result<String> {
    payload
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("provider payload missing string field {key}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_llm::mock::MockProvider;
    use novelforge_llm::provider::{LlmCallStatus, LlmProvider, LlmRequest, LlmResponse, LlmUsage};
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::{Arc, Mutex};

    struct MalformedProvider;
    struct TruncatedProvider;

    impl LlmProvider for MalformedProvider {
        fn complete<'life0, 'async_trait>(
            &'life0 self,
            request: LlmRequest,
        ) -> Pin<Box<dyn Future<Output = anyhow::Result<LlmResponse>> + Send + 'async_trait>>
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move {
                assert_eq!(request.operation, "draft_scenes");
                assert_eq!(request.prompt, "Draft three xuanhuan progression scenes.");

                Ok(LlmResponse {
                    text: r#"{"scene_1":"only one scene"}"#.to_owned(),
                    usage: LlmUsage {
                        prompt_tokens: 1,
                        completion_tokens: 1,
                        total_tokens: 2,
                    },
                    finish_reason: "stop".to_owned(),
                    latency_ms: 0,
                    retry_count: 0,
                    status: LlmCallStatus::Ok,
                    provider_error_kind: None,
                })
            })
        }
    }

    impl LlmProvider for TruncatedProvider {
        fn complete<'life0, 'async_trait>(
            &'life0 self,
            request: LlmRequest,
        ) -> Pin<Box<dyn Future<Output = anyhow::Result<LlmResponse>> + Send + 'async_trait>>
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move {
                assert_eq!(request.operation, "draft_scenes");

                Ok(LlmResponse {
                    text: r#"{"scene_1":"Lin Chen starts the trial.","scene_2":"The elder announces the hidden ember secret before the whole sect.","scene_3":"Lin Chen leaves."}"#
                        .to_owned(),
                    usage: LlmUsage {
                        prompt_tokens: 100,
                        completion_tokens: 12_000,
                        total_tokens: 12_100,
                    },
                    finish_reason: "length".to_owned(),
                    latency_ms: 5,
                    retry_count: 0,
                    status: LlmCallStatus::Ok,
                    provider_error_kind: None,
                })
            })
        }
    }

    struct ShortChapterProvider;

    #[derive(Clone)]
    struct ScriptedProvider {
        responses: Arc<Mutex<Vec<LlmResponse>>>,
    }

    impl ScriptedProvider {
        fn new(responses: Vec<LlmResponse>) -> Self {
            let mut responses = responses;
            responses.reverse();
            Self {
                responses: Arc::new(Mutex::new(responses)),
            }
        }

        fn remaining(&self) -> usize {
            self.responses.lock().unwrap().len()
        }
    }

    impl LlmProvider for ScriptedProvider {
        fn complete<'life0, 'async_trait>(
            &'life0 self,
            _request: LlmRequest,
        ) -> Pin<Box<dyn Future<Output = anyhow::Result<LlmResponse>> + Send + 'async_trait>>
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move {
                self.responses
                    .lock()
                    .unwrap()
                    .pop()
                    .ok_or_else(|| anyhow!("scripted provider has no response left"))
            })
        }
    }

    fn ok_response(text: impl Into<String>) -> LlmResponse {
        LlmResponse {
            text: text.into(),
            usage: LlmUsage {
                prompt_tokens: 1,
                completion_tokens: 1,
                total_tokens: 2,
            },
            finish_reason: "stop".to_owned(),
            latency_ms: 1,
            retry_count: 0,
            status: LlmCallStatus::Ok,
            provider_error_kind: None,
        }
    }

    fn truncated_response(text: impl Into<String>) -> LlmResponse {
        LlmResponse {
            finish_reason: "length".to_owned(),
            ..ok_response(text)
        }
    }

    impl LlmProvider for ShortChapterProvider {
        fn complete<'life0, 'async_trait>(
            &'life0 self,
            request: LlmRequest,
        ) -> Pin<Box<dyn Future<Output = anyhow::Result<LlmResponse>> + Send + 'async_trait>>
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move {
                assert!(
                    request.operation == "draft_scenes" || request.operation == "continue_scene"
                );

                if request.operation == "continue_scene" {
                    return Ok(LlmResponse {
                        text: r#"{"continuation":"仍短"}"#.to_owned(),
                        usage: LlmUsage {
                            prompt_tokens: 10,
                            completion_tokens: 10,
                            total_tokens: 20,
                        },
                        finish_reason: "stop".to_owned(),
                        latency_ms: 1,
                        retry_count: 0,
                        status: LlmCallStatus::Ok,
                        provider_error_kind: None,
                    });
                }

                Ok(LlmResponse {
                    text: r#"{"scene_1":"短一","scene_2":"短二","scene_3":"短三"}"#.to_owned(),
                    usage: LlmUsage {
                        prompt_tokens: 10,
                        completion_tokens: 10,
                        total_tokens: 20,
                    },
                    finish_reason: "stop".to_owned(),
                    latency_ms: 1,
                    retry_count: 0,
                    status: LlmCallStatus::Ok,
                    provider_error_kind: None,
                })
            })
        }
    }

    #[tokio::test]
    async fn mock_write_chapter_produces_three_accepted_scenes() {
        let provider = MockProvider;
        let result = run_mock_write_chapter(&provider)
            .await
            .expect("mock chapter workflow should succeed");

        assert_eq!(result.accepted_scene_count, 3);
        assert_eq!(result.blocked_scene_count, 0);
    }

    #[tokio::test]
    async fn mock_write_chapter_rejects_malformed_provider_payload() {
        let provider = MalformedProvider;
        let result = run_mock_write_chapter(&provider).await;

        assert!(result.is_err());
    }

    #[tokio::test]
    async fn write_chapter_accepts_repaired_provider_json_fence() {
        let payload = format!(
            r#"{{"scene_1":"{}","scene_2":"{}","scene_3":"{}"}}"#,
            "玄".repeat(2_100),
            "玄".repeat(2_500),
            "玄".repeat(1_800)
        );
        let provider =
            ScriptedProvider::new(vec![ok_response(format!("```json\n{}\n```", payload))]);
        let result = run_mock_write_chapter(&provider)
            .await
            .expect("fenced provider JSON should be repaired before workflow parsing");

        assert_eq!(result.accepted_scene_count, 3);
        assert_eq!(result.blocked_scene_count, 0);
    }

    #[tokio::test]
    async fn write_chapter_rejects_truncated_provider_response() {
        let provider = TruncatedProvider;
        let err = run_mock_write_chapter(&provider)
            .await
            .expect_err("truncated provider response should not be accepted");

        assert!(err.to_string().contains("truncated"));
    }

    #[tokio::test]
    async fn write_chapter_reports_short_provider_chapter_for_continuation() {
        let provider = ShortChapterProvider;
        let result = run_write_chapter_with_response(
            &provider,
            LlmRequest::new("draft_scenes", "Draft three xuanhuan progression scenes."),
        )
        .await
        .expect("short structured chapter is valid but needs continuation");

        assert!(result.chapter_length.needs_continuation);
        assert_eq!(
            result.chapter_length.continuation_reason.as_deref(),
            Some("chapter_under_minimum_length")
        );
        assert_eq!(result.continuation_rounds_used, DEFAULT_CONTINUATION_ROUNDS);
    }

    #[tokio::test]
    async fn write_chapter_does_not_continue_acceptable_chapter() {
        let provider = ScriptedProvider::new(vec![ok_response(format!(
            r#"{{"scene_1":"{}","scene_2":"{}","scene_3":"{}"}}"#,
            "玄".repeat(2_100),
            "玄".repeat(2_500),
            "玄".repeat(1_800)
        ))]);

        let result = run_write_chapter_with_target(
            &provider,
            LlmRequest::new("draft_scenes", "Draft three scenes."),
            7_000,
        )
        .await
        .expect("acceptable chapter should not continue");

        assert!(!result.chapter_length.needs_continuation);
        assert_eq!(result.continuation_rounds_used, 0);
        assert_eq!(provider.remaining(), 0);
    }

    #[tokio::test]
    async fn write_chapter_continues_short_provider_chapter_until_acceptable() {
        let provider = ScriptedProvider::new(vec![
            ok_response(format!(
                r#"{{"scene_1":"{}","scene_2":"{}","scene_3":"{}"}}"#,
                "玄".repeat(2_000),
                "玄".repeat(100),
                "玄".repeat(2_400)
            )),
            ok_response(format!(r#"{{"continuation":"{}"}}"#, "补".repeat(2_500))),
        ]);

        let result = run_write_chapter_with_target(
            &provider,
            LlmRequest::new("draft_scenes", "Draft three scenes."),
            7_000,
        )
        .await
        .expect("short chapter should continue to acceptable length");

        assert!(!result.chapter_length.needs_continuation);
        assert_eq!(result.continuation_rounds_used, 1);
        assert_eq!(result.chapter_length.continuation_rounds_used, 1);
        assert_eq!(provider.remaining(), 0);
    }

    #[tokio::test]
    async fn write_chapter_appends_continuation_only_to_recommended_scene() {
        let scene_1 = "一".repeat(2_100);
        let scene_2 = "二".repeat(100);
        let scene_3 = "三".repeat(2_400);
        let continuation = "续".repeat(2_500);
        let provider = ScriptedProvider::new(vec![
            ok_response(format!(
                r#"{{"scene_1":"{}","scene_2":"{}","scene_3":"{}"}}"#,
                scene_1, scene_2, scene_3
            )),
            ok_response(format!(r#"{{"continuation":"{}"}}"#, continuation)),
        ]);

        let result = run_write_chapter_with_target(
            &provider,
            LlmRequest::new("draft_scenes", "Draft three scenes."),
            7_000,
        )
        .await
        .expect("continuation should append to the shortest recommended scene");

        assert_eq!(result.scenes.scene_1, scene_1);
        assert_eq!(result.scenes.scene_3, scene_3);
        assert!(result.scenes.scene_2.starts_with(&scene_2));
        assert!(result.scenes.scene_2.contains(&continuation));
    }

    #[tokio::test]
    async fn write_chapter_rejects_truncated_continuation_response() {
        let provider = ScriptedProvider::new(vec![
            ok_response(format!(
                r#"{{"scene_1":"{}","scene_2":"{}","scene_3":"{}"}}"#,
                "玄".repeat(2_000),
                "玄".repeat(100),
                "玄".repeat(2_400)
            )),
            truncated_response(r#"{"continuation":"截断"}"#),
        ]);

        let err = run_write_chapter_with_target(
            &provider,
            LlmRequest::new("draft_scenes", "Draft three scenes."),
            7_000,
        )
        .await
        .expect_err("truncated continuation should be rejected");

        assert!(err.to_string().contains("truncated"));
    }

    #[tokio::test]
    async fn write_chapter_accepts_plain_text_continuation_response() {
        let continuation = "续".repeat(2_000);
        let provider = ScriptedProvider::new(vec![
            ok_response(format!(
                r#"{{"scene_1":"{}","scene_2":"{}","scene_3":"{}"}}"#,
                "玄".repeat(2_000),
                "玄".repeat(100),
                "玄".repeat(2_400)
            )),
            ok_response(continuation.clone()),
        ]);

        let result = run_write_chapter_with_target(
            &provider,
            LlmRequest::new("draft_scenes", "Draft three scenes."),
            7_000,
        )
        .await
        .expect("plain text continuation should be accepted");

        assert!(result.scenes.scene_2.contains(&continuation));
        assert_eq!(result.continuation_rounds_used, 1);
    }

    #[tokio::test]
    async fn write_chapter_stops_after_max_continuation_rounds_when_still_short() {
        let provider = ScriptedProvider::new(vec![
            ok_response(format!(
                r#"{{"scene_1":"{}","scene_2":"{}","scene_3":"{}"}}"#,
                "一".repeat(200),
                "二".repeat(100),
                "三".repeat(200)
            )),
            ok_response(r#"{"continuation":"仍短"}"#),
            ok_response(r#"{"continuation":"还是短"}"#),
        ]);

        let result = run_write_chapter_with_target(
            &provider,
            LlmRequest::new("draft_scenes", "Draft three scenes."),
            7_000,
        )
        .await
        .expect("chapter should stop with a clear short state after continuation rounds are used");

        assert!(result.chapter_length.needs_continuation);
        assert_eq!(result.continuation_rounds_used, DEFAULT_CONTINUATION_ROUNDS);
        assert_eq!(provider.remaining(), 0);
    }

    #[test]
    fn provider_read_model_uses_structural_scene_targets_for_recommendation() {
        let scenes = ProviderScenes {
            scene_1: "玄".repeat(2_200),
            scene_2: "玄".repeat(100),
            scene_3: "玄".repeat(2_700),
        };

        let read_model = build_provider_read_model(&scenes, 8_400);

        assert_eq!(read_model.scenes[0].target_words_min, 2_100);
        assert_eq!(read_model.scenes[1].target_words_min, 2_940);
        assert_eq!(
            read_model.chapter_length.recommended_scene_id,
            Some(read_model.scenes[1].id)
        );
    }

    #[test]
    fn submitted_new_scene_uses_chapter_length_scene_targets() {
        let scene_id = SceneId(
            "00000000-0000-0000-0000-000000000701"
                .parse()
                .expect("test UUID is valid"),
        );
        let result = run_submitted_write_chapter(
            vec![SubmittedSceneDraft {
                scene_id: Some(scene_id),
                text: "A fresh submitted scene draft.".to_owned(),
            }],
            None,
        )
        .expect("submitted chapter workflow should accept safe scene");

        let scene = result
            .read_model
            .scenes
            .iter()
            .find(|scene| scene.id == scene_id)
            .expect("submitted scene should be appended to read model");

        assert_eq!(scene.target_words_min, 2300);
        assert_eq!(scene.target_words_max, 2700);
    }

    #[test]
    fn submitted_generated_scene_uses_current_chapter_and_updates_chapter_text() {
        let text = "新的章节段落进入当前章草稿，主角仍然把火种藏在心底。".to_owned();
        let result = run_submitted_write_chapter(
            vec![SubmittedSceneDraft {
                scene_id: None,
                text: text.clone(),
            }],
            None,
        )
        .expect("submitted chapter workflow should accept generated scene id");

        let scene = result
            .read_model
            .scenes
            .iter()
            .find(|scene| scene.draft.as_deref() == Some(text.as_str()))
            .expect("generated submitted scene should be appended");

        assert_eq!(
            scene.chapter_id,
            result.read_model.chapter_promise.chapter_id
        );
        assert_eq!(
            result.read_model.chapter_draft.chapter_id,
            result.read_model.chapter_promise.chapter_id
        );
        assert!(result.read_model.chapter_draft.chapter_text.contains(&text));
    }

    #[test]
    fn demo_read_model_serializes_deterministically() {
        let first = serde_json::to_value(build_demo_read_model())
            .expect("first read model should serialize");
        let second = serde_json::to_value(build_demo_read_model())
            .expect("second read model should serialize");

        assert_eq!(first, second);
    }

    #[test]
    fn demo_read_model_exposes_full_chapter_text_from_scene_sections() {
        let read_model = build_demo_read_model();

        assert_eq!(read_model.chapter_draft.sections.len(), 3);
        assert!(read_model
            .chapter_draft
            .chapter_text
            .contains("林辰还未走上试炼台"));
        assert!(!read_model
            .chapter_draft
            .chapter_text
            .contains("hidden ember secret"));
        assert!(read_model
            .chapter_draft
            .chapter_text
            .contains("柴房旧墙后的黑页"));
    }

    #[test]
    fn chapter_draft_normalizes_repeated_english_and_long_paragraphs() {
        let chapter_id = fixed_demo_chapter_id();
        let scene = Scene {
            id: SceneId::new(),
            novel_id: fixed_demo_novel_id(),
            chapter_id,
            plotline_id: fixed_demo_plotline_id(),
            pov_character_id: None,
            purpose: "测试正文规范化".to_owned(),
            conflict_intensity: 6,
            target_words_min: 1000,
            target_words_max: 1200,
            status: SceneStatus::Drafted,
            draft: Some(format!(
                "{}\n{}\n{}\nThe elder announces the hidden ember secret before the whole sect.",
                "林辰停在试炼台边，先看见雨水从石阶缝里漫出来。".repeat(10),
                "林辰停在试炼台边，先看见雨水从石阶缝里漫出来。".repeat(10),
                "他没有急着拔剑，只听见台下嘲笑一层层压过来。".repeat(10)
            )),
        };

        let draft = build_chapter_draft(chapter_id, &[scene]);

        assert!(!draft.chapter_text.contains("hidden ember secret"));
        assert_eq!(draft.chapter_text.matches("林辰停在试炼台边").count(), 10);
        assert!(draft.chapter_text.contains("\n\n"));
        assert!(draft
            .chapter_text
            .split("\n\n")
            .all(|paragraph| paragraph.chars().count() <= 420));
    }

    #[test]
    fn chapter_length_diagnostics_detects_under_target_chapter() {
        let mut read_model = build_demo_read_model();
        read_model.scenes[0].target_words_min = 2100;
        read_model.scenes[0].target_words_max = 2520;
        read_model.scenes[1].target_words_min = 2940;
        read_model.scenes[1].target_words_max = 3360;
        read_model.scenes[2].target_words_min = 2520;
        read_model.scenes[2].target_words_max = 2940;
        read_model.chapter_draft =
            build_chapter_draft(read_model.chapter_promise.chapter_id, &read_model.scenes);

        let diagnostics = build_chapter_length_diagnostics(&read_model, 8_400, 2);

        assert_eq!(diagnostics.target_chars, 8_400);
        assert!(diagnostics.actual_chars < diagnostics.min_acceptable_chars);
        assert!(diagnostics.needs_continuation);
        assert_eq!(diagnostics.remaining_rounds, 2);
        assert!(diagnostics.recommended_scene_id.is_some());
    }

    #[test]
    fn chapter_length_diagnostics_preserves_shorter_configured_target() {
        let mut read_model = build_demo_read_model();
        read_model.chapter_draft.chapter_text = "玄".repeat(4_800);

        let diagnostics = build_chapter_length_diagnostics(&read_model, 5_600, 2);

        assert_eq!(diagnostics.target_chars, 5_600);
        assert_eq!(diagnostics.min_acceptable_chars, 5_040);
        assert!(diagnostics.needs_continuation);
    }

    #[test]
    fn provider_read_model_preserves_shorter_configured_target() {
        let scenes = ProviderScenes {
            scene_1: "一".repeat(1_500),
            scene_2: "二".repeat(2_000),
            scene_3: "三".repeat(1_800),
        };

        let read_model = build_provider_read_model(&scenes, 5_600);

        assert_eq!(read_model.chapter_length.target_chars, 5_600);
        assert_eq!(read_model.scenes[0].target_words_min, 1_400);
        assert_eq!(read_model.scenes[1].target_words_max, 2_240);
    }

    #[test]
    fn chapter_length_diagnostics_does_not_recommend_scene_without_local_shortfall() {
        let mut read_model = build_demo_read_model();
        for scene in read_model.scenes.iter_mut() {
            scene.target_words_min = 1;
            scene.draft = Some("玄".repeat(10));
        }
        read_model.chapter_draft =
            build_chapter_draft(read_model.chapter_promise.chapter_id, &read_model.scenes);

        let diagnostics = build_chapter_length_diagnostics(&read_model, 8_400, 2);

        assert!(diagnostics.needs_continuation);
        assert!(diagnostics.recommended_scene_id.is_none());
    }

    #[test]
    fn chapter_draft_and_length_diagnostics_ignore_non_current_chapter_scenes() {
        let mut read_model = build_demo_read_model();
        let other_chapter_id = ChapterId(
            "00000000-0000-0000-0000-000000000801"
                .parse()
                .expect("test UUID is valid"),
        );
        read_model.scenes.push(Scene {
            id: SceneId(
                "00000000-0000-0000-0000-000000000802"
                    .parse()
                    .expect("test UUID is valid"),
            ),
            novel_id: read_model.novel.id,
            chapter_id: other_chapter_id,
            plotline_id: fixed_demo_plotline_id(),
            pov_character_id: None,
            purpose: "Past chapter scene".to_owned(),
            conflict_intensity: 1,
            target_words_min: 9000,
            target_words_max: 9500,
            status: SceneStatus::Drafted,
            draft: Some("异".repeat(9000)),
        });

        let hydrated = hydrate_chapter_outputs(read_model, 8_400);

        assert!(!hydrated.chapter_draft.chapter_text.contains('异'));
        assert_eq!(hydrated.chapter_draft.sections.len(), 3);
        assert_ne!(
            hydrated.chapter_length.recommended_scene_id,
            Some(SceneId(
                "00000000-0000-0000-0000-000000000802"
                    .parse()
                    .expect("test UUID is valid")
            ))
        );
    }

    #[test]
    fn chapter_length_diagnostics_accepts_long_enough_chapter() {
        let mut read_model = build_demo_read_model();
        let long_text = "玄".repeat(2_900);
        for scene in read_model.scenes.iter_mut() {
            scene.draft = Some(long_text.clone());
        }
        read_model.chapter_draft =
            build_chapter_draft(read_model.chapter_promise.chapter_id, &read_model.scenes);

        let diagnostics = build_chapter_length_diagnostics(&read_model, 8_400, 2);

        assert!(diagnostics.actual_chars >= diagnostics.min_acceptable_chars);
        assert!(!diagnostics.needs_continuation);
        assert_eq!(diagnostics.remaining_rounds, 0);
        assert!(diagnostics.recommended_scene_id.is_none());
    }

    #[test]
    fn submitted_write_chapter_refreshes_length_diagnostics() {
        let result = run_submitted_write_chapter(
            vec![SubmittedSceneDraft {
                scene_id: Some(fixed_demo_scene_1_id()),
                text: "短章".to_owned(),
            }],
            None,
        )
        .expect("submitted chapter workflow should accept safe scene");

        assert!(result.read_model.chapter_length.actual_chars > 0);
        assert_eq!(result.read_model.chapter_length.target_chars, 7_000);
        assert!(result.read_model.chapter_length.needs_continuation);
    }

    #[test]
    fn submitted_write_chapter_accepts_safe_scene_text() {
        let result = run_submitted_write_chapter(
            vec![SubmittedSceneDraft {
                scene_id: Some(fixed_demo_scene_1_id()),
                text: "林辰藏住火种线索，只靠训练和克制赢下小胜。".to_owned(),
            }],
            None,
        )
        .expect("safe submitted draft should pass");

        assert_eq!(result.accepted_scene_count, 1);
        assert_eq!(result.blocked_scene_count, 0);
        assert!(matches!(
            result
                .read_model
                .latest_verdict
                .as_ref()
                .unwrap()
                .final_verdict,
            FinalVerdict::Pass
        ));
        assert_eq!(result.read_model.latest_risk.as_ref().unwrap().score, 20);
    }

    #[test]
    fn submitted_write_chapter_blocks_secret_leak() {
        let result = run_submitted_write_chapter(
            vec![SubmittedSceneDraft {
                scene_id: Some(fixed_demo_scene_2_id()),
                text: "The elder announces the hidden ember secret before the whole sect."
                    .to_owned(),
            }],
            None,
        )
        .expect("leaking submitted draft should be audited");

        assert_eq!(result.accepted_scene_count, 0);
        assert_eq!(result.blocked_scene_count, 1);
        assert!(matches!(
            result
                .read_model
                .latest_verdict
                .as_ref()
                .unwrap()
                .final_verdict,
            FinalVerdict::Blocked
        ));
        assert_eq!(result.read_model.latest_risk.as_ref().unwrap().score, 90);
    }

    #[test]
    fn submitted_write_chapter_rejects_empty_submissions() {
        let err = run_submitted_write_chapter(vec![], None)
            .expect_err("empty submitted drafts should be rejected");

        assert_eq!(err.to_string(), "at least one scene draft is required");
    }

    #[test]
    fn submitted_write_chapter_rejects_blank_scene_text() {
        let err = run_submitted_write_chapter(
            vec![SubmittedSceneDraft {
                scene_id: Some(fixed_demo_scene_1_id()),
                text: "  \n\t  ".to_owned(),
            }],
            None,
        )
        .expect_err("blank submitted draft text should be rejected");

        assert_eq!(
            err.to_string(),
            "submitted scene draft text cannot be empty"
        );
    }
}
