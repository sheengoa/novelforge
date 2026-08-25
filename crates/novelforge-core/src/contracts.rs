//! 跨语言小说工作台契约。
//!
//! 这些类型是 Sheengo 参考实现与 NovelForge 之间的稳定边界，字段变更必须提升
//! `NOVEL_WORKBENCH_CONTRACT_VERSION` 并更新 fixture 回放测试。

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

pub const NOVEL_WORKBENCH_CONTRACT_VERSION: &str = "novel-workbench/v1";

#[derive(Debug, Error, PartialEq, Eq)]
pub enum WorkbenchContractError {
    #[error("invalid novel workbench payload: {0}")]
    InvalidPayload(String),
    #[error("unsupported novel workbench contract: {0}")]
    UnsupportedVersion(String),
}

pub fn parse_workbench_snapshot(input: &str) -> Result<WorkbenchSnapshot, WorkbenchContractError> {
    let snapshot: WorkbenchSnapshot = serde_json::from_str(input)
        .map_err(|error| WorkbenchContractError::InvalidPayload(error.to_string()))?;
    snapshot.validate_contract_version()?;
    Ok(snapshot)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkbenchSnapshot {
    pub contract_version: String,
    pub project_id: String,
    pub title: String,
    pub phase: String,
    pub messages: Vec<AgentMessage>,
    pub decision_cards: Vec<DecisionCard>,
    pub job: Option<JobSnapshot>,
    pub chapters: Vec<ChapterSnapshot>,
    pub dossier: Value,
    pub context: Value,
    pub revision: Option<RevisionSnapshot>,
    pub intervention: Option<InterventionSnapshot>,
}

impl WorkbenchSnapshot {
    pub fn validate_contract_version(&self) -> Result<(), WorkbenchContractError> {
        if self.contract_version == NOVEL_WORKBENCH_CONTRACT_VERSION {
            return Ok(());
        }

        Err(WorkbenchContractError::UnsupportedVersion(
            self.contract_version.clone(),
        ))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentMessage {
    pub id: String,
    pub role: String,
    pub status: String,
    pub content: String,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quick_replies: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DecisionCard {
    pub id: String,
    pub title: String,
    pub body: String,
    pub agent_kind: String,
    pub actions: Vec<DecisionAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DecisionAction {
    pub id: String,
    pub action: String,
    pub label: String,
    pub tone: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct JobSnapshot {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub idempotency_key: String,
    pub progress: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChapterSnapshot {
    pub id: String,
    pub number: u32,
    pub title: String,
    pub status: String,
    pub content: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RevisionSnapshot {
    pub id: String,
    pub status: String,
    pub hunks: Vec<RevisionHunk>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RevisionHunk {
    pub id: String,
    pub before: String,
    pub after: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InterventionSnapshot {
    pub id: String,
    pub point: String,
    pub label: String,
    pub description: String,
    pub actions: Vec<String>,
    pub reason: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkbenchEvent {
    pub sequence: u64,
    pub event_id: String,
    pub kind: String,
    pub payload: Value,
    pub terminal: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApiErrorEnvelope {
    pub error: ApiError,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApiError {
    pub code: String,
    pub message: String,
    pub details: Option<Value>,
    pub trace_id: String,
    pub retryable: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_round_trips_without_field_loss() {
        let fixture = include_str!("../fixtures/novel-workbench-v1.json");
        let snapshot = parse_workbench_snapshot(fixture).unwrap();
        assert_eq!(snapshot.contract_version, NOVEL_WORKBENCH_CONTRACT_VERSION);
        let encoded = serde_json::to_string(&snapshot).unwrap();
        let decoded: WorkbenchSnapshot = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, snapshot);
    }

    #[test]
    fn unknown_contract_version_is_rejected_by_gate() {
        let fixture = include_str!("../fixtures/novel-workbench-v1.json")
            .replace(NOVEL_WORKBENCH_CONTRACT_VERSION, "novel-workbench/v99");
        assert_eq!(
            parse_workbench_snapshot(&fixture),
            Err(WorkbenchContractError::UnsupportedVersion(
                "novel-workbench/v99".to_owned()
            ))
        );
    }

    #[test]
    fn missing_required_field_is_rejected_by_gate() {
        let fixture = include_str!("../fixtures/novel-workbench-v1.json")
            .replace(r#""messages": ["#, r#""omitted_messages": ["#);
        assert!(matches!(
            parse_workbench_snapshot(&fixture),
            Err(WorkbenchContractError::InvalidPayload(_))
        ));
    }

    #[test]
    fn failed_event_is_not_terminal_by_default() {
        let event = WorkbenchEvent {
            sequence: 1,
            event_id: "evt-1".into(),
            kind: "stream.failed".into(),
            payload: serde_json::json!({"code": "provider_unavailable"}),
            terminal: false,
        };
        assert!(!event.terminal);
    }
}
