import { useState } from "react";

export type RevisionDiffHunk = {
  id: string;
  before: string;
  after: string;
  instruction?: string;
  action?: "accept" | "revert" | "accepted" | "reverted" | null;
};

type RevisionDiffPanelProps = {
  hunks: RevisionDiffHunk[];
  loaded?: number;
  total?: number;
  isLoading?: boolean;
  pendingHunkId?: string | null;
  onLoadMore?: () => void;
  onDecision?: (hunkId: string, action: "apply" | "reject") => Promise<void>;
  onAccept?: (hunkId: string, afterOverride?: string) => void;
  onRevert?: (hunkId: string) => void;
};

export function RevisionDiffPanel({
  hunks,
  loaded = hunks.length,
  total = hunks.length,
  isLoading = false,
  pendingHunkId = null,
  onLoadMore,
  onDecision,
  onAccept,
  onRevert,
}: RevisionDiffPanelProps) {
  const [localActions, setLocalActions] = useState<Record<string, "apply" | "reject">>({});
  const pendingCount = hunks.filter((hunk) => {
    const action = localActions[hunk.id] ?? normalizeAction(hunk.action);
    return action === null;
  }).length;
  const canLoadMore = loaded < total && onLoadMore !== undefined;

  async function decide(hunk: RevisionDiffHunk, action: "apply" | "reject") {
    setLocalActions((current) => ({ ...current, [hunk.id]: action }));
    if (onDecision) {
      await onDecision(hunk.id, action);
    } else if (action === "apply") {
      onAccept?.(hunk.id);
    } else {
      onRevert?.(hunk.id);
    }
  }

  return (
    <section data-testid="revision-diff-panel" className="rounded-[18px] border border-white/[0.08] bg-white/[0.018]">
      <header className="flex items-center justify-between gap-4 border-b border-white/[0.08] px-5 py-4">
        <div>
          <p className="text-[11px] uppercase tracking-[0.18em] text-muted-foreground">Revision · review</p>
          <h2 className="mt-1 text-base font-semibold text-foreground">修订审查</h2>
        </div>
        <span className="rounded-full border border-white/[0.08] px-3 py-1 text-xs text-muted-foreground">
          已加载 {loaded}/{total} · {pendingCount} pending
        </span>
      </header>
      <div className="max-h-[520px] space-y-3 overflow-auto p-4">
        {hunks.length === 0 ? (
          <p className="rounded-[14px] border border-dashed border-white/[0.08] px-4 py-5 text-sm text-muted-foreground">
            选中正文片段后，可在这里审查返修差异。
          </p>
        ) : (
          hunks.map((hunk) => {
            const action = localActions[hunk.id] ?? normalizeAction(hunk.action);
            return (
              <article key={hunk.id} data-testid={`revision-hunk-${hunk.id}`} className="rounded-[14px] border border-white/[0.08] bg-[#05090b]/80 p-4">
                <div className="mb-3 flex items-start justify-between gap-3">
                  <div>
                    <p className="text-xs font-semibold text-foreground">{hunk.instruction ?? "返修建议"}</p>
                    <p className="mt-1 text-[11px] text-muted-foreground">{hunk.id}</p>
                  </div>
                  <span className="rounded-full border border-white/[0.08] px-2 py-1 text-[11px] text-muted-foreground">
                    {action === "apply" ? "已应用" : action === "reject" ? "已拒绝" : "待处理"}
                  </span>
                </div>
                <div className="grid gap-3 xl:grid-cols-2">
                  <DiffBlock label="Before" text={hunk.before} tone="before" />
                  <DiffBlock label="After" text={hunk.after} tone="after" />
                </div>
                {action === null ? (
                  <div className="mt-3 flex flex-wrap justify-end gap-2">
                    <button
                      type="button"
                      disabled={pendingHunkId !== null}
                      onClick={() => void decide(hunk, "reject")}
                      className="h-9 rounded-[8px] border border-white/[0.1] px-3 text-xs font-semibold text-muted-foreground transition hover:border-white/[0.2] hover:text-foreground disabled:cursor-not-allowed disabled:opacity-45"
                    >
                      拒绝
                    </button>
                    <button
                      type="button"
                      disabled={pendingHunkId !== null}
                      onClick={() => void decide(hunk, "apply")}
                      className="h-9 rounded-[8px] bg-accent px-3 text-xs font-semibold text-accent-foreground transition hover:bg-white disabled:cursor-not-allowed disabled:opacity-45"
                    >
                      {pendingHunkId === hunk.id ? "正在应用..." : "应用到正文"}
                    </button>
                  </div>
                ) : null}
              </article>
            );
          })
        )}
      </div>
      {canLoadMore ? (
        <footer className="border-t border-white/[0.08] px-4 py-3">
          <button
            type="button"
            disabled={isLoading}
            onClick={onLoadMore}
            className="h-9 rounded-full border border-white/[0.1] px-4 text-xs font-semibold text-muted-foreground transition hover:border-white/[0.18] hover:bg-white/[0.04] disabled:cursor-not-allowed disabled:opacity-50"
          >
            {isLoading ? "加载中" : "加载更多修订"}
          </button>
        </footer>
      ) : null}
    </section>
  );
}

function normalizeAction(action: RevisionDiffHunk["action"]): "apply" | "reject" | null {
  if (action === "accept" || action === "accepted") return "apply";
  if (action === "revert" || action === "reverted") return "reject";
  return null;
}

function DiffBlock({ label, text, tone }: { label: string; text: string; tone: "before" | "after" }) {
  return (
    <div className={["rounded-[12px] border px-3 py-3 text-sm leading-6", tone === "before" ? "border-white/[0.07] bg-white/[0.018] text-muted-foreground" : "border-white/[0.12] bg-white/[0.04] text-foreground"].join(" ")}>
      <p className="mb-2 text-[11px] uppercase tracking-[0.16em] text-muted-foreground">{label}</p>
      <p className="whitespace-pre-wrap">{text}</p>
    </div>
  );
}
