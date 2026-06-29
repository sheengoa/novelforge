import { useEffect } from "react";

import { connectJobEvents } from "../api/websocket";
import { AppShell } from "./AppShell";
import { Dashboard } from "../pages/Dashboard";
import { Editor } from "../pages/Editor";
import { PlotLines } from "../pages/PlotLines";
import { Review } from "../pages/Review";
import { Settings } from "../pages/Settings";
import { useSessionStore } from "../stores/sessionStore";

export function App() {
  const currentPage = useSessionStore((state) => state.currentPage);
  const currentTaskId = useSessionStore((state) => state.currentTaskId);
  const setWebsocketStatus = useSessionStore((state) => state.setWebsocketStatus);
  const setCurrentJobStep = useSessionStore((state) => state.setCurrentJobStep);
  const appendLiveGeneratedText = useSessionStore((state) => state.appendLiveGeneratedText);
  const completeLiveGeneration = useSessionStore((state) => state.completeLiveGeneration);
  const failLiveGeneration = useSessionStore((state) => state.failLiveGeneration);
  const setRiskState = useSessionStore((state) => state.setRiskState);

  useEffect(() => {
    if (!currentTaskId) {
      return undefined;
    }

    setWebsocketStatus("connecting");

    return connectJobEvents(
      currentTaskId,
      (event) => {
        if (event.kind === "job_step_changed") {
          setCurrentJobStep(event.step);
          return;
        }

        if (event.kind === "provider_text_delta") {
          appendLiveGeneratedText(event.job_id, event.sequence, event.delta);
          return;
        }

        if (event.kind === "provider_text_completed") {
          completeLiveGeneration(event.job_id, event.text);
          return;
        }

        if (event.kind === "provider_text_failed") {
          failLiveGeneration(event.job_id, event.message);
          return;
        }

        setRiskState(event.score, event.action);
      },
      {
        onOpen: () => setWebsocketStatus("connected"),
        onClose: () => setWebsocketStatus("closed"),
        onError: () => setWebsocketStatus("closed"),
      },
    );
  }, [
    appendLiveGeneratedText,
    completeLiveGeneration,
    currentTaskId,
    failLiveGeneration,
    setCurrentJobStep,
    setRiskState,
    setWebsocketStatus,
  ]);

  const page = {
    dashboard: <Dashboard />,
    "plot-lines": <PlotLines />,
    editor: <Editor />,
    review: <Review />,
    settings: <Settings />,
  }[currentPage];

  return (
    <AppShell>
      {page}
    </AppShell>
  );
}
