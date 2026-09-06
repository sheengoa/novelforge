import { useEffect } from "react";

import { connectJobEvents } from "../api/websocket";
import { CharacterChangeDetail } from "../pages/CharacterChangeDetail";
import { Dashboard } from "../pages/Dashboard";
import { Editor } from "../pages/Editor";
import { MasterOutlineBranchDetail } from "../pages/MasterOutlineBranchDetail";
import { Projects } from "../pages/Projects";
import { PlotLines } from "../pages/PlotLines";
import { Publish } from "../pages/Publish";
import { Review } from "../pages/Review";
import { Settings } from "../pages/Settings";
import { WorldBible } from "../pages/WorldBible";
import { useSessionStore } from "../stores/sessionStore";
import type { RealtimeStreamAnnotation } from "../stores/sessionStore";
import { AppShell } from "./AppShell";
import { PageErrorBoundary } from "./PageErrorBoundary";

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
              message: "新的人工介入请求",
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
      <PageErrorBoundary key={currentPage}>{page}</PageErrorBoundary>
    </AppShell>
  );
}
