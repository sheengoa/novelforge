import { CheckCircle2, CircleDot, FileWarning, LockKeyhole } from "lucide-react";
import { clsx } from "clsx";

import { useI18n } from "../i18n";
import type { TranslationKey } from "../i18n";

export type SceneStatus = "accepted" | "observed" | "blocked" | "locked" | (string & {});

export type SceneBoardScene = {
  id: string;
  title: string;
  status: SceneStatus;
  summary: string;
};

const defaultScenes: SceneBoardScene[] = [
  {
    id: "opening-pack",
    title: "Opening pack",
    status: "accepted",
    summary: "Recap and accepted premise constraints are sealed.",
  },
  {
    id: "scene-one",
    title: "Scene one",
    status: "accepted",
    summary: "Outer sect pressure and debt terms land cleanly.",
  },
  {
    id: "scene-two",
    title: "Scene two",
    status: "observed",
    summary: "Observer marks a tone drift but no fatal conflict.",
  },
  {
    id: "scene-three",
    title: "Scene three",
    status: "blocked",
    summary: "Knowledge leak requires rewrite or accepted evidence.",
  },
  {
    id: "scene-four",
    title: "Scene four",
    status: "locked",
    summary: "Waiting for scene three arbitration.",
  },
];

const statusMeta = {
  accepted: {
    label: "Accepted",
    translationKey: "component.accepted",
    icon: CheckCircle2,
    className: "border-pass/30 bg-pass/10 text-pass",
  },
  observed: {
    label: "Observed",
    translationKey: "component.observed",
    icon: CircleDot,
    className: "border-border bg-muted text-muted-foreground",
  },
  blocked: {
    label: "Blocked",
    translationKey: "component.blocked",
    icon: FileWarning,
    className: "border-blocker/30 bg-blocker/10 text-blocker",
  },
  locked: {
    label: "Locked",
    translationKey: "component.locked",
    icon: LockKeyhole,
    className: "border-border bg-surface text-muted-foreground",
  },
} satisfies Record<string, { label: string; translationKey: TranslationKey; icon: typeof CheckCircle2; className: string }>;

function metaForStatus(status: SceneStatus) {
  if (status === "drafted" || status === "accepted" || status === "published") {
    return statusMeta.accepted;
  }

  if (status === "audited" || status === "revising" || status === "blocked") {
    return statusMeta.blocked;
  }

  if (status === "planned" || status === "drafting" || status === "observed") {
    return statusMeta.observed;
  }

  return statusMeta.locked;
}

type SceneBoardProps = {
  scenes?: SceneBoardScene[];
  selectedScene?: string;
  onSelectScene?: (sceneId: string) => void;
};

export function SceneBoard({
  scenes = defaultScenes,
  selectedScene = "scene-three",
  onSelectScene,
}: SceneBoardProps) {
  const { t } = useI18n();

  return (
    <section className="workbench-panel rounded-lg p-5 sm:p-6" aria-labelledby="scene-board-title">
      <div className="flex flex-col gap-2 sm:flex-row sm:items-end sm:justify-between">
        <div>
          <p className="text-sm font-medium text-muted-foreground">{t("component.sceneBoard")}</p>
          <h2 id="scene-board-title" className="mt-2 text-xl font-semibold">
            {t("component.acceptancePipeline")}
          </h2>
        </div>
        <p className="text-sm text-muted-foreground">
          {scenes.length} {t("component.scenesTracked")}
        </p>
      </div>

      <div className="mt-5 grid gap-3 sm:grid-cols-2 xl:grid-cols-5">
        {scenes.map((scene) => {
          const meta = metaForStatus(scene.status);
          const Icon = meta.icon;
          const selected = scene.id === selectedScene;
          const className = clsx(
            "min-h-36 rounded-md border bg-surface-raised p-4 text-left",
            onSelectScene ? "focus-ring transition hover:border-accent" : "",
            selected ? "border-accent shadow-panel" : "border-border",
          );
          const content = (
            <>
              <div className="flex items-start justify-between gap-3">
                <h3 className="text-sm font-semibold">{scene.title}</h3>
                <span
                  className={clsx(
                    "inline-flex min-h-8 items-center gap-1.5 rounded-full border px-2.5 text-xs font-semibold",
                    meta.className,
                  )}
                >
                  <Icon aria-hidden="true" className="h-3.5 w-3.5" />
                  {t(meta.translationKey)}
                </span>
              </div>
              <p className="mt-4 text-sm leading-6 text-muted-foreground">{scene.summary}</p>
            </>
          );

          if (!onSelectScene) {
            return (
              <article key={scene.id} className={className}>
                {content}
              </article>
            );
          }

          return (
            <button
              key={scene.id}
              type="button"
              aria-pressed={selected}
              onClick={() => onSelectScene?.(scene.id)}
              className={className}
            >
              {content}
            </button>
          );
        })}
      </div>
    </section>
  );
}
