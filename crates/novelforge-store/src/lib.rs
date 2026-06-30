pub mod chapters;
pub mod db;
pub mod drafts;
pub mod event_store;
pub mod job_queue;
pub mod jobs;
pub mod novels;
pub mod operation_history;
pub mod projections;
pub mod quality_confirmation;
pub mod settings;
pub mod telemetry;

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
