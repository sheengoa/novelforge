pub mod chapters;
pub mod characters;
pub mod db;
pub mod drafts;
pub mod event_store;
pub mod guided_setup;
pub mod interventions;
pub mod job_queue;
pub mod jobs;
pub mod master_outline;
pub mod novel_settings;
pub mod novels;
pub mod operation_history;
pub mod plotlines;
pub mod projections;
pub mod quality_confirmation;
pub mod revision_hunks;
pub mod revision_requests;
pub mod series_state;
pub mod settings;
pub mod telemetry;
pub mod world_bible;

pub use event_store::EventStore;

#[cfg(test)]
mod phase_2_schema_tests {
    use sqlx::{
        sqlite::{SqliteConnectOptions, SqlitePoolOptions},
        Row,
    };
    use std::str::FromStr;

    #[tokio::test]
    async fn phase_2_tables_exist_after_migration() {
        let pool = crate::db::connect_memory().await.unwrap();

        for table_name in [
            "local_users",
            "novels",
            "novel_settings",
            "provider_configs",
            "provider_routes",
            "scene_draft_revisions",
            "llm_call_telemetry",
            "export_manifests",
        ] {
            let exists: bool = sqlx::query_scalar(
                r#"
                SELECT EXISTS (
                    SELECT 1
                    FROM sqlite_master
                    WHERE type = 'table' AND name = ?
                )
                "#,
            )
            .bind(table_name)
            .fetch_one(&pool)
            .await
            .unwrap();

            assert!(exists, "missing table {table_name}");
        }
    }

    #[tokio::test]
    async fn series_production_tables_exist_after_migration() {
        let pool = crate::db::connect_memory().await.unwrap();

        for table in ["chapters", "series_state"] {
            let count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?",
            )
            .bind(table)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(count, 1, "missing table {table}");
        }
    }

    #[tokio::test]
    async fn chapters_unique_index_on_novel_and_index() {
        use sqlx::Row;
        let pool = crate::db::connect_memory().await.unwrap();
        let rows = sqlx::query("PRAGMA index_list(chapters)")
            .fetch_all(&pool)
            .await
            .unwrap();
        let has_unique = rows.iter().any(|row| row.get::<i64, _>("unique") == 1);
        assert!(has_unique, "chapters must have a UNIQUE constraint");
    }

    #[tokio::test]
    async fn v2_chapter_columns_exist_after_migration() {
        let pool = crate::db::connect_memory().await.unwrap();
        let rows = sqlx::query("PRAGMA table_info(chapters)")
            .fetch_all(&pool)
            .await
            .unwrap();
        let columns = rows
            .iter()
            .map(|row| row.get::<String, _>("name"))
            .collect::<std::collections::BTreeSet<_>>();

        for column in [
            "draft",
            "content",
            "annotations_json",
            "word_count",
            "length_target_min",
            "length_target_max",
            "published_at",
        ] {
            assert!(columns.contains(column), "missing chapters.{column}");
        }
    }

    #[tokio::test]
    async fn chapter_snapshots_table_exists_after_migration() {
        let pool = crate::db::connect_memory().await.unwrap();
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'chapter_snapshots'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count, 1, "missing chapter_snapshots");
    }

    #[tokio::test]
    async fn master_outline_tables_exist_after_migration() {
        let pool = crate::db::connect_memory().await.unwrap();

        for table in [
            "master_outline",
            "arcs",
            "master_beats",
            "master_outline_snapshots",
            "master_outline_branches",
            "chapter_anchor",
            "world_bible",
            "characters",
            "plot_lines",
            "deviation_log",
        ] {
            let count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?",
            )
            .bind(table)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(count, 1, "missing table {table}");
        }
    }

    #[tokio::test]
    async fn master_outline_core_columns_exist_after_migration() {
        let pool = crate::db::connect_memory().await.unwrap();

        for (table, expected_columns) in [
            (
                "master_outline",
                vec![
                    "id",
                    "novel_id",
                    "branch_id",
                    "version",
                    "title",
                    "premise",
                    "ending_anchor",
                    "status",
                    "created_at",
                    "updated_at",
                ],
            ),
            (
                "arcs",
                vec![
                    "id",
                    "outline_id",
                    "arc_index",
                    "title",
                    "summary",
                    "chapter_range_start",
                    "chapter_range_end",
                    "status",
                    "created_at",
                    "updated_at",
                ],
            ),
            (
                "master_beats",
                vec![
                    "id",
                    "arc_id",
                    "beat_type",
                    "chapter_slot",
                    "anchored",
                    "intensity",
                    "summary",
                    "constraints_json",
                    "foreshadowing_json",
                    "character_refs_json",
                    "plotlines_json",
                    "dependencies_json",
                    "sort_order",
                    "created_at",
                    "updated_at",
                ],
            ),
            (
                "chapter_anchor",
                vec![
                    "id",
                    "chapter_id",
                    "beat_id",
                    "constraints_json",
                    "was_satisfied",
                    "fidelity_score",
                    "created_at",
                ],
            ),
        ] {
            let rows = sqlx::query(&format!("PRAGMA table_info({table})"))
                .fetch_all(&pool)
                .await
                .unwrap();
            let columns = rows
                .iter()
                .map(|row| row.get::<String, _>("name"))
                .collect::<std::collections::BTreeSet<_>>();

            for column in expected_columns {
                assert!(columns.contains(column), "missing {table}.{column}");
            }
        }
    }

    #[tokio::test]
    async fn world_bible_columns_exist_after_migration() {
        let pool = crate::db::connect_memory().await.unwrap();
        let rows = sqlx::query("PRAGMA table_info(world_bible)")
            .fetch_all(&pool)
            .await
            .unwrap();
        let columns = rows
            .iter()
            .map(|row| row.get::<String, _>("name"))
            .collect::<std::collections::BTreeSet<_>>();

        for column in [
            "novel_id",
            "settings_json",
            "rules_json",
            "locations_json",
            "timeline_json",
            "version",
            "updated_at",
        ] {
            assert!(columns.contains(column), "missing world_bible.{column}");
        }
    }

    #[tokio::test]
    async fn characters_columns_exist_after_migration() {
        let pool = crate::db::connect_memory().await.unwrap();
        let rows = sqlx::query("PRAGMA table_info(characters)")
            .fetch_all(&pool)
            .await
            .unwrap();
        let columns = rows
            .iter()
            .map(|row| row.get::<String, _>("name"))
            .collect::<std::collections::BTreeSet<_>>();

        for column in [
            "id",
            "novel_id",
            "name",
            "aliases_json",
            "role",
            "traits_json",
            "relationships_json",
            "arc_stage",
            "arc_beats_json",
            "rule_bindings_json",
            "first_appearance_chapter",
            "status",
            "died_in_chapter",
            "updated_at",
        ] {
            assert!(columns.contains(column), "missing characters.{column}");
        }
    }

    #[tokio::test]
    async fn plotline_and_deviation_columns_exist_after_migration() {
        let pool = crate::db::connect_memory().await.unwrap();

        for (table, expected_columns) in [
            (
                "plot_lines",
                vec![
                    "id",
                    "novel_id",
                    "name",
                    "type",
                    "priority",
                    "status",
                    "last_chapter_progressed",
                    "forget_risk_score",
                    "notes_json",
                ],
            ),
            (
                "deviation_log",
                vec![
                    "id",
                    "chapter_id",
                    "beat_id",
                    "severity",
                    "category",
                    "description",
                    "resolution",
                    "resolved_at",
                    "created_at",
                ],
            ),
        ] {
            let rows = sqlx::query(&format!("PRAGMA table_info({table})"))
                .fetch_all(&pool)
                .await
                .unwrap();
            let columns = rows
                .iter()
                .map(|row| row.get::<String, _>("name"))
                .collect::<std::collections::BTreeSet<_>>();

            for column in expected_columns {
                assert!(columns.contains(column), "missing {table}.{column}");
            }
        }
    }

    #[tokio::test]
    async fn revision_request_columns_exist_after_migration() {
        let pool = crate::db::connect_memory().await.unwrap();
        let rows = sqlx::query("PRAGMA table_info(revision_requests)")
            .fetch_all(&pool)
            .await
            .unwrap();
        let columns = rows
            .iter()
            .map(|row| row.get::<String, _>("name"))
            .collect::<std::collections::BTreeSet<_>>();

        for column in [
            "id",
            "job_id",
            "chapter_id",
            "status",
            "decision",
            "revision_hunk_id",
            "instruction",
            "quote_text",
            "quote_start_char",
            "quote_end_char",
            "created_at",
            "updated_at",
        ] {
            assert!(
                columns.contains(column),
                "missing revision_requests.{column}"
            );
        }
    }

    #[tokio::test]
    async fn interventions_columns_exist_after_migration() {
        let pool = crate::db::connect_memory().await.unwrap();
        let rows = sqlx::query("PRAGMA table_info(interventions)")
            .fetch_all(&pool)
            .await
            .unwrap();
        let columns = rows
            .iter()
            .map(|row| row.get::<String, _>("name"))
            .collect::<std::collections::BTreeSet<_>>();

        for column in [
            "id",
            "novel_id",
            "chapter_id",
            "point",
            "label",
            "description",
            "actions_json",
            "status",
            "decision",
            "decision_note",
            "created_at",
            "updated_at",
            "resolved_at",
        ] {
            assert!(columns.contains(column), "missing interventions.{column}");
        }
    }

    #[tokio::test]
    async fn phase_3_job_tables_exist_after_migration() {
        let pool = crate::db::connect_memory().await.unwrap();

        for table in ["job_queue", "job_attempts", "operation_history"] {
            let count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?",
            )
            .bind(table)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(count, 1, "missing table {table}");
        }
    }

    #[tokio::test]
    async fn roadmap_high_frequency_indexes_exist_after_migration() {
        let pool = crate::db::connect_memory().await.unwrap();

        for (index_name, expected_columns) in [
            (
                "idx_event_store_novel_sequence",
                vec!["novel_id", "sequence"],
            ),
            (
                "idx_workflow_events_job_created_id",
                vec!["job_id", "created_at", "workflow_event_id"],
            ),
            (
                "idx_candidate_artifacts_job_type",
                vec!["job_id", "artifact_type"],
            ),
            (
                "idx_llm_call_telemetry_created_provider_operation",
                vec!["created_at", "provider_kind", "operation"],
            ),
        ] {
            let rows = sqlx::query(&format!("PRAGMA index_info({index_name})"))
                .fetch_all(&pool)
                .await
                .unwrap();
            let columns = rows
                .iter()
                .map(|row| row.get::<String, _>("name"))
                .collect::<Vec<_>>();

            assert_eq!(columns, expected_columns, "unexpected index {index_name}");
        }
    }

    #[tokio::test]
    async fn migrations_upgrade_legacy_nullable_idempotency_rows() {
        let options = SqliteConnectOptions::from_str("sqlite::memory:")
            .unwrap()
            .create_if_missing(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .unwrap();

        sqlx::query(
            r#"
            CREATE TABLE event_store (
                sequence INTEGER PRIMARY KEY AUTOINCREMENT,
                event_id TEXT NOT NULL UNIQUE,
                novel_id TEXT NOT NULL,
                aggregate_id TEXT NOT NULL,
                aggregate_version INTEGER NOT NULL,
                event_type TEXT NOT NULL,
                payload_schema_version INTEGER NOT NULL,
                payload_json TEXT NOT NULL,
                actor_json TEXT NOT NULL,
                causation_id TEXT,
                correlation_id TEXT NOT NULL,
                idempotency_key TEXT,
                created_at TEXT NOT NULL,
                UNIQUE (aggregate_id, aggregate_version),
                UNIQUE (novel_id, idempotency_key)
            )
            "#,
        )
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            r#"
            INSERT INTO event_store (
                event_id,
                novel_id,
                aggregate_id,
                aggregate_version,
                event_type,
                payload_schema_version,
                payload_json,
                actor_json,
                causation_id,
                correlation_id,
                idempotency_key,
                created_at
            )
            VALUES (
                '11111111-1111-1111-1111-111111111111',
                '22222222-2222-2222-2222-222222222222',
                '33333333-3333-3333-3333-333333333333',
                1,
                'novel_created',
                1,
                '{"title":"Legacy Novel"}',
                '{"Agent":"planner"}',
                NULL,
                '44444444-4444-4444-4444-444444444444',
                NULL,
                '1700000000000000000'
            )
            "#,
        )
        .execute(&pool)
        .await
        .unwrap();

        sqlx::migrate!("./migrations").run(&pool).await.unwrap();

        let columns = sqlx::query("PRAGMA table_info(event_store)")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert!(columns.iter().any(|row| {
            row.get::<String, _>("name") == "idempotency_key" && row.get::<i64, _>("notnull") == 1
        }));

        let idempotency_key: String =
            sqlx::query_scalar("SELECT idempotency_key FROM event_store WHERE sequence = 1")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(
            idempotency_key,
            "legacy:11111111-1111-1111-1111-111111111111"
        );
    }
}

#[cfg(test)]
mod perf_schema_tests {
    use sqlx::Row;

    #[tokio::test]
    async fn job_idempotency_generated_columns_and_indexes_exist_after_migration() {
        let pool = crate::db::connect_memory().await.unwrap();

        for (table, index_name, expected_columns) in [
            (
                "jobs",
                "idx_jobs_novel_idempotency_key",
                vec!["novel_id", "idempotency_key"],
            ),
            (
                "job_queue",
                "idx_job_queue_novel_kind_idempotency_key",
                vec!["novel_id", "job_kind", "idempotency_key"],
            ),
        ] {
            // 生成列是 hidden 列，PRAGMA table_info 不显示，须用 table_xinfo；
            // hidden == 2 表示 VIRTUAL 生成列。
            let columns = sqlx::query(&format!("PRAGMA table_xinfo({table})"))
                .fetch_all(&pool)
                .await
                .unwrap();
            assert!(
                columns.iter().any(|row| {
                    row.get::<String, _>("name") == "idempotency_key"
                        && row.get::<i64, _>("hidden") == 2
                }),
                "missing {table}.idempotency_key virtual generated column"
            );

            let index_columns = sqlx::query(&format!("PRAGMA index_info({index_name})"))
                .fetch_all(&pool)
                .await
                .unwrap();
            let names = index_columns
                .iter()
                .map(|row| row.get::<String, _>("name"))
                .collect::<Vec<_>>();
            assert_eq!(names, expected_columns, "unexpected index {index_name}");
        }
    }

    #[tokio::test]
    async fn jobs_idempotency_generated_column_serves_completed_lookup() {
        let pool = crate::db::connect_memory().await.unwrap();
        let novel_a = "aaaaaaaa-1111-1111-1111-111111111111";
        let novel_b = "bbbbbbbb-2222-2222-2222-222222222222";

        for (novel_id, job_id, payload) in [
            (
                novel_a,
                "job-a-1",
                r#"{"workflow":"phase_1b_submitted_write_chapter","idempotency_key":"key-1"}"#,
            ),
            (
                novel_a,
                "job-a-2",
                r#"{"workflow":"phase_1b_submitted_write_chapter","idempotency_key":"key-2"}"#,
            ),
            // 非提交式工作流的行即使同键也不参与去重（与旧扫描语义一致）。
            (
                novel_a,
                "job-a-3",
                r#"{"workflow":"other","idempotency_key":"key-1"}"#,
            ),
            (
                novel_b,
                "job-b-1",
                r#"{"workflow":"phase_1b_submitted_write_chapter","idempotency_key":"key-1"}"#,
            ),
        ] {
            sqlx::query(
                r#"
                INSERT INTO jobs (job_id, novel_id, status, payload_json, created_at, updated_at)
                VALUES (?, ?, 'completed', ?, '1', '1')
                "#,
            )
            .bind(job_id)
            .bind(novel_id)
            .bind(payload)
            .execute(&pool)
            .await
            .unwrap();
        }

        let lookup = r#"
            SELECT job_id, payload_json
            FROM jobs
            WHERE novel_id = ?
              AND idempotency_key = ?
              AND status = 'completed'
              AND (
                  json_extract(payload_json, '$.workflow') = 'phase_1b_submitted_write_chapter'
                  OR json_extract(payload_json, '$.engine') = 'agent_team_primary_write_chapter'
              )
            ORDER BY created_at ASC
            LIMIT 1
        "#;

        let (job_id, payload_json): (String, String) = sqlx::query_as(lookup)
            .bind(novel_a)
            .bind("key-1")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(job_id, "job-a-1");
        let payload: serde_json::Value = serde_json::from_str(&payload_json).unwrap();
        assert_eq!(payload["idempotency_key"], "key-1");

        let miss: Option<String> = sqlx::query_as::<_, (String, String)>(lookup)
            .bind(novel_b)
            .bind("missing-key")
            .fetch_optional(&pool)
            .await
            .unwrap()
            .map(|(job_id, _)| job_id);
        assert!(miss.is_none());

        let plan = sqlx::query(&format!("EXPLAIN QUERY PLAN {lookup}"))
            .bind(novel_a)
            .bind("key-1")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert!(
            plan.iter().any(|row| row
                .get::<String, _>("detail")
                .contains("idx_jobs_novel_idempotency_key")),
            "lookup must use the idempotency-key index"
        );
    }

    #[tokio::test]
    async fn job_queue_idempotency_generated_column_serves_write_series_lookup() {
        use novelforge_core::ids::NovelId;

        let pool = crate::db::connect_memory().await.unwrap();
        let novel_id = uuid::Uuid::now_v7();

        for (key, chapter_count) in [("series-key-1", 3), ("series-key-2", 5)] {
            crate::job_queue::enqueue_job(
                &pool,
                Some(NovelId(novel_id)),
                "write_series",
                serde_json::json!({ "idempotency_key": key, "chapter_count": chapter_count }),
            )
            .await
            .unwrap();
        }

        let lookup = "SELECT queue_job_id, status, payload_json \
            FROM job_queue \
            WHERE novel_id = ? AND job_kind = 'write_series' AND idempotency_key = ? \
            ORDER BY created_at DESC LIMIT 1";

        let (queue_job_id, status, payload_json): (String, String, String) = sqlx::query_as(lookup)
            .bind(novel_id.to_string())
            .bind("series-key-2")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(status, "queued");
        let payload: serde_json::Value = serde_json::from_str(&payload_json).unwrap();
        assert_eq!(payload["idempotency_key"], "series-key-2");
        assert_eq!(payload["chapter_count"], 5);
        assert!(uuid::Uuid::parse_str(&queue_job_id).is_ok());

        let plan = sqlx::query(&format!("EXPLAIN QUERY PLAN {lookup}"))
            .bind(novel_id.to_string())
            .bind("series-key-2")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert!(
            plan.iter().any(|row| row
                .get::<String, _>("detail")
                .contains("idx_job_queue_novel_kind_idempotency_key")),
            "lookup must use the idempotency-key index"
        );
    }

    #[tokio::test]
    async fn job_idempotency_indexes_allow_duplicate_keys() {
        // 同 novel 同键多行是真实形态（team 路径的运行中任务可被重复提交建行），
        // 因此迁移只建普通索引，不引入会阻塞历史库升级的唯一约束。
        let pool = crate::db::connect_memory().await.unwrap();

        for job_id in ["dup-1", "dup-2"] {
            sqlx::query(
                r#"
                INSERT INTO jobs (job_id, novel_id, status, payload_json, created_at, updated_at)
                VALUES (?, 'dup-novel', 'completed', '{"workflow":"phase_1b_submitted_write_chapter","idempotency_key":"dup"}', '1', '1')
                "#,
            )
            .bind(job_id)
            .execute(&pool)
            .await
            .unwrap();
        }
        let jobs_with_key: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE idempotency_key = 'dup'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(jobs_with_key, 2);

        use novelforge_core::ids::NovelId;
        let novel_id = uuid::Uuid::now_v7();
        for chapter_count in [1, 2] {
            crate::job_queue::enqueue_job(
                &pool,
                Some(NovelId(novel_id)),
                "write_series",
                serde_json::json!({ "idempotency_key": "dup", "chapter_count": chapter_count }),
            )
            .await
            .unwrap();
        }
        let queue_with_key: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM job_queue WHERE idempotency_key = 'dup'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(queue_with_key, 2);
    }
}
