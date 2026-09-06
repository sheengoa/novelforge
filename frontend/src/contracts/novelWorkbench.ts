/**
 * novel-workbench/v1 工作台契约（前端侧）。
 *
 * 权威来源（本文件不再手写类型）：
 * - JSON Schema：`./generated/novel-workbench-v1.schema.json`，由后端契约
 *   `crates/novelforge-core/src/contracts.rs` 的 schemars 派生导出，
 *   `cargo test -p novelforge-core` 会校验它与代码保持同步；
 * - TS 类型：`./generated/novel-workbench-v1.d.ts`，由
 *   `npm run generate:contract-types`（scripts/generate-contract-types.mjs）
 *   从上述 Schema 生成。
 *
 * 后端契约变更后的同步流程：cargo test 重写 schema → 运行
 * `npm run generate:contract-types` → 检查受影响的运行时守卫与用例。
 * 下方运行时守卫是编译期类型的互补校验：类型约束静态代码，守卫约束
 * 运行时数据（后端为权威；守卫刻意比生成类型宽松的部分见各自注释）。
 */
import type {
  AgentMessage,
  ChapterSnapshot,
  DecisionAction,
  DecisionCard,
  InterventionSnapshot,
  JobSnapshot,
  RevisionHunk,
  RevisionSnapshot,
  WorkbenchSnapshot,
} from "./generated/novel-workbench-v1";
import type { NOVEL_WORKBENCH_CONTRACT_VERSION as GENERATED_CONTRACT_VERSION } from "./generated/novel-workbench-v1";

export type {
  AgentMessage,
  ChapterSnapshot,
  DecisionAction,
  DecisionCard,
  InterventionSnapshot,
  JobSnapshot,
  RevisionHunk,
  RevisionSnapshot,
  WorkbenchSnapshot,
};

export const NOVEL_WORKBENCH_CONTRACT_VERSION = "novel-workbench/v1" as const;

// 编译期断言：本文件的手写版本常量必须与生成契约一致（后端为权威），
// 两端版本漂移时此赋值无法通过类型检查。
const _generatedContractVersion: typeof GENERATED_CONTRACT_VERSION =
  NOVEL_WORKBENCH_CONTRACT_VERSION;
void _generatedContractVersion;

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

function isString(value: unknown): value is string {
  return typeof value === "string";
}

function isAgentMessage(value: unknown): value is AgentMessage {
  return (
    isRecord(value) &&
    isString(value.id) &&
    isString(value.role) &&
    isString(value.status) &&
    isString(value.content) &&
    isString(value.created_at) &&
    !Number.isNaN(Date.parse(value.created_at)) &&
    (value.questions === undefined ||
      (Array.isArray(value.questions) && value.questions.every(isString))) &&
    (value.quick_replies === undefined ||
      (Array.isArray(value.quick_replies) && value.quick_replies.every(isString)))
  );
}

function isDecisionAction(value: unknown): value is DecisionAction {
  return (
    isRecord(value) &&
    isString(value.id) &&
    isString(value.action) &&
    isString(value.label) &&
    isString(value.tone)
  );
}

function isDecisionCard(value: unknown): value is DecisionCard {
  return (
    isRecord(value) &&
    isString(value.id) &&
    isString(value.title) &&
    isString(value.body) &&
    isString(value.agent_kind) &&
    Array.isArray(value.actions) &&
    value.actions.every(isDecisionAction)
  );
}

function isJobSnapshot(value: unknown): value is JobSnapshot {
  return (
    isRecord(value) &&
    isString(value.id) &&
    isString(value.kind) &&
    isString(value.status) &&
    isString(value.idempotency_key) &&
    typeof value.progress === "number" &&
    Number.isInteger(value.progress) &&
    value.progress >= 0 &&
    value.progress <= 100
  );
}

function isChapterSnapshot(value: unknown): value is ChapterSnapshot {
  return (
    isRecord(value) &&
    isString(value.id) &&
    typeof value.number === "number" &&
    Number.isInteger(value.number) &&
    value.number > 0 &&
    isString(value.title) &&
    isString(value.status) &&
    (value.content === null || isString(value.content))
  );
}

function isRevisionHunk(value: unknown): value is RevisionHunk {
  return (
    isRecord(value) &&
    isString(value.id) &&
    isString(value.before) &&
    isString(value.after) &&
    isString(value.status)
  );
}

function isRevisionSnapshot(value: unknown): value is RevisionSnapshot {
  return (
    isRecord(value) &&
    isString(value.id) &&
    isString(value.status) &&
    Array.isArray(value.hunks) &&
    value.hunks.every(isRevisionHunk)
  );
}

function isInterventionSnapshot(value: unknown): value is InterventionSnapshot {
  return (
    isRecord(value) &&
    isString(value.id) &&
    isString(value.point) &&
    isString(value.label) &&
    isString(value.description) &&
    Array.isArray(value.actions) &&
    value.actions.every(isString) &&
    isString(value.reason) &&
    isString(value.status)
  );
}

export function parseWorkbenchSnapshot(value: unknown): WorkbenchSnapshot {
  if (!isRecord(value)) {
    throw new Error("novel workbench snapshot must be an object");
  }
  const snapshot = value as Partial<WorkbenchSnapshot>;
  if (snapshot.contract_version !== NOVEL_WORKBENCH_CONTRACT_VERSION) {
    throw new Error(`unsupported novel workbench contract: ${String(snapshot.contract_version)}`);
  }
  if (
    typeof snapshot.project_id !== "string" ||
    typeof snapshot.title !== "string" ||
    typeof snapshot.phase !== "string" ||
    !Array.isArray(snapshot.messages) ||
    !Array.isArray(snapshot.decision_cards) ||
    !Array.isArray(snapshot.chapters) ||
    !snapshot.messages.every(isAgentMessage) ||
    !snapshot.decision_cards.every(isDecisionCard) ||
    (snapshot.job !== null && !isJobSnapshot(snapshot.job)) ||
    !snapshot.chapters.every(isChapterSnapshot) ||
    !isRecord(snapshot.dossier) ||
    !isRecord(snapshot.context) ||
    (snapshot.revision !== null && !isRevisionSnapshot(snapshot.revision)) ||
    (snapshot.intervention !== null && !isInterventionSnapshot(snapshot.intervention))
  ) {
    throw new Error("novel workbench snapshot has invalid required fields");
  }
  return snapshot as WorkbenchSnapshot;
}
