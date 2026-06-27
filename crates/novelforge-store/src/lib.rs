pub mod db;
pub mod drafts;
pub mod event_store;
pub mod jobs;
pub mod novels;
pub mod projections;
pub mod settings;
pub mod telemetry;

pub use event_store::EventStore;

#[cfg(test)]
mod phase_2_schema_tests {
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
}
