//! 跨语言小说工作台契约。
//!
//! 这些类型是 Rust 服务与 Vite 工作台之间的稳定边界，字段变更必须提升
//! `NOVEL_WORKBENCH_CONTRACT_VERSION` 并更新 fixture 回放测试。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use uuid::Uuid;

pub const NOVEL_WORKBENCH_CONTRACT_VERSION: &str = "novel-workbench/v1";

/// 已知的工作台契约版本集合。当前仅 `v1`；演进到新版本时在此登记并保留
/// 旧版本的解析逻辑，不在集合内的版本一律拒绝。
pub const KNOWN_WORKBENCH_CONTRACT_VERSIONS: &[&str] = &[NOVEL_WORKBENCH_CONTRACT_VERSION];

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

/// 工作台快照契约（契约版本：novel-workbench/v1）。
///
/// 前端编译期类型与运行时校验均由本结构的 JSON Schema 驱动：修改字段后
/// 运行 `cargo test -p novelforge-core` 同步重写
/// `frontend/src/contracts/generated/novel-workbench-v1.schema.json`，再于
/// frontend 目录运行 `npm run generate:contract-types` 重新生成 TS 类型。
/// `dossier`/`context` 的顶层形状见 [`WorkbenchDossier`] 与 [`WorkbenchContext`]。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct WorkbenchSnapshot {
    pub contract_version: String,
    pub project_id: String,
    pub title: String,
    pub phase: String,
    pub messages: Vec<AgentMessage>,
    pub decision_cards: Vec<DecisionCard>,
    pub job: Option<JobSnapshot>,
    pub chapters: Vec<ChapterSnapshot>,
    /// 立意卷宗。线上为任意 JSON 对象，顶层形状由 [`WorkbenchDossier`] 描述。
    #[schemars(with = "WorkbenchDossier")]
    pub dossier: Value,
    /// 工作台上下文。线上为任意 JSON 对象，顶层形状由 [`WorkbenchContext`] 描述。
    #[schemars(with = "WorkbenchContext")]
    pub context: Value,
    pub revision: Option<RevisionSnapshot>,
    pub intervention: Option<InterventionSnapshot>,
}

impl WorkbenchSnapshot {
    pub fn validate_contract_version(&self) -> Result<(), WorkbenchContractError> {
        if KNOWN_WORKBENCH_CONTRACT_VERSIONS.contains(&self.contract_version.as_str()) {
            return Ok(());
        }

        Err(WorkbenchContractError::UnsupportedVersion(
            self.contract_version.clone(),
        ))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct DecisionCard {
    pub id: String,
    pub title: String,
    pub body: String,
    pub agent_kind: String,
    pub actions: Vec<DecisionAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct DecisionAction {
    pub id: String,
    pub action: String,
    pub label: String,
    pub tone: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct JobSnapshot {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub idempotency_key: String,
    pub progress: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct ChapterSnapshot {
    pub id: String,
    pub number: u32,
    pub title: String,
    pub status: String,
    pub content: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct RevisionSnapshot {
    pub id: String,
    pub status: String,
    pub hunks: Vec<RevisionHunk>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct RevisionHunk {
    pub id: String,
    pub before: String,
    pub after: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct InterventionSnapshot {
    pub id: String,
    pub point: String,
    pub label: String,
    pub description: String,
    pub actions: Vec<String>,
    pub reason: String,
    pub status: String,
}

/// `WorkbenchSnapshot::dossier` 的顶层形状。该结构仅用于约束 JSON Schema：
/// 线上 `dossier` 仍是任意 JSON 对象，由 novelforge-server 的
/// `load_workbench_snapshot` 构造；调整构造逻辑时须同步更新此形状。
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorkbenchDossier {
    /// 目标读者画像。
    pub target_reader: String,
    /// 全书长期承诺（情感/价值层面的兑现）。
    pub long_term_promise: String,
    /// 引导式立意当前步骤；未进入引导流程时为 null。
    pub current_step: Option<String>,
    /// 引导式立意草稿：键集合随工作流阶段由前端与 server 共同演进，
    /// 内部结构完全开放。
    pub draft: Value,
}

/// `WorkbenchSnapshot::context` 的顶层形状。该结构仅用于约束 JSON Schema：
/// 线上 `context` 仍是任意 JSON 对象，由 novelforge-server 的
/// `load_workbench_snapshot` 构造；调整构造逻辑时须同步更新此形状。
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorkbenchContext {
    /// 总纲：正常为 [`WorkbenchOutline`] 描述的 master outline 形状，导入
    /// 草稿期也可能为 legacy 形状或空态。
    pub outline: WorkbenchOutline,
    /// 世界圣经：正常为 [`WorkbenchWorld`] 形状，导入草稿期也可能为
    /// legacy 形状。
    pub world: WorkbenchWorld,
    /// 世界规则列表（`world.rules` 的引用）；元素结构随世界圣经存储格式演进。
    pub world_rules: Vec<Value>,
    /// 角色列表；元素顶层键见 [`WorkbenchCharacter`]，元素键均可缺省。
    pub characters: Vec<WorkbenchCharacter>,
    /// 故事线列表；元素顶层键见 [`WorkbenchPlotline`]，元素键均可缺省。
    pub plotlines: Vec<WorkbenchPlotline>,
}

/// 工作台 `context.world` 的松散形状。键均可缺省：导入草稿期可能整体
/// 替换为 legacy 世界圣经形状，各列表元素结构亦随存储格式演进。
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorkbenchWorld {
    pub settings: Option<Value>,
    /// 世界规则；通常为规则对象数组，legacy 形状中可能为任意 JSON。
    pub rules: Option<Value>,
    pub locations: Option<Value>,
    pub timeline: Option<Value>,
    pub version: Option<u32>,
    pub updated_at: Option<String>,
}

/// 工作台 `context.outline` 的松散形状。键均可缺省：正常为 master outline
/// 形状，导入草稿期为 legacy 形状，未建立时为空态
/// `{ status, premise, acts, beats }`。
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorkbenchOutline {
    pub outline_id: Option<Uuid>,
    pub novel_id: Option<Uuid>,
    pub branch_id: Option<Uuid>,
    pub version: Option<u32>,
    pub title: Option<String>,
    pub premise: Option<String>,
    pub ending_anchor: Option<String>,
    pub status: Option<String>,
    pub arcs: Option<Vec<WorkbenchOutlineArc>>,
}

/// 总纲弧线的松散形状；元素键均可缺省。
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorkbenchOutlineArc {
    pub id: Option<Uuid>,
    pub outline_id: Option<Uuid>,
    pub index: Option<u32>,
    pub title: Option<String>,
    pub summary: Option<String>,
    pub chapter_range_start: Option<u32>,
    pub chapter_range_end: Option<u32>,
    pub status: Option<String>,
    pub beats: Option<Vec<WorkbenchOutlineBeat>>,
}

/// 总纲节拍的松散形状；元素键均可缺省，引用类字段结构随存储格式演进。
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorkbenchOutlineBeat {
    pub id: Option<Uuid>,
    pub arc_id: Option<Uuid>,
    pub beat_type: Option<String>,
    pub chapter_slot: Option<u32>,
    pub anchored: Option<bool>,
    pub intensity: Option<f64>,
    pub summary: Option<String>,
    pub constraints: Option<Value>,
    pub foreshadowing: Option<Value>,
    pub character_refs: Option<Value>,
    pub plotlines: Option<Value>,
    pub dependencies: Option<Value>,
    pub sort_order: Option<u32>,
}

/// 工作台 `context.characters` 元素的松散形状；元素键均可缺省，导入草稿期
/// 可能整体替换为 legacy 形状。
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorkbenchCharacter {
    pub id: Option<Uuid>,
    pub name: Option<String>,
    pub aliases: Option<Value>,
    pub role: Option<String>,
    pub traits: Option<Value>,
    pub relationships: Option<Value>,
    pub arc_stage: Option<String>,
    pub arc_beats: Option<Value>,
    pub rule_bindings: Option<Value>,
    pub status: Option<String>,
}

/// 工作台 `context.plotlines` 元素的松散形状；元素键均可缺省，导入草稿期
/// 可能整体替换为 legacy 形状。
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorkbenchPlotline {
    pub id: Option<Uuid>,
    pub name: Option<String>,
    #[serde(rename = "type")]
    pub line_type: Option<String>,
    pub priority: Option<u32>,
    pub status: Option<String>,
    pub last_chapter_progressed: Option<u32>,
    pub forget_risk_score: Option<f64>,
    pub notes: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct WorkbenchEvent {
    pub sequence: u64,
    pub event_id: String,
    pub kind: String,
    pub payload: Value,
    pub terminal: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct ApiErrorEnvelope {
    pub error: ApiError,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, JsonSchema)]
pub struct ApiError {
    pub code: String,
    pub message: String,
    pub details: Option<Value>,
    pub trace_id: String,
    pub retryable: bool,
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use schemars::schema_for;

    use super::*;

    #[test]
    fn generated_schema_matches_committed_frontend_copy() {
        let mut schema = schema_for!(WorkbenchSnapshot);
        let metadata = schema.schema.metadata.get_or_insert_with(Default::default);
        metadata.title = Some("WorkbenchSnapshot".to_owned());
        let description = metadata.description.as_deref().unwrap_or_default();
        assert!(
            description.contains(NOVEL_WORKBENCH_CONTRACT_VERSION),
            "WorkbenchSnapshot 文档注释必须声明当前契约版本，前端类型生成脚本依赖它提取 VERSION 常量"
        );

        // 根 schema 与提交到 frontend 的副本逐字节比对，契约演进时必须
        // 连同 schema 与 TS 类型一起提交，避免前后端类型漂移。
        let rendered = format!("{}\n", serde_json::to_string_pretty(&schema).unwrap());
        let schema_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../frontend/src/contracts/generated/novel-workbench-v1.schema.json");
        let committed = fs::read_to_string(&schema_path).unwrap_or_default();
        if committed == rendered {
            return;
        }
        if let Some(parent) = schema_path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&schema_path, &rendered).unwrap();
        panic!(
            "WorkbenchSnapshot 的 JSON Schema 已随契约代码更新：已重写 {}，请检查内容并在 frontend 目录运行 npm run generate:contract-types 后一并提交",
            schema_path.display()
        );
    }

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
