import { Suspense, lazy, useEffect, useRef } from "react";

import { connectJobEvents } from "../api/websocket";
import { useI18n } from "../i18n";
import { useSessionStore } from "../stores/sessionStore";
import type { RealtimeStreamAnnotation } from "../stores/sessionStore";
import { PageErrorBoundary } from "./PageErrorBoundary";
import { WorkbenchRoot } from "./WorkbenchRoot";

// PERF-11：工作台是唯一页面，仍保持 React.lazy 按需加载与按页 ErrorBoundary。
const Editor = lazy(() =>
  import("../pages/Editor").then((module) => ({ default: module.Editor })),
);

/** 懒加载工作台时的骨架占位：与页面等高的最小占位，避免布局跳动。 */
function PageFallback() {
  const { t } = useI18n();
  return (
    <div
      role="status"
      aria-live="polite"
      data-testid="page-loading"
      className="grid min-h-[60vh] place-items-center text-sm text-muted-foreground"
    >
      {t("common.loading")}
    </div>
  );
}

function streamAnnotationFromFrame(
  annotation: Record<string, unknown>,
): RealtimeStreamAnnotation | null {
  const severity = annotation.severity;
  const start = annotation.start_char ?? annotation.start;
  const end = annotation.end_char ?? annotation.end;

  if (
    typeof annotation.id !== "string" ||
    typeof start !== "number" ||
    typeof end !== "number" ||
    (severity !== "fatal" &&
      severity !== "important" &&
      severity !== "world_rule" &&
      severity !== "suggestion") ||
    typeof annotation.agent !== "string" ||
    typeof annotation.message !== "string"
  ) {
    return null;
  }

  return {
    id: annotation.id,
    start,
    end,
    severity,
    agent: annotation.agent,
    message: annotation.message,
    suggestion:
      typeof annotation.suggestion === "string" ? annotation.suggestion : undefined,
  };
}

export function App() {
  const currentTaskId = useSessionStore((state) => state.currentTaskId);
  const theme = useSessionStore((state) => state.theme);
  const setWebsocketStatus = useSessionStore((state) => state.setWebsocketStatus);
  const setCurrentJobStep = useSessionStore((state) => state.setCurrentJobStep);
  const appendLiveGeneratedText = useSessionStore((state) => state.appendLiveGeneratedText);
  const completeLiveGeneration = useSessionStore((state) => state.completeLiveGeneration);
  const failLiveGeneration = useSessionStore((state) => state.failLiveGeneration);
  const interruptLiveGeneration = useSessionStore((state) => state.interruptLiveGeneration);
  const recordStreamAnnotation = useSessionStore((state) => state.recordStreamAnnotation);
  const recordRevisionHunk = useSessionStore((state) => state.recordRevisionHunk);
  const setAgentStatuses = useSessionStore((state) => state.setAgentStatuses);
  const setV2FrameSender = useSessionStore((state) => state.setV2FrameSender);
  const recordInterventionNotification = useSessionStore(
    (state) => state.recordInterventionNotification,
  );
  const pushToast = useSessionStore((state) => state.pushToast);
  const setRiskState = useSessionStore((state) => state.setRiskState);
  const recordIncomingChatMessage = useSessionStore(
    (state) => state.recordIncomingChatMessage,
  );
  const resetLiveGeneration = useSessionStore((state) => state.resetLiveGeneration);
  const { t } = useI18n();
  // useI18n 的 t 每次渲染都是新引用，进 effect 依赖会导致 WS 连接反复重建；
  // 用 latest-ref 模式让回调读取最新语言，而不破坏连接生命周期。
  const translateRef = useRef(t);
  translateRef.current = t;

  useEffect(() => {
    if (!currentTaskId) {
      return undefined;
    }

    setWebsocketStatus("connecting");

    const connection = connectJobEvents(
      currentTaskId,
      (event) => {
        if ("type" in event) {
          if (event.type === "stream.token") {
            appendLiveGeneratedText(currentTaskId, event.position, event.token, event.chapter_id);
          }
          if (event.type === "stream.complete") {
            completeLiveGeneration(currentTaskId, "", null, event.chapter_id);
          }
          if (event.type === "stream.annotation") {
            const annotation = streamAnnotationFromFrame(event.annotation);
            if (annotation) {
              recordStreamAnnotation(annotation);
            }
          }
          if (event.type === "stream.interrupted") {
            interruptLiveGeneration(currentTaskId, event.reason, event.position, event.chapter_id);
          }
          if (event.type === "intervention.created") {
            recordInterventionNotification();
            pushToast({
              tone: "warning",
              message: translateRef.current("app.interventionToast"),
            });
          }
          if (event.type === "revision.hunk") {
            recordRevisionHunk({
              chapterId: event.chapter_id,
              hunkId: event.hunk_id,
              before: event.before,
              after: event.after,
              status: event.status,
              action: event.action,
            });
          }
          if (event.type === "agent.status") {
            setAgentStatuses(event.agents);
          }
          if (event.type === "chat.message") {
            recordIncomingChatMessage({
              id: event.id,
              text: event.text,
              command: event.command,
              timestamp: event.timestamp,
            });
          }
          return;
        }

        if (event.kind === "job_step_changed") {
          setCurrentJobStep(event.step);
          return;
        }

        if (event.kind === "provider_text_delta") {
          appendLiveGeneratedText(event.job_id, event.sequence, event.delta);
          return;
        }

        if (event.kind === "provider_text_completed") {
          completeLiveGeneration(event.job_id, event.text, event.operation);
          return;
        }

        if (event.kind === "provider_text_failed") {
          failLiveGeneration(event.job_id, event.message);
          return;
        }

        if (event.kind === "events_missed") {
          // ARCH-09：丢帧提示由 websocket 连接层处理（断开重连 → 服务端全量重放），
          // 应用层安全忽略，避免落入兜底分支误触 setRiskState。
          return;
        }

        setRiskState(event.score, event.action);
      },
      {
        // BIZ-11：重连状态机统一由 connectJobEvents 上报并写入 sessionStore，
        // 保持连接生命周期可观测（重连中、已连接等）。
        onStatus: setWebsocketStatus,
        // ARCH-09：events_missed 重连前清空流式缓冲并保持 jobId，让服务端全量
        // 重放从 sequence 1 重建正文；否则重放帧 sequence ≤ 已见最大值会被
        // appendLiveGeneratedText 全部去重，正文缺口永久残留。
        // 重放帧不带 chapter_id，resetLiveGeneration 的章节过滤保持 null 以放行。
        onEventsMissed: () => {
          const state = useSessionStore.getState();
          if (state.liveGenerationStatus === "streaming" && currentTaskId) {
            resetLiveGeneration(currentTaskId);
          }
        },
      },
    );
    setV2FrameSender(connection.sendFrame);

    return () => {
      setV2FrameSender(null);
      connection.disconnect();
    };
  }, [
    appendLiveGeneratedText,
    completeLiveGeneration,
    currentTaskId,
    failLiveGeneration,
    interruptLiveGeneration,
    pushToast,
    recordIncomingChatMessage,
    recordInterventionNotification,
    recordRevisionHunk,
    resetLiveGeneration,
    recordStreamAnnotation,
    setAgentStatuses,
    setCurrentJobStep,
    setRiskState,
    setV2FrameSender,
    setWebsocketStatus,
  ]);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  return (
    <WorkbenchRoot>
      <PageErrorBoundary>
        <Suspense fallback={<PageFallback />}>
          <Editor />
        </Suspense>
      </PageErrorBoundary>
    </WorkbenchRoot>
  );
}
