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

// ARCH-09：服务端广播队列溢出（Lagged）时的丢帧提示，由连接层触发重连补偿。
export type EventsMissedEvent = {
  kind: "events_missed";
};

export type JobEvent =
  | JobStepChangedEvent
  | RiskScoreChangedEvent
  | ProviderTextDeltaEvent
  | ProviderTextCompletedEvent
  | ProviderTextFailedEvent
  | EventsMissedEvent;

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
  /** 连接状态回调：connecting 首次连接、connected 已建立、reconnecting 退避重连中、closed 主动断开。 */
  onStatus?: (status: "connecting" | "connected" | "reconnecting" | "closed") => void;
  /**
   * ARCH-09：收到 events_missed（广播队列溢出）后、断开重连之前调用。
   * 应用层借此清空流式正文缓冲，让重连后的全量重放能从 sequence 1 重建，
   * 否则重放帧 sequence ≤ 已见最大值会被下游按序去重，正文缺口永久残留。
   */
  onEventsMissed?: () => void;
};

export type JobEventConnection = {
  disconnect: () => void;
  sendFrame: (frame: V2Frame) => boolean;
};

type JobTicketResponse = {
  ticket: string;
};

// BIZ-11：指数退避重连节奏 1s/2s/4s/8s，之后封顶 15s。
const RECONNECT_DELAYS_MS = [1_000, 2_000, 4_000, 8_000] as const;
const RECONNECT_MAX_DELAY_MS = 15_000;
// 心跳周期 25s；60s 未收到任何下行帧则主动断开并触发重连。
const HEARTBEAT_INTERVAL_MS = 25_000;
const IDLE_DISCONNECT_MS = 60_000;
// ws.rs 的 parse_v2_ws_frame 对无法反序列化的文本帧直接 continue（忽略），
// 因此用服务端必然忽略的 {"type":"ping"} 文本帧作为心跳是安全的。
const HEARTBEAT_FRAME = JSON.stringify({ type: "ping" });

function getWebsocketUrl(jobId: string, ticket: string): string {
  const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
  const path = `/api/ws/jobs/${encodeURIComponent(jobId)}?ticket=${encodeURIComponent(ticket)}`;

  return `${protocol}//${window.location.host}${path}`;
}

// BIZ-12：ticket 请求同样不得无超时；jsdom 的 AbortSignal 未实现 timeout()，
// 测试环境降级为不挂信号（与 client.ts 的 request<T> 同模式）。
function createTicketTimeoutSignal(ms: number): AbortSignal | undefined {
  return typeof AbortSignal.timeout === "function" ? AbortSignal.timeout(ms) : undefined;
}

async function requestJobTicket(jobId: string): Promise<string> {
  const sessionToken = getSessionToken();
  const timeoutSignal = createTicketTimeoutSignal(30_000);
  const response = await fetch(
    `/api/ws/jobs/${encodeURIComponent(jobId)}/ticket`,
    {
      method: "POST",
      headers: {
        Accept: "application/json",
        // 无可用令牌时不发送会话头，由后端 require_session 返回 401 显式暴露鉴权问题。
        ...(sessionToken ? { "x-novelforge-session": sessionToken } : {}),
      },
      // 30s 超时：超时/网络异常时 fetch reject，由调用方走 scheduleReconnect 退避，
      // 而不是让 connecting 状态永久卡死。
      ...(timeoutSignal ? { signal: timeoutSignal } : {}),
    },
  );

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

  if (event.kind === "events_missed") {
    return {
      kind: "events_missed",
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
  // 游标语义：ws.rs 不支持断点续传，服务端每次新连接都以 last_event_id=None 全量重放
  // 事件历史并按 job 关联小说附带风险快照（首帧行为，无风险记录时不发），因此客户端
  // 重连后不发送任何游标，直接依赖服务端重放；下游消费（appendLiveGeneratedText 按
  // sequence 去重、终态后拒绝写入）已保证重放幂等。广播队列溢出时服务端会下发
  // events_missed 提示（ARCH-09），客户端据此断开重连，以上述全量重放作为重新拉快照。
  let socket: WebSocket | null = null;
  // disposed：调用方已 disconnect()，此后不再重连；finished：作业已到终态，通道自然结束。
  let disposed = false;
  let finished = false;
  // 连续失败次数，连接成功后清零，用于计算退避间隔。
  let attempt = 0;
  let reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  let heartbeatTimer: ReturnType<typeof setInterval> | null = null;
  let idleTimer: ReturnType<typeof setTimeout> | null = null;

  function stopHeartbeat() {
    if (heartbeatTimer !== null) {
      clearInterval(heartbeatTimer);
      heartbeatTimer = null;
    }
    if (idleTimer !== null) {
      clearTimeout(idleTimer);
      idleTimer = null;
    }
  }

  // 空闲看门狗：距最近一次下行帧 60s 后主动断开，走 close → 重连路径。
  function armIdleWatchdog(target: WebSocket) {
    if (idleTimer !== null) {
      clearTimeout(idleTimer);
    }
    idleTimer = setTimeout(() => {
      idleTimer = null;
      if (!disposed && !finished && target === socket && target.readyState === WebSocket.OPEN) {
        target.close();
      }
    }, IDLE_DISCONNECT_MS);
  }

  function startHeartbeat(target: WebSocket) {
    stopHeartbeat();
    heartbeatTimer = setInterval(() => {
      if (target.readyState === WebSocket.OPEN) {
        target.send(HEARTBEAT_FRAME);
      }
    }, HEARTBEAT_INTERVAL_MS);
    armIdleWatchdog(target);
  }

  function scheduleReconnect() {
    if (disposed || finished) {
      return;
    }

    const delay =
      attempt < RECONNECT_DELAYS_MS.length ? RECONNECT_DELAYS_MS[attempt] : RECONNECT_MAX_DELAY_MS;
    attempt += 1;
    options.onStatus?.("reconnecting");
    reconnectTimer = setTimeout(() => {
      reconnectTimer = null;
      void openSocket();
    }, delay);
  }

  // ws.rs：job_completed / provider_text_failed 之后服务端停止下发任何事件，
  // 若继续保活，空闲断线会触发无意义的永久重连循环；这里视为通道自然结束，
  // 关闭套接字并停用心跳/重连，状态保持 connected 不渲染为故障。
  function handleTerminalEvent() {
    finished = true;
    stopHeartbeat();
    if (socket && socket.readyState === WebSocket.OPEN) {
      socket.close();
    }
  }

  function isTerminalJobEvent(event: WebsocketEvent): boolean {
    if (!("kind" in event)) {
      return false;
    }

    return (
      (event.kind === "job_step_changed" && event.step === "job_completed") ||
      event.kind === "provider_text_failed"
    );
  }

  async function openSocket(): Promise<void> {
    if (disposed || finished) {
      return;
    }

    // 首次连接上报 connecting；退避重连在 scheduleReconnect 里已上报
    // reconnecting，这里不重复上报，保持每个重连周期一次状态通知。
    if (attempt === 0) {
      options.onStatus?.("connecting");
    }

    let ticket: string;
    try {
      ticket = await requestJobTicket(jobId);
    } catch {
      // NEW-F-8：ticket 请求失败同样进入退避循环，而不是永远停摆。
      if (disposed) {
        return;
      }
      scheduleReconnect();
      return;
    }

    if (disposed || finished) {
      return;
    }

    const target = new WebSocket(getWebsocketUrl(jobId, ticket));
    socket = target;

    target.addEventListener("open", () => {
      if (disposed) {
        target.close();
        return;
      }
      attempt = 0;
      options.onStatus?.("connected");
      startHeartbeat(target);
    });

    target.addEventListener("message", (message) => {
      if (typeof message.data !== "string") {
        return;
      }

      // 任何下行帧都证明连接存活，重置空闲看门狗。
      armIdleWatchdog(target);

      const event = parseJobEvent(message.data) ?? parseV2Frame(message.data);

      if (!event) {
        return;
      }

      // ARCH-09：events_missed 是连接层信号，不转发给 onEvent；先通知应用层
      // （如清空流式缓冲），再主动断开走下方既有重连路径，重连后服务端全量
      // 重放事件历史，完成"重新拉快照"补偿。
      if ("kind" in event && event.kind === "events_missed") {
        options.onEventsMissed?.();
        target.close();
        return;
      }

      onEvent(event);

      if (isTerminalJobEvent(event)) {
        handleTerminalEvent();
      }
    });

    target.addEventListener("close", () => {
      if (socket === target) {
        socket = null;
      }
      stopHeartbeat();
      scheduleReconnect();
    });

    // 浏览器在协议错误时先发 error 再发 close，统一由 close 调度重连，
    // 因此这里不需要监听 error 事件。
  }

  function disconnect() {
    disposed = true;

    if (reconnectTimer !== null) {
      clearTimeout(reconnectTimer);
      reconnectTimer = null;
    }
    stopHeartbeat();

    if (
      socket &&
      (socket.readyState === WebSocket.OPEN || socket.readyState === WebSocket.CONNECTING)
    ) {
      socket.close();
    }
    socket = null;

    options.onStatus?.("closed");
  }

  function sendFrame(frame: V2Frame): boolean {
    if (!socket || socket.readyState !== WebSocket.OPEN) {
      return false;
    }

    socket.send(JSON.stringify(frame));
    return true;
  }

  void openSocket();

  return {
    disconnect,
    sendFrame,
  };
}
