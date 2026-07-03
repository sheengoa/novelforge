import { getSessionToken } from "./client";

export type JobStepChangedEvent = {
  kind: "job_step_changed";
  step: string;
};

export type RiskScoreChangedEvent = {
  kind: "risk_score_changed";
  score: number;
  action: string;
};

export type ProviderTextDeltaEvent = {
  kind: "provider_text_delta";
  job_id: string;
  operation: string;
  sequence: number;
  delta: string;
};

export type ProviderTextCompletedEvent = {
  kind: "provider_text_completed";
  job_id: string;
  operation: string;
  text: string;
  finish_reason?: string;
};

export type ProviderTextFailedEvent = {
  kind: "provider_text_failed";
  job_id: string;
  operation: string;
  message: string;
};

export type JobEvent =
  | JobStepChangedEvent
  | RiskScoreChangedEvent
  | ProviderTextDeltaEvent
  | ProviderTextCompletedEvent
  | ProviderTextFailedEvent;

export type V2QuoteRef = {
  chapter_id: string;
  start_char: number;
  end_char: number;
  text: string;
};

export type V2ChatMessageFrame = {
  type: "chat.message";
  id: string;
  text: string;
  quote: V2QuoteRef | null;
  command: string | null;
  timestamp: string;
};

export type V2StreamTokenFrame = {
  type: "stream.token";
  chapter_id: string;
  token: string;
  position: number;
};

export type V2AnnotationFrame = {
  type: "stream.annotation";
  annotation: Record<string, unknown>;
};

export type V2StreamCompleteFrame = {
  type: "stream.complete";
  chapter_id: string;
  word_count: number;
};

export type V2StreamInterruptedFrame = {
  type: "stream.interrupted";
  chapter_id: string;
  reason: string;
  position: number;
};

export type V2AgentStatusFrame = {
  type: "agent.status";
  agents: Array<{
    kind: string;
    status: string;
  }>;
};

export type V2InterventionCreatedFrame = {
  type: "intervention.created";
  intervention_id: string;
  novel_id: string;
  chapter_id: string | null;
  point: string;
  label: string;
  status: string;
};

export type V2RevisionHunkFrame = {
  type: "revision.hunk";
  chapter_id: string;
  hunk_id: string;
  before: string;
  after: string;
  status: string;
  action: string | null;
};

export type V2Frame =
  | V2ChatMessageFrame
  | V2StreamTokenFrame
  | V2AnnotationFrame
  | V2StreamCompleteFrame
  | V2StreamInterruptedFrame
  | V2AgentStatusFrame
  | V2InterventionCreatedFrame
  | V2RevisionHunkFrame;

export type WebsocketEvent = JobEvent | V2Frame;

type JobEventConnectionOptions = {
  onOpen?: () => void;
  onClose?: () => void;
  onError?: () => void;
};

export type JobEventConnection = {
  disconnect: () => void;
  sendFrame: (frame: V2Frame) => boolean;
};

type JobTicketResponse = {
  ticket: string;
};

function getWebsocketUrl(jobId: string, ticket: string): string {
  const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
  const path = `/api/ws/jobs/${encodeURIComponent(jobId)}?ticket=${encodeURIComponent(ticket)}`;

  return `${protocol}//${window.location.host}${path}`;
}

async function requestJobTicket(jobId: string): Promise<string> {
  const response = await fetch(`/api/ws/jobs/${encodeURIComponent(jobId)}/ticket`, {
    method: "POST",
    headers: {
      Accept: "application/json",
      "x-novelforge-session": getSessionToken(),
    },
  });

  if (!response.ok) {
    throw new Error(`Ticket request failed: ${response.status} ${response.statusText}`);
  }

  const body = (await response.json()) as Partial<JobTicketResponse>;

  if (typeof body.ticket !== "string" || body.ticket.trim() === "") {
    throw new Error("Ticket request returned no ticket");
  }

  return body.ticket;
}

export function parseJobEvent(raw: string): JobEvent | null {
  let message: unknown;

  try {
    message = JSON.parse(raw);
  } catch {
    return null;
  }

  if (!message || typeof message !== "object" || !("kind" in message)) {
    return null;
  }

  const event = message as Record<string, unknown>;

  if (event.kind === "job_step_changed" && typeof event.step === "string") {
    return {
      kind: "job_step_changed",
      step: event.step,
    };
  }

  if (
    event.kind === "risk_score_changed" &&
    typeof event.score === "number" &&
    typeof event.action === "string"
  ) {
    return {
      kind: "risk_score_changed",
      score: event.score,
      action: event.action,
    };
  }

  if (
    event.kind === "provider_text_delta" &&
    typeof event.job_id === "string" &&
    typeof event.operation === "string" &&
    typeof event.sequence === "number" &&
    typeof event.delta === "string"
  ) {
    return {
      kind: "provider_text_delta",
      job_id: event.job_id,
      operation: event.operation,
      sequence: event.sequence,
      delta: event.delta,
    };
  }

  if (
    event.kind === "provider_text_completed" &&
    typeof event.job_id === "string" &&
    typeof event.operation === "string" &&
    typeof event.text === "string"
  ) {
    return {
      kind: "provider_text_completed",
      job_id: event.job_id,
      operation: event.operation,
      text: event.text,
      finish_reason: typeof event.finish_reason === "string" ? event.finish_reason : undefined,
    };
  }

  if (
    event.kind === "provider_text_failed" &&
    typeof event.job_id === "string" &&
    typeof event.operation === "string" &&
    typeof event.message === "string"
  ) {
    return {
      kind: "provider_text_failed",
      job_id: event.job_id,
      operation: event.operation,
      message: event.message,
    };
  }

  return null;
}

function parseQuoteRef(value: unknown): V2QuoteRef | null {
  if (!value || typeof value !== "object") {
    return null;
  }

  const quote = value as Record<string, unknown>;

  if (
    typeof quote.chapter_id === "string" &&
    typeof quote.start_char === "number" &&
    typeof quote.end_char === "number" &&
    typeof quote.text === "string"
  ) {
    return {
      chapter_id: quote.chapter_id,
      start_char: quote.start_char,
      end_char: quote.end_char,
      text: quote.text,
    };
  }

  return null;
}

export function parseV2Frame(raw: string): V2Frame | null {
  let message: unknown;

  try {
    message = JSON.parse(raw);
  } catch {
    return null;
  }

  if (!message || typeof message !== "object" || !("type" in message)) {
    return null;
  }

  const frame = message as Record<string, unknown>;

  if (
    frame.type === "chat.message" &&
    typeof frame.id === "string" &&
    typeof frame.text === "string" &&
    (frame.command === null || typeof frame.command === "string") &&
    typeof frame.timestamp === "string"
  ) {
    const quote = frame.quote === null || frame.quote === undefined ? null : parseQuoteRef(frame.quote);

    if (frame.quote !== null && frame.quote !== undefined && quote === null) {
      return null;
    }

    return {
      type: "chat.message",
      id: frame.id,
      text: frame.text,
      quote,
      command: frame.command,
      timestamp: frame.timestamp,
    };
  }

  if (
    frame.type === "stream.token" &&
    typeof frame.chapter_id === "string" &&
    typeof frame.token === "string" &&
    typeof frame.position === "number"
  ) {
    return {
      type: "stream.token",
      chapter_id: frame.chapter_id,
      token: frame.token,
      position: frame.position,
    };
  }

  if (
    frame.type === "stream.annotation" &&
    frame.annotation !== null &&
    typeof frame.annotation === "object"
  ) {
    return {
      type: "stream.annotation",
      annotation: frame.annotation as Record<string, unknown>,
    };
  }

  if (
    frame.type === "stream.complete" &&
    typeof frame.chapter_id === "string" &&
    typeof frame.word_count === "number"
  ) {
    return {
      type: "stream.complete",
      chapter_id: frame.chapter_id,
      word_count: frame.word_count,
    };
  }

  if (
    frame.type === "stream.interrupted" &&
    typeof frame.chapter_id === "string" &&
    typeof frame.reason === "string" &&
    typeof frame.position === "number"
  ) {
    return {
      type: "stream.interrupted",
      chapter_id: frame.chapter_id,
      reason: frame.reason,
      position: frame.position,
    };
  }

  if (frame.type === "agent.status" && Array.isArray(frame.agents)) {
    const agents = frame.agents;

    if (
      agents.every(
        (agent) =>
          agent &&
          typeof agent === "object" &&
          typeof (agent as Record<string, unknown>).kind === "string" &&
          typeof (agent as Record<string, unknown>).status === "string",
      )
    ) {
      return {
        type: "agent.status",
        agents: agents.map((agent) => ({
          kind: (agent as Record<string, string>).kind,
          status: (agent as Record<string, string>).status,
        })),
      };
    }
  }

  if (
    frame.type === "intervention.created" &&
    typeof frame.intervention_id === "string" &&
    typeof frame.novel_id === "string" &&
    (frame.chapter_id === null || typeof frame.chapter_id === "string") &&
    typeof frame.point === "string" &&
    typeof frame.label === "string" &&
    typeof frame.status === "string"
  ) {
    return {
      type: "intervention.created",
      intervention_id: frame.intervention_id,
      novel_id: frame.novel_id,
      chapter_id: frame.chapter_id,
      point: frame.point,
      label: frame.label,
      status: frame.status,
    };
  }

  if (
    frame.type === "revision.hunk" &&
    typeof frame.chapter_id === "string" &&
    typeof frame.hunk_id === "string" &&
    typeof frame.before === "string" &&
    typeof frame.after === "string" &&
    typeof frame.status === "string" &&
    (frame.action === null || typeof frame.action === "string")
  ) {
    return {
      type: "revision.hunk",
      chapter_id: frame.chapter_id,
      hunk_id: frame.hunk_id,
      before: frame.before,
      after: frame.after,
      status: frame.status,
      action: frame.action,
    };
  }

  return null;
}

export function connectJobEvents(
  jobId: string,
  onEvent: (event: WebsocketEvent) => void,
  options: JobEventConnectionOptions = {},
): JobEventConnection {
  let socket: WebSocket | null = null;
  let closed = false;

  void requestJobTicket(jobId)
    .then((ticket) => {
      if (closed) {
        return;
      }

      socket = new WebSocket(getWebsocketUrl(jobId, ticket));

      socket.addEventListener("open", () => options.onOpen?.());
      socket.addEventListener("close", () => options.onClose?.());
      socket.addEventListener("error", () => options.onError?.());
      socket.addEventListener("message", (message) => {
        if (typeof message.data !== "string") {
          return;
        }

        const event = parseJobEvent(message.data) ?? parseV2Frame(message.data);

        if (event) {
          onEvent(event);
        }
      });
    })
    .catch(() => {
      if (!closed) {
        options.onError?.();
      }
    });

  function disconnect() {
    closed = true;

    if (
      socket &&
      (socket.readyState === WebSocket.OPEN || socket.readyState === WebSocket.CONNECTING)
    ) {
      socket.close();
    }
  }

  function sendFrame(frame: V2Frame): boolean {
    if (!socket || socket.readyState !== WebSocket.OPEN) {
      return false;
    }

    socket.send(JSON.stringify(frame));
    return true;
  }

  return {
    disconnect,
    sendFrame,
  };
}
