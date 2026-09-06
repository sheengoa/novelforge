use anyhow::bail;
use async_trait::async_trait;

use crate::provider::{
    LlmCallStatus, LlmProvider, LlmRequest, LlmResponse, LlmStreamEvent, LlmStreamSink, LlmUsage,
};

const MOCK_THREE_SCENES: &str = include_str!("../fixtures/mock_three_scenes.json");
const MOCK_CONTINUATION: &str = r#"{"continuation":"林辰没有立刻追击，只把断剑重新压低。雨水从剑脊滑过，把那一点暗金痕迹重新盖进锈色里。\n\n他知道自己刚才赢得太险，所以更不能让胜利显得轻松。台下弟子的惊呼还没散去，长老席的目光已经比寒气更冷。\n\n于是他先退半步，任由伤口继续流血，再用最普通的外门吐纳法稳住呼吸。这样的笨拙足够真实，也足够让旁人相信，他只是侥幸抓住了沈秋的破绽。"}"#;
const MOCK_DIRECTOR_CHAT: &str = r#"{"reply":"我会把你的想法整理进当前连载方案，并在下一步写作前检查人物动机、世界规则和剧情线。","questions":["你希望这一段优先推进哪条剧情线？"],"quick_replies":["确认当前方向","规划下一章"]}"#;
const MOCK_WRITE_SERIES_CHAPTER: &str = "暮色漫过演武场的时候，林辰终于把最后一道剑势收进鞘里。\n\n他没有去看四周的目光，只低头确认掌心的伤口已经结痂。今天赢得侥幸，但侥幸也是赢——外门弟子能站在这里的，从来不是天赋最好的人，而是最不肯退的人。\n\n远处传来晚课的钟声，一共九响。他默数到第七响时转身下山，步子和来时一样稳。至于沈秋放出的那句三日之约，他打算先睡一觉，再想怎么接。";

#[derive(Debug, Default, Clone)]
pub struct MockProvider;

#[derive(Debug, Default, Clone)]
pub struct LeakingMockProvider;

/// 将完整文本按句切分为流式 chunk：在中文句号、问号、叹号、省略号或
/// 换行处断开，标点与换行附着在句尾。逐字符分组、不增删任何字符，
/// 因此各 chunk 顺序拼接与原文逐字节一致。
fn split_into_sentence_chunks(text: &str) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        current.push(ch);
        let boundary = match ch {
            '。' | '？' | '！' | '\n' => true,
            // 省略号可能写作 ……（或 … 跟句点），收齐连续省略号再断句。
            '…' => !matches!(chars.peek(), Some('…') | Some('.')),
            _ => false,
        };
        if boundary {
            // 段落之间的连续换行并入当前句尾，避免产生只含换行的零碎 chunk。
            if ch == '\n' {
                while chars.peek() == Some(&'\n') {
                    current.push(chars.next().unwrap());
                }
            }
            chunks.push(std::mem::take(&mut current));
        }
    }

    if !current.is_empty() {
        chunks.push(current);
    }

    chunks
}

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
            "director_chat" => {
                serde_json::from_str::<serde_json::Value>(MOCK_DIRECTOR_CHAT)?;

                Ok(LlmResponse {
                    text: MOCK_DIRECTOR_CHAT.to_owned(),
                    usage: LlmUsage {
                        prompt_tokens: 240,
                        completion_tokens: 120,
                        total_tokens: 360,
                    },
                    finish_reason: "stop".to_owned(),
                    latency_ms: 0,
                    retry_count: 0,
                    status: LlmCallStatus::Ok,
                    provider_error_kind: None,
                })
            }
            "write_series" => Ok(LlmResponse {
                text: MOCK_WRITE_SERIES_CHAPTER.to_owned(),
                usage: LlmUsage {
                    prompt_tokens: 220,
                    completion_tokens: 260,
                    total_tokens: 480,
                },
                finish_reason: "stop".to_owned(),
                latency_ms: 0,
                retry_count: 0,
                status: LlmCallStatus::Ok,
                provider_error_kind: None,
            }),
            operation => bail!("unsupported mock LLM operation: {operation}"),
        }
    }

    /// 按句推送 TextDelta，模拟真实 provider 的流式节奏供前端联调。
    /// TextDelta 拼接与 `complete` 返回文本逐字节一致，事件以
    /// Usage、Finished 收尾，与默认实现的事件序列语义相同。
    async fn stream_complete_into(
        &self,
        request: LlmRequest,
        sink: &mut dyn LlmStreamSink,
    ) -> anyhow::Result<()> {
        let response = self.complete(request).await?;
        for chunk in split_into_sentence_chunks(&response.text) {
            sink.push(LlmStreamEvent::TextDelta(chunk)).await?;
        }
        sink.push(LlmStreamEvent::Usage(response.usage)).await?;
        sink.push(LlmStreamEvent::Finished {
            finish_reason: response.finish_reason,
        })
        .await
    }
}

#[async_trait]
impl LlmProvider for LeakingMockProvider {
    async fn complete(&self, request: LlmRequest) -> anyhow::Result<LlmResponse> {
        let mut response = MockProvider.complete(request.clone()).await?;
        if request.operation == "draft_scenes" {
            let mut payload: serde_json::Value = serde_json::from_str(&response.text)?;
            if let Some(scene) = payload.get("scene_2").and_then(serde_json::Value::as_str) {
                payload["scene_2"] = serde_json::Value::String(format!(
                    "{scene}\nThe elder announces the hidden ember secret before the whole sect."
                ));
            }
            response.text = serde_json::to_string(&payload)?;
        }
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::CollectingStreamSink;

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

    #[tokio::test]
    async fn leaking_mock_provider_injects_secret_leak_only_for_explicit_tests() {
        let response = LeakingMockProvider
            .complete(LlmRequest::new("draft_scenes", "Draft three scenes."))
            .await
            .expect("leaking mock should return draft scenes");

        assert!(response.text.contains("hidden ember secret"));
    }

    #[test]
    fn sentence_chunks_concatenate_to_original_text() {
        let samples = [
            MOCK_CONTINUATION,
            MOCK_DIRECTOR_CHAT,
            MOCK_WRITE_SERIES_CHAPTER,
            "第一句。第二句！第三句？结尾没有标点",
            "省略号……后续。\n\n新段落？\n收尾",
            "…开头省略号\n\n段落结束",
        ];

        for text in samples {
            let chunks = split_into_sentence_chunks(text);
            assert!(!chunks.is_empty(), "text should produce chunks: {text}");
            assert!(
                chunks.iter().all(|chunk| !chunk.is_empty()),
                "chunks should not be empty: {chunks:?}"
            );
            assert_eq!(
                chunks.concat(),
                text,
                "concatenation must be byte-identical"
            );
        }
    }

    #[tokio::test]
    async fn stream_complete_into_pushes_sentence_deltas_with_same_concatenation() {
        for operation in [
            "draft_scenes",
            "continue_scene",
            "director_chat",
            "write_series",
        ] {
            let complete = MockProvider
                .complete(LlmRequest::new(operation, "写"))
                .await
                .expect("mock operation should succeed");

            let mut sink = CollectingStreamSink::default();
            MockProvider
                .stream_complete_into(LlmRequest::new(operation, "写"), &mut sink)
                .await
                .expect("mock stream should succeed");

            let streamed = sink
                .events
                .iter()
                .filter_map(|event| match event {
                    LlmStreamEvent::TextDelta(delta) => Some(delta.as_str()),
                    _ => None,
                })
                .collect::<String>();
            assert_eq!(
                streamed, complete.text,
                "streamed deltas must concatenate to the complete text ({operation})"
            );
            assert!(
                sink.events.len() > 3,
                "operation {operation} should stream multiple sentence chunks"
            );
            assert!(matches!(
                sink.events.last(),
                Some(LlmStreamEvent::Finished { .. })
            ));
            assert!(matches!(
                sink.events.iter().rev().nth(1),
                Some(LlmStreamEvent::Usage(_))
            ));
        }
    }
}
