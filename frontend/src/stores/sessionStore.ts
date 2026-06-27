import { create } from "zustand";

export type WorkbenchPage = "dashboard" | "plot-lines" | "editor" | "review" | "settings";
export type WebsocketStatus = "idle" | "connecting" | "connected" | "reconnecting" | "closed";

type SessionState = {
  currentNovelId: string | null;
  currentNovelName: string;
  currentPage: WorkbenchPage;
  currentTaskId: string | null;
  websocketStatus: WebsocketStatus;
  acceptedSceneCount: number;
  blockedSceneCount: number;
  currentJobStep: string | null;
  riskScore: number;
  riskAction: string | null;
  setCurrentNovel: (novelId: string | null, novelName: string) => void;
  setCurrentPage: (page: WorkbenchPage) => void;
  setCurrentTaskId: (taskId: string | null) => void;
  setWebsocketStatus: (status: WebsocketStatus) => void;
  setJobCounts: (acceptedSceneCount: number, blockedSceneCount: number) => void;
  setCurrentJobStep: (step: string | null) => void;
  setRiskState: (score: number, action: string | null) => void;
};

export const useSessionStore = create<SessionState>((set) => ({
  currentNovelId: null,
  currentNovelName: "Ember Ascendant",
  currentPage: "dashboard",
  currentTaskId: null,
  websocketStatus: "idle",
  acceptedSceneCount: 0,
  blockedSceneCount: 0,
  currentJobStep: null,
  riskScore: 0,
  riskAction: null,
  setCurrentNovel: (currentNovelId, currentNovelName) => set({ currentNovelId, currentNovelName }),
  setCurrentPage: (currentPage) => set({ currentPage }),
  setCurrentTaskId: (currentTaskId) => set({ currentTaskId }),
  setWebsocketStatus: (websocketStatus) => set({ websocketStatus }),
  setJobCounts: (acceptedSceneCount, blockedSceneCount) =>
    set({ acceptedSceneCount, blockedSceneCount }),
  setCurrentJobStep: (currentJobStep) => set({ currentJobStep }),
  setRiskState: (riskScore, riskAction) => set({ riskScore, riskAction }),
}));
