export type JobStepStatus = "queued" | "running" | "accepted" | "blocked" | "failed" | (string & {});

export type JobStepChangedEvent = {
  type: "job_step_changed";
  job_id?: string;
  step: string;
  status: JobStepStatus;
  message?: string;
};

export type RiskScoreChangedEvent = {
  type: "risk_score_changed";
  job_id?: string;
  score: number;
  reason?: string;
};

export type JobEvent = JobStepChangedEvent | RiskScoreChangedEvent;

function getWebsocketUrl(jobId: string): string {
  const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
  const path = `/api/jobs/${encodeURIComponent(jobId)}/events`;

  return `${protocol}//${window.location.host}${path}`;
}

function parseJobEvent(raw: string): JobEvent | null {
  let message: unknown;

  try {
    message = JSON.parse(raw);
  } catch {
    return null;
  }

  if (!message || typeof message !== "object" || !("type" in message)) {
    return null;
  }

  const event = message as Record<string, unknown>;

  if (
    event.type === "job_step_changed" &&
    typeof event.step === "string" &&
    typeof event.status === "string"
  ) {
    return {
      type: "job_step_changed",
      job_id: typeof event.job_id === "string" ? event.job_id : undefined,
      step: event.step,
      status: event.status,
      message: typeof event.message === "string" ? event.message : undefined,
    };
  }

  if (event.type === "risk_score_changed" && typeof event.score === "number") {
    return {
      type: "risk_score_changed",
      job_id: typeof event.job_id === "string" ? event.job_id : undefined,
      score: event.score,
      reason: typeof event.reason === "string" ? event.reason : undefined,
    };
  }

  return null;
}

export function connectJobEvents(jobId: string, onEvent: (event: JobEvent) => void): () => void {
  const socket = new WebSocket(getWebsocketUrl(jobId));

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
