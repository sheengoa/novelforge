use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub provider_kind: String,
    pub base_url: Option<String>,
    pub model: String,
    pub api_key_env: Option<String>,
    pub allow_local_base_url: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedactedProviderConfig {
    pub provider_kind: String,
    pub base_url: Option<String>,
    pub model: String,
    pub api_key_configured: bool,
    pub allow_local_base_url: bool,
}

impl ProviderConfig {
    pub fn redacted(&self) -> RedactedProviderConfig {
        RedactedProviderConfig {
            provider_kind: self.provider_kind.clone(),
            base_url: self.base_url.clone(),
            model: self.model.clone(),
            api_key_configured: self
                .api_key_env
                .as_ref()
                .is_some_and(|value| !value.trim().is_empty()),
            allow_local_base_url: self.allow_local_base_url,
        }
    }
}

pub fn validate_provider_config(config: &ProviderConfig) -> Result<()> {
    if config.provider_kind.trim().is_empty() {
        bail!("provider kind is required");
    }

    if config.model.trim().is_empty() {
        bail!("provider model is required");
    }

    if let Some(base_url) = config.base_url.as_deref() {
        let normalized = base_url.trim().to_ascii_lowercase();

        if normalized.is_empty() {
            bail!("provider base URL cannot be blank");
        }

        if !config.allow_local_base_url && is_local_or_private_url(&normalized) {
            bail!("local provider URL is not allowed without explicit local override");
        }
    }

    Ok(())
}

fn is_local_or_private_url(url: &str) -> bool {
    [
        "localhost",
        "127.",
        "0.0.0.0",
        "[::1]",
        "://10.",
        "://192.168.",
        "://172.16.",
        "://172.17.",
        "://172.18.",
        "://172.19.",
        "://172.2",
        "://172.30.",
        "://172.31.",
        "169.254.169.254",
    ]
    .iter()
    .any(|pattern| url.contains(pattern))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_private_provider_url_by_default() {
        let config = ProviderConfig {
            provider_kind: "openai_compatible".to_owned(),
            base_url: Some("http://127.0.0.1:11434/v1".to_owned()),
            model: "test-model".to_owned(),
            api_key_env: Some("NOVELFORGE_TEST_KEY".to_owned()),
            allow_local_base_url: false,
        };

        let err = validate_provider_config(&config).unwrap_err();
        assert!(err
            .to_string()
            .contains("local provider URL is not allowed"));
    }

    #[test]
    fn rejects_private_and_metadata_provider_urls_by_default() {
        for base_url in [
            "http://169.254.169.254/latest/meta-data",
            "http://10.0.0.1/v1",
            "http://172.20.0.1/v1",
            "http://192.168.1.1/v1",
            "http://[::1]/v1",
        ] {
            let config = ProviderConfig {
                provider_kind: "openai_compatible".to_owned(),
                base_url: Some(base_url.to_owned()),
                model: "writer".to_owned(),
                api_key_env: Some("NOVELFORGE_TEST_KEY".to_owned()),
                allow_local_base_url: false,
            };

            let err = validate_provider_config(&config).unwrap_err();
            assert!(
                err.to_string()
                    .contains("local provider URL is not allowed"),
                "{base_url}"
            );
        }
    }

    #[test]
    fn allows_local_provider_url_when_explicit() {
        let config = ProviderConfig {
            provider_kind: "openai_compatible".to_owned(),
            base_url: Some("http://127.0.0.1:11434/v1".to_owned()),
            model: "test-model".to_owned(),
            api_key_env: None,
            allow_local_base_url: true,
        };

        validate_provider_config(&config).unwrap();
    }
}
