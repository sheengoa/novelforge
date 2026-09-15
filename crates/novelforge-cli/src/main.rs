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
        "version" => Ok(render_version()),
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
    ensure_target_database_is_idle(&target_path).await?;
    let preflight = run_restore_preflight(&manifest_path, &database_path).await?;

    if let Some(parent) = target_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(database_path, &target_path)?;
    // 覆盖后清理可能残留的 WAL/SHM，避免旧日志被应用到恢复出的数据库。
    for suffix in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(PathBuf::from(format!("{}{suffix}", target_path.display())));
    }

    let pool = novelforge_store::db::connect(database_url).await?;
    let rebuilt_projection_count = rebuild_restored_read_model_projections(&pool).await?;
    pool.close().await;

    Ok(format!(
        "Restore complete: {}\n{}\nProjection rebuild: {} read model(s)",
        target_path.display(),
        preflight.render(),
        rebuilt_projection_count
    ))
}

/// 恢复前确认目标数据库当前没有活跃写入方：
/// 无法取得写锁时拒绝执行，防止覆盖正在被服务使用的数据库。
///
/// 空闲运行中的 server 在 WAL 模式下不持有写锁，写锁探测探不到它，
/// 因此补充默认服务端口的连通性预检。端口有监听时再做一次 HTTP 指纹
/// 确认（/api/health 返回 {"status":"ok"}）：确认是 NovelForge 才拒绝；
/// 恰好占用同端口的其他服务不阻断恢复，仅输出提示。
///
/// 残留的 WAL/SHM 边车文件（如上次进程崩溃遗留）只输出警告——
/// 它们会在覆盖完成后被强制删除，避免旧日志被应用到恢复出的数据库。
async fn ensure_target_database_is_idle(target_path: &Path) -> anyhow::Result<()> {
    use sqlx::Connection as _;
    use std::str::FromStr;

    if !target_path.exists() {
        return Ok(());
    }
    for suffix in ["-wal", "-shm"] {
        let sidecar = PathBuf::from(format!("{}{suffix}", target_path.display()));
        if sidecar.exists() {
            eprintln!(
                "warning: target database has a {suffix} sidecar file; \
                 if a server is still running, stop it before restoring. \
                 The stale sidecar will be removed after the restore."
            );
        }
    }

    let port = std::env::var("NOVELFORGE_BIND_ADDR")
        .ok()
        .and_then(|bind_addr| bind_addr.rsplit(':').next()?.parse::<u16>().ok())
        .unwrap_or(3000);
    if let Some(verdict) = probe_novelforge_health(port) {
        match verdict {
            HealthProbe::NovelForge => {
                anyhow::bail!(
                    "a NovelForge server is responding on port {port}; \
                     stop it before restoring"
                );
            }
            HealthProbe::OtherService => {
                eprintln!(
                    "note: port {port} is used by another (non-NovelForge) service; \
                     continuing with the restore"
                );
            }
        }
    }

    let options = sqlx::sqlite::SqliteConnectOptions::from_str(&format!(
        "sqlite://{}",
        target_path.display()
    ))?
    .busy_timeout(std::time::Duration::from_millis(500));
    let mut connection = sqlx::sqlite::SqliteConnection::connect_with(&options).await?;
    if let Err(error) = sqlx::query("BEGIN IMMEDIATE")
        .execute(&mut connection)
        .await
    {
        anyhow::bail!(
            "target database is locked by another process ({error}); \
             stop the running server before restoring"
        );
    }
    let _ = sqlx::query("ROLLBACK").execute(&mut connection).await;
    connection.close().await?;

    Ok(())
}

/// 端口健康探测结论。
enum HealthProbe {
    /// 端口上的服务应答了 NovelForge 的 /api/health 指纹。
    NovelForge,
    /// 端口被其他（非 NovelForge）服务占用。
    OtherService,
}

/// 探测本机端口的服务是否为 NovelForge server。
///
/// 无监听（连接失败）返回 None；用裸 TCP 发送 HTTP 请求避免引入
/// HTTP 客户端依赖。整体限时 2 秒，任何 IO/解析异常一律按
/// OtherService 处理——探测的目的是识别在跑的 NovelForge，而不是
/// 阻断恢复。
fn probe_novelforge_health(port: u16) -> Option<HealthProbe> {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::time::Duration;

    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
    let request =
        format!("GET /api/health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(request.as_bytes()).is_err() {
        return Some(HealthProbe::OtherService);
    }
    let mut response = Vec::new();
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    let mut buffer = [0u8; 1024];
    while response.len() < 8 * 1024 && std::time::Instant::now() < deadline {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => response.extend_from_slice(&buffer[..read]),
            Err(_) => break,
        }
    }
    let body = String::from_utf8_lossy(&response);
    // NovelForge /api/health 的响应体固定为 {"status":"ok"}。
    if body.contains(r#""status":"ok""#) {
        Some(HealthProbe::NovelForge)
    } else {
        Some(HealthProbe::OtherService)
    }
}

fn render_version() -> String {
    format!(
        "novelforge-cli {}\nsupported backup schema_version: {}",
        env!("CARGO_PKG_VERSION"),
        SUPPORTED_BACKUP_SCHEMA_VERSION
    )
}

async fn rebuild_restored_read_model_projections(pool: &sqlx::SqlitePool) -> anyhow::Result<usize> {
    let novels = novelforge_store::novels::list_novels(pool).await?;
    let mut rebuilt = 0;
    for novel in novels {
        if novelforge_engine::product_runtime::rebuild_read_model_projection(pool, novel.novel_id)
            .await?
            .is_some()
        {
            rebuilt += 1;
        }
    }
    Ok(rebuilt)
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
        let pool = novelforge_store::db::connect_for_validation(&validation_database_url).await?;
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
        "cli_version": env!("CARGO_PKG_VERSION"),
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
struct DoctorProviderInfo {
    /// 数据库 provider_configs 中配置的 provider 类型；None 表示未配置，使用内置 mock 默认。
    kind: Option<String>,
    model: Option<String>,
    base_url: Option<String>,
    api_key_env: Option<String>,
    /// api_key_env 指向的环境变量当前是否存在；未配置 api_key_env 时为 None。
    api_key_env_present: Option<bool>,
}

impl DoctorProviderInfo {
    fn unconfigured() -> Self {
        Self {
            kind: None,
            model: None,
            base_url: None,
            api_key_env: None,
            api_key_env_present: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DoctorReport {
    database_url_configured: bool,
    database_connection: &'static str,
    projection_check: &'static str,
    provider: DoctorProviderInfo,
    /// 最新已应用的 sqlx 迁移版本；无法读取时为 "unknown"。
    schema_version: String,
    /// 数据库 -wal 边车文件大小（字节）；非文件库时为 None。
    wal_file_size_bytes: Option<u64>,
    /// backups 目录中最近一次备份的时间戳（Unix 秒）；无备份或目录不可读时为 None。
    latest_backup_at: Option<i64>,
}

/// 扫描数据库同级的 backups 目录，取最近一次备份的时间戳。
/// 目录内带 manifest.json 的子目录优先使用 manifest 的 created_at（Unix 秒），
/// 其余条目回退到文件系统修改时间（覆盖 pre-migrate 快照等场景）。
fn latest_backup_timestamp(database_path: Option<&Path>) -> Option<i64> {
    let database_path = database_path?;
    let backup_dir = database_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("backups"), |parent| parent.join("backups"));
    let entries = std::fs::read_dir(&backup_dir).ok()?;

    let mut latest: Option<i64> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        let manifest_timestamp = std::fs::read_to_string(path.join("manifest.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|manifest| {
                let created_at = manifest.get("created_at")?;
                // 备份 manifest 的 created_at 以字符串形式记录 Unix 秒，同时兼容数字。
                created_at.as_i64().or_else(|| {
                    created_at
                        .as_str()
                        .and_then(|text| text.parse::<i64>().ok())
                })
            });
        let entry_timestamp = manifest_timestamp.or_else(|| {
            entry
                .metadata()
                .ok()
                .and_then(|meta| meta.modified().ok())
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map(|duration| duration.as_secs() as i64)
        });
        if let Some(timestamp) = entry_timestamp {
            latest = Some(latest.map_or(timestamp, |current| current.max(timestamp)));
        }
    }
    latest
}

/// 数据库 -wal 边车文件大小（字节）；文件不存在时为 0。
fn wal_file_size_bytes(database_path: &Path) -> u64 {
    std::fs::metadata(PathBuf::from(format!("{}-wal", database_path.display())))
        .map(|meta| meta.len())
        .unwrap_or(0)
}

async fn run_doctor(database_url: &str) -> DoctorReport {
    let database_url_configured = std::env::var("NOVELFORGE_DATABASE_URL")
        .ok()
        .is_some_and(|value| !value.trim().is_empty());

    let database_file_path = sqlite_file_path(database_url).ok();
    let wal_file_size_bytes = database_file_path.as_deref().map(wal_file_size_bytes);
    let latest_backup_at = latest_backup_timestamp(database_file_path.as_deref());

    let Ok(pool) = novelforge_store::db::connect(database_url).await else {
        return DoctorReport {
            database_url_configured,
            database_connection: "failed",
            projection_check: "unavailable",
            provider: DoctorProviderInfo::unconfigured(),
            schema_version: "unknown".to_owned(),
            wal_file_size_bytes,
            latest_backup_at,
        };
    };

    let provider = match novelforge_store::settings::load_provider_settings(&pool).await {
        Ok(Some(settings)) => DoctorProviderInfo {
            api_key_env_present: settings
                .api_key_env
                .as_ref()
                .map(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty())),
            kind: Some(settings.provider_kind),
            model: Some(settings.model),
            base_url: settings.base_url,
            api_key_env: settings.api_key_env,
        },
        _ => DoctorProviderInfo::unconfigured(),
    };

    let schema_version =
        match sqlx::query_scalar::<_, Option<i64>>("SELECT MAX(version) FROM _sqlx_migrations")
            .fetch_one(&pool)
            .await
        {
            Ok(Some(version)) => version.to_string(),
            _ => "unknown".to_owned(),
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
        provider,
        schema_version,
        wal_file_size_bytes,
        latest_backup_at,
    }
}

impl DoctorReport {
    fn render(&self) -> String {
        let config_status = if self.database_url_configured {
            "present"
        } else {
            "default"
        };

        // 未配置 provider 时保持既有的 "provider: mock" 输出，并注明来源。
        let provider_line = match &self.provider.kind {
            Some(kind) => format!("provider: {kind}"),
            None => "provider: mock（数据库未配置，使用内置默认）".to_owned(),
        };
        let model_line = match &self.provider.model {
            Some(model) => format!("provider_model: {model}"),
            None => "provider_model: 未配置".to_owned(),
        };
        let base_url_line = match &self.provider.base_url {
            Some(base_url) => format!("provider_base_url: {base_url}"),
            None => "provider_base_url: 未配置".to_owned(),
        };
        let api_key_env_line = match (
            &self.provider.api_key_env,
            self.provider.api_key_env_present,
        ) {
            (Some(name), Some(true)) => format!("provider_api_key_env: {name}（环境变量已设置）"),
            (Some(name), Some(false)) => {
                format!("provider_api_key_env: {name}（环境变量未设置）")
            }
            (Some(name), None) => format!("provider_api_key_env: {name}"),
            (None, _) => "provider_api_key_env: 未配置".to_owned(),
        };
        let wal_line = match self.wal_file_size_bytes {
            Some(size) => format!("wal_file_size_bytes: {size}"),
            None => "wal_file_size_bytes: unavailable（非文件库）".to_owned(),
        };
        let backup_line = match self.latest_backup_at {
            Some(timestamp) => format!("latest_backup: {timestamp}"),
            None => "latest_backup: none".to_owned(),
        };

        [
            "NovelForge doctor".to_owned(),
            format!("config: {config_status}"),
            provider_line,
            model_line,
            base_url_line,
            api_key_env_line,
            format!("schema_version: {}", self.schema_version),
            wal_line,
            backup_line,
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

    async fn insert_v2_restore_fixture(pool: &sqlx::SqlitePool) {
        let novel_id = "018ff100-0000-7000-8000-000000000001";
        let chapter_id = "018ff100-0000-7000-8000-000000000002";
        let outline_id = "018ff100-0000-7000-8000-000000000003";
        let arc_id = "018ff100-0000-7000-8000-000000000004";
        let beat_id = "018ff100-0000-7000-8000-000000000005";
        let novel_id_value =
            novelforge_core::ids::NovelId(uuid::Uuid::parse_str(novel_id).unwrap());
        let chapter_id_value =
            novelforge_core::ids::ChapterId(uuid::Uuid::parse_str(chapter_id).unwrap());
        let beat_id_value = uuid::Uuid::parse_str(beat_id).unwrap();

        novelforge_store::series_state::upsert_series_state_with_event(
            pool,
            &novelforge_store::series_state::SeriesStateRow {
                novel_id: novel_id_value,
                state_json: r#"{"current_chapter":1}"#.to_owned(),
                updated_at: "2026-07-01T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        novelforge_store::chapters::upsert_chapter_with_event(
            pool,
            &novelforge_store::chapters::ChapterRow {
                chapter_id: chapter_id_value,
                novel_id: novel_id_value,
                chapter_index: 1,
                title: "第一章".to_owned(),
                status: "published".to_owned(),
                plan_json: Some(r#"{"goal":"开篇"}"#.to_owned()),
                body_json: None,
                final_verdict: None,
                draft: Some("草稿".to_owned()),
                content: Some("正文".to_owned()),
                annotations_json: r#"[{"severity":"world_rule"}]"#.to_owned(),
                word_count: 2,
                length_target_min: Some(7000),
                length_target_max: Some(10000),
                published_at: Some("2026-07-01T00:01:00Z".to_owned()),
            },
        )
        .await
        .unwrap();
        novelforge_store::chapters::insert_chapter_snapshot_with_event(
            pool,
            novel_id_value,
            &novelforge_store::chapters::ChapterSnapshotRow {
                id: uuid::Uuid::parse_str("018ff100-0000-7000-8000-000000000006").unwrap(),
                chapter_id: chapter_id_value,
                snapshot_type: "post_revise".to_owned(),
                content: "正文".to_owned(),
                created_at: "2026-07-01T00:02:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let outline = novelforge_store::master_outline::MasterOutlineRow {
            id: uuid::Uuid::parse_str(outline_id).unwrap(),
            novel_id: novel_id_value,
            branch_id: None,
            version: 1,
            title: "总纲".to_owned(),
            premise: "前提".to_owned(),
            ending_anchor: "结局".to_owned(),
            status: "Active".to_owned(),
            created_at: "2026-07-01T00:00:00Z".to_owned(),
            updated_at: "2026-07-01T00:00:00Z".to_owned(),
        };
        let arc = novelforge_store::master_outline::ArcRow {
            id: uuid::Uuid::parse_str(arc_id).unwrap(),
            outline_id: outline.id,
            arc_index: 1,
            title: "第一卷".to_owned(),
            summary: "卷概要".to_owned(),
            chapter_range_start: Some(1),
            chapter_range_end: Some(10),
            status: "Draft".to_owned(),
            created_at: "2026-07-01T00:01:00Z".to_owned(),
            updated_at: "2026-07-01T00:01:00Z".to_owned(),
        };
        let beat = novelforge_store::master_outline::MasterBeatRow {
            id: beat_id_value,
            arc_id: arc.id,
            beat_type: "Setup".to_owned(),
            chapter_slot: Some(1),
            anchored: true,
            intensity: 0.5,
            summary: "关键情节点".to_owned(),
            constraints_json: "[]".to_owned(),
            foreshadowing_json: "[]".to_owned(),
            character_refs_json: "[]".to_owned(),
            plotlines_json: "[]".to_owned(),
            dependencies_json: "[]".to_owned(),
            sort_order: 0,
            created_at: "2026-07-01T00:02:00Z".to_owned(),
            updated_at: "2026-07-01T00:02:00Z".to_owned(),
        };
        novelforge_store::master_outline::insert_master_outline_tree_with_event(
            pool,
            &outline,
            &[(arc, vec![beat])],
        )
        .await
        .unwrap();
        novelforge_store::world_bible::upsert_world_bible_with_event(
            pool,
            &novelforge_store::world_bible::WorldBibleRow {
                novel_id: novel_id_value,
                settings_json: "[]".to_owned(),
                rules_json: r#"[{"id":"rule-1"}]"#.to_owned(),
                locations_json: "[]".to_owned(),
                timeline_json: "[]".to_owned(),
                version: 1,
                updated_at: "2026-07-01T00:03:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        novelforge_store::characters::upsert_character_with_event(
            pool,
            &novelforge_store::characters::CharacterRow {
                id: uuid::Uuid::parse_str("018ff100-0000-7000-8000-000000000007").unwrap(),
                novel_id: novel_id_value,
                name: "林越".to_owned(),
                aliases_json: "[]".to_owned(),
                role: "protagonist".to_owned(),
                traits_json: "[]".to_owned(),
                relationships_json: "[]".to_owned(),
                arc_stage: "awakening".to_owned(),
                arc_beats_json: "[]".to_owned(),
                rule_bindings_json: "[]".to_owned(),
                first_appearance_chapter: Some(1),
                status: "active".to_owned(),
                died_in_chapter: None,
                updated_at: "2026-07-01T00:04:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        novelforge_store::plotlines::upsert_plot_line_with_event(
            pool,
            &novelforge_store::plotlines::PlotLineRow {
                id: uuid::Uuid::parse_str("018ff100-0000-7000-8000-000000000008").unwrap(),
                novel_id: novel_id_value,
                name: "主线".to_owned(),
                line_type: "main".to_owned(),
                priority: 9,
                status: "active".to_owned(),
                last_chapter_progressed: Some(1),
                forget_risk_score: 0.1,
                notes_json: "[]".to_owned(),
            },
        )
        .await
        .unwrap();
        novelforge_store::plotlines::insert_deviation_log_with_event(
            pool,
            novel_id_value,
            &novelforge_store::plotlines::DeviationLogRow {
                id: uuid::Uuid::parse_str("018ff100-0000-7000-8000-000000000009").unwrap(),
                chapter_id: chapter_id_value,
                beat_id: beat_id_value,
                severity: "Minor".to_owned(),
                category: "BeatDrift".to_owned(),
                description: "轻微偏移".to_owned(),
                resolution: "Accepted".to_owned(),
                resolved_at: None,
                created_at: "2026-07-01T00:05:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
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
    async fn doctor_reports_real_provider_settings() {
        let database_url = test_database_url("doctor-provider");
        let pool = novelforge_store::db::connect(&database_url).await.unwrap();
        novelforge_store::settings::save_provider_settings(
            &pool,
            &novelforge_core::api::ProviderSettingsRequest {
                provider_kind: "openai_compatible".to_owned(),
                base_url: Some("http://127.0.0.1:11434/v1".to_owned()),
                model: "local-model".to_owned(),
                api_key_env: None,
                allow_local_base_url: true,
            },
        )
        .await
        .unwrap();
        pool.close().await;

        let output = handle_command(Some("doctor"), &database_url).await.unwrap();

        assert!(output.contains("provider: openai_compatible"));
        assert!(output.contains("provider_model: local-model"));
        assert!(output.contains("provider_base_url: http://127.0.0.1:11434/v1"));
        assert!(output.contains("provider_api_key_env: 未配置"));
    }

    #[tokio::test]
    async fn doctor_reports_schema_version_wal_and_backup() {
        // 使用独立临时目录，避免共享 temp 目录中并行测试的 backups 条目干扰断言。
        let unique_root = std::env::temp_dir().join(format!(
            "novelforge-cli-doctor-obs-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let database_path = unique_root.join("novelforge.sqlite");
        let database_url = format!("sqlite:{}", database_path.display());
        let pool = novelforge_store::db::connect(&database_url).await.unwrap();
        pool.close().await;
        std::fs::write(database_path.with_extension("sqlite-wal"), b"1234567").unwrap();
        let backup_dir = unique_root.join("backups").join("pre-upgrade");
        std::fs::create_dir_all(&backup_dir).unwrap();
        std::fs::write(
            backup_dir.join("manifest.json"),
            serde_json::json!({"schema_version": 1, "created_at": "1750000000"}).to_string(),
        )
        .unwrap();

        let output = handle_command(Some("doctor"), &database_url).await.unwrap();

        assert!(!output.contains("schema_version: unknown"));
        let wal_line = output
            .lines()
            .find(|line| line.starts_with("wal_file_size_bytes: "))
            .expect("doctor output reports wal file size");
        assert!(wal_line["wal_file_size_bytes: ".len()..]
            .parse::<u64>()
            .is_ok());
        assert!(output.contains("latest_backup: 1750000000"));

        let _ = std::fs::remove_dir_all(unique_root);
    }

    #[test]
    fn wal_file_size_bytes_reports_zero_for_missing_sidecar() {
        let path = std::env::temp_dir().join(format!(
            "novelforge-cli-wal-absent-{}-{}.sqlite",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        assert_eq!(wal_file_size_bytes(&path), 0);
    }

    #[test]
    fn latest_backup_timestamp_prefers_manifest_created_at() {
        let root = std::env::temp_dir().join(format!(
            "novelforge-cli-backup-scan-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let database_path = root.join("novelforge.sqlite");
        let backup_dir = root.join("backups").join("old");
        std::fs::create_dir_all(&backup_dir).unwrap();
        std::fs::write(
            backup_dir.join("manifest.json"),
            serde_json::json!({"schema_version": 1, "created_at": "1700000000"}).to_string(),
        )
        .unwrap();

        assert_eq!(
            latest_backup_timestamp(Some(&database_path)),
            Some(1_700_000_000)
        );

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn latest_backup_timestamp_returns_none_without_backups_dir() {
        let root = std::env::temp_dir().join(format!(
            "novelforge-cli-backup-absent-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let database_path = root.join("novelforge.sqlite");
        assert_eq!(latest_backup_timestamp(Some(&database_path)), None);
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
        assert!(output.contains("accepted_scene_count: 3"));
        assert!(output.contains("blocked_scene_count: 0"));

        let pool = novelforge_store::db::connect(&database_url).await.unwrap();
        assert!(
            novelforge_engine::demo_runtime::load_or_rebuild_demo_read_model(&pool)
                .await
                .unwrap()
                .is_some()
        );
        let novels = novelforge_store::novels::list_novels(&pool).await.unwrap();
        assert_eq!(novels.len(), 1);
        assert_eq!(novels[0].title, "Ember Ascendant");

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
    async fn restore_preserves_v2_series_tables() {
        let database_url = test_database_url("restore-v2-source");
        let pool = novelforge_store::db::connect(&database_url).await.unwrap();
        insert_v2_restore_fixture(&pool).await;
        pool.close().await;

        let output_dir = std::env::temp_dir().join(format!(
            "novelforge-restore-v2-backup-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&output_dir);
        handle_command(
            Some(&format!("backup:{}", output_dir.display())),
            &database_url,
        )
        .await
        .unwrap();

        let restore_database_url = test_database_url("restore-v2-target");
        handle_command(
            Some(&format!("restore:{}", output_dir.display())),
            &restore_database_url,
        )
        .await
        .unwrap();

        let restored = novelforge_store::db::connect(&restore_database_url)
            .await
            .unwrap();
        for table in [
            "chapters",
            "series_state",
            "master_outline",
            "world_bible",
            "characters",
            "plot_lines",
            "chapter_snapshots",
            "deviation_log",
        ] {
            let sql = format!("SELECT COUNT(*) FROM {table}");
            let count: i64 = sqlx::query_scalar(&sql).fetch_one(&restored).await.unwrap();
            assert_eq!(count, 1, "expected restored row in {table}");
        }
        let event_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM event_store WHERE event_type IN (
                'chapter_upserted',
                'series_state_upserted',
                'chapter_snapshot_upserted',
                'master_outline_upserted',
                'world_bible_upserted',
                'character_upserted',
                'plot_line_upserted',
                'deviation_log_upserted'
            )",
        )
        .fetch_one(&restored)
        .await
        .unwrap();
        assert_eq!(
            event_count, 8,
            "expected restored V2 fixture projection events"
        );
    }

    #[tokio::test]
    async fn restore_rebuilds_read_model_projection_from_events() {
        let database_url = test_database_url("restore-projection-source");
        let pool = novelforge_store::db::connect(&database_url).await.unwrap();
        let created = novelforge_engine::product_runtime::create_novel(
            &pool,
            novelforge_core::api::CreateNovelRequest {
                title: "Ash Crown".to_owned(),
                target_reader: "Progression readers".to_owned(),
                long_term_promise: "A fallen heir rebuilds a flame empire.".to_owned(),
            },
        )
        .await
        .unwrap();
        sqlx::query("DELETE FROM read_model_current WHERE novel_id = ?")
            .bind(created.novel_id.0.to_string())
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM projection_status WHERE novel_id = ?")
            .bind(created.novel_id.0.to_string())
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;

        let output_dir = std::env::temp_dir().join(format!(
            "novelforge-restore-projection-backup-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&output_dir);
        handle_command(
            Some(&format!("backup:{}", output_dir.display())),
            &database_url,
        )
        .await
        .unwrap();

        let restore_database_url = test_database_url("restore-projection-target");
        handle_command(
            Some(&format!("restore:{}", output_dir.display())),
            &restore_database_url,
        )
        .await
        .unwrap();

        let restored = novelforge_store::db::connect(&restore_database_url)
            .await
            .unwrap();
        let projection_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM read_model_current WHERE novel_id = ?")
                .bind(created.novel_id.0.to_string())
                .fetch_one(&restored)
                .await
                .unwrap();
        let status_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM projection_status WHERE novel_id = ? AND projection_name = 'read_model_current'",
        )
        .bind(created.novel_id.0.to_string())
        .fetch_one(&restored)
        .await
        .unwrap();

        assert_eq!(projection_count, 1);
        assert_eq!(status_count, 1);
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

    #[tokio::test]
    async fn version_command_reports_cli_version_and_backup_schema() {
        let output = handle_command(Some("version"), "sqlite::memory:")
            .await
            .unwrap();

        assert!(output.contains(env!("CARGO_PKG_VERSION")));
        assert!(output.contains(&SUPPORTED_BACKUP_SCHEMA_VERSION.to_string()));
    }

    #[tokio::test]
    async fn backup_manifest_records_cli_version() {
        let database_url = test_database_url("manifest-version-source");
        handle_command(Some("demo-seed"), &database_url)
            .await
            .unwrap();
        let output_dir = std::env::temp_dir().join(format!(
            "novelforge-manifest-version-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&output_dir);

        handle_command(
            Some(&format!("backup:{}", output_dir.display())),
            &database_url,
        )
        .await
        .unwrap();

        let manifest: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(output_dir.join("manifest.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(manifest["cli_version"], env!("CARGO_PKG_VERSION"));
    }

    #[tokio::test]
    async fn restore_cleans_stale_wal_sidecar_and_succeeds() {
        let database_url = test_database_url("restore-wal-source");
        handle_command(Some("demo-seed"), &database_url)
            .await
            .unwrap();
        let output_dir = std::env::temp_dir().join(format!(
            "novelforge-restore-wal-backup-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&output_dir);
        handle_command(
            Some(&format!("backup:{}", output_dir.display())),
            &database_url,
        )
        .await
        .unwrap();

        let target_path = sqlite_file_path(&test_database_url("restore-wal-target")).unwrap();
        std::fs::create_dir_all(target_path.parent().unwrap()).unwrap();
        std::fs::write(target_path.with_extension("sqlite-wal"), b"stale wal").unwrap();

        handle_command(
            Some(&format!("restore:{}", output_dir.display())),
            &format!("sqlite://{}", target_path.display()),
        )
        .await
        .expect("stale sidecar should only warn, not block restore");

        assert!(
            !target_path.with_extension("sqlite-wal").exists(),
            "stale WAL sidecar must be removed after restore"
        );
    }

    #[tokio::test]
    async fn restore_rejects_locked_target_database() {
        use sqlx::Connection as _;
        use std::str::FromStr;

        let source_url = test_database_url("restore-lock-source");
        handle_command(Some("demo-seed"), &source_url)
            .await
            .unwrap();
        let output_dir = std::env::temp_dir().join(format!(
            "novelforge-restore-lock-backup-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&output_dir);
        handle_command(
            Some(&format!("backup:{}", output_dir.display())),
            &source_url,
        )
        .await
        .unwrap();

        // 目标库存在且被外部连接以写事务锁住，模拟正在运行的服务。
        let target_url = test_database_url("restore-lock-target");
        handle_command(Some("demo-seed"), &target_url)
            .await
            .unwrap();
        let options = sqlx::sqlite::SqliteConnectOptions::from_str(&format!(
            "sqlite://{}",
            sqlite_file_path(&target_url).unwrap().display()
        ))
        .unwrap()
        .busy_timeout(std::time::Duration::from_millis(100));
        let mut holder = sqlx::sqlite::SqliteConnection::connect_with(&options)
            .await
            .unwrap();
        sqlx::query("BEGIN IMMEDIATE")
            .execute(&mut holder)
            .await
            .unwrap();

        let error = handle_command(
            Some(&format!("restore:{}", output_dir.display())),
            &target_url,
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("locked by another process"));

        holder.close().await.unwrap();
    }

    /// 指纹探测：NovelForge 应答拒绝恢复；异己服务（如开发服务器）
    /// 占用同端口时只提示不阻断。真实场景来自开发机 3000 端口被
    /// 其他项目占用导致的误判。
    #[test]
    fn health_probe_distinguishes_novelforge_from_other_services() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let fingerprint = |body: &'static str| {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let server = std::thread::spawn(move || {
                let (mut socket, _) = listener.accept().unwrap();
                let mut buffer = [0u8; 1024];
                let _ = socket.read(&mut buffer);
                let response =
                    format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{body}");
                let _ = socket.write_all(response.as_bytes());
            });
            let verdict = probe_novelforge_health(port);
            server.join().unwrap();
            verdict
        };

        assert!(matches!(
            fingerprint(r#"{"status":"ok"}"#),
            Some(HealthProbe::NovelForge)
        ));
        // 异己服务对 /api/health 的典型响应（HTML 404 或其他 JSON）不得误判。
        assert!(matches!(
            fingerprint("<!doctype html><html></html>"),
            Some(HealthProbe::OtherService)
        ));
        assert!(matches!(
            fingerprint(r#"{"error":"not_found"}"#),
            Some(HealthProbe::OtherService)
        ));
    }

    #[test]
    fn health_probe_returns_none_when_nothing_listens() {
        // 绑定后立刻释放拿到一个大概率空闲的端口。
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        assert!(probe_novelforge_health(port).is_none());
    }
}
