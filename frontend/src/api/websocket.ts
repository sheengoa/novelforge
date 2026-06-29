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

type JobEventConnectionOptions = {
  onOpen?: () => void;
  onClose?: () => void;
  onError?: () => void;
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

export function connectJobEvents(
  jobId: string,
  onEvent: (event: JobEvent) => void,
  options: JobEventConnectionOptions = {},
): () => void {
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

        const event = parseJobEvent(message.data);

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

  return () => {
    closed = true;

    if (
      socket &&
      (socket.readyState === WebSocket.OPEN || socket.readyState === WebSocket.CONNECTING)
    ) {
      socket.close();
    }
  };
}
