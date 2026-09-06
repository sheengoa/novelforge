import { create } from "zustand";

import type { V2Frame } from "../api/websocket";

export type WorkbenchPage =
  | "dashboard"
  | "projects"
  | "publish"
  | "plot-lines"
  | "world-bible"
  | "character-change-detail"
  | "master-outline-branch-detail"
  | "editor"
  | "review"
  | "settings";
export type WebsocketStatus = "idle" | "connecting" | "connected" | "reconnecting" | "closed";
export type Language = "en" | "zh";
export type Theme = "light" | "dark";
export type LiveGenerationStatus = "idle" | "streaming" | "completed" | "failed" | "interrupted";
export type LiveGenerationInterruption = {
  reason: string;
  position: number;
};

export type RealtimeRevisionHunk = {
  chapterId: string;
  hunkId: string;
  before: string;
  after: string;
  status: string;
  action: string | null;
};

export type RealtimeAgentStatus = {
  kind: string;
  status: string;
};

export type RealtimeStreamAnnotation = {
  id: string;
  start: number;
  end: number;
  severity: "fatal" | "important" | "world_rule" | "suggestion";
  agent: string;
  message: string;
  suggestion?: string;
};

export type ToastTone = "success" | "warning" | "error";

export type ToastNotification = {
  id: string;
  tone: ToastTone;
  message: string;
};

export type CharacterChangeDetailContext = {
  interventionId: string | null;
  description: string;
};

export type MasterOutlineBranchDetailContext = {
  id: string;
  label: string;
  status: string;
  parent_label?: string;
  diff_summary?: string;
  conflict_count?: number;
  diff_items?: Array<{
    kind: string;
    label: string;
    before: string;
    after: string;
  }>;
};

export const SESSION_STORAGE_KEY = "novelforge.session.v1";

type PersistedSessionState = {
  version: 1;
  currentNovelId: string | null;
  currentNovelName: string;
  currentPage: WorkbenchPage;
  language: Language;
  theme: Theme;
};

type SessionState = {
  currentNovelId: string | null;
  currentNovelName: string;
  currentPage: WorkbenchPage;
  currentTaskId: string | null;
  language: Language;
  theme: Theme;
  websocketStatus: WebsocketStatus;
  acceptedSceneCount: number;
  blockedSceneCount: number;
  currentJobStep: string | null;
  liveGenerationJobId: string | null;
  liveGenerationOperation: string | null;
  liveGenerationChapterId: string | null;
  liveGeneratedText: string;
  liveGenerationSequence: number;
  liveGenerationStatus: LiveGenerationStatus;
  liveGenerationError: string | null;
  liveGenerationInterruption: LiveGenerationInterruption | null;
  streamAnnotations: RealtimeStreamAnnotation[];
  revisionHunks: RealtimeRevisionHunk[];
  agentStatuses: RealtimeAgentStatus[];
  v2FrameSender: ((frame: V2Frame) => boolean) | null;
  toasts: ToastNotification[];
  characterChangeDetailContext: CharacterChangeDetailContext | null;
  masterOutlineBranchDetailContext: MasterOutlineBranchDetailContext | null;
  interventionNotificationVersion: number;
  riskScore: number;
  riskAction: string | null;
  incomingChatMessage: {
    id: string;
    text: string;
    command: string | null;
    timestamp: string;
  } | null;
  setCurrentNovel: (novelId: string | null, novelName: string) => void;
  setCurrentPage: (page: WorkbenchPage) => void;
  setLanguage: (language: Language) => void;
  setTheme: (theme: Theme) => void;
  setCurrentTaskId: (taskId: string | null) => void;
  setWebsocketStatus: (status: WebsocketStatus) => void;
  setJobCounts: (acceptedSceneCount: number, blockedSceneCount: number) => void;
  setCurrentJobStep: (step: string | null) => void;
  resetLiveGeneration: (jobId: string | null, chapterId?: string | null) => void;
  appendLiveGeneratedText: (
    jobId: string,
    sequence: number,
    delta: string,
    chapterId?: string | null,
  ) => void;
  completeLiveGeneration: (
    jobId: string,
    text: string,
    operation?: string | null,
    chapterId?: string | null,
  ) => void;
  failLiveGeneration: (jobId: string, message: string) => void;
  interruptLiveGeneration: (
    jobId: string,
    reason: string,
    position: number,
    chapterId?: string | null,
  ) => void;
  recordStreamAnnotation: (annotation: RealtimeStreamAnnotation) => void;
  recordRevisionHunk: (hunk: RealtimeRevisionHunk) => void;
  setAgentStatuses: (agents: RealtimeAgentStatus[]) => void;
  setV2FrameSender: (sender: ((frame: V2Frame) => boolean) | null) => void;
  sendV2Frame: (frame: V2Frame) => boolean;
  pushToast: (toast: Omit<ToastNotification, "id">) => string;
  dismissToast: (toastId: string) => void;
  openCharacterChangeDetail: (context: CharacterChangeDetailContext) => void;
  openMasterOutlineBranchDetail: (context: MasterOutlineBranchDetailContext) => void;
  recordInterventionNotification: () => void;
  setRiskState: (score: number, action: string | null) => void;
  recordIncomingChatMessage: (message: {
    id: string;
    text: string;
    command: string | null;
    timestamp: string;
  }) => void;
  clearIncomingChatMessage: () => void;
};

function isWorkbenchPage(value: unknown): value is WorkbenchPage {
  return (
    value === "dashboard" ||
    value === "projects" ||
    value === "publish" ||
    value === "plot-lines" ||
    value === "world-bible" ||
    value === "character-change-detail" ||
    value === "master-outline-branch-detail" ||
    value === "editor" ||
    value === "review" ||
    value === "settings"
  );
}

function isLanguage(value: unknown): value is Language {
  return value === "en" || value === "zh";
}

function isTheme(value: unknown): value is Theme {
  return value === "light" || value === "dark";
}

function loadPersistedSession(): PersistedSessionState {
  const fallback: PersistedSessionState = {
    version: 1,
    currentNovelId: null,
    currentNovelName: "",
    currentPage: "dashboard",
    language: "zh",
    theme: "light",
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
      theme: isTheme(parsed.theme) ? parsed.theme : fallback.theme,
    };
  } catch {
    return fallback;
  }
}

function persistSession(state: Pick<SessionState, "currentNovelId" | "currentNovelName" | "currentPage" | "language" | "theme">) {
  if (typeof localStorage === "undefined") {
    return;
  }

  const persisted: PersistedSessionState = {
    version: 1,
    currentNovelId: state.currentNovelId,
    currentNovelName: state.currentNovelName,
    currentPage: state.currentPage,
    language: state.language,
    theme: state.theme,
  };

  localStorage.setItem(SESSION_STORAGE_KEY, JSON.stringify(persisted));
}

const persistedSession = loadPersistedSession();
let nextToastId = 1;

function isTerminalLiveGenerationStatus(status: LiveGenerationStatus): boolean {
  return status === "completed" || status === "failed" || status === "interrupted";
}

export const useSessionStore = create<SessionState>((set, get) => ({
  currentNovelId: persistedSession.currentNovelId,
  currentNovelName: persistedSession.currentNovelName,
  currentPage: persistedSession.currentPage,
  language: persistedSession.language,
  theme: persistedSession.theme,
  currentTaskId: null,
  websocketStatus: "idle",
  acceptedSceneCount: 0,
  blockedSceneCount: 0,
  currentJobStep: null,
  liveGenerationJobId: null,
  liveGenerationOperation: null,
  liveGenerationChapterId: null,
  liveGeneratedText: "",
  liveGenerationSequence: 0,
  liveGenerationStatus: "idle",
  liveGenerationError: null,
  liveGenerationInterruption: null,
  streamAnnotations: [],
  revisionHunks: [],
  agentStatuses: [],
  v2FrameSender: null,
  toasts: [],
  characterChangeDetailContext: null,
  masterOutlineBranchDetailContext: null,
  interventionNotificationVersion: 0,
  riskScore: 0,
  riskAction: null,
  incomingChatMessage: null,
  setCurrentNovel: (currentNovelId, currentNovelName) =>
    set((state) => {
      if (state.currentNovelId === currentNovelId) {
        // 同一项目内的重复调用（路由导航、切语言）不得中断进行中的流式生成。
        if (state.currentNovelName === currentNovelName) {
          return {};
        }
        const renamed = { ...state, currentNovelName };
        persistSession(renamed);
        return { currentNovelName };
      }
      // 切换项目时清空上一本书的实时状态，防止旧正文与消息串入新项目视图。
      const next = { ...state, currentNovelId, currentNovelName };
      persistSession(next);
      return {
        currentNovelId,
        currentNovelName,
        currentTaskId: null,
        currentJobStep: null,
        agentStatuses: [],
        revisionHunks: [],
        incomingChatMessage: null,
        riskScore: 0,
        riskAction: null,
        liveGenerationChapterId: null,
        liveGenerationJobId: null,
        liveGeneratedText: "",
        liveGenerationSequence: 0,
        liveGenerationStatus: "idle" as const,
        liveGenerationError: null,
        liveGenerationInterruption: null,
        streamAnnotations: [],
      };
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
  setTheme: (theme) =>
    set((state) => {
      const next = { ...state, theme };
      persistSession(next);
      return { theme };
    }),
  setCurrentTaskId: (currentTaskId) => set({ currentTaskId }),
  setWebsocketStatus: (websocketStatus) => set({ websocketStatus }),
  setJobCounts: (acceptedSceneCount, blockedSceneCount) =>
    set({ acceptedSceneCount, blockedSceneCount }),
  setCurrentJobStep: (currentJobStep) => set({ currentJobStep }),
  resetLiveGeneration: (jobId, chapterId = null) =>
    set({
      liveGenerationJobId: jobId,
      liveGenerationOperation: null,
      liveGenerationChapterId: chapterId,
      liveGeneratedText: "",
      liveGenerationSequence: 0,
      liveGenerationStatus: jobId ? "streaming" : "idle",
      liveGenerationError: null,
      liveGenerationInterruption: null,
      streamAnnotations: [],
    }),
  appendLiveGeneratedText: (jobId, sequence, delta, chapterId = null) =>
    set((state) => {
      // 帧携带章节 id 时只接受当前查看章节的流式 token，旧章节任务不得写入。
      if (chapterId && state.liveGenerationChapterId && state.liveGenerationChapterId !== chapterId) {
        return {};
      }
      if (state.liveGenerationJobId && state.liveGenerationJobId !== jobId) {
        return {};
      }
      if (isTerminalLiveGenerationStatus(state.liveGenerationStatus)) {
        return {};
      }
      if (sequence <= state.liveGenerationSequence) {
        return {};
      }
      return {
        liveGenerationJobId: jobId,
        liveGenerationOperation: state.liveGenerationOperation,
        liveGenerationChapterId: chapterId ?? state.liveGenerationChapterId,
        liveGeneratedText: `${state.liveGeneratedText}${delta}`,
        liveGenerationSequence: sequence,
        liveGenerationStatus: "streaming",
        liveGenerationInterruption: null,
      };
    }),
  completeLiveGeneration: (jobId, text, operation = null, chapterId = null) =>
    set((state) => {
      if (chapterId && state.liveGenerationChapterId && state.liveGenerationChapterId !== chapterId) {
        return {};
      }
      if (state.liveGenerationJobId && state.liveGenerationJobId !== jobId) {
        return {};
      }
      if (isTerminalLiveGenerationStatus(state.liveGenerationStatus)) {
        return {};
      }
      return {
        liveGenerationJobId: jobId,
        liveGenerationOperation: operation,
        liveGeneratedText: text || state.liveGeneratedText,
        liveGenerationStatus: "completed",
        liveGenerationInterruption: null,
      };
    }),
  failLiveGeneration: (jobId, message) =>
    set((state) => {
      if (state.liveGenerationJobId && state.liveGenerationJobId !== jobId) {
        return {};
      }
      if (isTerminalLiveGenerationStatus(state.liveGenerationStatus)) {
        return {};
      }
      return {
        liveGenerationJobId: jobId,
        liveGenerationOperation: state.liveGenerationOperation,
        liveGenerationStatus: "failed",
        liveGenerationError: message,
        liveGenerationInterruption: null,
      };
    }),
  interruptLiveGeneration: (jobId, reason, position, chapterId = null) =>
    set((state) => {
      if (chapterId && state.liveGenerationChapterId && state.liveGenerationChapterId !== chapterId) {
        return {};
      }
      if (state.liveGenerationJobId && state.liveGenerationJobId !== jobId) {
        return {};
      }
      return {
        liveGenerationJobId: jobId,
        liveGenerationOperation: state.liveGenerationOperation,
        liveGenerationStatus: "interrupted",
        liveGenerationInterruption: { reason, position },
      };
    }),
  recordStreamAnnotation: (annotation) =>
    set((state) => {
      const existingIndex = state.streamAnnotations.findIndex(
        (existing) => existing.id === annotation.id,
      );

      if (existingIndex === -1) {
        return { streamAnnotations: [...state.streamAnnotations, annotation] };
      }

      return {
        streamAnnotations: state.streamAnnotations.map((existing, index) =>
          index === existingIndex ? annotation : existing,
        ),
      };
    }),
  recordRevisionHunk: (hunk) =>
    set((state) => {
      const existingIndex = state.revisionHunks.findIndex(
        (existing) => existing.hunkId === hunk.hunkId,
      );

      if (existingIndex === -1) {
        return { revisionHunks: [...state.revisionHunks, hunk] };
      }

      return {
        revisionHunks: state.revisionHunks.map((existing, index) =>
          index === existingIndex ? hunk : existing,
        ),
      };
    }),
  setAgentStatuses: (agentStatuses) => set({ agentStatuses }),
  setV2FrameSender: (v2FrameSender) => set({ v2FrameSender }),
  sendV2Frame: (frame) => {
    const sender = get().v2FrameSender;
    return sender ? sender(frame) : false;
  },
  pushToast: (toast) => {
    const id = `toast-${nextToastId}`;
    nextToastId += 1;
    set((state) => ({
      toasts: [...state.toasts, { id, ...toast }],
    }));
    return id;
  },
  dismissToast: (toastId) =>
    set((state) => ({
      toasts: state.toasts.filter((toast) => toast.id !== toastId),
    })),
  openCharacterChangeDetail: (characterChangeDetailContext) =>
    set((state) => {
      const next = { ...state, currentPage: "character-change-detail" as const };
      persistSession(next);
      return {
        currentPage: "character-change-detail",
        characterChangeDetailContext,
      };
    }),
  openMasterOutlineBranchDetail: (masterOutlineBranchDetailContext) =>
    set((state) => {
      const next = { ...state, currentPage: "master-outline-branch-detail" as const };
      persistSession(next);
      return {
        currentPage: "master-outline-branch-detail",
        masterOutlineBranchDetailContext,
      };
    }),
  recordInterventionNotification: () =>
    set((state) => ({
      interventionNotificationVersion: state.interventionNotificationVersion + 1,
    })),
  setRiskState: (riskScore, riskAction) => set({ riskScore, riskAction }),
  recordIncomingChatMessage: (message) => set({ incomingChatMessage: message }),
  clearIncomingChatMessage: () => set({ incomingChatMessage: null }),
}));
