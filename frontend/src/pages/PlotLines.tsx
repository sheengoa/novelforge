import { GitBranch, ListChecks, Milestone } from "lucide-react";
import { useEffect, useState } from "react";

import { getCurrentReadModel, type CurrentReadModel } from "../api/client";
import { SceneBoard } from "../components/SceneBoard";
import { TaskStatusBar } from "../components/TaskStatusBar";
import {
  formatErrorDetail,
  formatSceneLabel,
  formatStatus,
  translate,
  useI18n,
  type TranslationKey,
} from "../i18n";
import { useSessionStore, type Language } from "../stores/sessionStore";

function formatValue(language: Language, value: string | undefined): string {
  if (!value) {
    return formatStatus(language, "active");
  }

  return formatStatus(language, value);
}

export function PlotLines() {
  const { language, t } = useI18n();
  const currentNovelId = useSessionStore((state) => state.currentNovelId);
  const [readModel, setReadModel] = useState<CurrentReadModel | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);

  useEffect(() => {
    let active = true;

    async function loadPlotLines() {
      if (!currentNovelId) {
        setReadModel(null);
        setLoadError(null);
        return;
      }

      try {
        const current = await getCurrentReadModel(currentNovelId);

        if (active) {
          setReadModel(current);
          setLoadError(null);
        }
      } catch (error) {
        if (active) {
          const detail = formatErrorDetail(error);
          setLoadError(
            detail
              ? translate(language, "plot.unavailableWithMessage", { message: detail })
              : translate(language, "plot.unavailable"),
          );
        }
      }
    }

    void loadPlotLines();

    return () => {
      active = false;
    };
  }, [currentNovelId, language, reloadKey]);

  const plotLines = readModel?.plotlines ?? [];
  const scenes =
    readModel?.scenes.map((scene, index) => ({
      id: scene.id,
      title: formatSceneLabel(language, index + 1),
      status: scene.status,
      summary: scene.purpose,
    })) ?? [];
  const acceptanceRules: TranslationKey[] = [
    "plot.ruleProjectionFacts",
    "plot.ruleVisibleMovement",
    "plot.ruleBlockedScenes",
  ];

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-6 px-4 py-6 sm:px-6 lg:px-8 lg:py-8">
      <TaskStatusBar />

      <section className="border-b border-border pb-6">
        <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
          <GitBranch aria-hidden="true" className="h-4 w-4" />
          {t("plot.kicker")}
        </div>
        <h1 className="mt-2 text-3xl font-semibold leading-tight sm:text-4xl">
          {t("plot.title")}
        </h1>
        <p className="mt-3 max-w-2xl text-base leading-7 text-muted-foreground">
          {t("plot.description")}
        </p>
      </section>

      <section className="grid gap-4 lg:grid-cols-3" aria-label={t("plot.storyLineList")}>
        {!currentNovelId ? (
          <div className="rounded-md border border-border bg-surface-raised p-4 text-sm font-semibold text-muted-foreground lg:col-span-3">
            {t("empty.selectNovel")}
          </div>
        ) : null}
        {loadError ? (
          <div
            role="alert"
            className="flex flex-col gap-3 rounded-md border border-blocker/30 bg-blocker/10 p-4 text-sm font-semibold text-blocker sm:flex-row sm:items-center sm:justify-between"
          >
            <span>{loadError}</span>
            <button
              type="button"
              onClick={() => setReloadKey((key) => key + 1)}
              className="focus-ring inline-flex h-10 items-center justify-center rounded-md border border-blocker/30 px-3 text-sm font-semibold"
            >
              {t("common.retry")}
            </button>
          </div>
        ) : null}
        {plotLines.map((line) => (
          <article key={line.name} className="workbench-panel min-h-44 rounded-lg p-5">
            <div className="flex items-start justify-between gap-3">
              <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-md border border-border bg-surface-raised">
                <Milestone aria-hidden="true" className="h-5 w-5 text-accent" />
              </div>
              <span className="rounded-full border border-border bg-surface-raised px-3 py-1 text-xs font-semibold text-muted-foreground">
                {formatValue(language, line.status)}
              </span>
            </div>
            <h2 className="mt-5 text-lg font-semibold">{line.name}</h2>
            <p className="mt-3 text-sm leading-6 text-muted-foreground">
              {t("plot.lineSummary", {
                kind: formatValue(language, line.kind),
                risk: formatValue(language, line.reader_forget_risk),
              })}
            </p>
          </article>
        ))}
      </section>

      {currentNovelId ? <SceneBoard scenes={scenes} selectedScene={scenes[0]?.id} /> : null}

      <section className="workbench-panel rounded-lg p-5 sm:p-6">
        <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
          <ListChecks aria-hidden="true" className="h-4 w-4" />
          {t("plot.acceptanceRules")}
        </div>
        <div className="mt-5 grid gap-3 md:grid-cols-3">
          {acceptanceRules.map((ruleKey) => (
            <div key={ruleKey} className="rounded-md border border-border bg-surface-raised p-4">
              <p className="text-sm font-semibold">{t(ruleKey)}</p>
            </div>
          ))}
        </div>
      </section>
    </div>
  );
}
