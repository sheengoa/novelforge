use std::{
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const DEFAULT_DATABASE_URL: &str = "sqlite:.novelforge/novelforge.sqlite";
const SUPPORTED_BACKUP_SCHEMA_VERSION: u64 = 1;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let command = std::env::args().nth(1);
    let database_url = std::env::var("NOVELFORGE_DATABASE_URL")
        .unwrap_or_else(|_| DEFAULT_DATABASE_URL.to_owned());
    let output = handle_command(command.as_deref(), &database_url).await?;
    println!("{output}");
    Ok(())
}

async fn handle_command(command: Option<&str>, database_url: &str) -> anyhow::Result<String> {
    if let Some(path) = command.and_then(|value| value.strip_prefix("backup:")) {
        return run_backup(database_url, path).await;
    }
    if let Some(path) = command.and_then(|value| value.strip_prefix("restore:")) {
        return run_restore(database_url, path).await;
    }

    match command.unwrap_or("doctor") {
        "doctor" => Ok(run_doctor(database_url).await.render()),
        "demo-seed" => {
            let pool = novelforge_store::db::connect(database_url).await?;
            let result = novelforge_engine::demo_runtime::seed_demo(&pool).await?;

            Ok(format!(
                "Demo seed ready: Ember Ascendant\njob_id: {}\naccepted_scene_count: {}\nblocked_scene_count: {}",
                result.job_id.0, result.accepted_scene_count, result.blocked_scene_count
            ))
        }
        "reset-demo" => {
            let pool = novelforge_store::db::connect(database_url).await?;
            novelforge_engine::demo_runtime::reset_demo(&pool).await?;

            Ok("Demo reset complete".to_owned())
        }
        name => anyhow::bail!("unknown command: {name}"),
    }
}

async fn run_backup(database_url: &str, output_path: &str) -> anyhow::Result<String> {
    sqlite_file_path(database_url)?;
    let output_dir = Path::new(output_path);
    std::fs::create_dir_all(output_dir)?;

    let database_snapshot_path = output_dir.join("database.sqlite");
    write_database_snapshot(database_url, &database_snapshot_path).await?;
    validate_database_integrity(&database_snapshot_path).await?;
    write_manifest(output_dir, database_url)?;
    // Read metadata from the snapshot to avoid TOCTOU with live database writes
    write_redacted_config_from_snapshot(&database_snapshot_path, output_dir).await?;
    write_events_jsonl_from_snapshot(&database_snapshot_path, output_dir).await?;

    Ok(format!("Backup complete: {}", output_dir.display()))
}

async fn run_restore(database_url: &str, backup_path: &str) -> anyhow::Result<String> {
    let target_path = sqlite_file_path(database_url)?;
    let backup_dir = Path::new(backup_path);
    let manifest_path = backup_dir.join("manifest.json");
    let database_path = backup_dir.join("database.sqlite");

    if !manifest_path.exists() {
        anyhow::bail!("restore requires manifest.json");
    }
    if !database_path.exists() {
        anyhow::bail!("restore requires database.sqlite");
    }
    let preflight = run_restore_preflight(&manifest_path, &database_path).await?;

    if let Some(parent) = target_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(database_path, &target_path)?;

    let pool = novelforge_store::db::connect(database_url).await?;
    pool.close().await;

    Ok(format!(
        "Restore complete: {}\n{}",
        target_path.display(),
        preflight.render()
    ))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RestorePreflightReport {
    manifest: &'static str,
    integrity: &'static str,
    migrations: &'static str,
}

impl RestorePreflightReport {
    fn render(&self) -> String {
        format!(
            "Preflight: manifest {}, integrity {}, migrations {}",
            self.manifest, self.integrity, self.migrations
        )
    }
}

async fn run_restore_preflight(
    manifest_path: &Path,
    database_path: &Path,
) -> anyhow::Result<RestorePreflightReport> {
    validate_manifest(manifest_path)?;
    validate_backup_database(database_path).await?;

    Ok(RestorePreflightReport {
        manifest: "ok",
        integrity: "ok",
        migrations: "ok",
    })
}

fn validate_manifest(manifest_path: &Path) -> anyhow::Result<()> {
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(manifest_path)?)?;
    let schema_version = manifest
        .get("schema_version")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| anyhow::anyhow!("restore manifest missing schema_version"))?;

    if schema_version != SUPPORTED_BACKUP_SCHEMA_VERSION {
        anyhow::bail!("unsupported backup schema_version: {schema_version}");
    }

    Ok(())
}

async fn validate_backup_database(database_path: &Path) -> anyhow::Result<()> {
    let validation_path = std::env::temp_dir().join(format!(
        "novelforge-restore-validation-{}-{}.sqlite",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));

    let validation_result = async {
        std::fs::copy(database_path, &validation_path)?;
        let validation_database_url = format!("sqlite:{}", validation_path.display());
        let pool = novelforge_store::db::connect(&validation_database_url).await?;
        pool.close().await;
        validate_database_integrity(&validation_path).await?;
        anyhow::Ok(())
    }
    .await;

    let _ = std::fs::remove_file(&validation_path);

    if validation_result.is_err() {
        anyhow::bail!("restore backup database is invalid");
    }

    Ok(())
}

async fn validate_database_integrity(database_path: &Path) -> anyhow::Result<()> {
    let database_url = format!("sqlite:{}", database_path.display());
    let pool = novelforge_store::db::connect(&database_url).await?;
    let result: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(&pool)
        .await?;
    pool.close().await;

    if result != "ok" {
        anyhow::bail!("sqlite integrity_check failed: {result}");
    }

    Ok(())
}

fn sqlite_file_path(database_url: &str) -> anyhow::Result<PathBuf> {
    let raw = database_url
        .strip_prefix("sqlite://")
        .or_else(|| database_url.strip_prefix("sqlite:"))
        .ok_or_else(|| anyhow::anyhow!("backup only supports sqlite:<path> database URLs"))?;
    let (database, params) = raw
        .split_once('?')
        .map_or((raw, ""), |(database, params)| (database, params));

    if database == ":memory:"
        || database.trim().is_empty()
        || params
            .split('&')
            .any(|param| matches!(param, "mode=memory" | "mode=memory;"))
    {
        anyhow::bail!("backup requires a file-backed SQLite database");
    }

    Ok(PathBuf::from(database))
}

async fn write_database_snapshot(database_url: &str, output_path: &Path) -> anyhow::Result<()> {
    let _ = std::fs::remove_file(output_path);
    let escaped = output_path.to_string_lossy().replace('\'', "''");
    let pool = novelforge_store::db::connect(database_url).await?;
    sqlx::query(&format!("VACUUM main INTO '{escaped}'"))
        .execute(&pool)
        .await?;
    pool.close().await;
    Ok(())
}

fn write_manifest(output_dir: &Path, database_url: &str) -> anyhow::Result<()> {
    let created_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_secs()
        .to_string();
    let manifest = serde_json::json!({
        "schema_version": 1,
        "created_at": created_at,
        "database_url_redacted": redact_database_url(database_url),
    });

    std::fs::write(
        output_dir.join("manifest.json"),
        serde_json::to_string_pretty(&manifest)?,
    )?;

    Ok(())
}

async fn write_redacted_config_from_snapshot(
    snapshot_path: &Path,
    output_dir: &Path,
) -> anyhow::Result<()> {
    let snapshot_url = format!("sqlite://{}", snapshot_path.display());
    let pool = novelforge_store::db::connect(&snapshot_url).await?;
    let rows = sqlx::query_as::<_, (String, Option<String>, String, Option<String>, bool)>(
        r#"
        SELECT provider_kind, base_url, model, api_key_env, allow_local_base_url
        FROM provider_configs
        WHERE enabled = 1
        ORDER BY updated_at DESC
        "#,
    )
    .fetch_all(&pool)
    .await?;

    let mut config = String::new();
    for (index, (provider_kind, base_url, model, api_key_env, allow_local_base_url)) in
        rows.into_iter().enumerate()
    {
        if index > 0 {
            config.push('\n');
        }
        config.push_str("[[providers]]\n");
        config.push_str(&format!(
            "provider_kind = \"{}\"\n",
            toml_escape(&provider_kind)
        ));
        if let Some(base_url) = base_url {
            config.push_str(&format!("base_url = \"{}\"\n", toml_escape(&base_url)));
        }
        config.push_str(&format!("model = \"{}\"\n", toml_escape(&model)));
        if let Some(api_key_env) = api_key_env {
            config.push_str(&format!(
                "api_key_env = \"{}\"\n",
                toml_escape(&api_key_env)
            ));
        }
        config.push_str(&format!(
            "allow_local_base_url = {}\n",
            if allow_local_base_url {
                "true"
            } else {
                "false"
            }
        ));
    }

    if config.is_empty() {
        config.push_str(
            "[[providers]]\nprovider_kind = \"mock\"\napi_key_env = \"\"\nallow_local_base_url = false\n",
        );
    }

    std::fs::write(output_dir.join("config.redacted.toml"), config)?;
    Ok(())
}

fn toml_escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

async fn write_events_jsonl_from_snapshot(
    snapshot_path: &Path,
    output_dir: &Path,
) -> anyhow::Result<()> {
    let snapshot_url = format!("sqlite://{}", snapshot_path.display());
    let pool = novelforge_store::db::connect(&snapshot_url).await?;
    let rows = sqlx::query_as::<_, (i64, String, String, String)>(
        r#"
        SELECT sequence, event_type, payload_json, created_at
        FROM event_store
        ORDER BY sequence
        "#,
    )
    .fetch_all(&pool)
    .await?;

    let mut output = String::new();
    for (sequence, event_type, payload_json, created_at) in rows {
        let payload: serde_json::Value = serde_json::from_str(&payload_json)?;
        let line = serde_json::json!({
            "sequence": sequence,
            "event_type": event_type,
            "payload": payload,
            "created_at": created_at,
        });
        output.push_str(&serde_json::to_string(&line)?);
        output.push('\n');
    }

    std::fs::write(output_dir.join("events.jsonl"), output)?;
    Ok(())
}

fn redact_database_url(database_url: &str) -> String {
    if database_url.starts_with("sqlite:") {
        "sqlite:<redacted>".to_owned()
    } else {
        "<redacted>".to_owned()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DoctorReport {
    database_url_configured: bool,
    database_connection: &'static str,
    projection_check: &'static str,
}

async fn run_doctor(database_url: &str) -> DoctorReport {
    let database_url_configured = std::env::var("NOVELFORGE_DATABASE_URL")
        .ok()
        .is_some_and(|value| !value.trim().is_empty());

    let Ok(pool) = novelforge_store::db::connect(database_url).await else {
        return DoctorReport {
            database_url_configured,
            database_connection: "failed",
            projection_check: "unavailable",
        };
    };

    let projection_check =
        match novelforge_engine::demo_runtime::demo_projection_is_current(&pool).await {
            Ok(true) => "current",
            Ok(false) => "missing",
            Err(_) => "unavailable",
        };

    DoctorReport {
        database_url_configured,
        database_connection: "ok",
        projection_check,
    }
}

impl DoctorReport {
    fn render(&self) -> String {
        let config_status = if self.database_url_configured {
            "present"
        } else {
            "default"
        };

        [
            "NovelForge doctor".to_owned(),
            format!("config: {config_status}"),
            "provider: mock".to_owned(),
            format!("database_url_configured: {}", self.database_url_configured),
            format!("database_connection: {}", self.database_connection),
            format!("projection_check: {}", self.projection_check),
        ]
        .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_database_url(name: &str) -> String {
        let path = std::env::temp_dir().join(format!(
            "novelforge-cli-{name}-{}.sqlite",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);

        format!("sqlite:{}", path.display())
    }

    #[tokio::test]
    async fn defaults_to_doctor() {
        let output = handle_command(None, &test_database_url("defaults"))
            .await
            .unwrap();

        assert!(output.contains("NovelForge doctor"));
        assert!(output.contains("config:"));
        assert!(output.contains("provider: mock"));
        assert!(output.contains("database_connection: ok"));
    }

    #[tokio::test]
    async fn runs_doctor() {
        let output = handle_command(Some("doctor"), &test_database_url("doctor"))
            .await
            .unwrap();

        assert!(output.contains("NovelForge doctor"));
        assert!(output.contains("provider: mock"));
    }

    #[tokio::test]
    async fn doctor_reports_missing_projection_before_seed() {
        let report = run_doctor(&test_database_url("missing-projection")).await;

        assert_eq!(report.database_connection, "ok");
        assert_eq!(report.projection_check, "missing");
    }

    #[tokio::test]
    async fn runs_demo_seed_and_doctor_sees_projection() {
        let database_url = test_database_url("seed");

        let output = handle_command(Some("demo-seed"), &database_url)
            .await
            .unwrap();
        assert!(output.contains("Demo seed ready: Ember Ascendant"));
        assert!(output.contains("accepted_scene_count: 2"));
        assert!(output.contains("blocked_scene_count: 1"));

        let pool = novelforge_store::db::connect(&database_url).await.unwrap();
        assert!(
            novelforge_engine::demo_runtime::load_or_rebuild_demo_read_model(&pool)
                .await
                .unwrap()
                .is_some()
        );

        let report = run_doctor(&database_url).await;
        assert_eq!(report.projection_check, "current");
    }

    #[tokio::test]
    async fn runs_reset_demo() {
        let database_url = test_database_url("reset");

        handle_command(Some("demo-seed"), &database_url)
            .await
            .unwrap();
        assert_eq!(
            handle_command(Some("reset-demo"), &database_url)
                .await
                .unwrap(),
            "Demo reset complete"
        );

        let pool = novelforge_store::db::connect(&database_url).await.unwrap();
        assert!(
            novelforge_engine::demo_runtime::load_or_rebuild_demo_read_model(&pool)
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn backup_writes_manifest_and_database_copy() {
        let database_url = test_database_url("backup");
        handle_command(Some("demo-seed"), &database_url)
            .await
            .unwrap();
        let output_dir =
            std::env::temp_dir().join(format!("novelforge-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&output_dir);
        let command = format!("backup:{}", output_dir.display());

        let output = handle_command(Some(&command), &database_url).await.unwrap();

        assert!(output.contains("Backup complete"));
        assert!(output_dir.join("manifest.json").exists());
        assert!(output_dir.join("database.sqlite").exists());
        validate_database_integrity(&output_dir.join("database.sqlite"))
            .await
            .unwrap();
    }

    #[test]
    fn sqlite_file_path_supports_sqlite_double_slash_relative_urls() {
        assert_eq!(
            sqlite_file_path("sqlite://.novelforge/novelforge.sqlite")
                .unwrap()
                .to_string_lossy(),
            ".novelforge/novelforge.sqlite"
        );
    }

    #[test]
    fn sqlite_file_path_supports_sqlite_triple_slash_absolute_urls() {
        assert_eq!(
            sqlite_file_path("sqlite:///tmp/novelforge.sqlite")
                .unwrap()
                .to_string_lossy(),
            "/tmp/novelforge.sqlite"
        );
    }

    #[tokio::test]
    async fn backup_snapshot_can_be_opened_after_source_connection_stays_alive() {
        let database_url = test_database_url("backup-online-source");
        let pool = novelforge_store::db::connect(&database_url).await.unwrap();
        novelforge_engine::demo_runtime::seed_demo(&pool)
            .await
            .unwrap();

        let output_dir =
            std::env::temp_dir().join(format!("novelforge-online-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&output_dir);

        handle_command(
            Some(&format!("backup:{}", output_dir.display())),
            &database_url,
        )
        .await
        .unwrap();

        let backup_database_url =
            format!("sqlite:{}", output_dir.join("database.sqlite").display());
        let backup_pool = novelforge_store::db::connect(&backup_database_url)
            .await
            .unwrap();
        assert!(
            novelforge_engine::demo_runtime::load_or_rebuild_demo_read_model(&backup_pool)
                .await
                .unwrap()
                .is_some()
        );

        pool.close().await;
    }

    #[tokio::test]
    async fn backup_redacts_provider_secret_values() {
        let database_url = test_database_url("backup-redacts");
        let pool = novelforge_store::db::connect(&database_url).await.unwrap();
        sqlx::query(
            r#"
            INSERT INTO local_users (user_id, display_name, role, created_at, updated_at)
            VALUES ('local-user', 'Local User', 'owner', '0', '0')
            "#,
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            r#"
            INSERT INTO provider_configs (
                provider_id,
                owner_id,
                provider_kind,
                base_url,
                model,
                api_key_env,
                enabled,
                allow_local_base_url,
                created_at,
                updated_at
            )
            VALUES (
                'local-default-provider',
                'local-user',
                'openai_compatible',
                'https://api.example.test/v1',
                'writer',
                'NOVELFORGE_TEST_SECRET_VALUE',
                1,
                1,
                '0',
                '0'
            )
            "#,
        )
        .execute(&pool)
        .await
        .unwrap();
        pool.close().await;
        std::env::set_var("NOVELFORGE_TEST_SECRET_VALUE", "should-not-appear");

        let output_dir =
            std::env::temp_dir().join(format!("novelforge-backup-redacts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&output_dir);
        let command = format!("backup:{}", output_dir.display());

        handle_command(Some(&command), &database_url).await.unwrap();

        let redacted_config =
            std::fs::read_to_string(output_dir.join("config.redacted.toml")).unwrap();
        assert!(redacted_config.contains("NOVELFORGE_TEST_SECRET_VALUE"));
        assert!(redacted_config.contains("allow_local_base_url = true"));
        assert!(!redacted_config.contains("should-not-appear"));
        let manifest = std::fs::read_to_string(output_dir.join("manifest.json")).unwrap();
        let events = std::fs::read_to_string(output_dir.join("events.jsonl")).unwrap();
        assert!(!manifest.contains("should-not-appear"));
        assert!(!events.contains("should-not-appear"));

        std::env::remove_var("NOVELFORGE_TEST_SECRET_VALUE");
    }

    #[tokio::test]
    async fn restore_copies_backup_database_and_runs_migrations() {
        let database_url = test_database_url("restore-source");
        handle_command(Some("demo-seed"), &database_url)
            .await
            .unwrap();
        let output_dir =
            std::env::temp_dir().join(format!("novelforge-restore-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&output_dir);
        handle_command(
            Some(&format!("backup:{}", output_dir.display())),
            &database_url,
        )
        .await
        .unwrap();

        let restore_database_url = test_database_url("restore-target");
        let output = handle_command(
            Some(&format!("restore:{}", output_dir.display())),
            &restore_database_url,
        )
        .await
        .unwrap();

        assert!(output.contains("Restore complete"));
        assert!(output.contains("Preflight: manifest ok, integrity ok, migrations ok"));
        let pool = novelforge_store::db::connect(&restore_database_url)
            .await
            .unwrap();
        assert!(
            novelforge_engine::demo_runtime::load_or_rebuild_demo_read_model(&pool)
                .await
                .unwrap()
                .is_some()
        );
    }

    #[tokio::test]
    async fn restore_rejects_unsupported_backup_manifest_version() {
        let database_url = test_database_url("restore-version-source");
        handle_command(Some("demo-seed"), &database_url)
            .await
            .unwrap();
        let output_dir = std::env::temp_dir().join(format!(
            "novelforge-restore-version-backup-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&output_dir);
        handle_command(
            Some(&format!("backup:{}", output_dir.display())),
            &database_url,
        )
        .await
        .unwrap();

        std::fs::write(
            output_dir.join("manifest.json"),
            serde_json::json!({
                "schema_version": 999,
                "created_at": "0",
                "database_url_redacted": "sqlite:<redacted>"
            })
            .to_string(),
        )
        .unwrap();

        let restore_database_url = test_database_url("restore-version-target");
        let error = handle_command(
            Some(&format!("restore:{}", output_dir.display())),
            &restore_database_url,
        )
        .await
        .unwrap_err();

        assert_eq!(error.to_string(), "unsupported backup schema_version: 999");
    }

    #[tokio::test]
    async fn restore_rejects_corrupted_backup_without_overwriting_target() {
        let target_database_url = test_database_url("restore-corrupt-target");
        handle_command(Some("demo-seed"), &target_database_url)
            .await
            .unwrap();

        let output_dir = std::env::temp_dir().join(format!(
            "novelforge-restore-corrupt-backup-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&output_dir);
        std::fs::create_dir_all(&output_dir).unwrap();
        std::fs::write(
            output_dir.join("manifest.json"),
            serde_json::json!({
                "schema_version": 1,
                "created_at": "0",
                "database_url_redacted": "sqlite:<redacted>"
            })
            .to_string(),
        )
        .unwrap();
        std::fs::write(output_dir.join("database.sqlite"), "not a sqlite database").unwrap();

        let error = handle_command(
            Some(&format!("restore:{}", output_dir.display())),
            &target_database_url,
        )
        .await
        .unwrap_err();

        assert_eq!(error.to_string(), "restore backup database is invalid");

        let pool = novelforge_store::db::connect(&target_database_url)
            .await
            .unwrap();
        assert!(
            novelforge_engine::demo_runtime::load_or_rebuild_demo_read_model(&pool)
                .await
                .unwrap()
                .is_some()
        );
    }

    #[tokio::test]
    async fn rejects_unknown_command() {
        let err = handle_command(Some("wat"), &test_database_url("unknown"))
            .await
            .unwrap_err();

        assert_eq!(err.to_string(), "unknown command: wat");
    }
}
