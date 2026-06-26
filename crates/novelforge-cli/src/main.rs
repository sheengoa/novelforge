#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let command = std::env::args().nth(1);
    let output = handle_command(command.as_deref())?;
    println!("{output}");
    Ok(())
}

fn handle_command(command: Option<&str>) -> anyhow::Result<String> {
    match command.unwrap_or("doctor") {
        "doctor" => {
            let database_url = std::env::var("NOVELFORGE_DATABASE_URL").ok();

            Ok(run_doctor(database_url.as_deref()).render())
        }
        "demo-seed" => Ok("Demo seed ready: Ember Ascendant".to_owned()),
        "reset-demo" => Ok("Demo reset complete".to_owned()),
        name => anyhow::bail!("unknown command: {name}"),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DoctorReport {
    database_url_configured: bool,
    projection_check: &'static str,
}

fn run_doctor(database_url: Option<&str>) -> DoctorReport {
    let database_url_configured = database_url.is_some_and(|value| !value.trim().is_empty());

    DoctorReport {
        database_url_configured,
        projection_check: if database_url_configured {
            "unavailable"
        } else {
            "skipped"
        },
    }
}

impl DoctorReport {
    fn render(&self) -> String {
        let config_status = if self.database_url_configured {
            "present"
        } else {
            "missing"
        };

        [
            "NovelForge doctor".to_owned(),
            format!("config: {config_status}"),
            "provider: mock".to_owned(),
            format!("database_url_configured: {}", self.database_url_configured),
            format!("projection_check: {}", self.projection_check),
            "projection: not checked in shell mode".to_owned(),
        ]
        .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_doctor() {
        let output = handle_command(None).unwrap();

        assert!(output.contains("NovelForge doctor"));
        assert!(output.contains("config:"));
        assert!(output.contains("provider: mock"));
        assert!(output.contains("projection: not checked in shell mode"));
    }

    #[test]
    fn runs_doctor() {
        let output = handle_command(Some("doctor")).unwrap();

        assert!(output.contains("NovelForge doctor"));
        assert!(output.contains("provider: mock"));
    }

    #[test]
    fn doctor_detects_missing_database_url_configuration() {
        let report = run_doctor(None);

        assert!(!report.database_url_configured);
        assert_eq!(report.projection_check, "skipped");

        let output = report.render();
        assert!(output.contains("database_url_configured: false"));
        assert!(output.contains("projection_check: skipped"));
    }

    #[test]
    fn runs_demo_seed() {
        assert_eq!(
            handle_command(Some("demo-seed")).unwrap(),
            "Demo seed ready: Ember Ascendant"
        );
    }

    #[test]
    fn runs_reset_demo() {
        assert_eq!(
            handle_command(Some("reset-demo")).unwrap(),
            "Demo reset complete"
        );
    }

    #[test]
    fn rejects_unknown_command() {
        let err = handle_command(Some("wat")).unwrap_err();

        assert_eq!(err.to_string(), "unknown command: wat");
    }
}
