use crate::anthropic_messages::AnthropicMessagesProvider;
use crate::azure_openai_chat_completions::AzureOpenAiChatCompletionsProvider;
use crate::config::ProviderConfig;
use crate::gemini_generate_content::GeminiGenerateContentProvider;
use crate::mock::MockProvider;
use crate::ollama_chat::OllamaChatProvider;
use crate::openai_compatible::OpenAiCompatibleProvider;
use crate::provider::LlmProvider;
use anyhow::Result;

/// 按配置构造对应的 LLM Provider 实例。
///
/// 供 server 路由与 engine 后台任务 worker 共用，是 Provider 选型的唯一入口。
pub fn build_provider(config: ProviderConfig) -> Result<Box<dyn LlmProvider>> {
    match config.provider_kind.as_str() {
        "mock" => Ok(Box::new(MockProvider)),
        "openai_compatible" => Ok(Box::new(OpenAiCompatibleProvider::new(config)?)),
        "anthropic_messages" => Ok(Box::new(AnthropicMessagesProvider::new(config)?)),
        "gemini_generate_content" => Ok(Box::new(GeminiGenerateContentProvider::new(config)?)),
        "ollama_chat" => Ok(Box::new(OllamaChatProvider::new(config)?)),
        "azure_openai_chat_completions" => {
            Ok(Box::new(AzureOpenAiChatCompletionsProvider::new(config)?))
        }
        provider_kind => anyhow::bail!("unsupported provider kind: {provider_kind}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ProviderConfig;

    #[test]
    fn builds_mock_provider_without_credentials() {
        let config = ProviderConfig {
            provider_kind: "mock".to_owned(),
            base_url: None,
            model: "mock-model".to_owned(),
            api_key_env: None,
            allow_local_base_url: false,
        };

        build_provider(config).expect("mock provider should build");
    }

    #[test]
    fn rejects_unsupported_provider_kind() {
        let config = ProviderConfig {
            provider_kind: "unknown_kind".to_owned(),
            base_url: None,
            model: "m".to_owned(),
            api_key_env: None,
            allow_local_base_url: false,
        };

        let error = match build_provider(config) {
            Err(error) => error,
            Ok(_) => panic!("unsupported provider kind should not build"),
        };
        assert!(error.to_string().contains("unsupported provider kind"));
    }
}
