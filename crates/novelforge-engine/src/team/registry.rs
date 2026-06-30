//! Agent Registry：集中描述创作团队各角色的能力、默认模型层级、超时与重试。
//!
//! Registry 只描述角色 metadata，不调用 provider，也不读数据库。`AgentRunner`
//! 负责把 registry 定义与用户的 `provider_routes` 合并成 `LlmRequest`。

use std::collections::HashMap;

use crate::agent_runtime::AgentKind;

/// 模型层级，表达任务复杂度意图，不绑定具体厂商命名。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModelTier {
    /// 轻量整理、润色、格式化。
    Low,
    /// 主体内容生产、常规一致性判断。
    Medium,
    /// 深度规划、严格审查、综合裁定。
    High,
}

impl ModelTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

/// 单个角色的静态定义。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentDefinition {
    pub kind: AgentKind,
    pub display_name: &'static str,
    pub role_description: &'static str,
    pub default_model_tier: ModelTier,
    pub timeout_ms: u64,
    pub max_retries: u8,
    pub output_schema_name: &'static str,
    /// 是否允许产出正文变更，只有 Writer / Polisher 为真。
    pub allows_text_mutation: bool,
    /// 是否允许在 provider 不可用或 Mock 路径下走确定性兜底。
    pub deterministic_fallback: bool,
}

/// 注册所有创作团队角色。
#[derive(Debug, Clone)]
pub struct AgentRegistry {
    definitions: HashMap<AgentKind, AgentDefinition>,
}

impl AgentRegistry {
    /// 返回指定角色的定义。
    pub fn definition(&self, kind: AgentKind) -> Option<&AgentDefinition> {
        self.definitions.get(&kind)
    }

    /// 返回指定角色的默认模型层级。
    pub fn model_tier(&self, kind: AgentKind) -> Option<ModelTier> {
        self.definitions
            .get(&kind)
            .map(|def| def.default_model_tier)
    }

    /// 已注册角色数量。
    pub fn len(&self) -> usize {
        self.definitions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.definitions.is_empty()
    }
}

impl Default for AgentRegistry {
    fn default() -> Self {
        let definitions = [
            AgentDefinition {
                kind: AgentKind::Outliner,
                display_name: "大纲师",
                role_description: "规划章节目标、场景分配与承诺兑现点，不撰写最终正文。",
                default_model_tier: ModelTier::High,
                timeout_ms: 30_000,
                max_retries: 2,
                output_schema_name: "OutlineArtifact",
                allows_text_mutation: false,
                deterministic_fallback: true,
            },
            AgentDefinition {
                kind: AgentKind::Writer,
                display_name: "执笔",
                role_description: "根据大纲与返修焦点生成或定向重写章节草稿。",
                default_model_tier: ModelTier::Medium,
                timeout_ms: 30_000,
                max_retries: 2,
                output_schema_name: "DraftArtifact",
                allows_text_mutation: true,
                deterministic_fallback: true,
            },
            AgentDefinition {
                kind: AgentKind::Auditor,
                display_name: "审校",
                role_description: "检查设定、禁忌、证据引用与阻塞问题，只报告不裁定。",
                default_model_tier: ModelTier::High,
                timeout_ms: 30_000,
                max_retries: 2,
                output_schema_name: "AuditArtifact",
                allows_text_mutation: false,
                deterministic_fallback: true,
            },
            AgentDefinition {
                kind: AgentKind::Continuity,
                display_name: "连续性",
                role_description: "检查承诺兑现、故事线推进与读者遗忘风险，只报告不裁定。",
                default_model_tier: ModelTier::Medium,
                timeout_ms: 30_000,
                max_retries: 2,
                output_schema_name: "ContinuityArtifact",
                allows_text_mutation: false,
                deterministic_fallback: true,
            },
            AgentDefinition {
                kind: AgentKind::Polisher,
                display_name: "润色",
                role_description: "在通过质量门禁后做文风和句法润色，不得掩盖致命或重要问题。",
                default_model_tier: ModelTier::Low,
                timeout_ms: 30_000,
                max_retries: 2,
                output_schema_name: "PolishArtifact",
                allows_text_mutation: true,
                deterministic_fallback: true,
            },
            AgentDefinition {
                kind: AgentKind::Director,
                display_name: "总监",
                role_description: "综合审校与连续性结果做最终裁定，生成返修焦点，不直接改正文。",
                default_model_tier: ModelTier::High,
                timeout_ms: 30_000,
                max_retries: 2,
                output_schema_name: "DirectorArtifact",
                allows_text_mutation: false,
                deterministic_fallback: true,
            },
            AgentDefinition {
                kind: AgentKind::Reviewer,
                display_name: "复审",
                role_description: "兼容旧 route 与 telemetry 的复审角色，迁移完成后再评估删除。",
                default_model_tier: ModelTier::Medium,
                timeout_ms: 30_000,
                max_retries: 2,
                output_schema_name: "AuditArtifact",
                allows_text_mutation: false,
                deterministic_fallback: true,
            },
        ]
        .into_iter()
        .map(|def| (def.kind, def))
        .collect();

        Self { definitions }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_registry_registers_all_roles() {
        let registry = AgentRegistry::default();
        assert_eq!(registry.len(), AgentKind::all().len());
        for kind in AgentKind::all() {
            let definition = registry
                .definition(kind)
                .unwrap_or_else(|| panic!("registry missing definition for {kind:?}"));
            assert_eq!(definition.kind, kind);
            assert!(!definition.display_name.is_empty());
            assert!(!definition.role_description.is_empty());
            assert!(!definition.output_schema_name.is_empty());
            assert!(definition.timeout_ms > 0);
        }
    }

    #[test]
    fn only_writer_and_polisher_may_mutate_text() {
        let registry = AgentRegistry::default();
        for kind in AgentKind::all() {
            let allows = registry.definition(kind).unwrap().allows_text_mutation;
            let expected = matches!(kind, AgentKind::Writer | AgentKind::Polisher);
            assert_eq!(allows, expected, "text mutation policy wrong for {kind:?}");
        }
    }

    #[test]
    fn default_model_tiers_follow_design() {
        let registry = AgentRegistry::default();
        assert_eq!(
            registry.model_tier(AgentKind::Outliner),
            Some(ModelTier::High)
        );
        assert_eq!(
            registry.model_tier(AgentKind::Writer),
            Some(ModelTier::Medium)
        );
        assert_eq!(
            registry.model_tier(AgentKind::Auditor),
            Some(ModelTier::High)
        );
        assert_eq!(
            registry.model_tier(AgentKind::Continuity),
            Some(ModelTier::Medium)
        );
        assert_eq!(
            registry.model_tier(AgentKind::Polisher),
            Some(ModelTier::Low)
        );
        assert_eq!(
            registry.model_tier(AgentKind::Director),
            Some(ModelTier::High)
        );
    }
}
