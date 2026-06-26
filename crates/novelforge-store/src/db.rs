use anyhow::Result;
use sqlx::{
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
    SqlitePool,
};
use std::{path::PathBuf, str::FromStr};

pub async fn connect(database_url: &str) -> Result<SqlitePool> {
    create_sqlite_parent_dir(database_url)?;
    let options = SqliteConnectOptions::from_str(database_url)?.create_if_missing(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(pool)
}

pub async fn connect_memory() -> Result<SqlitePool> {
    connect("sqlite::memory:").await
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
}
