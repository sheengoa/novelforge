import { GitBranch, ListChecks, Milestone } from "lucide-react";
import { useEffect, useState } from "react";

import { getCurrentReadModel, type CurrentReadModel } from "../api/client";
import { SceneBoard } from "../components/SceneBoard";
import { TaskStatusBar } from "../components/TaskStatusBar";
import { useSessionStore } from "../stores/sessionStore";

function formatValue(value: string | undefined): string {
  if (!value) {
    return "Active";
  }

  return value.replace(/_/g, " ");
}

export function PlotLines() {
  const currentNovelId = useSessionStore((state) => state.currentNovelId);
  const [readModel, setReadModel] = useState<CurrentReadModel | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;

    async function loadPlotLines() {
      try {
        const current = await getCurrentReadModel(currentNovelId);

        if (active) {
          setReadModel(current);
          setLoadError(null);
        }
      } catch (error) {
        if (active) {
          setLoadError(error instanceof Error ? error.message : "Plot lines unavailable");
        }
      }
    }

    void loadPlotLines();

    return () => {
      active = false;
    };
  }, [currentNovelId]);

  const plotLines = readModel?.plotlines ?? [];
  const scenes =
    readModel?.scenes.map((scene, index) => ({
      id: scene.id,
      title: `Scene ${index + 1}`,
      status: scene.status,
      summary: scene.purpose,
    })) ?? [];

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-6 px-4 py-6 sm:px-6 lg:px-8 lg:py-8">
      <TaskStatusBar />

      <section className="border-b border-border pb-6">
        <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
          <GitBranch aria-hidden="true" className="h-4 w-4" />
          Plot operations
        </div>
        <h1 className="mt-2 text-3xl font-semibold leading-tight sm:text-4xl">Plot lines</h1>
        <p className="mt-3 max-w-2xl text-base leading-7 text-muted-foreground">
          Track promises, dependencies, and scene acceptance before downstream chapter drafting.
        </p>
      </section>

      <section className="grid gap-4 lg:grid-cols-3" aria-label="Story line list">
        {loadError ? (
          <div
            role="alert"
            className="rounded-md border border-blocker/30 bg-blocker/10 p-4 text-sm font-semibold text-blocker"
          >
            {loadError}
          </div>
        ) : null}
        {plotLines.map((line) => (
          <article key={line.name} className="workbench-panel min-h-44 rounded-lg p-5">
            <div className="flex items-start justify-between gap-3">
              <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-md border border-border bg-surface-raised">
                <Milestone aria-hidden="true" className="h-5 w-5 text-accent" />
              </div>
              <span className="rounded-full border border-border bg-surface-raised px-3 py-1 text-xs font-semibold text-muted-foreground">
                {formatValue(line.status)}
              </span>
            </div>
            <h2 className="mt-5 text-lg font-semibold">{line.name}</h2>
            <p className="mt-3 text-sm leading-6 text-muted-foreground">
              {formatValue(line.kind)} line, forget risk {formatValue(line.reader_forget_risk)}.
            </p>
          </article>
        ))}
      </section>

      <SceneBoard scenes={scenes} selectedScene={scenes[0]?.id} />

      <section className="workbench-panel rounded-lg p-5 sm:p-6">
        <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
          <ListChecks aria-hidden="true" className="h-4 w-4" />
          Acceptance rules
        </div>
        <div className="mt-5 grid gap-3 md:grid-cols-3">
          {["Facts must exist in projection", "Promises need visible movement", "Blocked scenes stop later beats"].map(
            (rule) => (
              <div key={rule} className="rounded-md border border-border bg-surface-raised p-4">
                <p className="text-sm font-semibold">{rule}</p>
              </div>
            ),
          )}
        </div>
      </section>
    </div>
  );
}
