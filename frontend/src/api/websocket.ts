export type JobStepChangedEvent = {
  kind: "job_step_changed";
  step: string;
};

export type RiskScoreChangedEvent = {
  kind: "risk_score_changed";
  score: number;
  action: string;
};

export type JobEvent = JobStepChangedEvent | RiskScoreChangedEvent;

type JobEventConnectionOptions = {
  onOpen?: () => void;
  onClose?: () => void;
  onError?: () => void;
};

function getWebsocketUrl(jobId: string): string {
  const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
  const session = encodeURIComponent(getSessionToken());
  const path = `/api/ws/jobs/${encodeURIComponent(jobId)}?session=${session}`;

  return `${protocol}//${window.location.host}${path}`;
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

  return null;
}

export function connectJobEvents(
  jobId: string,
  onEvent: (event: JobEvent) => void,
  options: JobEventConnectionOptions = {},
): () => void {
  const socket = new WebSocket(getWebsocketUrl(jobId));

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

  return () => {
    if (socket.readyState === WebSocket.OPEN || socket.readyState === WebSocket.CONNECTING) {
      socket.close();
    }
  };
}
import { getSessionToken } from "./client";
