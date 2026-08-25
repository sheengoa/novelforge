import { X } from "lucide-react";

import type { AgentStatus } from "./AgentStatusIndicator";

const roster = [
  ["Director", "对外沟通与推进"],
  ["Outliner", "章节规划"],
  ["Writer", "正文生成"],
  ["Auditor", "质量检查"],
  ["Continuity", "设定与连续性"],
  ["Polisher", "风格修订"],
] as const;

function statusMeta(status: string) {
  const normalized = status.toLowerCase();
  if (normalized.includes("fail") || normalized.includes("error")) {
    return { label: "异常", dot: "bg-rose-300/90", className: "border-rose-300/20 bg-rose-300/[0.08] text-rose-100/86" };
  }
  if (normalized.includes("work") || normalized.includes("stream")) {
    return { label: "写入中", dot: "bg-sky-200/90", className: "border-sky-200/18 bg-sky-200/[0.07] text-sky-100/82" };
  }
  if (normalized.includes("think")) {
    return { label: "思考中", dot: "bg-amber-200/90", className: "border-amber-200/18 bg-amber-200/[0.07] text-amber-100/82" };
  }
  if (normalized.includes("wait") || normalized.includes("block")) {
    return { label: "待确认", dot: "bg-violet-200/90", className: "border-violet-200/18 bg-violet-200/[0.07] text-violet-100/82" };
  }
  if (normalized.includes("complete") || normalized.includes("done")) {
    return { label: "已完成", dot: "bg-teal-200/90", className: "border-teal-200/18 bg-teal-200/[0.07] text-teal-100/82" };
  }
  return { label: "空闲", dot: "bg-emerald-300/85", className: "border-emerald-300/18 bg-emerald-300/[0.07] text-emerald-100/80" };
}

export function AgentRosterPopover({
  agents,
  onClose,
}: {
  agents: AgentStatus[];
  onClose: () => void;
}) {
  const statusFor = (name: string) => {
    const item = agents.find((candidate) => candidate.kind.toLowerCase() === name.toLowerCase());
    return item?.status ?? "idle";
  };

  return (
    <div
      data-testid="agent-roster-popover"
      className="absolute right-0 top-11 z-40 w-[292px] rounded-[16px] border border-white/[0.1] bg-[#04090b]/95 p-3 text-left shadow-[0_28px_80px_rgba(0,0,0,0.38),inset_0_1px_0_rgba(255,255,255,0.05)] backdrop-blur-xl"
    >
      <div className="mb-2 flex items-center justify-between border-b border-white/[0.08] pb-3">
        <p className="text-xs font-semibold text-foreground">内部 Agent</p>
        <button type="button" aria-label="关闭 Agent 状态面板" onClick={onClose} className="focus-ring rounded-full p-1 text-muted-foreground hover:text-foreground">
          <X aria-hidden="true" className="h-3.5 w-3.5" />
        </button>
      </div>
      <p className="mb-2 text-[11px] text-muted-foreground">仅 Director 与你对话</p>
      <div className="space-y-1.5">
        {roster.map(([name, brief]) => {
          const meta = statusMeta(statusFor(name));
          return (
            <div key={name} className="grid grid-cols-[9px_1fr_auto] items-center gap-3 rounded-[10px] px-2 py-2 text-xs transition hover:bg-white/[0.035]">
              <span className={`h-2 w-2 rounded-full ${meta.dot}`} />
              <span className="min-w-0">
                <span className="block truncate font-semibold text-foreground">{name}</span>
                <span className="block truncate text-[11px] text-muted-foreground">{brief}</span>
              </span>
              <span className={`rounded-full border px-2 py-1 text-[11px] ${meta.className}`}>{meta.label}</span>
            </div>
          );
        })}
      </div>
    </div>
  );
}
