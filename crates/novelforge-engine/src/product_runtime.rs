use std::collections::BTreeMap;

use anyhow::Result;
use novelforge_core::{
    api::{
        CreateNovelRequest, CreateNovelResponse, CurrentReadModel, ExportedChapter,
        NovelExportResponse,
    },
    ids::{ChapterId, NovelId, PlotLineId, SceneId},
    models::{
        AuthorIntent, ChapterPromise, CurrentFocus, ForgetRisk, GenreId, Novel, NovelStatus,
        OpeningPack, PlotLine, PlotLineKind, PlotLineStatus, Scene, SceneStatus,
    },
};
use novelforge_store::{
    novels::{insert_novel, NewNovel},
    projections::{load_current_read_model, save_current_read_model},
};
use sqlx::SqlitePool;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::workflow::{build_chapter_draft, hydrate_chapter_outputs};

pub async fn create_novel(
    pool: &SqlitePool,
    request: CreateNovelRequest,
) -> Result<CreateNovelResponse> {
    if let Err(error) = request.validate() {
        anyhow::bail!(error.code());
    }

    let novel_id = NovelId::new();
    let now = OffsetDateTime::now_utc();
    let genre = GenreId("xuanhuan".to_owned());

    insert_novel(
        pool,
        NewNovel {
            novel_id,
            title: request.title.clone(),
            genre: genre.clone(),
            target_reader: request.target_reader.clone(),
            long_term_promise: request.long_term_promise.clone(),
        },
    )
    .await?;

    let read_model = build_initial_read_model(
        novel_id,
        now,
        request.title.clone(),
        genre,
        request.target_reader.clone(),
        request.long_term_promise.clone(),
    );

    save_current_read_model(pool, novel_id, &read_model).await?;

    Ok(CreateNovelResponse {
        novel_id,
        title: request.title,
    })
}

fn build_initial_read_model(
    novel_id: NovelId,
    now: OffsetDateTime,
    title: String,
    genre: GenreId,
    target_reader: String,
    long_term_promise: String,
) -> CurrentReadModel {
    let chapter_id = ChapterId::new();
    let plotline_id = PlotLineId::new();
    let scenes: Vec<Scene> = (1..=3)
        .map(|index| Scene {
            id: SceneId::new(),
            novel_id,
            chapter_id,
            plotline_id,
            pov_character_id: None,
            purpose: format!("Draft opening scene {index} for {title}."),
            conflict_intensity: 5,
            target_words_min: 2300,
            target_words_max: 2700,
            status: SceneStatus::Planned,
            draft: None,
        })
        .collect();
    let chapter_draft = build_chapter_draft(chapter_id, &scenes);

    let read_model = CurrentReadModel {
        novel: Novel {
            id: novel_id,
            title: title.clone(),
            genre,
            status: NovelStatus::Drafting,
            created_at: now,
            updated_at: now,
        },
        author_intent: AuthorIntent {
            novel_id,
            target_reader,
            long_term_promise: long_term_promise.clone(),
            must_keep: Vec::new(),
            must_avoid: Vec::new(),
            tone_preference: Vec::new(),
        },
        current_focus: CurrentFocus {
            novel_id,
            chapter_start: 1,
            chapter_end: 1,
            focus_points: vec![
                "Establish the opening situation and protagonist pressure.".to_owned(),
                "Turn the long-term promise into concrete scene stakes.".to_owned(),
            ],
            priority_plotlines: vec![plotline_id],
            temporary_constraints: Vec::new(),
        },
        opening_pack: OpeningPack {
            novel_id,
            protagonist_hook: "Define the protagonist hook before drafting.".to_owned(),
            core_conflict: "Define the central conflict before drafting.".to_owned(),
            power_or_edge: None,
            first_payoff: "Define the first reader payoff before drafting.".to_owned(),
            long_term_promise,
            taboo_checks: Vec::new(),
        },
        plotlines: vec![PlotLine {
            id: plotline_id,
            novel_id,
            name: format!("{title} main arc"),
            kind: PlotLineKind::Main,
            priority: 1,
            status: PlotLineStatus::Active,
            last_progressed_chapter: None,
            reader_forget_risk: ForgetRisk::Low,
        }],
        scenes,
        chapter_draft,
        chapter_length: Default::default(),
        chapter_promise: ChapterPromise {
            chapter_id,
            opening_hook: "Define the opening hook before drafting.".to_owned(),
            reader_expectation: "Define the reader expectation before drafting.".to_owned(),
            promised_payoff: Vec::new(),
            delivered_payoff: Vec::new(),
            new_reader_debt: Vec::new(),
            ending_hook: "Define the ending hook before drafting.".to_owned(),
            next_chapter_pull: "Define the next chapter pull before drafting.".to_owned(),
        },
        latest_verdict: None,
        latest_risk: None,
    };

    hydrate_chapter_outputs(read_model, 7_000)
}

pub async fn load_read_model(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> Result<Option<CurrentReadModel>> {
    Ok(load_current_read_model(pool, novel_id)
        .await?
        .map(hydrate_read_model))
}

pub async fn export_novel(
    pool: &SqlitePool,
    novel_id: NovelId,
) -> Result<Option<NovelExportResponse>> {
    let Some(read_model) = load_current_read_model(pool, novel_id)
        .await?
        .map(hydrate_read_model)
    else {
        return Ok(None);
    };

    let mut chapters_by_id = BTreeMap::<String, (ChapterId, Vec<_>)>::new();
    for scene in read_model.scenes {
        let key = scene.chapter_id.0.to_string();
        chapters_by_id
            .entry(key)
            .or_insert_with(|| (scene.chapter_id, Vec::new()))
            .1
            .push(scene);
    }

    let export = NovelExportResponse {
        novel_id,
        title: read_model.novel.title,
        chapters: chapters_by_id
            .into_values()
            .map(|(chapter_id, scenes)| ExportedChapter {
                chapter_text: build_chapter_draft(chapter_id, &scenes).chapter_text,
                chapter_id,
                scenes,
            })
            .collect(),
        audit_records: read_model.latest_verdict.into_iter().collect(),
        plotlines: read_model.plotlines,
    };

    record_export_manifest(pool, novel_id, &export).await?;

    Ok(Some(export))
}

pub fn render_novel_export_txt(export: &NovelExportResponse) -> String {
    let mut output = String::new();

    output.push_str(&format!("{}\n", export.title));
    output.push('\n');

    for (index, chapter) in export.chapters.iter().enumerate() {
        output.push_str(&format!("第 {} 章\n", index + 1));
        output.push_str(&chapter.chapter_text);
        output.push('\n');
        output.push('\n');
    }

    output.trim_end().to_owned()
}

pub fn render_novel_export_md(export: &NovelExportResponse) -> String {
    let mut output = String::new();

    output.push_str(&format!("# {}\n\n", export.title));

    for (index, chapter) in export.chapters.iter().enumerate() {
        output.push_str(&format!("## 第 {} 章\n\n", index + 1));
        output.push_str(&chapter.chapter_text);
        output.push_str("\n\n");
    }

    output.trim_end().to_owned()
}

fn hydrate_read_model(mut read_model: CurrentReadModel) -> CurrentReadModel {
    read_model.chapter_draft =
        build_chapter_draft(read_model.chapter_promise.chapter_id, &read_model.scenes);
    hydrate_chapter_outputs(read_model, 7_000)
}

async fn record_export_manifest(
    pool: &SqlitePool,
    novel_id: NovelId,
    export: &NovelExportResponse,
) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO export_manifests (
            export_id,
            novel_id,
            export_kind,
            payload_json,
            created_at
        )
        VALUES (?, ?, 'novel_json', ?, ?)
        "#,
    )
    .bind(Uuid::now_v7().to_string())
    .bind(novel_id.0.to_string())
    .bind(serde_json::to_string(export)?)
    .bind(OffsetDateTime::now_utc().unix_timestamp_nanos().to_string())
    .execute(pool)
    .await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use novelforge_core::api::CreateNovelRequest;

    #[tokio::test]
    async fn rejects_invalid_novel_metadata() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let err = create_novel(
            &pool,
            CreateNovelRequest {
                title: " ".to_owned(),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap_err();

        assert!(err.to_string().contains("invalid_novel_title"));
    }

    #[tokio::test]
    async fn creates_novel_and_loads_its_read_model() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let created = create_novel(
            &pool,
            CreateNovelRequest {
                title: "Ash Crown".to_owned(),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap();

        let read_model = load_read_model(&pool, created.novel_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(read_model.novel.title, "Ash Crown");
        assert_eq!(
            read_model.author_intent.long_term_promise,
            "A fallen heir rebuilds a flame empire."
        );
        assert!(read_model
            .plotlines
            .iter()
            .all(|plotline| plotline.name != "Hidden ember path"));
        assert!(read_model.scenes.iter().all(|scene| {
            let draft = scene.draft.as_deref().unwrap_or_default();
            !scene.purpose.contains("hidden ember") && !draft.contains("Lin Chen")
        }));
        assert!(read_model.chapter_draft.chapter_text.is_empty());
        assert_eq!(read_model.chapter_draft.sections.len(), 3);
        assert_eq!(read_model.chapter_length.target_chars, 7_000);
        assert!(read_model.chapter_length.needs_continuation);
        assert!(read_model.latest_verdict.is_none());
    }

    #[tokio::test]
    async fn exports_novel_chapters_audit_records_and_plotlines() {
        let pool = novelforge_store::db::connect_memory().await.unwrap();

        let created = create_novel(
            &pool,
            CreateNovelRequest {
                title: "Ash Crown".to_owned(),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap();

        let exported = export_novel(&pool, created.novel_id)
            .await
            .unwrap()
            .unwrap();

        assert_eq!(exported.novel_id, created.novel_id);
        assert_eq!(exported.title, "Ash Crown");
        assert!(!exported.chapters.is_empty());
        assert!(!exported.chapters[0].scenes.is_empty());
        assert!(exported.chapters[0].chapter_text.is_empty());
        assert!(exported.audit_records.is_empty());
        assert!(!exported.plotlines.is_empty());

        let manifest_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM export_manifests WHERE novel_id = ?")
                .bind(created.novel_id.0.to_string())
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(manifest_count, 1);
    }

    #[test]
    fn renders_novel_export_txt_with_chapter_numbering() {
        let export = NovelExportResponse {
            novel_id: NovelId::new(),
            title: "Ash Crown".to_owned(),
            chapters: vec![ExportedChapter {
                chapter_id: ChapterId::new(),
                chapter_text: "第一段".to_owned(),
                scenes: Vec::new(),
            }],
            audit_records: Vec::new(),
            plotlines: Vec::new(),
        };

        let text = render_novel_export_txt(&export);
        assert!(text.contains("Ash Crown"));
        assert!(text.contains("第 1 章"));
        assert!(text.contains("第一段"));
    }

    #[test]
    fn renders_novel_export_md_with_heading_structure() {
        let export = NovelExportResponse {
            novel_id: NovelId::new(),
            title: "Ash Crown".to_owned(),
            chapters: vec![ExportedChapter {
                chapter_id: ChapterId::new(),
                chapter_text: "第一段".to_owned(),
                scenes: Vec::new(),
            }],
            audit_records: Vec::new(),
            plotlines: Vec::new(),
        };

        let text = render_novel_export_md(&export);
        assert!(text.contains("# Ash Crown"));
        assert!(text.contains("## 第 1 章"));
        assert!(text.contains("第一段"));
    }
}
