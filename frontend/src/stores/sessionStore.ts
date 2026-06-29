import { create } from "zustand";

export type WorkbenchPage = "dashboard" | "plot-lines" | "editor" | "review" | "settings";
export type WebsocketStatus = "idle" | "connecting" | "connected" | "reconnecting" | "closed";
export type Language = "en" | "zh";

export const SESSION_STORAGE_KEY = "novelforge.session.v1";

type PersistedSessionState = {
  version: 1;
  currentNovelId: string | null;
  currentNovelName: string;
  currentPage: WorkbenchPage;
  language: Language;
};

type SessionState = {
  currentNovelId: string | null;
  currentNovelName: string;
  currentPage: WorkbenchPage;
  currentTaskId: string | null;
  language: Language;
  websocketStatus: WebsocketStatus;
  acceptedSceneCount: number;
  blockedSceneCount: number;
  currentJobStep: string | null;
  liveGenerationJobId: string | null;
  liveGeneratedText: string;
  liveGenerationSequence: number;
  liveGenerationStatus: "idle" | "streaming" | "completed" | "failed";
  liveGenerationError: string | null;
  riskScore: number;
  riskAction: string | null;
  setCurrentNovel: (novelId: string | null, novelName: string) => void;
  setCurrentPage: (page: WorkbenchPage) => void;
  setLanguage: (language: Language) => void;
  setCurrentTaskId: (taskId: string | null) => void;
  setWebsocketStatus: (status: WebsocketStatus) => void;
  setJobCounts: (acceptedSceneCount: number, blockedSceneCount: number) => void;
  setCurrentJobStep: (step: string | null) => void;
  resetLiveGeneration: (jobId: string | null) => void;
  appendLiveGeneratedText: (jobId: string, sequence: number, delta: string) => void;
  completeLiveGeneration: (jobId: string, text: string) => void;
  failLiveGeneration: (jobId: string, message: string) => void;
  setRiskState: (score: number, action: string | null) => void;
};

function isWorkbenchPage(value: unknown): value is WorkbenchPage {
  return (
    value === "dashboard" ||
    value === "plot-lines" ||
    value === "editor" ||
    value === "review" ||
    value === "settings"
  );
}

function isLanguage(value: unknown): value is Language {
  return value === "en" || value === "zh";
}

function loadPersistedSession(): PersistedSessionState {
  const fallback: PersistedSessionState = {
    version: 1,
    currentNovelId: null,
    currentNovelName: "Ember Ascendant",
    currentPage: "dashboard",
    language: "zh",
  };

  if (typeof localStorage === "undefined") {
    return fallback;
  }

  try {
    const raw = localStorage.getItem(SESSION_STORAGE_KEY);

    if (!raw) {
      return fallback;
    }

    const parsed = JSON.parse(raw) as Partial<PersistedSessionState>;

    if (parsed.version !== 1) {
      return fallback;
    }

    return {
      version: 1,
      currentNovelId:
        typeof parsed.currentNovelId === "string" || parsed.currentNovelId === null
          ? parsed.currentNovelId
          : fallback.currentNovelId,
      currentNovelName:
        typeof parsed.currentNovelName === "string" && parsed.currentNovelName.trim()
          ? parsed.currentNovelName
          : fallback.currentNovelName,
      currentPage: isWorkbenchPage(parsed.currentPage)
        ? parsed.currentPage
        : fallback.currentPage,
      language: isLanguage(parsed.language) ? parsed.language : fallback.language,
    };
  } catch {
    return fallback;
  }
}

function persistSession(state: Pick<SessionState, "currentNovelId" | "currentNovelName" | "currentPage" | "language">) {
  if (typeof localStorage === "undefined") {
    return;
  }

  const persisted: PersistedSessionState = {
    version: 1,
    currentNovelId: state.currentNovelId,
    currentNovelName: state.currentNovelName,
    currentPage: state.currentPage,
    language: state.language,
  };

  localStorage.setItem(SESSION_STORAGE_KEY, JSON.stringify(persisted));
}

const persistedSession = loadPersistedSession();

export const useSessionStore = create<SessionState>((set) => ({
  currentNovelId: persistedSession.currentNovelId,
  currentNovelName: persistedSession.currentNovelName,
  currentPage: persistedSession.currentPage,
  language: persistedSession.language,
  currentTaskId: null,
  websocketStatus: "idle",
  acceptedSceneCount: 0,
  blockedSceneCount: 0,
  currentJobStep: null,
  liveGenerationJobId: null,
  liveGeneratedText: "",
  liveGenerationSequence: 0,
  liveGenerationStatus: "idle",
  liveGenerationError: null,
  riskScore: 0,
  riskAction: null,
  setCurrentNovel: (currentNovelId, currentNovelName) =>
    set((state) => {
      const next = { ...state, currentNovelId, currentNovelName };
      persistSession(next);
      return { currentNovelId, currentNovelName };
    }),
  setCurrentPage: (currentPage) =>
    set((state) => {
      const next = { ...state, currentPage };
      persistSession(next);
      return { currentPage };
    }),
  setLanguage: (language) =>
    set((state) => {
      const next = { ...state, language };
      persistSession(next);
      return { language };
    }),
  setCurrentTaskId: (currentTaskId) => set({ currentTaskId }),
  setWebsocketStatus: (websocketStatus) => set({ websocketStatus }),
  setJobCounts: (acceptedSceneCount, blockedSceneCount) =>
    set({ acceptedSceneCount, blockedSceneCount }),
  setCurrentJobStep: (currentJobStep) => set({ currentJobStep }),
  resetLiveGeneration: (jobId) =>
    set({
      liveGenerationJobId: jobId,
      liveGeneratedText: "",
      liveGenerationSequence: 0,
      liveGenerationStatus: jobId ? "streaming" : "idle",
      liveGenerationError: null,
    }),
  appendLiveGeneratedText: (jobId, sequence, delta) =>
    set((state) => {
      if (state.liveGenerationJobId && state.liveGenerationJobId !== jobId) {
        return {};
      }
      if (sequence <= state.liveGenerationSequence) {
        return {};
      }
      return {
        liveGenerationJobId: jobId,
        liveGeneratedText: `${state.liveGeneratedText}${delta}`,
        liveGenerationSequence: sequence,
        liveGenerationStatus: "streaming",
      };
    }),
  completeLiveGeneration: (jobId, text) =>
    set((state) => {
      if (state.liveGenerationJobId && state.liveGenerationJobId !== jobId) {
        return {};
      }
      return {
        liveGenerationJobId: jobId,
        liveGeneratedText: text || state.liveGeneratedText,
        liveGenerationStatus: "completed",
      };
    }),
  failLiveGeneration: (jobId, message) =>
    set((state) => {
      if (state.liveGenerationJobId && state.liveGenerationJobId !== jobId) {
        return {};
      }
      return {
        liveGenerationJobId: jobId,
        liveGenerationStatus: "failed",
        liveGenerationError: message,
      };
    }),
  setRiskState: (riskScore, riskAction) => set({ riskScore, riskAction }),
}));
