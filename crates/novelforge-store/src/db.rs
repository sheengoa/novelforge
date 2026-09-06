use anyhow::Result;
use sqlx::{
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
    SqlitePool,
};
use std::{path::PathBuf, str::FromStr};

pub async fn connect(database_url: &str) -> Result<SqlitePool> {
    connect_with_max_connections(database_url, 1).await
}

pub async fn connect_with_max_connections(
    database_url: &str,
    max_connections: u32,
) -> Result<SqlitePool> {
    connect_inner(database_url, max_connections, true).await
}

/// 备份校验专用：对临时副本建立连接并演练迁移，但跳过迁移前快照，
/// 避免校验过程向临时目录倾倒 pre-migrate 快照文件。
pub async fn connect_for_validation(database_url: &str) -> Result<SqlitePool> {
    connect_inner(database_url, 1, false).await
}

async fn connect_inner(
    database_url: &str,
    max_connections: u32,
    snapshot_before_migrate: bool,
) -> Result<SqlitePool> {
    create_sqlite_parent_dir(database_url)?;
    let options = SqliteConnectOptions::from_str(database_url)?.create_if_missing(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(max_connections)
        .acquire_timeout(std::time::Duration::from_secs(10))
        .connect_with(options)
        .await?;
    configure_sqlite_runtime(&pool, sqlite_file_path(database_url).is_some()).await?;
    if snapshot_before_migrate {
        snapshot_before_migration(database_url, &pool).await;
    }
    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(pool)
}

/// 文件库存在待应用的新迁移时，先落一个迁移前快照，保证升级可回退。
///
/// 快照失败只记录告警，不阻塞启动；内存库跳过。
async fn snapshot_before_migration(database_url: &str, pool: &SqlitePool) {
    let Some(db_path) = sqlite_file_path(database_url) else {
        return;
    };
    let Ok(pending) = pending_migration_count(pool).await else {
        return;
    };
    if pending == 0 {
        return;
    }

    let backup_dir = db_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(|parent| parent.join("backups"))
        .unwrap_or_else(|| PathBuf::from("backups"));
    if let Err(error) = std::fs::create_dir_all(&backup_dir) {
        tracing::warn!(error = %error, "pre-migration snapshot directory creation failed");
        return;
    }
    let created_at = time::OffsetDateTime::now_utc().unix_timestamp_nanos();
    let target = backup_dir.join(format!("pre-migrate-{created_at}.sqlite"));
    let escaped = target.to_string_lossy().replace('\'', "''");
    match sqlx::query(&format!("VACUUM main INTO '{escaped}'"))
        .execute(pool)
        .await
    {
        Ok(_) => tracing::info!(
            path = %target.display(),
            pending_migrations = pending,
            "pre-migration snapshot created"
        ),
        Err(error) => {
            tracing::warn!(error = %error, "pre-migration snapshot failed; continuing migration")
        }
    }
}

async fn pending_migration_count(pool: &SqlitePool) -> Result<u64> {
    let applied: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
        .fetch_optional(pool)
        .await?
        .unwrap_or(0);
    let total = sqlx::migrate!("./migrations").iter().count() as i64;

    Ok((total - applied).max(0) as u64)
}

pub async fn connect_memory() -> Result<SqlitePool> {
    connect("sqlite::memory:").await
}

/// 提交事务；任一内部步骤已失败时先尽力回滚，再透传原错误。
///
/// 供"业务行写入 + 事件追加"同事务的 store 函数统一收口（ARCH-04）：
/// 整个函数要么两表都提交、要么都不提交。
pub(crate) async fn commit_or_rollback<T>(
    tx: sqlx::Transaction<'_, sqlx::Sqlite>,
    result: Result<T>,
) -> Result<T> {
    match result {
        Ok(value) => {
            tx.commit().await?;
            Ok(value)
        }
        Err(error) => {
            if let Err(rollback_error) = tx.rollback().await {
                tracing::warn!(error = %rollback_error, "事务回滚失败");
            }
            Err(error)
        }
    }
}

fn create_sqlite_parent_dir(database_url: &str) -> Result<()> {
    let Some(path) = sqlite_file_path(database_url) else {
        return Ok(());
    };

    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }

    Ok(())
}

fn sqlite_file_path(database_url: &str) -> Option<PathBuf> {
    let url = database_url
        .trim_start_matches("sqlite://")
        .trim_start_matches("sqlite:");
    let mut database_and_params = url.splitn(2, '?');
    let database = database_and_params.next().unwrap_or_default();
    let params = database_and_params.next().unwrap_or_default();

    if database.is_empty()
        || database == ":memory:"
        || params
            .split('&')
            .any(|param| matches!(param, "mode=memory" | "mode=memory;"))
    {
        return None;
    }

    Some(PathBuf::from(database))
}

async fn configure_sqlite_runtime(pool: &SqlitePool, file_backed: bool) -> Result<()> {
    sqlx::query("PRAGMA foreign_keys = ON")
        .execute(pool)
        .await?;
    sqlx::query("PRAGMA busy_timeout = 5000")
        .execute(pool)
        .await?;

    if file_backed {
        sqlx::query("PRAGMA journal_mode = WAL")
            .execute(pool)
            .await?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[tokio::test]
    async fn connect_creates_parent_directory_for_file_backed_database() {
        let root = std::env::temp_dir().join(format!("novelforge-store-{}", Uuid::now_v7()));
        let database_path = root.join("nested").join("novelforge.sqlite");
        let database_url = format!("sqlite://{}", database_path.display());

        let pool = connect(&database_url).await.unwrap();
        pool.close().await;

        assert!(database_path.exists());

        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn file_backed_connections_enable_runtime_pragmas() {
        let root =
            std::env::temp_dir().join(format!("novelforge-store-pragmas-{}", Uuid::now_v7()));
        let database_path = root.join("novelforge.sqlite");
        let database_url = format!("sqlite://{}", database_path.display());

        let pool = connect(&database_url).await.unwrap();
        let foreign_keys: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
        let busy_timeout: i64 = sqlx::query_scalar("PRAGMA busy_timeout")
            .fetch_one(&pool)
            .await
            .unwrap();
        let journal_mode: String = sqlx::query_scalar("PRAGMA journal_mode")
            .fetch_one(&pool)
            .await
            .unwrap();
        pool.close().await;

        assert_eq!(foreign_keys, 1);
        assert!(busy_timeout > 0);
        assert_eq!(journal_mode.to_ascii_lowercase(), "wal");

        let _ = std::fs::remove_dir_all(root);
    }
}
