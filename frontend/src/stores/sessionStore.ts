import { create } from "zustand";

export type WorkbenchPage = "dashboard" | "plot-lines" | "editor" | "review" | "settings";
export type WebsocketStatus = "idle" | "connecting" | "connected" | "reconnecting" | "closed";

type SessionState = {
  currentNovelId: string;
  currentNovelName: string;
  currentPage: WorkbenchPage;
  currentTaskId: string | null;
  websocketStatus: WebsocketStatus;
  setCurrentPage: (page: WorkbenchPage) => void;
  setCurrentTaskId: (taskId: string | null) => void;
  setWebsocketStatus: (status: WebsocketStatus) => void;
};

export const useSessionStore = create<SessionState>((set) => ({
  currentNovelId: "novel-ember-ascendant",
  currentNovelName: "Ember Ascendant",
  currentPage: "dashboard",
  currentTaskId: "job-ch07-scene03",
  websocketStatus: "connected",
  setCurrentPage: (currentPage) => set({ currentPage }),
  setCurrentTaskId: (currentTaskId) => set({ currentTaskId }),
  setWebsocketStatus: (websocketStatus) => set({ websocketStatus }),
}));
