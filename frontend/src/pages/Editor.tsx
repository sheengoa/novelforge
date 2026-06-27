import { useEffect, useState } from "react";
import { ArrowRight, FilePenLine, Save, SendHorizonal } from "lucide-react";

import { ChapterPromisePanel } from "../components/ChapterPromisePanel";
import { SceneBoard } from "../components/SceneBoard";
import { TaskStatusBar } from "../components/TaskStatusBar";
import {
  getSceneDraft,
  recoverDraftConflict,
  saveSceneDraft,
  startWriteChapter,
} from "../api/client";
import { editorScenes, useEditorStore } from "../stores/editorStore";
import { useSessionStore } from "../stores/sessionStore";

export function Editor() {
  const currentChapter = useEditorStore((state) => state.currentChapter);
  const currentSceneId = useEditorStore((state) => state.currentSceneId);
  const currentScene = useEditorStore((state) => state.currentScene);
  const draft = useEditorStore((state) => state.draft);
  const saveState = useEditorStore((state) => state.saveState);
  const setDraft = useEditorStore((state) => state.setDraft);
  const setCurrentScene = useEditorStore((state) => state.setCurrentScene);
  const markSaved = useEditorStore((state) => state.markSaved);
  const currentNovelId = useSessionStore((state) => state.currentNovelId);
  const setCurrentPage = useSessionStore((state) => state.setCurrentPage);
  const setCurrentTaskId = useSessionStore((state) => state.setCurrentTaskId);
  const setJobCounts = useSessionStore((state) => state.setJobCounts);
  const setCurrentJobStep = useSessionStore((state) => state.setCurrentJobStep);
  const setRiskState = useSessionStore((state) => state.setRiskState);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const [draftConflict, setDraftConflict] = useState<string | null>(null);
  const [draftRecoveryMessage, setDraftRecoveryMessage] = useState<string | null>(null);
  const [draftRevision, setDraftRevision] = useState<number | null>(null);
  const [isSubmitting, setIsSubmitting] = useState(false);

  useEffect(() => {
    let active = true;

    async function loadDraft() {
      if (!currentNovelId) {
        return;
      }

      try {
        const loaded = await getSceneDraft(currentNovelId, currentSceneId);

        if (active) {
          setDraft(loaded.draft_text);
          setDraftRevision(loaded.revision);
          markSaved();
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
              ? "Draft changed elsewhere. Reload the scene before saving again."
              : "Unable to autosave draft.",
          );
        }
      })();
    }, 800);

    return () => window.clearTimeout(timeout);
  }, [currentNovelId, currentSceneId, draft, draftRevision, markSaved, saveState]);

  async function handleSubmit() {
    setSubmitError(null);
    setIsSubmitting(true);

    try {
      const idempotencyKey = globalThis.crypto?.randomUUID?.() ?? `${currentSceneId}-${Date.now()}`;
      const result = await startWriteChapter({
        idempotency_key: idempotencyKey,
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
      setSubmitError(
        error instanceof Error
          ? `Unable to start chapter writing job: ${error.message}`
          : "Unable to start chapter writing job.",
      );
    } finally {
      setIsSubmitting(false);
    }
  }

  async function handleReloadScene() {
    if (!currentNovelId) {
      return;
    }

    const loaded = await getSceneDraft(currentNovelId, currentSceneId);
    setDraft(loaded.draft_text);
    setDraftRevision(loaded.revision);
    setDraftConflict(null);
    setDraftRecoveryMessage(null);
    markSaved();
  }

  async function handleKeepLocalCopy() {
    const recovery = await recoverDraftConflict();
    setDraftRecoveryMessage(recovery.message);
  }

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-6 px-4 py-6 sm:px-6 lg:px-8 lg:py-8">
      <TaskStatusBar />

      <section className="flex flex-col gap-4 border-b border-border pb-6 lg:flex-row lg:items-end lg:justify-between">
        <div className="min-w-0">
          <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
            <FilePenLine aria-hidden="true" className="h-4 w-4" />
            Drafting desk
          </div>
          <h1 className="mt-2 text-3xl font-semibold leading-tight sm:text-4xl">Editor</h1>
          <p className="mt-3 max-w-2xl text-base leading-7 text-muted-foreground">
            {currentChapter} is staged for guarded revision before review arbitration.
          </p>
        </div>
        <div className="flex flex-wrap gap-3">
          <button
            type="button"
            onClick={markSaved}
            className="focus-ring inline-flex h-11 items-center justify-center gap-2 rounded-md border border-border bg-surface px-4 text-sm font-semibold transition hover:bg-surface-raised"
          >
            <Save aria-hidden="true" className="h-4 w-4" />
            Mark saved
          </button>
          <button
            type="button"
            onClick={handleSubmit}
            disabled={isSubmitting}
            className="focus-ring inline-flex h-11 items-center justify-center gap-2 rounded-md bg-accent px-4 text-sm font-semibold text-accent-foreground transition hover:opacity-95 disabled:cursor-not-allowed disabled:opacity-60"
          >
            <SendHorizonal aria-hidden="true" className="h-4 w-4" />
            {isSubmitting ? "Submitting" : "Submit chapter"}
          </button>
          <button
            type="button"
            onClick={() => setCurrentPage("review")}
            className="focus-ring inline-flex h-11 items-center justify-center gap-2 rounded-md border border-border bg-surface px-4 text-sm font-semibold transition hover:bg-surface-raised"
          >
            Review
            <ArrowRight aria-hidden="true" className="h-4 w-4" />
          </button>
        </div>
      </section>

      {submitError ? (
        <div
          role="alert"
          className="rounded-md border border-blocker/30 bg-blocker/10 p-4 text-sm font-semibold text-blocker"
        >
          {submitError}
        </div>
      ) : null}

      {draftConflict ? (
        <div
          role="alert"
          className="rounded-md border border-blocker/30 bg-blocker/10 p-4 text-sm font-semibold text-blocker"
        >
          <p>{draftConflict}</p>
          <div className="mt-3 flex flex-wrap gap-2">
            <button
              type="button"
              onClick={handleReloadScene}
              className="focus-ring inline-flex h-9 items-center justify-center rounded-md border border-blocker/30 bg-surface px-3 text-sm font-semibold text-foreground"
            >
              Reload scene
            </button>
            <button
              type="button"
              onClick={handleKeepLocalCopy}
              className="focus-ring inline-flex h-9 items-center justify-center rounded-md border border-blocker/30 bg-surface px-3 text-sm font-semibold text-foreground"
            >
              Keep local copy
            </button>
          </div>
          {draftRecoveryMessage ? <p className="mt-3">{draftRecoveryMessage}</p> : null}
        </div>
      ) : null}

      <section className="grid gap-4 lg:grid-cols-[minmax(0,1.45fr)_minmax(320px,0.75fr)]">
        <div className="workbench-panel rounded-lg p-5 sm:p-6">
          <div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
            <div>
              <p className="text-sm font-medium text-muted-foreground">{currentChapter}</p>
              <h2 className="mt-2 text-xl font-semibold">{currentScene}</h2>
            </div>
            <span className="rounded-full border border-border bg-surface-raised px-3 py-1 text-xs font-semibold text-muted-foreground">
              {saveState}
            </span>
          </div>
          <label htmlFor="scene-draft" className="mt-5 block text-sm font-semibold">
            Scene draft
          </label>
          <textarea
            id="scene-draft"
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
            className="focus-ring mt-3 min-h-80 w-full resize-y rounded-md border border-border bg-background p-4 text-base leading-7 text-foreground"
          />
        </div>

        <div className="flex flex-col gap-4">
          <ChapterPromisePanel />
          <div className="workbench-panel rounded-lg p-5">
            <h2 className="text-lg font-semibold">Scene list</h2>
            <div className="mt-4 grid gap-2">
              {editorScenes.map((scene) => (
                <button
                  key={scene.id}
                  type="button"
                  onClick={() => setCurrentScene(scene.id)}
                  className="focus-ring min-h-11 rounded-md border border-border bg-surface-raised px-3 text-left text-sm font-semibold transition hover:border-accent"
                >
                  {scene.title}
                </button>
              ))}
            </div>
          </div>
        </div>
      </section>

      <SceneBoard
        scenes={editorScenes.map(({ id, title, status, summary }) => ({
          id,
          title,
          status,
          summary,
        }))}
        selectedScene={currentSceneId}
        onSelectScene={setCurrentScene}
      />
    </div>
  );
}
