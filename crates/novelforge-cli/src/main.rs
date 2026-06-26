const DEFAULT_DATABASE_URL: &str = "sqlite:.novelforge/novelforge.sqlite";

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
    async fn rejects_unknown_command() {
        let err = handle_command(Some("wat"), &test_database_url("unknown"))
            .await
            .unwrap_err();

        assert_eq!(err.to_string(), "unknown command: wat");
    }
}
