// 本文件由 frontend/scripts/generate-contract-types.mjs 自动生成，请勿手改。
// 来源 schema：src/contracts/generated/novel-workbench-v1.schema.json
//   （由 crates/novelforge-core/src/contracts.rs 经 schemars 导出，cargo test 时同步校验）。
// 重新生成：在 frontend 目录运行 npm run generate:contract-types。

export declare const NOVEL_WORKBENCH_CONTRACT_VERSION: "novel-workbench/v1";

/**
 * AgentMessage（由后端契约导出）。
 */

export type AgentMessage = {
  content: string;
  created_at: string;
  id: string;
  questions?: string[];
  quick_replies?: string[];
  role: string;
  status: string;
  [key: string]: unknown;
};

/**
 * ChapterSnapshot（由后端契约导出）。
 */

export type ChapterSnapshot = {
  content?: string | null;
  id: string;
  number: number;
  status: string;
  title: string;
  [key: string]: unknown;
};

/**
 * DecisionAction（由后端契约导出）。
 */

export type DecisionAction = {
  action: string;
  id: string;
  label: string;
  tone: string;
  [key: string]: unknown;
};

/**
 * DecisionCard（由后端契约导出）。
 */

export type DecisionCard = {
  actions: DecisionAction[];
  agent_kind: string;
  body: string;
  id: string;
  title: string;
  [key: string]: unknown;
};

/**
 * InterventionSnapshot（由后端契约导出）。
 */

export type InterventionSnapshot = {
  actions: string[];
  description: string;
  id: string;
  label: string;
  point: string;
  reason: string;
  status: string;
  [key: string]: unknown;
};

/**
 * JobSnapshot（由后端契约导出）。
 */

export type JobSnapshot = {
  id: string;
  idempotency_key: string;
  kind: string;
  progress: number;
  status: string;
  [key: string]: unknown;
};

/**
 * RevisionHunk（由后端契约导出）。
 */

export type RevisionHunk = {
  after: string;
  before: string;
  id: string;
  status: string;
  [key: string]: unknown;
};

/**
 * RevisionSnapshot（由后端契约导出）。
 */

export type RevisionSnapshot = {
  hunks: RevisionHunk[];
  id: string;
  status: string;
  [key: string]: unknown;
};

/**
 * 工作台 `context.characters` 元素的松散形状；元素键均可缺省，导入草稿期 可能整体替换为 legacy 形状。
 */

export type WorkbenchCharacter = {
  aliases?: unknown;
  arc_beats?: unknown;
  arc_stage?: string | null;
  id?: string | null;
  name?: string | null;
  relationships?: unknown;
  role?: string | null;
  rule_bindings?: unknown;
  status?: string | null;
  traits?: unknown;
  [key: string]: unknown;
};

/**
 * `WorkbenchSnapshot::context` 的顶层形状。该结构仅用于约束 JSON Schema： 线上 `context` 仍是任意 JSON 对象，由 novelforge-server 的 `load_workbench_snapshot` 构造；调整构造逻辑时须同步更新此形状。
 */

export type WorkbenchContext = {
  /**
   * 角色列表；元素顶层键见 [`WorkbenchCharacter`]，元素键均可缺省。
   */
  characters: WorkbenchCharacter[];
  /**
   * 总纲：正常为 [`WorkbenchOutline`] 描述的 master outline 形状，导入 草稿期也可能为 legacy 形状或空态。
   */
  outline: WorkbenchOutline;
  /**
   * 故事线列表；元素顶层键见 [`WorkbenchPlotline`]，元素键均可缺省。
   */
  plotlines: WorkbenchPlotline[];
  /**
   * 世界圣经：正常为 [`WorkbenchWorld`] 形状，导入草稿期也可能为 legacy 形状。
   */
  world: WorkbenchWorld;
  /**
   * 世界规则列表（`world.rules` 的引用）；元素结构随世界圣经存储格式演进。
   */
  world_rules: unknown[];
  [key: string]: unknown;
};

/**
 * `WorkbenchSnapshot::dossier` 的顶层形状。该结构仅用于约束 JSON Schema： 线上 `dossier` 仍是任意 JSON 对象，由 novelforge-server 的 `load_workbench_snapshot` 构造；调整构造逻辑时须同步更新此形状。
 */

export type WorkbenchDossier = {
  /**
   * 引导式立意当前步骤；未进入引导流程时为 null。
   */
  current_step?: string | null;
  /**
   * 引导式立意草稿：键集合随工作流阶段由前端与 server 共同演进， 内部结构完全开放。
   */
  draft: unknown;
  /**
   * 全书长期承诺（情感/价值层面的兑现）。
   */
  long_term_promise: string;
  /**
   * 目标读者画像。
   */
  target_reader: string;
  [key: string]: unknown;
};

/**
 * 工作台 `context.outline` 的松散形状。键均可缺省：正常为 master outline 形状，导入草稿期为 legacy 形状，未建立时为空态 `{ status, premise, acts, beats }`。
 */

export type WorkbenchOutline = {
  arcs?: WorkbenchOutlineArc[] | null;
  branch_id?: string | null;
  ending_anchor?: string | null;
  novel_id?: string | null;
  outline_id?: string | null;
  premise?: string | null;
  status?: string | null;
  title?: string | null;
  version?: number | null;
  [key: string]: unknown;
};

/**
 * 总纲弧线的松散形状；元素键均可缺省。
 */

export type WorkbenchOutlineArc = {
  beats?: WorkbenchOutlineBeat[] | null;
  chapter_range_end?: number | null;
  chapter_range_start?: number | null;
  id?: string | null;
  index?: number | null;
  outline_id?: string | null;
  status?: string | null;
  summary?: string | null;
  title?: string | null;
  [key: string]: unknown;
};

/**
 * 总纲节拍的松散形状；元素键均可缺省，引用类字段结构随存储格式演进。
 */

export type WorkbenchOutlineBeat = {
  anchored?: boolean | null;
  arc_id?: string | null;
  beat_type?: string | null;
  chapter_slot?: number | null;
  character_refs?: unknown;
  constraints?: unknown;
  dependencies?: unknown;
  foreshadowing?: unknown;
  id?: string | null;
  intensity?: number | null;
  plotlines?: unknown;
  sort_order?: number | null;
  summary?: string | null;
  [key: string]: unknown;
};

/**
 * 工作台 `context.plotlines` 元素的松散形状；元素键均可缺省，导入草稿期 可能整体替换为 legacy 形状。
 */

export type WorkbenchPlotline = {
  forget_risk_score?: number | null;
  id?: string | null;
  last_chapter_progressed?: number | null;
  name?: string | null;
  notes?: unknown;
  priority?: number | null;
  status?: string | null;
  type?: string | null;
  [key: string]: unknown;
};

/**
 * 工作台 `context.world` 的松散形状。键均可缺省：导入草稿期可能整体 替换为 legacy 世界圣经形状，各列表元素结构亦随存储格式演进。
 */

export type WorkbenchWorld = {
  locations?: unknown;
  /**
   * 世界规则；通常为规则对象数组，legacy 形状中可能为任意 JSON。
   */
  rules?: unknown;
  settings?: unknown;
  timeline?: unknown;
  updated_at?: string | null;
  version?: number | null;
  [key: string]: unknown;
};

/**
 * 工作台快照契约（契约版本：novel-workbench/v1）。
 *
 * 前端编译期类型与运行时校验均由本结构的 JSON Schema 驱动：修改字段后 运行 `cargo test -p novelforge-core` 同步重写 `frontend/src/contracts/generated/novel-workbench-v1.schema.json`，再于 frontend 目录运行 `npm run generate:contract-types` 重新生成 TS 类型。 `dossier`/`context` 的顶层形状见 [`WorkbenchDossier`] 与 [`WorkbenchContext`]。
 */

export type WorkbenchSnapshot = {
  chapters: ChapterSnapshot[];
  /**
   * 工作台上下文。线上为任意 JSON 对象，顶层形状由 [`WorkbenchContext`] 描述。
   */
  context: WorkbenchContext;
  contract_version: string;
  decision_cards: DecisionCard[];
  /**
   * 立意卷宗。线上为任意 JSON 对象，顶层形状由 [`WorkbenchDossier`] 描述。
   */
  dossier: WorkbenchDossier;
  intervention?: InterventionSnapshot | null;
  job?: JobSnapshot | null;
  messages: AgentMessage[];
  phase: string;
  project_id: string;
  revision?: RevisionSnapshot | null;
  title: string;
  [key: string]: unknown;
};
