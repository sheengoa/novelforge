import { CheckCircle2, Clock3, Radio, ShieldX } from "lucide-react";
import { clsx } from "clsx";

import { useSessionStore } from "../stores/sessionStore";

type TaskStatusBarProps = {
  accepted?: number;
  blocked?: number;
  elapsed?: string;
};

export function TaskStatusBar({ accepted = 2, blocked = 1, elapsed = "42m" }: TaskStatusBarProps) {
  const currentTaskId = useSessionStore((state) => state.currentTaskId);
  const websocketStatus = useSessionStore((state) => state.websocketStatus);

  const items = [
    { label: "Task", value: currentTaskId ?? "No active job", icon: Radio },
    { label: "Elapsed", value: elapsed, icon: Clock3 },
    { label: "Accepted", value: String(accepted), icon: CheckCircle2 },
    { label: "Blocked", value: String(blocked), icon: ShieldX },
  ];

  return (
    <section className="workbench-panel rounded-lg p-3" aria-label="Task status">
      <div className="grid gap-2 sm:grid-cols-2 xl:grid-cols-4">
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
        Event stream {websocketStatus}
      </div>
    </section>
  );
}
