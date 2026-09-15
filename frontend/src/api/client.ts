import type { WorkbenchSnapshot } from "../contracts/novelWorkbench";
import { parseWorkbenchSnapshot } from "../contracts/novelWorkbench";

export type ReviewVerdict = "pass" | "blocked" | "revise" | "human_review" | (string & {});

export type CurrentReview = {
  final_verdict: ReviewVerdict;
  fatal_findings: number;
  risk_score?: number | null;
  risk_action?: string | null;
};

export type StartWriteChapterResponse = {
  job_id: string;
  accepted_scene_count: number;
  blocked_scene_count: number;
};

export type GeneratePreviewRequest = {
  prompt: string;
  operation?: string;
  novel_id?: string | null;
};

export type GeneratePreviewResponse = {
  job_id: string;
};

export type JobStatusResponse = {
  queue_job_id: string;
  status: string;
  progress_step: string;
  progress_percent: number;
};

export type RevisionRepairJobResponse = {
  revision_request_id: string;
  chapter_id: string;
  job: {
    queue_job_id: string;
    job_kind: string;
    status: string;
    progress_step: string;
    progress_percent: number;
    payload_json: unknown;
  };
};

export type CreateNovelRequest = {
  title: string;
  target_reader: string;
  long_term_promise: string;
};

export type CreateNovelResponse = {
  novel_id: string;
  title: string;
};

export type NovelSummary = {
  novel_id: string;
  title: string;
  genre: string;
  status: string;
};

export type ListNovelsResponse = {
  novels: NovelSummary[];
};

export type CreationReadiness = {
  status?: string;
  checks?: Record<string, { ready?: boolean; message?: string }>;
};

const CREATION_READINESS_CHECK_ORDER = ["database", "provider", "worker_queue"] as const;

/** Return the user-facing infrastructure warnings in the frozen product order. */
export function getCreationReadinessMessages(readiness: CreationReadiness): string[] {
  return CREATION_READINESS_CHECK_ORDER.flatMap((key) => {
    const check = readiness.checks?.[key];
    return check?.ready === false && check.message ? [check.message] : [];
  });
}

/** Return the frozen Agent-facing impact summary for failed readiness checks. */
export function getCreationReadinessImpactMessages(
  readiness: CreationReadiness,
): string[] {
  const checks = readiness.checks ?? {};
  const unavailable = new Set(
    Object.entries(checks)
      .filter(([, check]) => check.ready === false)
      .map(([name]) => name),
  );
  const impacts: string[] = [];
  if (unavailable.has("provider")) impacts.push("模型生成暂不可用");
  if (unavailable.has("worker_queue")) impacts.push("后台写作任务暂不可用");
  if (unavailable.has("artifact_storage") || unavailable.has("artifacts") || unavailable.has("object_storage")) {
    impacts.push("产物存储和导出可能受影响");
  }
  if (unavailable.has("search") || unavailable.has("meilisearch")) impacts.push("全文检索暂不可用");
  return impacts;
}

export async function getCreationReadiness(): Promise<CreationReadiness> {
  return request("/api/ready", {
    allowStatus: [503],
    action: "Failed to load creation readiness",
  });
}

export type LegacyAgentMessage = {
  id: string;
  role: "user" | "agent" | "system";
  title: string;
  body: string;
  agentKind?: string | null;
  status?: string;
  timestamp?: string;
  quickReplies?: string[];
  questions?: string[];
};

export type LegacyWorkbenchJob = {
  id: string;
  project_id?: string;
  status: string;
  idempotency_key?: string;
  current_role?: string | null;
  error?: string | null;
  context?: Record<string, unknown>;
};

export type LegacyWriteSeriesRequest = {
  idempotency_key: string;
  start_chapter_index: number;
  chapter_count: number;
  title_prefix: string;
  goal: string;
};

export type LegacyWriteSeriesResponse = {
  project_id: string;
  status: string;
  job: LegacyWorkbenchJob;
};

export type LegacyExportResponse = {
  target_format: string;
  content: string;
};

export async function sendLegacyAgentMessage(
  novelId: string,
  payload: {
    message: string;
    setup_mode?: string;
    decision_mode?: string;
    record_user_message?: boolean;
  },
): Promise<{ message: LegacyAgentMessage; agent_messages: LegacyAgentMessage[] }> {
  return request(`/api/novel/v2/${encodeURIComponent(novelId)}/agent-chat`, {
    method: "POST",
    headers: apiHeaders(true),
    body: JSON.stringify(payload),
    action: "Failed to send Director message",
  });
}

export type LegacyWritingFlowUpdate = {
  workflow_stage?: string;
  start_mode?: string;
  setup_mode?: string;
  decision_mode?: string;
  confirmation_node?: string;
  writing_mode?: string;
  writing_chapter_count?: number;
  setup_dossier?: unknown;
  chapter_plan?: unknown;
  import_candidates?: unknown;
  decision_card?: unknown;
};

export async function updateLegacyWritingFlow(
  novelId: string,
  request_: LegacyWritingFlowUpdate,
): Promise<{ agent_messages: LegacyAgentMessage[]; [key: string]: unknown }> {
  return request(`/api/v1/novel/v2/${encodeURIComponent(novelId)}/writing-flow`, {
    method: "PATCH",
    headers: apiHeaders(true),
    body: JSON.stringify(request_),
    action: "Failed to update writing flow",
  });
}

export type LegacyDecisionAction = {
  card_id: string;
  action_id: string;
  action: string;
  payload?: unknown;
};

export async function submitLegacyDecisionAction(
  novelId: string,
  request_: LegacyDecisionAction,
): Promise<{
  decision_action_result: unknown;
  decision_action_results: unknown[];
  decision_cards: unknown[];
  agent_messages: LegacyAgentMessage[];
}> {
  return request(
    `/api/novel/v2/${encodeURIComponent(novelId)}/writing-flow/decision-action-results`,
    {
      method: "POST",
      headers: apiHeaders(true),
      body: JSON.stringify(request_),
      action: "Failed to submit decision action",
    },
  );
}

export async function writeLegacyNovelSeries(
  novelId: string,
  payload: LegacyWriteSeriesRequest,
): Promise<LegacyWriteSeriesResponse> {
  return request(`/api/novel/v2/${encodeURIComponent(novelId)}/chapters/write-series`, {
    method: "POST",
    headers: apiHeaders(true),
    body: JSON.stringify(payload),
    action: "Failed to start continuous writing",
  });
}

export async function cancelLegacyNovelJob(
  novelId: string,
  jobId: string,
): Promise<LegacyWorkbenchJob> {
  return request(
    `/api/novel/v2/${encodeURIComponent(novelId)}/jobs/${encodeURIComponent(jobId)}/cancel`,
    {
      method: "POST",
      headers: apiHeaders(),
      action: "Failed to cancel novel job",
    },
  );
}

export async function getLegacyNovelJob(
  novelId: string,
  jobId: string,
): Promise<LegacyWorkbenchJob> {
  return request(
    `/api/novel/v2/${encodeURIComponent(novelId)}/jobs/${encodeURIComponent(jobId)}`,
    {
      headers: apiHeaders(),
      action: "Failed to load novel job status",
    },
  );
}

export async function resetLegacyNovelProject(novelId: string): Promise<{ project_id: string; reset: true }> {
  return request(`/api/novel/v2/${encodeURIComponent(novelId)}/reset`, {
    method: "POST",
    headers: apiHeaders(true),
    body: JSON.stringify({ confirmation: "重新开始" }),
    action: "Failed to reset novel project",
  });
}

export async function exportLegacyNovelProject(
  novelId: string,
  targetFormat: "md" | "txt" | "json" = "md",
): Promise<LegacyExportResponse> {
  return request(`/api/novel/v2/${encodeURIComponent(novelId)}/export`, {
    method: "POST",
    headers: apiHeaders(true),
    body: JSON.stringify({ target_format: targetFormat }),
    action: "Failed to export novel project",
  });
}

export type ChapterAnnotation = {
  id: string;
  start_char: number;
  end_char: number;
  severity: "fatal" | "important" | "world_rule" | "suggestion" | (string & {});
  agent: string;
  category: string;
  message: string;
  suggestion?: string | null;
  created_at: string;
  resolved: boolean;
};

export type ChapterResponse = {
  chapter_id: string;
  novel_id: string;
  chapter_number: number;
  title: string;
  draft: string;
  content: string;
  annotations: ChapterAnnotation[];
  word_count: number;
  length_target_min?: number | null;
  length_target_max?: number | null;
  status: string;
  created_at: string;
  updated_at: string;
  published_at?: string | null;
};

export type ListChaptersResponse = {
  chapters: ChapterResponse[];
};

const LEGACY_CHAPTER_TIMESTAMP = "1970-01-01T00:00:00Z";

function legacyRecord(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" ? (value as Record<string, unknown>) : {};
}

function legacyText(value: unknown, fallback = ""): string {
  return typeof value === "string" ? value : fallback;
}

function legacyNumber(value: unknown, fallback = 0): number {
  return typeof value === "number" && Number.isFinite(value)
    ? value
    : typeof value === "string" && value.trim() !== "" && Number.isFinite(Number(value))
      ? Number(value)
      : fallback;
}

/** 将兼容接口章节 payload 映射为 NovelForge 工作台章节模型。 */
export function mapLegacyChapter(item: unknown, novelId: string): ChapterResponse {
  const record = legacyRecord(item);
  const chapterId = legacyText(record.id);
  if (!chapterId) {
    throw new Error("Legacy chapter payload is missing id");
  }

  const draft = legacyText(record.draft);
  const content = legacyText(record.content, draft);
  const annotations = Array.isArray(record.annotations) ? record.annotations : [];
  const wordCount = legacyNumber(record.word_count, content.replace(/\s/g, "").length);

  return {
    chapter_id: chapterId,
    novel_id: legacyText(record.project_id, novelId),
    chapter_number: legacyNumber(record.index),
    title: legacyText(record.title, "未命名章节"),
    draft,
    content,
    annotations: annotations as ChapterAnnotation[],
    word_count: wordCount,
    length_target_min:
      typeof record.length_target_min === "number" ? record.length_target_min : null,
    length_target_max:
      typeof record.length_target_max === "number" ? record.length_target_max : null,
    status: legacyText(record.status, "draft"),
    created_at: legacyText(record.created_at, LEGACY_CHAPTER_TIMESTAMP),
    updated_at: legacyText(record.updated_at, LEGACY_CHAPTER_TIMESTAMP),
    published_at: typeof record.published_at === "string" ? record.published_at : null,
  };
}

export type NovelSettingsResponse = {
  novel_id: string;
  default_length_target_min: number;
  default_length_target_max: number;
};

export type UpsertNovelSettingsRequest = {
  default_length_target_min: number;
  default_length_target_max: number;
};

export type ApplyRevisionHunkRequest = {
  hunk_id: string;
  before: string;
  after: string;
  action: "accept" | "revert";
};

export type ApplyRevisionHunkResponse = {
  hunk_id: string;
  action: "accept" | "revert" | (string & {});
  chapter_id: string;
  content: string;
  word_count: number;
};

export type MasterBeatDto = {
  beat_type: string;
  chapter_slot?: number | null;
  anchored: boolean;
  intensity: number;
  summary: string;
  constraints: unknown[];
  foreshadowing: unknown[];
  character_refs: unknown[];
  plotlines: string[];
  dependencies: string[];
  sort_order: number;
};

export type ArcDto = {
  index: number;
  title: string;
  summary: string;
  chapter_range_start?: number | null;
  chapter_range_end?: number | null;
  status: string;
  beats: MasterBeatDto[];
};

export type MasterOutlineResponse = {
  outline_id: string;
  novel_id: string;
  title: string;
  premise: string;
  ending_anchor: string;
  version: number;
  arcs: ArcDto[];
};

export type UpsertMasterOutlineRequest = {
  title: string;
  premise: string;
  ending_anchor: string;
  arcs: ArcDto[];
};

export type MasterOutlineSnapshotResponse = {
  id: string;
  outline_id: string;
  snapshot_type: string;
  triggered_by_chapter?: string | null;
  created_at: string;
};

export type ListMasterOutlineSnapshotsResponse = {
  snapshots: MasterOutlineSnapshotResponse[];
};

export type MasterOutlineBranchResponse = {
  id: string;
  parent_outline_id: string;
  label: string;
  status: string;
  merged_from_branch_id?: string | null;
  parent_label?: string | null;
  diff_summary?: string | null;
  conflict_count?: number | null;
  diff_items?: MasterOutlineBranchDiffItem[];
  created_at: string;
};

export type MasterOutlineBranchDiffItem = {
  kind: string;
  label: string;
  before: string;
  after: string;
};

export type MasterOutlineBranchMergeDecision = "use_branch" | "keep_main";

export type CreateMasterOutlineBranchRequest = {
  label: string;
};

export type MergeMasterOutlineBranchRequest = {
  selections: Array<{
    kind: string;
    label: string;
    decision: MasterOutlineBranchMergeDecision;
  }>;
};

export type ListMasterOutlineBranchesResponse = {
  branches: MasterOutlineBranchResponse[];
};

export type WorldBibleResponse = {
  novel_id: string;
  settings: unknown[];
  rules: unknown[];
  locations: unknown[];
  timeline: unknown[];
  version: number;
};

export type UpsertWorldBibleRequest = {
  settings: unknown[];
  rules: unknown[];
  locations: unknown[];
  timeline: unknown[];
};

export type CharacterResponse = {
  id: string;
  novel_id: string;
  name: string;
  aliases: string[];
  role: string;
  traits: string[];
  relationships: unknown[];
  arc_stage: string;
  arc_beats: unknown[];
  rule_bindings: unknown[];
  first_appearance_chapter?: number | null;
  status: string;
  died_in_chapter?: number | null;
};

export type ListCharactersResponse = {
  characters: CharacterResponse[];
};

export type CreateCharacterRequest = {
  name: string;
  aliases?: string[];
  role: string;
  traits?: string[];
  relationships?: unknown[];
  arc_stage: string;
  arc_beats?: unknown[];
  rule_bindings?: unknown[];
  first_appearance_chapter?: number | null;
  status: string;
  died_in_chapter?: number | null;
};

export type GuidedSetupRequest = {
  premise: string;
  ending_anchor: string;
  characters?: CreateCharacterRequest[];
  world_bible: UpsertWorldBibleRequest;
  arcs?: ArcDto[];
};

export type CrossEntityFinding = {
  severity: string;
  category: string;
  message: string;
};

export type CrossEntityValidationReport = {
  finding_count: number;
  findings: CrossEntityFinding[];
};

export type GuidedSetupResponse = {
  outline: MasterOutlineResponse;
  world_bible: WorldBibleResponse;
  characters: CharacterResponse[];
  initial_cross_validation: CrossEntityValidationReport;
};

export type DeferGuidedSetupCrossValidationRequest = CrossEntityFinding;

export type GuidedSetupDraftRequest = {
  current_step?: string | null;
  draft: Record<string, unknown>;
};

export type GuidedSetupDraftResponse = {
  current_step?: string | null;
  draft: Record<string, unknown>;
  updated_at: string;
};

export type ProduceNextChapterRequest = {
  human_intervention_required?: boolean;
  intervention_point?: string | null;
};

export type ProduceNextChapterResponse = {
  mode: string;
  stages: string[];
  history: Array<{
    stage: string;
    status: string;
  }>;
  pending_intervention?: {
    id?: string | null;
    point: string;
    label: string;
    description: string;
    actions: string[];
  } | null;
};

export type ResolveInterventionRequest = {
  decision: string;
  decision_note?: string | null;
};

export type ResolveInterventionResponse = {
  intervention_id: string;
  status: string;
  decision: string;
  decision_note?: string | null;
};

export type InterventionResponse = {
  id: string;
  point: string;
  label: string;
  description: string;
  actions: string[];
  status: string;
  decision?: string | null;
  decision_note?: string | null;
};

export type ListInterventionsResponse = {
  interventions: InterventionResponse[];
};

export type SceneDraftSubmission = {
  scene_id: string | null;
  text: string;
};

export type SaveSceneDraftRequest = {
  base_revision: number | null;
  draft_text: string;
};

export type SceneDraftResponse = {
  scene_id: string;
  revision: number;
  draft_text: string;
};

export type StartWriteChapterRequest = {
  idempotency_key?: string;
  novel_id?: string;
  scene_drafts: SceneDraftSubmission[];
};

export type SettingsResponse = {
  provider_kind: string;
  base_url?: string | null;
  model: string;
  api_key_env?: string | null;
  api_key_configured: boolean;
  allow_local_base_url: boolean;
};

export type ProviderSettingsRequest = {
  provider_kind: string;
  base_url: string | null;
  model: string;
  api_key_env: string | null;
  allow_local_base_url: boolean;
};

export type ProviderHealthResponse = {
  status: string;
  provider_kind: string;
  model: string;
};

export type DiagnosticsResponse = {
  total_llm_calls: number;
  total_tokens: number;
  average_latency_ms: number;
  error_count: number;
  blocked_call_count: number;
  human_intervention_count: number;
  blocker_rate_percent: number;
  human_intervention_rate_percent: number;
  trace_id_count: number;
  latency_buckets: LatencyBucketSummary[];
  failure_classes: FailureClassSummary[];
  cost_by_novel: CostSummary[];
  cost_by_agent: CostSummary[];
  quality_metrics: BusinessQualityMetrics;
};

export type BusinessQualityMetrics = {
  current_read_model_count: number;
  chapter_length_ok_count: number;
  chapter_length_ok_rate_percent: number;
  chapter_continuation_count: number;
  average_continuation_rounds: number;
  blocked_verdict_count: number;
  blocked_verdict_rate_percent: number;
  quality_confirmation_count: number;
  false_positive_confirmation_count: number;
  human_confirmation_count: number;
  human_confirmation_rate_percent: number;
};

export type LatencyBucketSummary = {
  bucket: string;
  call_count: number;
};

export type FailureClassSummary = {
  error_kind: string;
  call_count: number;
};

export type CostSummary = {
  scope: string;
  total_calls: number;
  total_tokens: number;
};

export type OperationHistoryItem = {
  operation_kind: string;
  status: string;
  message: string;
  created_at: string;
};

export type OperationHistoryResponse = {
  operations: OperationHistoryItem[];
};

export type DiagnosticsExportResponse = {
  trace_id: string;
  settings: SettingsResponse;
  diagnostics: DiagnosticsResponse;
  recent_operations: OperationHistoryItem[];
  job_summary: {
    total_jobs: number;
    queued_jobs?: number;
    running_jobs?: number;
    failed_jobs?: number;
    cancelled_jobs?: number;
  };
  migration_version: number;
};

export type QualityReportResponse = {
  final_verdict: ReviewVerdict;
  fatal_count: number;
  important_count: number;
  suggestion_count: number;
  human_confirmation_required: boolean;
  false_positive_state: string;
  human_confirmation_state: string;
  explanations: QualityExplanation[];
};

export type QualityConfirmationAction = "confirm_human_review" | "mark_false_positive";

export type QualityConfirmationResponse = {
  false_positive_state: string;
  human_confirmation_state: string;
  message: string;
};

export type QualityExplanation = {
  severity: string;
  category: string;
  evidence_quote: string;
  suggested_action: string;
};

export type RecoveryActionResponse = {
  action: string;
  status: string;
  message: string;
};

export type NovelExportResponse = {
  novel_id: string;
  title: string;
  chapters: Array<{
    chapter_id: string;
    chapter_text: string;
    scenes: Array<{
      id: string;
      purpose: string;
      status: string;
      draft?: string | null;
    }>;
  }>;
  audit_records: unknown[];
  plotlines: unknown[];
  chapter_records: unknown[];
  chapter_snapshots: unknown[];
  series_state: unknown;
  master_outline: unknown;
  world_bible: unknown;
  characters: unknown[];
  plotline_records: unknown[];
  deviations: unknown[];
};

export type NovelExportFormat = "json" | "txt" | "md";

export type CurrentReadModel = {
  novel: {
    title: string;
  };
  chapter_draft?: {
    chapter_id: string;
    chapter_text: string;
    sections: Array<{
      scene_id: string;
      purpose: string;
      text: string;
    }>;
  };
  chapter_length?: {
    target_chars: number;
    min_acceptable_chars: number;
    actual_chars: number;
    needs_continuation: boolean;
    continuation_reason?: string | null;
    continuation_rounds_used: number;
    remaining_rounds: number;
    recommended_scene_id?: string | null;
  };
  plotlines: Array<{
    name: string;
    kind?: string;
    status?: string;
    reader_forget_risk?: string;
  }>;
  scenes: Array<{
    id: string;
    purpose: string;
    status: string;
    draft?: string | null;
  }>;
  latest_verdict?: {
    final_verdict: string;
    accepted_findings: Array<{
      severity: string;
      category: string;
      suggested_action: string;
      evidence: Array<{
        scene_id: string;
        quote: string;
      }>;
    }>;
    required_actions: string[];
  } | null;
  latest_risk?: {
    score: number;
    action: string;
  } | null;
};

// SEC-05：会话令牌只保存在模块级内存中，不再持久化到 localStorage。
// /api/runtime-config.js 注入的令牌优先；历史版本遗留在 localStorage 的旧令牌
// 在首次读取时迁移进内存并移除该键，持久化存储中不再保留任何会话令牌。
const LEGACY_TOKEN_STORAGE_KEY = "novelforge.sessionToken";
let memorySessionToken: string | null = null;
let runtimeTokenConsumed = false;

function readRuntimeToken(): string | null {
  if (runtimeTokenConsumed) return null;
  runtimeTokenConsumed = true;
  const runtimeToken = (
    globalThis as { __NOVELFORGE_RUNTIME_CONFIG__?: { sessionToken?: string } }
  ).__NOVELFORGE_RUNTIME_CONFIG__?.sessionToken;
  return runtimeToken ?? null;
}

function resolveSessionToken(): string | null {
  if (memorySessionToken) return memorySessionToken;

  const runtimeToken = readRuntimeToken();
  if (runtimeToken) memorySessionToken = runtimeToken;

  // 读取兼容：清除旧版本持久化的令牌；无运行时令牌时迁移进内存，之后不再回写。
  try {
    const legacyToken = window.localStorage.getItem(LEGACY_TOKEN_STORAGE_KEY);
    if (legacyToken) {
      window.localStorage.removeItem(LEGACY_TOKEN_STORAGE_KEY);
      if (!memorySessionToken) memorySessionToken = legacyToken;
    }
  } catch {
    // localStorage 不可用（隐私模式等）时忽略。
  }

  return memorySessionToken;
}

export function getSessionToken(): string {
  const resolved = resolveSessionToken();
  if (resolved) return resolved;

  // 生产环境由 /api/runtime-config.js 注入令牌，不再兜底硬编码令牌（BIZ-12）；
  // 本地 vite dev 经代理同样能拿到注入令牌，这里仅为 runtime-config.js 加载失败时
  // 保留与后端默认 NOVELFORGE_SESSION_TOKEN 一致的开发兜底，避免本地开发全量 401。
  if (import.meta.env.DEV) {
    return "local-dev-token";
  }

  return "";
}

/** 仅测试使用：清空内存令牌与 runtime 配置解析状态，恢复到未初始化形态。 */
export function resetSessionTokenForTests(): void {
  memorySessionToken = null;
  runtimeTokenConsumed = false;
}

function apiHeaders(hasJsonBody = false): HeadersInit {
  const sessionToken = getSessionToken();

  return {
    Accept: "application/json",
    ...(hasJsonBody ? { "Content-Type": "application/json" } : {}),
    // 无可用令牌时不发送会话头，由后端 require_session 返回 401 显式暴露鉴权问题。
    ...(sessionToken ? { "x-novelforge-session": sessionToken } : {}),
  };
}

function novelScopedPath(novelId: string | null | undefined, suffix: string, fallback: string): string {
  if (novelId && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(novelId)) {
    return `/api/novels/${novelId}${suffix}`;
  }

  return fallback;
}

async function readError(response: Response, action: string): Promise<Error> {
  let detail = "";

  try {
    detail = (await response.text()).trim();
  } catch {
    detail = "";
  }

  const statusText = response.statusText || "Unknown Error";
  const suffix = detail ? ` - ${detail}` : "";

  return new Error(`${action}: ${response.status} ${statusText}${suffix}`);
}

const DEFAULT_REQUEST_TIMEOUT_MS = 30_000;

type RequestOptions<T> = {
  /** HTTP 方法，默认 GET。 */
  method?: string;
  /** 请求头，通常来自 apiHeaders() / apiHeaders(true)。 */
  headers?: HeadersInit;
  /** 已序列化的 JSON 请求体。 */
  body?: string;
  /** 错误文案前缀，保持与既有 readError 用法一致。 */
  action: string;
  /** 超时毫秒数，默认 30s（BIZ-12：所有请求不得无超时）。 */
  timeoutMs?: number;
  /** 除 2xx 外额外视为成功的状态码（如 readiness 的 503）。 */
  allowStatus?: readonly number[];
  /** 命中 404 时返回 null（如场景草稿查询）。 */
  returnNullOn404?: boolean;
  /** 自定义响应解析；缺省做"对象/数组"轻量形状守卫后原样返回。 */
  parse?: (payload: unknown) => T;
};

function createTimeoutSignal(ms: number): AbortSignal | undefined {
  // jsdom 的 AbortSignal 未实现 timeout()，测试环境回退为不挂超时信号。
  return typeof AbortSignal.timeout === "function" ? AbortSignal.timeout(ms) : undefined;
}

async function request<T>(url: string, options: RequestOptions<T>): Promise<T> {
  const response = await fetch(url, {
    method: options.method ?? "GET",
    headers: options.headers ?? apiHeaders(),
    ...(options.body !== undefined ? { body: options.body } : {}),
    signal: createTimeoutSignal(options.timeoutMs ?? DEFAULT_REQUEST_TIMEOUT_MS),
  });

  if (options.returnNullOn404 && response.status === 404) {
    return null as T;
  }

  const statusAccepted =
    response.ok || (options.allowStatus?.includes(response.status) ?? false);
  if (!statusAccepted) {
    throw await readError(response, options.action);
  }

  const payload: unknown = await response.json();
  if (options.parse) {
    return options.parse(payload);
  }

  // 轻量形状守卫：响应必须是 JSON 对象/数组，拦截网关返回的 HTML 错误页等异常响应。
  if (payload === null || typeof payload !== "object") {
    throw new Error(`${options.action}: unexpected response payload`);
  }

  return payload as T;
}

export async function getCurrentReview(novelId?: string | null): Promise<CurrentReview> {
  return request(novelScopedPath(novelId, "/review/current", "/api/review/current"), {
    action: "Failed to fetch current review",
  });
}

export async function getQualityReport(novelId?: string | null): Promise<QualityReportResponse> {
  return request(
    novelScopedPath(novelId, "/quality-report/current", "/api/quality-report/current"),
    {
      action: "Failed to fetch quality report",
    },
  );
}

export async function confirmQualityReport(
  novelId: string | null | undefined,
  action: QualityConfirmationAction,
): Promise<QualityConfirmationResponse> {
  return request(
    novelScopedPath(
      novelId,
      "/quality-report/confirmation",
      "/api/quality-report/confirmation",
    ),
    {
      method: "POST",
      headers: apiHeaders(true),
      body: JSON.stringify({ action }),
      action: "Failed to update quality confirmation",
    },
  );
}

export async function listNovels(): Promise<ListNovelsResponse> {
  return request("/api/novels", {
    method: "GET",
    action: "Failed to fetch novels",
  });
}

export async function getWorkbenchSnapshot(novelId: string): Promise<WorkbenchSnapshot> {
  return request(`/api/novels/${encodeURIComponent(novelId)}/workbench`, {
    action: "Failed to fetch novel workbench",
    parse: parseWorkbenchSnapshot,
  });
}

export async function getLegacyWorkbenchSnapshot(novelId: string): Promise<WorkbenchSnapshot> {
  return request(`/api/v1/novel/v2/${encodeURIComponent(novelId)}/workbench`, {
    action: "Failed to fetch novel workbench",
    parse: parseWorkbenchSnapshot,
  });
}

export async function getLegacyContextOverview(novelId: string): Promise<Record<string, unknown>> {
  return request(`/api/v1/novel/v2/${encodeURIComponent(novelId)}/context-overview`, {
    action: "Failed to fetch context overview",
  });
}

export async function getLegacyContextDetails(novelId: string): Promise<Record<string, unknown>> {
  return request(`/api/v1/novel/v2/${encodeURIComponent(novelId)}/context-details`, {
    action: "Failed to fetch context details",
  });
}

export async function getLegacyAgentFlow(novelId: string): Promise<Record<string, unknown>> {
  return request(`/api/v1/novel/v2/${encodeURIComponent(novelId)}/agent-flow`, {
    action: "Failed to fetch agent flow",
  });
}

export async function listLegacyCharacters(novelId: string): Promise<Record<string, unknown>> {
  return request(`/api/v1/novel/v2/${encodeURIComponent(novelId)}/characters`, {
    action: "Failed to fetch characters",
  });
}

export async function listLegacyPlotlines(novelId: string): Promise<Record<string, unknown>> {
  return request(`/api/v1/novel/v2/${encodeURIComponent(novelId)}/plotlines`, {
    action: "Failed to fetch plotlines",
  });
}

export async function getLegacyRuntimeActivity(
  novelId: string,
  page = 1,
  size = 20,
): Promise<Record<string, unknown>> {
  const query = new URLSearchParams({ page: String(page), size: String(size) });
  return request(
    `/api/v1/novel/v2/${encodeURIComponent(novelId)}/runtime-activity?${query.toString()}`,
    { action: "Failed to fetch runtime activity" },
  );
}

export async function listLegacyChapters(novelId: string): Promise<ListChaptersResponse> {
  const payload = await request<{ items?: unknown[]; chapters?: unknown[] }>(
    `/api/v1/novel/v2/${encodeURIComponent(novelId)}/chapters`,
    {
      action: "Failed to fetch chapters",
    },
  );
  const items = payload.items ?? payload.chapters ?? [];
  return { chapters: items.map((item) => mapLegacyChapter(item, novelId)) };
}

export async function createNovel(
  request_: CreateNovelRequest,
): Promise<CreateNovelResponse> {
  return request("/api/novels", {
    method: "POST",
    headers: apiHeaders(true),
    body: JSON.stringify(request_),
    action: "Failed to create novel",
  });
}

export async function listChapters(novelId: string): Promise<ListChaptersResponse> {
  return request(`/api/novels/${encodeURIComponent(novelId)}/chapters`, {
    action: "Failed to fetch chapters",
  });
}

/**
 * 章节列表统一入口：v2 列表为空或请求失败时回退到 legacy 兼容接口。
 * 演示种子（legacy pipeline）只写 legacy 章节，v2 列表返回空数组；
 * Editor 的章节预览早已按"取不到就用另一路"的方式处理（Editor loadChapterPreview），
 * 这里抽取共用辅助，保证侧栏计数、发布页与编辑器的章节数口径一致。
 * 两路都失败时抛出与 listChapters 一致前缀的错误。
 */
export async function listChaptersWithFallback(
  novelId: string,
): Promise<ListChaptersResponse> {
  let v2Response: ListChaptersResponse | null = null;
  try {
    v2Response = await listChapters(novelId);
    if (v2Response.chapters.length > 0) {
      return v2Response;
    }
  } catch {
    v2Response = null;
  }

  try {
    return await listLegacyChapters(novelId);
  } catch (legacyError) {
    if (v2Response) {
      return v2Response;
    }
    throw legacyError instanceof Error ? legacyError : new Error("Failed to fetch chapters");
  }
}

export async function updateNovelChapter(
  novelId: string,
  chapterId: string,
  request_: {
    length_target_min?: number | null;
    length_target_max?: number | null;
  },
): Promise<ChapterResponse> {
  return request(
    `/api/novels/${encodeURIComponent(novelId)}/chapters/${encodeURIComponent(chapterId)}`,
    {
      method: "PATCH",
      headers: apiHeaders(true),
      body: JSON.stringify(request_),
      action: "Failed to update novel chapter",
    },
  );
}

export type CreateNovelChapterRequest = {
  title: string;
  draft?: string | null;
  content?: string | null;
  length_target_min?: number | null;
  length_target_max?: number | null;
};

export type DeleteNovelChapterResponse = {
  deleted: boolean;
  chapter_id: string;
  novel_id: string;
};

/** 新建章节（BIZ-07）：POST /api/novels/:novel_id/chapters。 */
export async function createNovelChapter(
  novelId: string,
  request_: CreateNovelChapterRequest,
): Promise<ChapterResponse> {
  return request(`/api/novels/${encodeURIComponent(novelId)}/chapters`, {
    method: "POST",
    headers: apiHeaders(true),
    body: JSON.stringify(request_),
    action: "Failed to create novel chapter",
  });
}

/** 删除章节及其快照/偏差等子表记录（BIZ-07）：DELETE /api/novels/:novel_id/chapters/:chapter_id。 */
export async function deleteNovelChapter(
  novelId: string,
  chapterId: string,
): Promise<DeleteNovelChapterResponse> {
  return request(
    `/api/novels/${encodeURIComponent(novelId)}/chapters/${encodeURIComponent(chapterId)}`,
    {
      method: "DELETE",
      action: "Failed to delete novel chapter",
    },
  );
}

/** 发布章节快照（BIZ-07）：POST /api/novels/:novel_id/chapters/:chapter_id/publish。 */
export async function publishNovelChapter(
  novelId: string,
  chapterId: string,
): Promise<ChapterResponse> {
  return request(
    `/api/novels/${encodeURIComponent(novelId)}/chapters/${encodeURIComponent(chapterId)}/publish`,
    {
      method: "POST",
      headers: apiHeaders(true),
      action: "Failed to publish novel chapter",
    },
  );
}

export async function applyRevisionHunk(
  novelId: string,
  chapterId: string,
  request_: ApplyRevisionHunkRequest,
): Promise<ApplyRevisionHunkResponse> {
  return request(
    `/api/novels/${encodeURIComponent(novelId)}/chapters/${encodeURIComponent(chapterId)}/revision-hunks`,
    {
      method: "POST",
      headers: apiHeaders(true),
      body: JSON.stringify(request_),
      action: "Failed to apply revision hunk",
    },
  );
}

export async function getMasterOutline(novelId: string): Promise<MasterOutlineResponse> {
  return request(`/api/novels/${encodeURIComponent(novelId)}/outline`, {
    action: "Failed to fetch master outline",
  });
}

export async function upsertMasterOutline(
  novelId: string,
  request_: UpsertMasterOutlineRequest,
): Promise<MasterOutlineResponse> {
  return request(`/api/novels/${encodeURIComponent(novelId)}/outline`, {
    method: "PUT",
    headers: apiHeaders(true),
    body: JSON.stringify(request_),
    action: "Failed to save master outline",
  });
}

export async function listMasterOutlineBranches(
  novelId: string,
): Promise<ListMasterOutlineBranchesResponse> {
  return request(`/api/novels/${encodeURIComponent(novelId)}/outline/branches`, {
    action: "Failed to fetch master outline branches",
  });
}

export async function createMasterOutlineBranch(
  novelId: string,
  request_: CreateMasterOutlineBranchRequest,
): Promise<MasterOutlineBranchResponse> {
  return request(`/api/novels/${encodeURIComponent(novelId)}/outline/branches`, {
    method: "POST",
    headers: apiHeaders(true),
    body: JSON.stringify(request_),
    action: "Failed to create master outline branch",
  });
}

export async function listMasterOutlineSnapshots(
  novelId: string,
): Promise<ListMasterOutlineSnapshotsResponse> {
  return request(`/api/novels/${encodeURIComponent(novelId)}/outline/snapshots`, {
    action: "Failed to fetch master outline snapshots",
  });
}

export async function restoreMasterOutlineSnapshot(
  novelId: string,
  snapshotId: string,
): Promise<MasterOutlineResponse> {
  return request(
    `/api/novels/${encodeURIComponent(novelId)}/outline/snapshots/${encodeURIComponent(snapshotId)}/restore`,
    {
      method: "POST",
      headers: apiHeaders(),
      action: "Failed to restore master outline snapshot",
    },
  );
}

export async function mergeMasterOutlineBranch(
  novelId: string,
  branchId: string,
): Promise<MasterOutlineBranchResponse> {
  return updateMasterOutlineBranch(novelId, branchId, "merge");
}

export async function mergeSelectedMasterOutlineBranch(
  novelId: string,
  branchId: string,
  request_: MergeMasterOutlineBranchRequest,
): Promise<MasterOutlineBranchResponse> {
  return request(
    `/api/novels/${encodeURIComponent(novelId)}/outline/branches/${encodeURIComponent(branchId)}/merge-selected`,
    {
      method: "POST",
      headers: apiHeaders(true),
      body: JSON.stringify(request_),
      action: "Failed to merge selected master outline branch",
    },
  );
}

export async function abandonMasterOutlineBranch(
  novelId: string,
  branchId: string,
): Promise<MasterOutlineBranchResponse> {
  return updateMasterOutlineBranch(novelId, branchId, "abandon");
}

async function updateMasterOutlineBranch(
  novelId: string,
  branchId: string,
  action: "merge" | "abandon",
): Promise<MasterOutlineBranchResponse> {
  return request(
    `/api/novels/${encodeURIComponent(novelId)}/outline/branches/${encodeURIComponent(branchId)}/${action}`,
    {
      method: "POST",
      headers: apiHeaders(),
      action: "Failed to update master outline branch",
    },
  );
}

export async function getWorldBible(novelId: string): Promise<WorldBibleResponse> {
  return request(`/api/novels/${encodeURIComponent(novelId)}/world-bible`, {
    action: "Failed to fetch world bible",
  });
}

export async function upsertWorldBible(
  novelId: string,
  request_: UpsertWorldBibleRequest,
): Promise<WorldBibleResponse> {
  return request(`/api/novels/${encodeURIComponent(novelId)}/world-bible`, {
    method: "PUT",
    headers: apiHeaders(true),
    body: JSON.stringify(request_),
    action: "Failed to update world bible",
  });
}

export async function listCharacters(novelId: string): Promise<ListCharactersResponse> {
  return request(`/api/novels/${encodeURIComponent(novelId)}/characters`, {
    action: "Failed to fetch characters",
  });
}

export async function createCharacter(
  novelId: string,
  request_: CreateCharacterRequest,
): Promise<CharacterResponse> {
  return request(`/api/novels/${encodeURIComponent(novelId)}/characters`, {
    method: "POST",
    headers: apiHeaders(true),
    body: JSON.stringify(request_),
    action: "Failed to create character",
  });
}

export async function completeGuidedSetup(
  novelId: string,
  request_: GuidedSetupRequest,
): Promise<GuidedSetupResponse> {
  return request(`/api/novels/${encodeURIComponent(novelId)}/guided-setup/complete`, {
    method: "POST",
    headers: apiHeaders(true),
    body: JSON.stringify(request_),
    action: "Failed to complete guided setup",
  });
}

export async function deferGuidedSetupCrossValidation(
  novelId: string,
  request_: DeferGuidedSetupCrossValidationRequest,
): Promise<InterventionResponse> {
  return request(
    `/api/novels/${encodeURIComponent(novelId)}/guided-setup/defer-cross-validation`,
    {
      method: "POST",
      headers: apiHeaders(true),
      body: JSON.stringify(request_),
      action: "Failed to defer guided setup cross validation",
    },
  );
}

export async function getGuidedSetupDraft(
  novelId: string,
): Promise<GuidedSetupDraftResponse> {
  return request(`/api/novels/${encodeURIComponent(novelId)}/guided-setup/draft`, {
    action: "Failed to fetch guided setup draft",
  });
}

export async function upsertGuidedSetupDraft(
  novelId: string,
  request_: GuidedSetupDraftRequest,
): Promise<GuidedSetupDraftResponse> {
  return request(`/api/novels/${encodeURIComponent(novelId)}/guided-setup/draft`, {
    method: "PUT",
    headers: apiHeaders(true),
    body: JSON.stringify(request_),
    action: "Failed to save guided setup draft",
  });
}

export async function produceNextChapterPlan(
  novelId: string,
  request_: ProduceNextChapterRequest = {},
): Promise<ProduceNextChapterResponse> {
  return request(`/api/novels/${encodeURIComponent(novelId)}/chapters/next-plan`, {
    method: "POST",
    headers: apiHeaders(true),
    body: JSON.stringify(request_),
    action: "Failed to produce next chapter plan",
  });
}

export async function resolveIntervention(
  novelId: string,
  interventionId: string,
  request_: ResolveInterventionRequest,
): Promise<ResolveInterventionResponse> {
  return request(
    `/api/novels/${encodeURIComponent(novelId)}/interventions/${encodeURIComponent(interventionId)}/resolve`,
    {
      method: "POST",
      headers: apiHeaders(true),
      body: JSON.stringify(request_),
      action: "Failed to resolve intervention",
    },
  );
}

export async function listInterventions(
  novelId: string,
  status?: string,
): Promise<ListInterventionsResponse> {
  const query = status ? `?status=${encodeURIComponent(status)}` : "";
  return request(`/api/novels/${encodeURIComponent(novelId)}/interventions${query}`, {
    action: "Failed to fetch interventions",
  });
}

export async function getCurrentReadModel(novelId?: string | null): Promise<CurrentReadModel> {
  return request(novelScopedPath(novelId, "/read-model/current", "/api/read-model/current"), {
    action: "Failed to fetch current read model",
  });
}

export async function startWriteChapter(
  request?: StartWriteChapterRequest,
): Promise<StartWriteChapterResponse> {
  return startWriteChapterCompat(request);
}

export async function startV2ChapterWrite(
  novelId: string,
  chapterId: string,
  request_: StartWriteChapterRequest,
): Promise<StartWriteChapterResponse> {
  return request(
    `/api/novels/${encodeURIComponent(novelId)}/chapters/${encodeURIComponent(chapterId)}/write`,
    {
      method: "POST",
      headers: apiHeaders(true),
      body: JSON.stringify(request_),
      action: "Failed to start chapter writing job",
    },
  );
}

export async function startWriteChapterCompat(
  request_?: StartWriteChapterRequest,
): Promise<StartWriteChapterResponse> {
  return request("/api/jobs/write-chapter", {
    method: "POST",
    headers: apiHeaders(Boolean(request_)),
    ...(request_ ? { body: JSON.stringify(request_) } : {}),
    action: "Failed to start chapter writing job",
  });
}

export async function startGeneratePreview(
  request_: GeneratePreviewRequest,
): Promise<GeneratePreviewResponse> {
  return request("/api/jobs/generate-preview", {
    method: "POST",
    headers: apiHeaders(true),
    body: JSON.stringify(request_),
    action: "Failed to start provider generation preview",
  });
}

export async function cancelJob(queueJobId: string): Promise<JobStatusResponse> {
  return request(`/api/jobs/${encodeURIComponent(queueJobId)}/cancel`, {
    method: "POST",
    headers: apiHeaders(),
    action: "Failed to cancel job",
  });
}

export async function retryJob(queueJobId: string): Promise<JobStatusResponse> {
  return request(`/api/jobs/${encodeURIComponent(queueJobId)}/retry`, {
    method: "POST",
    headers: apiHeaders(),
    action: "Failed to retry job",
  });
}

export async function createRevisionRepairJob(
  queueJobId: string,
): Promise<RevisionRepairJobResponse> {
  return request(`/api/jobs/${encodeURIComponent(queueJobId)}/revision-requests/next`, {
    method: "POST",
    headers: apiHeaders(),
    action: "Failed to create revision repair job",
  });
}

export async function getSceneDraft(
  novelId: string,
  sceneId: string,
): Promise<SceneDraftResponse | null> {
  return request(`/api/novels/${novelId}/scenes/${sceneId}/draft`, {
    returnNullOn404: true,
    action: "Failed to fetch scene draft",
  });
}

export async function saveSceneDraft(
  novelId: string,
  sceneId: string,
  request_: SaveSceneDraftRequest,
): Promise<SceneDraftResponse> {
  return request(`/api/novels/${novelId}/scenes/${sceneId}/draft`, {
    method: "PUT",
    headers: apiHeaders(true),
    body: JSON.stringify(request_),
    action: "Failed to save scene draft",
  });
}

export async function getNovelSettings(novelId: string): Promise<NovelSettingsResponse> {
  return request(`/api/novels/${novelId}/settings`, {
    action: "Failed to fetch novel settings",
  });
}

export async function upsertNovelSettings(
  novelId: string,
  request_: UpsertNovelSettingsRequest,
): Promise<NovelSettingsResponse> {
  return request(`/api/novels/${novelId}/settings`, {
    method: "PUT",
    headers: apiHeaders(true),
    body: JSON.stringify(request_),
    action: "Failed to save novel settings",
  });
}

export async function getSettings(): Promise<SettingsResponse> {
  return request("/api/settings", {
    action: "Failed to fetch settings",
  });
}

export async function saveProviderSettings(
  request_: ProviderSettingsRequest,
): Promise<SettingsResponse> {
  return request("/api/settings/provider", {
    method: "PUT",
    headers: apiHeaders(true),
    body: JSON.stringify(request_),
    action: "Failed to save provider settings",
  });
}

export async function checkProviderHealth(): Promise<ProviderHealthResponse> {
  return request("/api/settings/provider/health", {
    method: "POST",
    headers: apiHeaders(),
    action: "Failed to check provider health",
  });
}

export async function getDiagnostics(): Promise<DiagnosticsResponse> {
  return request("/api/diagnostics", {
    action: "Failed to fetch diagnostics",
  });
}

export async function exportDiagnostics(): Promise<DiagnosticsExportResponse> {
  return request("/api/diagnostics/export", {
    action: "Failed to export diagnostics",
  });
}

export async function getOperations(): Promise<OperationHistoryResponse> {
  return request("/api/operations", {
    action: "Failed to fetch operations",
  });
}

async function postRecoveryAction(
  path: string,
  action: string,
): Promise<RecoveryActionResponse> {
  return request(path, {
    method: "POST",
    headers: apiHeaders(),
    action,
  });
}

export async function recoverProviderConfig(): Promise<RecoveryActionResponse> {
  return postRecoveryAction(
    "/api/recovery/provider-config",
    "Failed to check provider recovery",
  );
}

export async function recoverDraftConflict(): Promise<RecoveryActionResponse> {
  return postRecoveryAction(
    "/api/recovery/draft-conflict",
    "Failed to check draft recovery",
  );
}

export async function recoverBackupRestore(): Promise<RecoveryActionResponse> {
  return postRecoveryAction(
    "/api/recovery/backup-restore",
    "Failed to check backup recovery",
  );
}

export async function exportNovel(
  novelId: string,
  format: NovelExportFormat = "json",
): Promise<NovelExportResponse | string> {
  // 导出接口按 format 返回 JSON 或纯文本，非统一 JSON 通道，保留独立实现；
  // 仅补充与 request<T> 一致的 30s 超时。
  const response = await fetch(
    `/api/novels/${encodeURIComponent(novelId)}/export?format=${encodeURIComponent(format)}`,
    {
      headers: apiHeaders(),
      signal: createTimeoutSignal(DEFAULT_REQUEST_TIMEOUT_MS),
    },
  );

  if (!response.ok) {
    throw await readError(response, "Failed to export novel");
  }

  if (format !== "json") {
    return response.text();
  }

  const payload: unknown = await response.json();
  if (payload === null || typeof payload !== "object") {
    throw new Error("Failed to export novel: unexpected response payload");
  }

  return payload as NovelExportResponse;
}
