use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::str;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

pub fn parse_sse_events(raw: &str) -> Vec<SseEvent> {
    parse_sse_frames(raw.split("\n\n"))
}

pub fn parse_sse_events_lossy_line_endings(raw: &str) -> Vec<SseEvent> {
    let normalized = raw.replace("\r\n", "\n");
    parse_sse_events(&normalized)
}

fn parse_sse_frames<'a>(frames: impl Iterator<Item = &'a str>) -> Vec<SseEvent> {
    frames
        .filter_map(|event| {
            let mut event_name = None;
            let mut data_lines = Vec::new();

            for line in event.lines() {
                let line = line.trim();
                if let Some(value) = line.strip_prefix("event:") {
                    event_name = Some(value.trim().to_owned());
                } else if let Some(value) = line.strip_prefix("data:") {
                    data_lines.push(value.trim());
                }
            }

            if data_lines.is_empty() {
                return None;
            }

            Some(SseEvent {
                event: event_name,
                data: data_lines.join(""),
            })
        })
        .collect()
}

#[derive(Debug, Default)]
pub struct SseDecoder {
    buffer: String,
}

impl SseDecoder {
    pub fn push_str(&mut self, chunk: &str) -> Vec<SseEvent> {
        self.buffer.push_str(chunk);
        let mut frames = Vec::new();

        while let Some((frame, rest)) = take_next_sse_frame(&self.buffer) {
            frames.push(frame.to_owned());
            self.buffer = rest.to_owned();
        }

        parse_sse_frames(frames.iter().map(String::as_str))
    }
}

#[derive(Debug, Default)]
pub struct JsonLineDecoder {
    buffer: String,
}

impl JsonLineDecoder {
    pub fn push_str(&mut self, chunk: &str) -> Result<Vec<Value>> {
        self.buffer.push_str(chunk);
        let mut lines = Vec::new();

        while let Some(index) = self.buffer.find('\n') {
            let line = self.buffer[..index].trim_end_matches('\r').to_owned();
            self.buffer = self.buffer[index + 1..].to_owned();
            if !line.trim().is_empty() {
                lines.push(line);
            }
        }

        lines
            .into_iter()
            .map(|line| {
                serde_json::from_str(&line).with_context(|| "malformed provider stream chunk")
            })
            .collect()
    }
}

#[derive(Debug, Default)]
pub struct Utf8ChunkDecoder {
    buffer: Vec<u8>,
}

impl Utf8ChunkDecoder {
    pub fn push_bytes(&mut self, chunk: &[u8]) -> Result<Option<String>> {
        self.buffer.extend_from_slice(chunk);

        match str::from_utf8(&self.buffer) {
            Ok(text) => {
                let output = text.to_owned();
                self.buffer.clear();
                Ok(Some(output))
            }
            Err(error) if error.error_len().is_none() => {
                let valid_up_to = error.valid_up_to();
                if valid_up_to == 0 {
                    return Ok(None);
                }
                let output = str::from_utf8(&self.buffer[..valid_up_to])?.to_owned();
                self.buffer.drain(..valid_up_to);
                Ok(Some(output))
            }
            Err(_) => bail!("provider stream returned non-UTF-8 data"),
        }
    }

    pub fn finish(&self) -> Result<()> {
        if self.buffer.is_empty() {
            Ok(())
        } else {
            bail!("provider stream returned incomplete UTF-8 data")
        }
    }
}

fn take_next_sse_frame(raw: &str) -> Option<(&str, &str)> {
    let mut best = None;
    for delimiter in ["\r\n\r\n", "\n\n"] {
        if let Some(index) = raw.find(delimiter) {
            if best
                .map(|(best_index, _): (usize, &str)| index < best_index)
                .unwrap_or(true)
            {
                best = Some((index, delimiter));
            }
        }
    }

    best.map(|(index, delimiter)| {
        let frame = &raw[..index];
        let rest = &raw[index + delimiter.len()..];
        (frame, rest)
    })
}

pub fn parse_json_lines(raw: &str) -> Result<Vec<Value>> {
    raw.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_str(line).with_context(|| "malformed provider stream chunk"))
        .collect()
}

pub fn provider_error_message(value: &Value) -> String {
    if let Some(message) = value.get("message").and_then(Value::as_str) {
        return message.to_owned();
    }
    if let Some(error) = value.as_str() {
        return error.to_owned();
    }
    value.to_string()
}

pub fn bail_if_error_value(value: &Value) -> Result<()> {
    if let Some(error) = value.get("error") {
        bail!(
            "provider stream error: {}",
            sanitize_stream_error_message(&provider_error_message(error))
        );
    }
    Ok(())
}

pub fn sanitize_stream_error_message(message: &str) -> String {
    let mut output = String::with_capacity(message.len());
    let mut rest = message;

    while let Some(index) = rest.find("sk-") {
        output.push_str(&rest[..index]);
        output.push_str("sk-<redacted>");
        let secret = &rest[index + 3..];
        let end = secret
            .find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '-'))
            .unwrap_or(secret.len());
        rest = &secret[end..];
    }

    output.push_str(rest);
    output.chars().take(500).collect()
}

#[cfg(test)]
mod tests {
    use super::{JsonLineDecoder, SseDecoder, Utf8ChunkDecoder};

    #[test]
    fn sse_decoder_waits_for_complete_frame_and_supports_crlf() {
        let mut decoder = SseDecoder::default();

        assert!(decoder.push_str("data: {\"a\"").is_empty());
        let events = decoder.push_str(":1}\r\n\r\ndata: [DONE]\r\n\r\n");

        assert_eq!(events.len(), 2);
        assert_eq!(events[0].data, "{\"a\":1}");
        assert_eq!(events[1].data, "[DONE]");
    }

    #[test]
    fn json_line_decoder_waits_for_newline() {
        let mut decoder = JsonLineDecoder::default();

        assert!(decoder.push_str("{\"message\":").unwrap().is_empty());
        let values = decoder.push_str("{\"content\":\"甲\"}}\n").unwrap();

        assert_eq!(values.len(), 1);
        assert_eq!(values[0]["message"]["content"], "甲");
    }

    #[test]
    fn utf8_chunk_decoder_preserves_split_multibyte_characters() {
        let mut decoder = Utf8ChunkDecoder::default();
        let bytes = "剑".as_bytes();

        assert!(decoder.push_bytes(&bytes[..1]).unwrap().is_none());
        assert_eq!(
            decoder.push_bytes(&bytes[1..]).unwrap().as_deref(),
            Some("剑")
        );
    }
}
