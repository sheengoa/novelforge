import { Suspense, lazy, useEffect, useRef } from "react";

import { connectJobEvents } from "../api/websocket";
import { useI18n } from "../i18n";
import { useSessionStore } from "../stores/sessionStore";
import type { RealtimeStreamAnnotation } from "../stores/sessionStore";
import { AppShell } from "./AppShell";
import { PageErrorBoundary } from "./PageErrorBoundary";

// PERF-11：页面级代码分割。十个页面全部改为 React.lazy 按需加载，
// 首屏只携带当前页面的代码；ErrorBoundary 仍按页隔离。
const Dashboard = lazy(() =>
  import("../pages/Dashboard").then((module) => ({ default: module.Dashboard })),
);
const Projects = lazy(() =>
  import("../pages/Projects").then((module) => ({ default: module.Projects })),
);
const Publish = lazy(() =>
  import("../pages/Publish").then((module) => ({ default: module.Publish })),
);
const PlotLines = lazy(() =>
  import("../pages/PlotLines").then((module) => ({ default: module.PlotLines })),
);
const WorldBible = lazy(() =>
  import("../pages/WorldBible").then((module) => ({
    default: module.WorldBible,
  })),
);
const CharacterChangeDetail = lazy(() =>
  import("../pages/CharacterChangeDetail").then((module) => ({
    default: module.CharacterChangeDetail,
  })),
);
const MasterOutlineBranchDetail = lazy(() =>
  import("../pages/MasterOutlineBranchDetail").then((module) => ({
    default: module.MasterOutlineBranchDetail,
  })),
);
const Editor = lazy(() =>
  import("../pages/Editor").then((module) => ({ default: module.Editor })),
);
const Review = lazy(() =>
  import("../pages/Review").then((module) => ({ default: module.Review })),
);
const Settings = lazy(() =>
  import("../pages/Settings").then((module) => ({ default: module.Settings })),
);

/** 懒加载页面时的骨架占位：与 AppShell 内容区等高的最小占位，避免布局跳动。 */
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
  const currentPage = useSessionStore((state) => state.currentPage);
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
        // BIZ-11：重连状态机统一由 connectJobEvents 上报，写入 sessionStore 后
        // TaskStatusBar 的 "reconnecting"（重连中）文案才会真实生效。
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

  const page = {
    dashboard: <Dashboard />,
    projects: <Projects />,
    publish: <Publish />,
    "plot-lines": <PlotLines />,
    "world-bible": <WorldBible />,
    "character-change-detail": <CharacterChangeDetail />,
    "master-outline-branch-detail": <MasterOutlineBranchDetail />,
    editor: <Editor />,
    review: <Review />,
    settings: <Settings />,
  }[currentPage];

  return (
    <AppShell>
      <PageErrorBoundary key={currentPage}>
        <Suspense fallback={<PageFallback />}>{page}</Suspense>
      </PageErrorBoundary>
    </AppShell>
  );
}
