import { CheckCircle2, CircleDot, FileWarning, LockKeyhole } from "lucide-react";
import { clsx } from "clsx";

import { useI18n } from "../i18n";
import type { TranslationKey } from "../i18n";

export type SceneStatus = "accepted" | "observed" | "blocked" | "locked" | (string & {});

export type SceneBoardScene = {
  id: string;
  title?: string;
  titleKey?: TranslationKey;
  status: SceneStatus;
  summary?: string;
  summaryKey?: TranslationKey;
};

const defaultScenes: SceneBoardScene[] = [
  {
    id: "opening-pack",
    titleKey: "scene.openingPack",
    status: "accepted",
    summaryKey: "editor.demo.openingPack.summary",
  },
  {
    id: "scene-one",
    titleKey: "editor.demo.sceneOne.title",
    status: "accepted",
    summaryKey: "editor.demo.sceneOne.summary",
  },
  {
    id: "scene-two",
    titleKey: "editor.demo.sceneTwo.title",
    status: "observed",
    summaryKey: "editor.demo.sceneTwo.summary",
  },
  {
    id: "scene-three",
    titleKey: "editor.demo.sceneThree.title",
    status: "blocked",
    summaryKey: "editor.demo.sceneThree.summary",
  },
  {
    id: "scene-four",
    titleKey: "editor.demo.sceneFour.title",
    status: "locked",
    summaryKey: "editor.demo.sceneFour.summary",
  },
];

const statusMeta = {
  accepted: {
    translationKey: "component.accepted",
    icon: CheckCircle2,
    className: "border-pass/30 bg-pass/10 text-pass",
  },
  observed: {
    translationKey: "component.observed",
    icon: CircleDot,
    className: "border-border bg-muted text-muted-foreground",
  },
  blocked: {
    translationKey: "component.blocked",
    icon: FileWarning,
    className: "border-blocker/30 bg-blocker/10 text-blocker",
  },
  locked: {
    translationKey: "component.locked",
    icon: LockKeyhole,
    className: "border-border bg-surface text-muted-foreground",
  },
} satisfies Record<string, { translationKey: TranslationKey; icon: typeof CheckCircle2; className: string }>;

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
  scenes,
  selectedScene = "scene-three",
  onSelectScene,
}: SceneBoardProps) {
  const { t } = useI18n();
  const visibleScenes = scenes ?? defaultScenes;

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
          {visibleScenes.length} {t("component.scenesTracked")}
        </p>
      </div>

      <div className="mt-5 grid gap-3 sm:grid-cols-2 xl:grid-cols-5">
        {visibleScenes.length === 0 ? (
          <div className="rounded-md border border-border bg-surface-raised p-4 text-sm leading-6 text-muted-foreground sm:col-span-2 xl:col-span-5">
            {t("empty.selectNovel")}
          </div>
        ) : null}
        {visibleScenes.map((scene) => {
          const meta = metaForStatus(scene.status);
          const Icon = meta.icon;
          const selected = scene.id === selectedScene;
          const title = scene.titleKey ? t(scene.titleKey) : scene.title ?? "";
          const summary = scene.summaryKey ? t(scene.summaryKey) : scene.summary ?? "";
          const className = clsx(
            "min-h-36 rounded-md border bg-surface-raised p-4 text-left",
            onSelectScene ? "focus-ring transition hover:border-accent" : "",
            selected ? "border-accent shadow-panel" : "border-border",
          );
          const content = (
            <>
              <div className="flex items-start justify-between gap-3">
                <h3 className="text-sm font-semibold">{title}</h3>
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
              <p className="mt-4 text-sm leading-6 text-muted-foreground">{summary}</p>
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
