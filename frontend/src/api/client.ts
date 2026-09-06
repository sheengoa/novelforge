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
  const response = await fetch("/api/ready", { headers: apiHeaders() });
  if (response.status !== 503 && !response.ok) {
    throw await readError(response, "Failed to load creation readiness");
  }
  return response.json() as Promise<CreationReadiness>;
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
  const response = await fetch(`/api/novel/v2/${encodeURIComponent(novelId)}/agent-chat`, {
    method: "POST",
    headers: apiHeaders(true),
    body: JSON.stringify(payload),
  });
  if (!response.ok) {
    throw await readError(response, "Failed to send Director message");
  }
  return response.json() as Promise<{ message: LegacyAgentMessage; agent_messages: LegacyAgentMessage[] }>;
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
  request: LegacyWritingFlowUpdate,
): Promise<{ agent_messages: LegacyAgentMessage[]; [key: string]: unknown }> {
  const response = await fetch(
    `/api/v1/novel/v2/${encodeURIComponent(novelId)}/writing-flow`,
    {
      method: "PATCH",
      headers: apiHeaders(true),
      body: JSON.stringify(request),
    },
  );
  if (!response.ok) {
    throw await readError(response, "Failed to update writing flow");
  }
  return response.json() as Promise<{ agent_messages: LegacyAgentMessage[]; [key: string]: unknown }>;
}

export type LegacyDecisionAction = {
  card_id: string;
  action_id: string;
  action: string;
  payload?: unknown;
};

export async function submitLegacyDecisionAction(
  novelId: string,
  request: LegacyDecisionAction,
): Promise<{
  decision_action_result: unknown;
  decision_action_results: unknown[];
  decision_cards: unknown[];
  agent_messages: LegacyAgentMessage[];
}> {
  const response = await fetch(
    `/api/novel/v2/${encodeURIComponent(novelId)}/writing-flow/decision-action-results`,
    {
      method: "POST",
      headers: apiHeaders(true),
      body: JSON.stringify(request),
    },
  );
  if (!response.ok) {
    throw await readError(response, "Failed to submit decision action");
  }
  return response.json() as Promise<{
    decision_action_result: unknown;
    decision_action_results: unknown[];
    decision_cards: unknown[];
    agent_messages: LegacyAgentMessage[];
  }>;
}

export async function writeLegacyNovelSeries(
  novelId: string,
  payload: LegacyWriteSeriesRequest,
): Promise<LegacyWriteSeriesResponse> {
  const response = await fetch(
    `/api/novel/v2/${encodeURIComponent(novelId)}/chapters/write-series`,
    {
      method: "POST",
      headers: apiHeaders(true),
      body: JSON.stringify(payload),
    },
  );
  if (!response.ok) {
    throw await readError(response, "Failed to start continuous writing");
  }
  return response.json() as Promise<LegacyWriteSeriesResponse>;
}

export async function cancelLegacyNovelJob(
  novelId: string,
  jobId: string,
): Promise<LegacyWorkbenchJob> {
  const response = await fetch(
    `/api/novel/v2/${encodeURIComponent(novelId)}/jobs/${encodeURIComponent(jobId)}/cancel`,
    {
      method: "POST",
      headers: apiHeaders(),
    },
  );
  if (!response.ok) {
    throw await readError(response, "Failed to cancel novel job");
  }
  return response.json() as Promise<LegacyWorkbenchJob>;
}

export async function getLegacyNovelJob(
  novelId: string,
  jobId: string,
): Promise<LegacyWorkbenchJob> {
  const response = await fetch(
    `/api/novel/v2/${encodeURIComponent(novelId)}/jobs/${encodeURIComponent(jobId)}`,
    {
      headers: apiHeaders(),
    },
  );
  if (!response.ok) {
    throw await readError(response, "Failed to load novel job status");
  }
  return response.json() as Promise<LegacyWorkbenchJob>;
}

export async function resetLegacyNovelProject(novelId: string): Promise<{ project_id: string; reset: true }> {
  const response = await fetch(`/api/novel/v2/${encodeURIComponent(novelId)}/reset`, {
    method: "POST",
    headers: apiHeaders(true),
    body: JSON.stringify({ confirmation: "重新开始" }),
  });
  if (!response.ok) {
    throw await readError(response, "Failed to reset novel project");
  }
  return response.json() as Promise<{ project_id: string; reset: true }>;
}

export async function exportLegacyNovelProject(
  novelId: string,
  targetFormat: "md" | "txt" | "json" = "md",
): Promise<LegacyExportResponse> {
  const response = await fetch(`/api/novel/v2/${encodeURIComponent(novelId)}/export`, {
    method: "POST",
    headers: apiHeaders(true),
    body: JSON.stringify({ target_format: targetFormat }),
  });
  if (!response.ok) {
    throw await readError(response, "Failed to export novel project");
  }
  return response.json() as Promise<LegacyExportResponse>;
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

export function getSessionToken(): string {
  const runtimeToken = (
    globalThis as { __NOVELFORGE_RUNTIME_CONFIG__?: { sessionToken?: string } }
  ).__NOVELFORGE_RUNTIME_CONFIG__?.sessionToken;
  if (runtimeToken) return runtimeToken;

  const stored = window.localStorage.getItem("novelforge.sessionToken");
  if (stored) return stored;

  return "local-dev-token";
}

function apiHeaders(hasJsonBody = false): HeadersInit {
  return {
    Accept: "application/json",
    ...(hasJsonBody ? { "Content-Type": "application/json" } : {}),
    "x-novelforge-session": getSessionToken(),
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

export async function getCurrentReview(novelId?: string | null): Promise<CurrentReview> {
  const response = await fetch(novelScopedPath(novelId, "/review/current", "/api/review/current"), {
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to fetch current review");
  }

  return response.json() as Promise<CurrentReview>;
}

export async function getQualityReport(novelId?: string | null): Promise<QualityReportResponse> {
  const response = await fetch(
    novelScopedPath(novelId, "/quality-report/current", "/api/quality-report/current"),
    {
      headers: apiHeaders(),
    },
  );

  if (!response.ok) {
    throw await readError(response, "Failed to fetch quality report");
  }

  return response.json() as Promise<QualityReportResponse>;
}

export async function confirmQualityReport(
  novelId: string | null | undefined,
  action: QualityConfirmationAction,
): Promise<QualityConfirmationResponse> {
  const response = await fetch(
    novelScopedPath(
      novelId,
      "/quality-report/confirmation",
      "/api/quality-report/confirmation",
    ),
    {
      method: "POST",
      headers: apiHeaders(true),
      body: JSON.stringify({ action }),
    },
  );

  if (!response.ok) {
    throw await readError(response, "Failed to update quality confirmation");
  }

  return response.json() as Promise<QualityConfirmationResponse>;
}

export async function listNovels(): Promise<ListNovelsResponse> {
  const response = await fetch("/api/novels", {
    method: "GET",
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to fetch novels");
  }

  return response.json() as Promise<ListNovelsResponse>;
}

export async function getWorkbenchSnapshot(novelId: string): Promise<WorkbenchSnapshot> {
  const response = await fetch(`/api/novels/${encodeURIComponent(novelId)}/workbench`, {
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to fetch novel workbench");
  }

  return parseWorkbenchSnapshot(await response.json());
}

export async function getLegacyWorkbenchSnapshot(novelId: string): Promise<WorkbenchSnapshot> {
  const response = await fetch(`/api/v1/novel/v2/${encodeURIComponent(novelId)}/workbench`, {
    headers: apiHeaders(),
  });
  if (!response.ok) throw await readError(response, "Failed to fetch novel workbench");
  return parseWorkbenchSnapshot(await response.json());
}

export async function getLegacyContextOverview(novelId: string): Promise<Record<string, unknown>> {
  const response = await fetch(`/api/v1/novel/v2/${encodeURIComponent(novelId)}/context-overview`, {
    headers: apiHeaders(),
  });
  if (!response.ok) throw await readError(response, "Failed to fetch context overview");
  return response.json() as Promise<Record<string, unknown>>;
}

export async function getLegacyContextDetails(novelId: string): Promise<Record<string, unknown>> {
  const response = await fetch(`/api/v1/novel/v2/${encodeURIComponent(novelId)}/context-details`, {
    headers: apiHeaders(),
  });
  if (!response.ok) throw await readError(response, "Failed to fetch context details");
  return response.json() as Promise<Record<string, unknown>>;
}

export async function getLegacyAgentFlow(novelId: string): Promise<Record<string, unknown>> {
  const response = await fetch(`/api/v1/novel/v2/${encodeURIComponent(novelId)}/agent-flow`, {
    headers: apiHeaders(),
  });
  if (!response.ok) throw await readError(response, "Failed to fetch agent flow");
  return response.json() as Promise<Record<string, unknown>>;
}

export async function getLegacyEventsToken(): Promise<string> {
  const response = await fetch("/api/v1/events/token", {
    method: "POST",
    headers: apiHeaders(true),
  });
  if (!response.ok) throw await readError(response, "Failed to create event stream token");
  const payload = (await response.json()) as { sse_token?: string };
  return payload.sse_token ?? "";
}

export function openLegacyEvents(token: string): () => void {
  const controller = new AbortController();
  void fetch(`/api/v1/events?sse_token=${encodeURIComponent(token)}`, {
    headers: { Accept: "text/event-stream" },
    signal: controller.signal,
  }).catch(() => undefined);
  return () => controller.abort();
}

export async function connectLegacyEvents(): Promise<() => void> {
  return openLegacyEvents(await getLegacyEventsToken());
}

export async function listLegacyCharacters(novelId: string): Promise<Record<string, unknown>> {
  const response = await fetch(`/api/v1/novel/v2/${encodeURIComponent(novelId)}/characters`, {
    headers: apiHeaders(),
  });
  if (!response.ok) throw await readError(response, "Failed to fetch characters");
  return response.json() as Promise<Record<string, unknown>>;
}

export async function listLegacyPlotlines(novelId: string): Promise<Record<string, unknown>> {
  const response = await fetch(`/api/v1/novel/v2/${encodeURIComponent(novelId)}/plotlines`, {
    headers: apiHeaders(),
  });
  if (!response.ok) throw await readError(response, "Failed to fetch plotlines");
  return response.json() as Promise<Record<string, unknown>>;
}

export async function getLegacyRuntimeActivity(
  novelId: string,
  page = 1,
  size = 20,
): Promise<Record<string, unknown>> {
  const query = new URLSearchParams({ page: String(page), size: String(size) });
  const response = await fetch(
    `/api/v1/novel/v2/${encodeURIComponent(novelId)}/runtime-activity?${query.toString()}`,
    { headers: apiHeaders() },
  );
  if (!response.ok) throw await readError(response, "Failed to fetch runtime activity");
  return response.json() as Promise<Record<string, unknown>>;
}

export async function listLegacyChapters(novelId: string): Promise<ListChaptersResponse> {
  const response = await fetch(`/api/v1/novel/v2/${encodeURIComponent(novelId)}/chapters`, {
    headers: apiHeaders(),
  });
  if (!response.ok) throw await readError(response, "Failed to fetch chapters");
  const payload = (await response.json()) as { items?: unknown[]; chapters?: unknown[] };
  const items = payload.items ?? payload.chapters ?? [];
  return { chapters: items.map((item) => mapLegacyChapter(item, novelId)) };
}

export async function createNovel(
  request: CreateNovelRequest,
): Promise<CreateNovelResponse> {
  const response = await fetch("/api/novels", {
    method: "POST",
    headers: apiHeaders(true),
    body: JSON.stringify(request),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to create novel");
  }

  return response.json() as Promise<CreateNovelResponse>;
}

export async function listChapters(novelId: string): Promise<ListChaptersResponse> {
  const response = await fetch(`/api/novels/${encodeURIComponent(novelId)}/chapters`, {
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to fetch chapters");
  }

  return response.json() as Promise<ListChaptersResponse>;
}

export async function updateNovelChapter(
  novelId: string,
  chapterId: string,
  request: {
    length_target_min?: number | null;
    length_target_max?: number | null;
  },
): Promise<ChapterResponse> {
  const response = await fetch(
    `/api/novels/${encodeURIComponent(novelId)}/chapters/${encodeURIComponent(chapterId)}`,
    {
      method: "PATCH",
      headers: apiHeaders(true),
      body: JSON.stringify(request),
    },
  );

  if (!response.ok) {
    throw await readError(response, "Failed to update novel chapter");
  }

  return response.json() as Promise<ChapterResponse>;
}

export async function applyRevisionHunk(
  novelId: string,
  chapterId: string,
  request: ApplyRevisionHunkRequest,
): Promise<ApplyRevisionHunkResponse> {
  const response = await fetch(
    `/api/novels/${encodeURIComponent(novelId)}/chapters/${encodeURIComponent(chapterId)}/revision-hunks`,
    {
      method: "POST",
      headers: apiHeaders(true),
      body: JSON.stringify(request),
    },
  );

  if (!response.ok) {
    throw await readError(response, "Failed to apply revision hunk");
  }

  return response.json() as Promise<ApplyRevisionHunkResponse>;
}

export async function getMasterOutline(novelId: string): Promise<MasterOutlineResponse> {
  const response = await fetch(`/api/novels/${encodeURIComponent(novelId)}/outline`, {
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to fetch master outline");
  }

  return response.json() as Promise<MasterOutlineResponse>;
}

export async function upsertMasterOutline(
  novelId: string,
  request: UpsertMasterOutlineRequest,
): Promise<MasterOutlineResponse> {
  const response = await fetch(`/api/novels/${encodeURIComponent(novelId)}/outline`, {
    method: "PUT",
    headers: apiHeaders(true),
    body: JSON.stringify(request),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to save master outline");
  }

  return response.json() as Promise<MasterOutlineResponse>;
}

export async function listMasterOutlineBranches(
  novelId: string,
): Promise<ListMasterOutlineBranchesResponse> {
  const response = await fetch(`/api/novels/${encodeURIComponent(novelId)}/outline/branches`, {
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to fetch master outline branches");
  }

  return response.json() as Promise<ListMasterOutlineBranchesResponse>;
}

export async function createMasterOutlineBranch(
  novelId: string,
  request: CreateMasterOutlineBranchRequest,
): Promise<MasterOutlineBranchResponse> {
  const response = await fetch(`/api/novels/${encodeURIComponent(novelId)}/outline/branches`, {
    method: "POST",
    headers: apiHeaders(true),
    body: JSON.stringify(request),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to create master outline branch");
  }

  return response.json() as Promise<MasterOutlineBranchResponse>;
}

export async function listMasterOutlineSnapshots(
  novelId: string,
): Promise<ListMasterOutlineSnapshotsResponse> {
  const response = await fetch(`/api/novels/${encodeURIComponent(novelId)}/outline/snapshots`, {
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to fetch master outline snapshots");
  }

  return response.json() as Promise<ListMasterOutlineSnapshotsResponse>;
}

export async function restoreMasterOutlineSnapshot(
  novelId: string,
  snapshotId: string,
): Promise<MasterOutlineResponse> {
  const response = await fetch(
    `/api/novels/${encodeURIComponent(novelId)}/outline/snapshots/${encodeURIComponent(snapshotId)}/restore`,
    {
      method: "POST",
      headers: apiHeaders(),
    },
  );

  if (!response.ok) {
    throw await readError(response, "Failed to restore master outline snapshot");
  }

  return response.json() as Promise<MasterOutlineResponse>;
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
  request: MergeMasterOutlineBranchRequest,
): Promise<MasterOutlineBranchResponse> {
  const response = await fetch(
    `/api/novels/${encodeURIComponent(novelId)}/outline/branches/${encodeURIComponent(branchId)}/merge-selected`,
    {
      method: "POST",
      headers: apiHeaders(true),
      body: JSON.stringify(request),
    },
  );

  if (!response.ok) {
    throw await readError(response, "Failed to merge selected master outline branch");
  }

  return response.json() as Promise<MasterOutlineBranchResponse>;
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
  const response = await fetch(
    `/api/novels/${encodeURIComponent(novelId)}/outline/branches/${encodeURIComponent(branchId)}/${action}`,
    {
      method: "POST",
      headers: apiHeaders(),
    },
  );

  if (!response.ok) {
    throw await readError(response, "Failed to update master outline branch");
  }

  return response.json() as Promise<MasterOutlineBranchResponse>;
}

export async function getWorldBible(novelId: string): Promise<WorldBibleResponse> {
  const response = await fetch(`/api/novels/${encodeURIComponent(novelId)}/world-bible`, {
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to fetch world bible");
  }

  return response.json() as Promise<WorldBibleResponse>;
}

export async function upsertWorldBible(
  novelId: string,
  request: UpsertWorldBibleRequest,
): Promise<WorldBibleResponse> {
  const response = await fetch(`/api/novels/${encodeURIComponent(novelId)}/world-bible`, {
    method: "PUT",
    headers: apiHeaders(true),
    body: JSON.stringify(request),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to update world bible");
  }

  return response.json() as Promise<WorldBibleResponse>;
}

export async function listCharacters(novelId: string): Promise<ListCharactersResponse> {
  const response = await fetch(`/api/novels/${encodeURIComponent(novelId)}/characters`, {
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to fetch characters");
  }

  return response.json() as Promise<ListCharactersResponse>;
}

export async function createCharacter(
  novelId: string,
  request: CreateCharacterRequest,
): Promise<CharacterResponse> {
  const response = await fetch(`/api/novels/${encodeURIComponent(novelId)}/characters`, {
    method: "POST",
    headers: apiHeaders(true),
    body: JSON.stringify(request),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to create character");
  }

  return response.json() as Promise<CharacterResponse>;
}

export async function completeGuidedSetup(
  novelId: string,
  request: GuidedSetupRequest,
): Promise<GuidedSetupResponse> {
  const response = await fetch(
    `/api/novels/${encodeURIComponent(novelId)}/guided-setup/complete`,
    {
      method: "POST",
      headers: apiHeaders(true),
      body: JSON.stringify(request),
    },
  );

  if (!response.ok) {
    throw await readError(response, "Failed to complete guided setup");
  }

  return response.json() as Promise<GuidedSetupResponse>;
}

export async function deferGuidedSetupCrossValidation(
  novelId: string,
  request: DeferGuidedSetupCrossValidationRequest,
): Promise<InterventionResponse> {
  const response = await fetch(
    `/api/novels/${encodeURIComponent(novelId)}/guided-setup/defer-cross-validation`,
    {
      method: "POST",
      headers: apiHeaders(true),
      body: JSON.stringify(request),
    },
  );

  if (!response.ok) {
    throw await readError(response, "Failed to defer guided setup cross validation");
  }

  return response.json() as Promise<InterventionResponse>;
}

export async function getGuidedSetupDraft(
  novelId: string,
): Promise<GuidedSetupDraftResponse> {
  const response = await fetch(
    `/api/novels/${encodeURIComponent(novelId)}/guided-setup/draft`,
    {
      headers: apiHeaders(),
    },
  );

  if (!response.ok) {
    throw await readError(response, "Failed to fetch guided setup draft");
  }

  return response.json() as Promise<GuidedSetupDraftResponse>;
}

export async function upsertGuidedSetupDraft(
  novelId: string,
  request: GuidedSetupDraftRequest,
): Promise<GuidedSetupDraftResponse> {
  const response = await fetch(
    `/api/novels/${encodeURIComponent(novelId)}/guided-setup/draft`,
    {
      method: "PUT",
      headers: apiHeaders(true),
      body: JSON.stringify(request),
    },
  );

  if (!response.ok) {
    throw await readError(response, "Failed to save guided setup draft");
  }

  return response.json() as Promise<GuidedSetupDraftResponse>;
}

export async function produceNextChapterPlan(
  novelId: string,
  request: ProduceNextChapterRequest = {},
): Promise<ProduceNextChapterResponse> {
  const response = await fetch(`/api/novels/${encodeURIComponent(novelId)}/chapters/next-plan`, {
    method: "POST",
    headers: apiHeaders(true),
    body: JSON.stringify(request),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to produce next chapter plan");
  }

  return response.json() as Promise<ProduceNextChapterResponse>;
}

export async function resolveIntervention(
  novelId: string,
  interventionId: string,
  request: ResolveInterventionRequest,
): Promise<ResolveInterventionResponse> {
  const response = await fetch(
    `/api/novels/${encodeURIComponent(novelId)}/interventions/${encodeURIComponent(interventionId)}/resolve`,
    {
      method: "POST",
      headers: apiHeaders(true),
      body: JSON.stringify(request),
    },
  );

  if (!response.ok) {
    throw await readError(response, "Failed to resolve intervention");
  }

  return response.json() as Promise<ResolveInterventionResponse>;
}

export async function listInterventions(
  novelId: string,
  status?: string,
): Promise<ListInterventionsResponse> {
  const query = status ? `?status=${encodeURIComponent(status)}` : "";
  const response = await fetch(
    `/api/novels/${encodeURIComponent(novelId)}/interventions${query}`,
    {
      headers: apiHeaders(),
    },
  );

  if (!response.ok) {
    throw await readError(response, "Failed to fetch interventions");
  }

  return response.json() as Promise<ListInterventionsResponse>;
}

export async function getCurrentReadModel(novelId?: string | null): Promise<CurrentReadModel> {
  const response = await fetch(
    novelScopedPath(novelId, "/read-model/current", "/api/read-model/current"),
    {
    headers: apiHeaders(),
    },
  );

  if (!response.ok) {
    throw await readError(response, "Failed to fetch current read model");
  }

  return response.json() as Promise<CurrentReadModel>;
}

export async function startWriteChapter(
  request?: StartWriteChapterRequest,
): Promise<StartWriteChapterResponse> {
  return startWriteChapterCompat(request);
}

export async function startV2ChapterWrite(
  novelId: string,
  chapterId: string,
  request: StartWriteChapterRequest,
): Promise<StartWriteChapterResponse> {
  const response = await fetch(
    `/api/novels/${encodeURIComponent(novelId)}/chapters/${encodeURIComponent(chapterId)}/write`,
    {
      method: "POST",
      headers: apiHeaders(true),
      body: JSON.stringify(request),
    },
  );

  if (!response.ok) {
    throw await readError(response, "Failed to start chapter writing job");
  }

  return response.json() as Promise<StartWriteChapterResponse>;
}

export async function startWriteChapterCompat(
  request?: StartWriteChapterRequest,
): Promise<StartWriteChapterResponse> {
  const response = await fetch("/api/jobs/write-chapter", {
    method: "POST",
    headers: apiHeaders(Boolean(request)),
    ...(request ? { body: JSON.stringify(request) } : {}),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to start chapter writing job");
  }

  return response.json() as Promise<StartWriteChapterResponse>;
}

export async function startGeneratePreview(
  request: GeneratePreviewRequest,
): Promise<GeneratePreviewResponse> {
  const response = await fetch("/api/jobs/generate-preview", {
    method: "POST",
    headers: apiHeaders(true),
    body: JSON.stringify(request),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to start provider generation preview");
  }

  return response.json() as Promise<GeneratePreviewResponse>;
}

export async function cancelJob(queueJobId: string): Promise<JobStatusResponse> {
  const response = await fetch(`/api/jobs/${encodeURIComponent(queueJobId)}/cancel`, {
    method: "POST",
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to cancel job");
  }

  return response.json() as Promise<JobStatusResponse>;
}

export async function retryJob(queueJobId: string): Promise<JobStatusResponse> {
  const response = await fetch(`/api/jobs/${encodeURIComponent(queueJobId)}/retry`, {
    method: "POST",
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to retry job");
  }

  return response.json() as Promise<JobStatusResponse>;
}

export async function createRevisionRepairJob(
  queueJobId: string,
): Promise<RevisionRepairJobResponse> {
  const response = await fetch(
    `/api/jobs/${encodeURIComponent(queueJobId)}/revision-requests/next`,
    {
      method: "POST",
      headers: apiHeaders(),
    },
  );

  if (!response.ok) {
    throw await readError(response, "Failed to create revision repair job");
  }

  return response.json() as Promise<RevisionRepairJobResponse>;
}

export async function getSceneDraft(
  novelId: string,
  sceneId: string,
): Promise<SceneDraftResponse | null> {
  const response = await fetch(`/api/novels/${novelId}/scenes/${sceneId}/draft`, {
    headers: apiHeaders(),
  });

  if (response.status === 404) {
    return null;
  }

  if (!response.ok) {
    throw await readError(response, "Failed to fetch scene draft");
  }

  return response.json() as Promise<SceneDraftResponse>;
}

export async function saveSceneDraft(
  novelId: string,
  sceneId: string,
  request: SaveSceneDraftRequest,
): Promise<SceneDraftResponse> {
  const response = await fetch(`/api/novels/${novelId}/scenes/${sceneId}/draft`, {
    method: "PUT",
    headers: apiHeaders(true),
    body: JSON.stringify(request),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to save scene draft");
  }

  return response.json() as Promise<SceneDraftResponse>;
}

export async function getNovelSettings(novelId: string): Promise<NovelSettingsResponse> {
  const response = await fetch(`/api/novels/${novelId}/settings`, {
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to fetch novel settings");
  }

  return response.json() as Promise<NovelSettingsResponse>;
}

export async function upsertNovelSettings(
  novelId: string,
  request: UpsertNovelSettingsRequest,
): Promise<NovelSettingsResponse> {
  const response = await fetch(`/api/novels/${novelId}/settings`, {
    method: "PUT",
    headers: apiHeaders(true),
    body: JSON.stringify(request),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to save novel settings");
  }

  return response.json() as Promise<NovelSettingsResponse>;
}

export async function getSettings(): Promise<SettingsResponse> {
  const response = await fetch("/api/settings", {
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to fetch settings");
  }

  return response.json() as Promise<SettingsResponse>;
}

export async function saveProviderSettings(
  request: ProviderSettingsRequest,
): Promise<SettingsResponse> {
  const response = await fetch("/api/settings/provider", {
    method: "PUT",
    headers: apiHeaders(true),
    body: JSON.stringify(request),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to save provider settings");
  }

  return response.json() as Promise<SettingsResponse>;
}

export async function checkProviderHealth(): Promise<ProviderHealthResponse> {
  const response = await fetch("/api/settings/provider/health", {
    method: "POST",
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to check provider health");
  }

  return response.json() as Promise<ProviderHealthResponse>;
}

export async function getDiagnostics(): Promise<DiagnosticsResponse> {
  const response = await fetch("/api/diagnostics", {
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to fetch diagnostics");
  }

  return response.json() as Promise<DiagnosticsResponse>;
}

export async function exportDiagnostics(): Promise<DiagnosticsExportResponse> {
  const response = await fetch("/api/diagnostics/export", {
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to export diagnostics");
  }

  return response.json() as Promise<DiagnosticsExportResponse>;
}

export async function getOperations(): Promise<OperationHistoryResponse> {
  const response = await fetch("/api/operations", {
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to fetch operations");
  }

  return response.json() as Promise<OperationHistoryResponse>;
}

async function postRecoveryAction(
  path: string,
  action: string,
): Promise<RecoveryActionResponse> {
  const response = await fetch(path, {
    method: "POST",
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, action);
  }

  return response.json() as Promise<RecoveryActionResponse>;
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
  const response = await fetch(
    `/api/novels/${encodeURIComponent(novelId)}/export?format=${encodeURIComponent(format)}`,
    {
      headers: apiHeaders(),
    },
  );

  if (!response.ok) {
    throw await readError(response, "Failed to export novel");
  }

  return format === "json"
    ? (response.json() as Promise<NovelExportResponse>)
    : response.text();
}
