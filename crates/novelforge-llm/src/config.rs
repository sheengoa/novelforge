use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv6Addr};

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
        let normalized = base_url.trim();

        if normalized.is_empty() {
            bail!("provider base URL cannot be blank");
        }

        let parsed = reqwest::Url::parse(normalized)
            .map_err(|_| anyhow::anyhow!("provider base URL is invalid"))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            bail!("provider base URL scheme is not supported");
        }

        if !config.allow_local_base_url && is_local_or_private_url(&parsed) {
            bail!("local provider URL is not allowed without explicit local override");
        }
    }

    Ok(())
}

fn is_local_or_private_url(url: &reqwest::Url) -> bool {
    let Some(host) = url.host_str() else {
        return true;
    };

    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }

    let host_for_ip = host.trim_start_matches('[').trim_end_matches(']');

    match host_for_ip.parse::<IpAddr>() {
        Ok(IpAddr::V4(addr)) => {
            addr.is_loopback()
                || addr.is_private()
                || addr.is_link_local()
                || addr.is_unspecified()
                || addr.octets() == [169, 254, 169, 254]
        }
        Ok(IpAddr::V6(addr)) => {
            addr.is_loopback()
                || addr.is_unspecified()
                || is_unique_local_ipv6(addr)
                || is_unicast_link_local_ipv6(addr)
        }
        Err(_) => false,
    }
}

fn is_unique_local_ipv6(addr: Ipv6Addr) -> bool {
    (addr.segments()[0] & 0xfe00) == 0xfc00
}

fn is_unicast_link_local_ipv6(addr: Ipv6Addr) -> bool {
    (addr.segments()[0] & 0xffc0) == 0xfe80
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

    #[test]
    fn rejects_unsupported_provider_url_scheme() {
        let config = ProviderConfig {
            provider_kind: "openai_compatible".to_owned(),
            base_url: Some("file:///tmp/provider".to_owned()),
            model: "test-model".to_owned(),
            api_key_env: None,
            allow_local_base_url: true,
        };

        let err = validate_provider_config(&config).unwrap_err();
        assert!(err
            .to_string()
            .contains("provider base URL scheme is not supported"));
    }

    #[test]
    fn ignores_private_address_substrings_outside_host() {
        let config = ProviderConfig {
            provider_kind: "openai_compatible".to_owned(),
            base_url: Some("https://api.example.com/v1?q=127.0.0.1".to_owned()),
            model: "test-model".to_owned(),
            api_key_env: None,
            allow_local_base_url: false,
        };

        validate_provider_config(&config).unwrap();
    }
}
