import { useEffect, useState } from "react";
import {
  ArrowRight,
  FilePenLine,
  RotateCcw,
  Save,
  SendHorizonal,
  XCircle,
} from "lucide-react";

import { ChapterPromisePanel } from "../components/ChapterPromisePanel";
import { SceneBoard } from "../components/SceneBoard";
import { TaskStatusBar } from "../components/TaskStatusBar";
import {
  cancelJob,
  getSceneDraft,
  recoverDraftConflict,
  retryJob,
  saveSceneDraft,
  startGeneratePreview,
  startWriteChapter,
} from "../api/client";
import { formatSaveState, formatStatus, useI18n, type TranslationKey } from "../i18n";
import { editorScenes, useEditorStore } from "../stores/editorStore";
import { useSessionStore } from "../stores/sessionStore";

type LocalizedMessage = {
  key: TranslationKey;
};

export function Editor() {
  const { language, t } = useI18n();
  const currentChapterKey = useEditorStore((state) => state.currentChapterKey);
  const currentSceneId = useEditorStore((state) => state.currentSceneId);
  const currentSceneTitleKey = useEditorStore((state) => state.currentSceneTitleKey);
  const draft = useEditorStore((state) => state.draft);
  const saveState = useEditorStore((state) => state.saveState);
  const setDraft = useEditorStore((state) => state.setDraft);
  const setCurrentScene = useEditorStore((state) => state.setCurrentScene);
  const markSaved = useEditorStore((state) => state.markSaved);
  const currentNovelId = useSessionStore((state) => state.currentNovelId);
  const currentTaskId = useSessionStore((state) => state.currentTaskId);
  const liveGeneratedText = useSessionStore((state) => state.liveGeneratedText);
  const liveGenerationStatus = useSessionStore((state) => state.liveGenerationStatus);
  const liveGenerationError = useSessionStore((state) => state.liveGenerationError);
  const setCurrentPage = useSessionStore((state) => state.setCurrentPage);
  const setCurrentTaskId = useSessionStore((state) => state.setCurrentTaskId);
  const setJobCounts = useSessionStore((state) => state.setJobCounts);
  const setCurrentJobStep = useSessionStore((state) => state.setCurrentJobStep);
  const resetLiveGeneration = useSessionStore((state) => state.resetLiveGeneration);
  const setRiskState = useSessionStore((state) => state.setRiskState);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const [submitRecoveryHint, setSubmitRecoveryHint] = useState<string | null>(null);
  const [draftConflict, setDraftConflict] = useState<LocalizedMessage | null>(null);
  const [draftRecoveryMessage, setDraftRecoveryMessage] = useState<string | null>(null);
  const [jobRecoveryMessage, setJobRecoveryMessage] = useState<string | null>(null);
  const [actionMessage, setActionMessage] = useState<string | null>(null);
  const [draftRevision, setDraftRevision] = useState<number | null>(null);
  const [isSubmitting, setIsSubmitting] = useState(false);
  const [isGeneratingPreview, setIsGeneratingPreview] = useState(false);
  const currentChapter = t(currentChapterKey);
  const currentScene = t(currentSceneTitleKey);

  useEffect(() => {
    let active = true;

    async function loadDraft() {
      if (!currentNovelId) {
        return;
      }

      try {
        const loaded = await getSceneDraft(currentNovelId, currentSceneId);

        if (active) {
          setDraftRevision(loaded?.revision ?? null);

          if (useEditorStore.getState().saveState !== "dirty") {
            setDraft(loaded?.draft_text ?? "");
            markSaved();
          }
        }
      } catch {
        if (active) {
          setDraftRevision(null);
        }
      }
    }

    void loadDraft();

    return () => {
      active = false;
    };
  }, [currentNovelId, currentSceneId, markSaved, setDraft]);

  useEffect(() => {
    if (!currentNovelId || saveState !== "dirty") {
      return undefined;
    }

    const timeout = window.setTimeout(() => {
      void (async () => {
        try {
          const saved = await saveSceneDraft(currentNovelId, currentSceneId, {
            base_revision: draftRevision,
            draft_text: draft,
          });

          setDraftConflict(null);
          setDraftRevision(saved.revision);
          markSaved();
        } catch (error) {
          setDraftConflict(
            error instanceof Error && error.message.includes("409")
              ? { key: "editor.draftChangedElsewhere" }
              : { key: "editor.autosaveUnavailable" },
          );
        }
      })();
    }, 800);

    return () => window.clearTimeout(timeout);
  }, [currentNovelId, currentSceneId, draft, draftRevision, markSaved, saveState]);

  async function handleSubmit() {
    if (!currentNovelId) {
      setSubmitError(t("editor.selectNovelFirst"));
      return;
    }

    setSubmitError(null);
    setSubmitRecoveryHint(null);
    setIsSubmitting(true);

    try {
      const idempotencyKey = globalThis.crypto?.randomUUID?.() ?? `${currentSceneId}-${Date.now()}`;
      const result = await startWriteChapter({
        idempotency_key: idempotencyKey,
        novel_id: currentNovelId,
        scene_drafts: [
          {
            scene_id: currentSceneId,
            text: draft,
          },
        ],
      });
      setJobCounts(result.accepted_scene_count, result.blocked_scene_count);
      setCurrentJobStep("write_chapter_accepted");
      setRiskState(0, null);
      setCurrentTaskId(result.job_id);
    } catch (error) {
      const message = error instanceof Error ? error.message : "";
      setSubmitError(
        message
          ? t("editor.startJobUnavailableWithMessage", { message })
          : t("editor.startJobUnavailable"),
      );
      setSubmitRecoveryHint(t(recoveryHintKeyForSubmitError(message)));
    } finally {
      setIsSubmitting(false);
    }
  }

  async function handleGeneratePreview() {
    if (!currentNovelId) {
      setSubmitError(t("editor.selectNovelFirst"));
      return;
    }

    setSubmitError(null);
    setSubmitRecoveryHint(null);
    setIsGeneratingPreview(true);

    try {
      const result = await startGeneratePreview({
        prompt: draft.trim() || `${currentChapter} ${currentScene}`,
        operation: "draft_chapter",
        novel_id: currentNovelId,
      });
      resetLiveGeneration(result.job_id);
      setCurrentTaskId(result.job_id);
      setCurrentJobStep("provider_generation_started");
    } catch (error) {
      const message = error instanceof Error ? error.message : "";
      setSubmitError(
        message
          ? t("editor.startJobUnavailableWithMessage", { message })
          : t("editor.startJobUnavailable"),
      );
      setSubmitRecoveryHint(t(recoveryHintKeyForSubmitError(message)));
    } finally {
      setIsGeneratingPreview(false);
    }
  }

  async function handleReloadScene() {
    if (!currentNovelId) {
      return;
    }

    const loaded = await getSceneDraft(currentNovelId, currentSceneId);
    setDraft(loaded?.draft_text ?? "");
    setDraftRevision(loaded?.revision ?? null);
    setDraftConflict(null);
    setDraftRecoveryMessage(null);
    markSaved();
  }

  async function handleKeepLocalCopy() {
    const recovery = await recoverDraftConflict();
    setDraftRecoveryMessage(recovery.message);
  }

  async function handleCancelJob() {
    if (!currentTaskId) {
      setJobRecoveryMessage(t("editor.noActiveJobCancel"));
      return;
    }

    try {
      const job = await cancelJob(currentTaskId);
      setCurrentJobStep(job.progress_step);
      setJobRecoveryMessage(t("editor.jobStatus", { status: formatStatus(language, job.status) }));
    } catch (error) {
      setJobRecoveryMessage(
        error instanceof Error
          ? t("editor.cancelFailedWithMessage", { message: error.message })
          : t("editor.cancelFailed"),
      );
    }
  }

  async function handleRetryJob() {
    if (!currentTaskId) {
      setJobRecoveryMessage(t("editor.noActiveJobRetry"));
      return;
    }

    try {
      const job = await retryJob(currentTaskId);
      setCurrentTaskId(job.queue_job_id);
      setCurrentJobStep(job.progress_step);
      setJobRecoveryMessage(t("editor.jobStatus", { status: formatStatus(language, job.status) }));
    } catch (error) {
      setJobRecoveryMessage(
        error instanceof Error
          ? t("editor.retryFailedWithMessage", { message: error.message })
          : t("editor.retryFailed"),
      );
    }
  }

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-6 px-4 py-6 sm:px-6 lg:px-8 lg:py-8">
      <TaskStatusBar />

      <section className="flex flex-col gap-4 border-b border-border pb-6 lg:flex-row lg:items-end lg:justify-between">
        <div className="min-w-0">
          <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
            <FilePenLine aria-hidden="true" className="h-4 w-4" />
            {t("editor.kicker")}
          </div>
          <h1 className="mt-2 text-3xl font-semibold leading-tight sm:text-4xl">
            {t("editor.title")}
          </h1>
          <p className="mt-3 max-w-2xl text-base leading-7 text-muted-foreground">
            {currentChapter} {t("editor.description")}
          </p>
        </div>
        <div className="flex flex-wrap gap-3">
          <button
            type="button"
            disabled={!currentNovelId}
            onClick={() => {
              markSaved();
              setActionMessage(t("editor.markSavedFeedback"));
            }}
            className="focus-ring inline-flex h-11 items-center justify-center gap-2 rounded-md border border-border bg-surface px-4 text-sm font-semibold transition hover:bg-surface-raised disabled:cursor-not-allowed disabled:opacity-60"
          >
            <Save aria-hidden="true" className="h-4 w-4" />
            {t("editor.markSaved")}
          </button>
          <button
            type="button"
            onClick={handleSubmit}
            disabled={isSubmitting || !currentNovelId}
            className="focus-ring inline-flex h-11 items-center justify-center gap-2 rounded-md bg-accent px-4 text-sm font-semibold text-accent-foreground transition hover:opacity-95 disabled:cursor-not-allowed disabled:opacity-60"
          >
            <SendHorizonal aria-hidden="true" className="h-4 w-4" />
            {isSubmitting ? t("editor.submitting") : t("editor.submitChapter")}
          </button>
          <button
            type="button"
            onClick={handleGeneratePreview}
            disabled={isGeneratingPreview || !currentNovelId}
            className="focus-ring inline-flex h-11 items-center justify-center gap-2 rounded-md border border-border bg-surface px-4 text-sm font-semibold transition hover:bg-surface-raised disabled:cursor-not-allowed disabled:opacity-60"
          >
            <FilePenLine aria-hidden="true" className="h-4 w-4" />
            {isGeneratingPreview ? t("editor.generatingPreview") : t("editor.generatePreview")}
          </button>
          <button
            type="button"
            onClick={() => setCurrentPage("review")}
            className="focus-ring inline-flex h-11 items-center justify-center gap-2 rounded-md border border-border bg-surface px-4 text-sm font-semibold transition hover:bg-surface-raised"
          >
            {t("nav.review")}
            <ArrowRight aria-hidden="true" className="h-4 w-4" />
          </button>
        </div>
      </section>

      {!currentNovelId ? (
        <div className="rounded-md border border-border bg-surface-raised p-4 text-sm font-semibold text-muted-foreground">
          {t("empty.selectNovel")}
        </div>
      ) : null}

      {actionMessage ? (
        <div className="rounded-md border border-pass/30 bg-pass/10 p-4 text-sm font-semibold text-pass">
          {actionMessage}
        </div>
      ) : null}

      {submitError ? (
        <div
          role="alert"
          className="rounded-md border border-blocker/30 bg-blocker/10 p-4 text-sm font-semibold text-blocker"
        >
          <p>{submitError}</p>
          {submitRecoveryHint ? <p className="mt-3">{submitRecoveryHint}</p> : null}
        </div>
      ) : null}

      {draftConflict ? (
        <div
          role="alert"
          className="rounded-md border border-blocker/30 bg-blocker/10 p-4 text-sm font-semibold text-blocker"
        >
          <p>{t(draftConflict.key)}</p>
          {draftRecoveryMessage ? <p className="mt-3">{draftRecoveryMessage}</p> : null}
        </div>
      ) : null}

      {currentNovelId ? (
      <section className="workbench-panel rounded-lg p-5 sm:p-6" aria-labelledby="recovery-controls-title">
        <div className="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
          <div>
            <p className="text-sm font-medium text-muted-foreground">
              {t("editor.recoveryControls")}
            </p>
            <h2 id="recovery-controls-title" className="mt-2 text-xl font-semibold">
              {t("editor.jobDraftRecovery")}
            </h2>
          </div>
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              onClick={handleCancelJob}
              className="focus-ring inline-flex h-10 items-center justify-center gap-2 rounded-md border border-border px-3 text-sm font-semibold"
            >
              <XCircle aria-hidden="true" className="h-4 w-4" />
              {t("editor.cancelJob")}
            </button>
            <button
              type="button"
              onClick={handleRetryJob}
              className="focus-ring inline-flex h-10 items-center justify-center gap-2 rounded-md border border-border px-3 text-sm font-semibold"
            >
              <RotateCcw aria-hidden="true" className="h-4 w-4" />
              {t("editor.retryJob")}
            </button>
            <button
              type="button"
              onClick={handleReloadScene}
              disabled={!currentNovelId}
              className="focus-ring inline-flex h-10 items-center justify-center gap-2 rounded-md border border-border px-3 text-sm font-semibold disabled:cursor-not-allowed disabled:opacity-50"
            >
              <RotateCcw aria-hidden="true" className="h-4 w-4" />
              {t("editor.reloadScene")}
            </button>
            <button
              type="button"
              onClick={handleKeepLocalCopy}
              className="focus-ring inline-flex h-10 items-center justify-center rounded-md border border-border px-3 text-sm font-semibold"
            >
              {t("editor.keepLocalCopy")}
            </button>
          </div>
        </div>
        {jobRecoveryMessage ? (
          <p className="mt-3 text-sm font-semibold text-risk">{jobRecoveryMessage}</p>
        ) : null}
      </section>
      ) : null}

      {currentNovelId ? (
      <section className="grid gap-4 lg:grid-cols-[minmax(0,1.45fr)_minmax(320px,0.75fr)]">
        <div className="workbench-panel rounded-lg p-5 sm:p-6">
          <div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
            <div>
              <p className="text-sm font-medium text-muted-foreground">{currentChapter}</p>
              <h2 className="mt-2 text-xl font-semibold">{currentScene}</h2>
            </div>
            <span className="rounded-full border border-border bg-surface-raised px-3 py-1 text-xs font-semibold text-muted-foreground">
              {formatSaveState(language, saveState)}
            </span>
          </div>
          <label htmlFor="scene-draft" className="mt-5 block text-sm font-semibold">
            {t("editor.sceneDraft")}
          </label>
          <textarea
            id="scene-draft"
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
            className="focus-ring mt-3 min-h-80 w-full resize-y rounded-md border border-border bg-background p-4 text-base leading-7 text-foreground"
          />
          <div className="mt-5 rounded-md border border-border bg-surface-raised p-4">
            <div className="flex items-center justify-between gap-3">
              <h3 className="text-sm font-semibold">{t("editor.livePreview")}</h3>
              <span className="text-xs font-semibold text-muted-foreground">
                {liveGenerationStatus}
              </span>
            </div>
            <div className="mt-3 max-h-72 overflow-auto whitespace-pre-wrap rounded-md border border-border bg-background p-3 text-sm leading-6">
              {liveGeneratedText || t("editor.livePreviewEmpty")}
            </div>
            {liveGenerationError ? (
              <p className="mt-3 text-sm font-semibold text-blocker">{liveGenerationError}</p>
            ) : null}
          </div>
        </div>

        <div className="flex flex-col gap-4">
          <ChapterPromisePanel />
          <div className="workbench-panel rounded-lg p-5">
            <h2 className="text-lg font-semibold">{t("editor.sceneList")}</h2>
            <div className="mt-4 grid gap-2">
              {editorScenes.map((scene) => (
                <button
                  key={scene.id}
                  type="button"
                  onClick={() => setCurrentScene(scene.id)}
                  className="focus-ring min-h-11 rounded-md border border-border bg-surface-raised px-3 text-left text-sm font-semibold transition hover:border-accent"
                >
                  {t(scene.titleKey)}
                </button>
              ))}
            </div>
          </div>
        </div>
      </section>
      ) : null}

      {currentNovelId ? (
        <SceneBoard
          scenes={editorScenes.map(({ id, titleKey, status, summaryKey }) => ({
            id,
            titleKey,
            status,
            summaryKey,
          }))}
          selectedScene={currentSceneId}
          onSelectScene={setCurrentScene}
        />
      ) : null}
    </div>
  );
}

function recoveryHintKeyForSubmitError(message: string): TranslationKey {
  const normalized = message.toLowerCase();

  if (normalized.includes("timeout") || normalized.includes("timed out")) {
    return "editor.providerTimedOutHint";
  }

  if (
    normalized.includes("non-json") ||
    normalized.includes("non json") ||
    normalized.includes("malformed") ||
    normalized.includes("json")
  ) {
    return "editor.nonJsonHint";
  }

  return "editor.submitRecoveryHint";
}
