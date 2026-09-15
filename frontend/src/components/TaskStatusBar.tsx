import { AlertTriangle, CheckCircle2, Clock3, Radio, ShieldX } from "lucide-react";
import { clsx } from "clsx";

import { formatStatus, useI18n } from "../i18n";
import { useSessionStore } from "../stores/sessionStore";

type TaskStatusBarProps = {
  accepted?: number;
  blocked?: number;
  step?: string | null;
};

export function TaskStatusBar({ accepted, blocked, step }: TaskStatusBarProps) {
  const { language, t } = useI18n();
  const currentTaskId = useSessionStore((state) => state.currentTaskId);
  const websocketStatus = useSessionStore((state) => state.websocketStatus);
  const acceptedSceneCount = useSessionStore((state) => state.acceptedSceneCount);
  const blockedSceneCount = useSessionStore((state) => state.blockedSceneCount);
  const currentJobStep = useSessionStore((state) => state.currentJobStep);
  const riskScore = useSessionStore((state) => state.riskScore);
  const riskAction = useSessionStore((state) => state.riskAction);

  const acceptedValue = accepted ?? acceptedSceneCount;
  const blockedValue = blocked ?? blockedSceneCount;
  const stepValue = step ?? currentJobStep;
  const riskValue = riskAction ? `${riskScore} - ${formatStatus(language, riskAction)}` : String(riskScore);

  const items = [
    { label: t("task.task"), value: currentTaskId ?? t("task.noActiveJob"), icon: Radio },
    { label: t("task.step"), value: stepValue ? formatStatus(language, stepValue) : t("task.waiting"), icon: Clock3 },
    // 以下三项是实时会话遥测（写作任务/事件流推送，初始为 0），
    // 与页面内来自审稿快照的统计口径不同，标签标注"实时"以免误读。
    { label: t("task.acceptedLive"), value: String(acceptedValue), icon: CheckCircle2 },
    { label: t("task.blockedLive"), value: String(blockedValue), icon: ShieldX },
    { label: t("task.riskLive"), value: riskValue, icon: AlertTriangle },
  ];

  return (
    <section className="workbench-panel rounded-lg p-3" aria-label={t("task.statusAria")}>
      <div className="grid gap-2 sm:grid-cols-2 xl:grid-cols-5">
        {items.map((item) => {
          const Icon = item.icon;

          return (
            <div
              key={item.label}
              className="grid min-h-16 grid-cols-[36px_minmax(0,1fr)] items-center gap-3 rounded-md bg-surface-raised px-3"
            >
              <div className="flex h-9 w-9 items-center justify-center rounded-md border border-border bg-surface">
                <Icon aria-hidden="true" className="h-4 w-4 text-muted-foreground" />
              </div>
              <div className="min-w-0">
                <p className="text-xs font-medium uppercase text-muted-foreground">{item.label}</p>
                <p className="mt-1 truncate text-sm font-semibold">{item.value}</p>
              </div>
            </div>
          );
        })}
      </div>
      <div className="mt-3 flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
        <span
          className={clsx(
            "inline-flex h-2.5 w-2.5 rounded-full",
            websocketStatus === "connected" ? "bg-pass" : "bg-risk",
          )}
        />
        {t("task.eventStream")} {formatStatus(language, websocketStatus)}
      </div>
    </section>
  );
}
