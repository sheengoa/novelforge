import { CheckCircle2, CircleDashed, Target } from "lucide-react";

import { useI18n } from "../i18n";
import type { TranslationKey } from "../i18n";

const promises = [
  {
    labelKey: "component.promise.raiseEmberDebtPressure",
    stateKey: "component.promise.kept",
    state: "kept",
  },
  {
    labelKey: "component.promise.keepMeiKnowledgeBounded",
    stateKey: "component.promise.atRisk",
    state: "at-risk",
  },
  {
    labelKey: "component.promise.leaveOathUnresolved",
    stateKey: "component.promise.kept",
    state: "kept",
  },
] satisfies Array<{ labelKey: TranslationKey; stateKey: TranslationKey; state: "kept" | "at-risk" }>;

export function ChapterPromisePanel() {
  const { t } = useI18n();

  return (
    <section
      className="workbench-panel rounded-lg p-5 sm:p-6"
      aria-labelledby="chapter-promise-title"
    >
      <div className="flex items-start justify-between gap-4">
        <div>
          <p className="text-sm font-medium text-muted-foreground">
            {t("component.chapterPromise")}
          </p>
          <h2 id="chapter-promise-title" className="mt-2 text-xl font-semibold">
            {t("component.readerContract")}
          </h2>
        </div>
        <div className="flex h-11 w-11 shrink-0 items-center justify-center rounded-md border border-border bg-surface-raised">
          <Target aria-hidden="true" className="h-5 w-5 text-accent" />
        </div>
      </div>

      <div className="mt-5 grid gap-3">
        {promises.map((promise) => {
          const kept = promise.state === "kept";
          const Icon = kept ? CheckCircle2 : CircleDashed;

          return (
            <div
              key={promise.labelKey}
              className="grid min-h-16 grid-cols-[36px_minmax(0,1fr)] items-center gap-3 rounded-md border border-border bg-surface-raised p-3"
            >
              <div className="flex h-9 w-9 items-center justify-center rounded-md border border-border bg-surface">
                <Icon
                  aria-hidden="true"
                  className={kept ? "h-4 w-4 text-pass" : "h-4 w-4 text-risk"}
                />
              </div>
              <div className="min-w-0">
                <p className="text-sm font-semibold">{t(promise.labelKey)}</p>
                <p className="mt-1 text-xs text-muted-foreground">{t(promise.stateKey)}</p>
              </div>
            </div>
          );
        })}
      </div>
    </section>
  );
}
