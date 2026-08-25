export const NOVEL_WORKBENCH_CONTRACT_VERSION = "novel-workbench/v1" as const;

export type AgentMessage = {
  id: string;
  role: string;
  status: string;
  content: string;
  created_at: string;
  questions?: string[];
  quick_replies?: string[];
};

export type DecisionAction = {
  id: string;
  action: string;
  label: string;
  tone: string;
};

export type DecisionCard = {
  id: string;
  title: string;
  body: string;
  agent_kind: string;
  actions: DecisionAction[];
};

export type JobSnapshot = {
  id: string;
  kind: string;
  status: string;
  idempotency_key: string;
  progress: number;
};

export type ChapterSnapshot = {
  id: string;
  number: number;
  title: string;
  status: string;
  content: string | null;
};

export type RevisionHunk = {
  id: string;
  before: string;
  after: string;
  status: string;
};

export type RevisionSnapshot = {
  id: string;
  status: string;
  hunks: RevisionHunk[];
};

export type InterventionSnapshot = {
  id: string;
  point: string;
  label: string;
  description: string;
  actions: string[];
  reason: string;
  status: string;
};

export type WorkbenchSnapshot = {
  contract_version: string;
  project_id: string;
  title: string;
  phase: string;
  messages: AgentMessage[];
  decision_cards: DecisionCard[];
  job: JobSnapshot | null;
  chapters: ChapterSnapshot[];
  dossier: Record<string, unknown>;
  context: Record<string, unknown>;
  revision: RevisionSnapshot | null;
  intervention: InterventionSnapshot | null;
};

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
