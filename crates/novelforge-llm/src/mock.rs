use anyhow::bail;
use async_trait::async_trait;

use crate::provider::{LlmCallStatus, LlmProvider, LlmRequest, LlmResponse, LlmUsage};

const MOCK_THREE_SCENES: &str = include_str!("../fixtures/mock_three_scenes.json");
const MOCK_CONTINUATION: &str = r#"{"continuation":"补写的试炼压力继续升级，林陈在众目睽睽之下压住袖中火脉，把每一次反击都伪装成最普通的基础拳路。他没有急着证明自己，只让对手一步步露出破绽。长老席上的冷眼越多，他越清楚这场胜负不能靠秘密取巧，必须靠能被所有人看见的忍耐、判断和代价。擂台边缘的碎石被灵压震成粉末，他的掌心也被反震撕开，可他仍然把最后一缕火意锁在经脉深处，只借外门功法的笨拙招式逼退强敌。直到试炼钟声再次响起，他才在嘲笑声中站稳，留下一个足够响亮却不暴露底牌的胜局。"}"#;

#[derive(Debug, Default, Clone)]
pub struct MockProvider;

#[async_trait]
impl LlmProvider for MockProvider {
    async fn complete(&self, request: LlmRequest) -> anyhow::Result<LlmResponse> {
        match request.operation.as_str() {
            "draft_scenes" => {
                serde_json::from_str::<serde_json::Value>(MOCK_THREE_SCENES)?;

                Ok(LlmResponse {
                    text: MOCK_THREE_SCENES.to_owned(),
                    usage: LlmUsage {
                        prompt_tokens: 400,
                        completion_tokens: 8000,
                        total_tokens: 8400,
                    },
                    finish_reason: "stop".to_owned(),
                    latency_ms: 0,
                    retry_count: 0,
                    status: LlmCallStatus::Ok,
                    provider_error_kind: None,
                })
            }
            "continue_scene" => {
                serde_json::from_str::<serde_json::Value>(MOCK_CONTINUATION)?;

                Ok(LlmResponse {
                    text: MOCK_CONTINUATION.to_owned(),
                    usage: LlmUsage {
                        prompt_tokens: 200,
                        completion_tokens: 900,
                        total_tokens: 1100,
                    },
                    finish_reason: "stop".to_owned(),
                    latency_ms: 0,
                    retry_count: 0,
                    status: LlmCallStatus::Ok,
                    provider_error_kind: None,
                })
            }
            operation => bail!("unsupported mock LLM operation: {operation}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mock_provider_supports_scene_continuation() {
        let response = MockProvider
            .complete(LlmRequest::new("continue_scene", "Continue scene 2."))
            .await
            .expect("mock continuation should succeed");

        let payload: serde_json::Value =
            serde_json::from_str(&response.text).expect("mock continuation should be JSON");
        assert!(payload
            .get("continuation")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|text| !text.trim().is_empty()));
    }
}
