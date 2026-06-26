#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let command = std::env::args().nth(1);
    let output = handle_command(command.as_deref())?;
    println!("{output}");
    Ok(())
}

fn handle_command(command: Option<&str>) -> anyhow::Result<String> {
    match command.unwrap_or("doctor") {
        "doctor" => Ok(
            [
                "NovelForge doctor",
                "config: present",
                "provider: mock",
                "projection: not checked in shell mode",
            ]
            .join("\n"),
        ),
        "demo-seed" => Ok("Demo seed ready: Ember Ascendant".to_owned()),
        "reset-demo" => Ok("Demo reset complete".to_owned()),
        name => anyhow::bail!("unknown command: {name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_doctor() {
        let output = handle_command(None).unwrap();

        assert!(output.contains("NovelForge doctor"));
        assert!(output.contains("config: present"));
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
