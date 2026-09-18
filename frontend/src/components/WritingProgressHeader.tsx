import { useState, type ReactNode } from "react";

export type WritingMode = "single" | "multi";

export type WorkbenchJob = {
  id: string;
  status: string;
  error?: string | null;
  currentRole?: string | null;
  context?: Record<string, unknown>;
};

type WritingProgressHeaderProps = {
  title: string;
  currentChapterTitle: string | null;
  chapterCount: number;
  totalWords: number;
  workflowStage: string;
  latestJob: WorkbenchJob | null;
  writingMode: WritingMode;
  writingChapterCount: number;
  isWriting: boolean;
  isAwaitingConfirmation: boolean;
  onWritingModeChange: (mode: WritingMode) => void;
  onWritingChapterCountChange: (count: number) => void;
  onRequestSerialStart: () => void;
  onCancelWriting: () => void;
  onOpenNovelLibrary: () => void;
  onResetProject: () => void;
  exportControl: ReactNode;
};

const stages = [
  { id: "setup_dossier", label: "档案确认" },
  { id: "chapter_plan", label: "章节计划" },
  { id: "drafting", label: "正文写作" },
  { id: "revision_review", label: "审校返修" },
  { id: "chapter_finalized", label: "章节定稿" },
];

export function WritingProgressHeader({
  title,
  currentChapterTitle,
  chapterCount,
  totalWords,
  workflowStage,
  latestJob,
  writingMode,
  writingChapterCount,
  isWriting,
  isAwaitingConfirmation,
  onWritingModeChange,
  onWritingChapterCountChange,
  onRequestSerialStart,
  onCancelWriting,
  onOpenNovelLibrary,
  onResetProject,
  exportControl,
}: WritingProgressHeaderProps) {
  const [projectMenuOpen, setProjectMenuOpen] = useState(false);
  const normalizedTitle = title.trim() || "未命名档案";
  const normalizedStage = normalizeStage(workflowStage);
  const activeIndex = Math.max(0, stages.findIndex((stage) => stage.id === normalizedStage));
  const seriesStart = readContextNumber(latestJob, "start_chapter_index") ?? 1;
  const seriesCount = readContextNumber(latestJob, "chapter_count");
  const targetChapters = seriesCount
    ? Math.max(chapterCount, seriesStart + seriesCount - 1)
    : writingMode === "multi"
      ? chapterCount + clampChapterCount(writingChapterCount)
      : Math.max(chapterCount, 1);
  const remaining = Math.max(targetChapters - chapterCount, 0);
  const stageProgress = Math.round(((activeIndex + 1) / stages.length) * 100);
  const latestJobStatus = latestJob ? jobStatusLabel(latestJob.status) : null;
  const latestJobError = latestJob?.status === "failed" ? latestJob.error?.trim() : null;

  return (
    <header
      data-testid="writing-progress-header"
      data-stage={normalizedStage}
      className="mb-3 shrink-0 rounded-[18px] border border-white/[0.08] bg-[linear-gradient(180deg,rgba(255,255,255,0.04),rgba(255,255,255,0.014))] px-4 py-3 shadow-[0_20px_70px_rgba(0,0,0,0.18),inset_0_1px_0_rgba(255,255,255,0.04)]"
    >
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <h1 className="truncate text-lg font-semibold text-foreground">{normalizedTitle}</h1>
          <p className="mt-1 truncate text-xs text-muted-foreground">
            {currentChapterTitle ?? "未命名章节"}
          </p>
        </div>

        <div className="flex min-w-0 flex-wrap items-center justify-end gap-2">
          <div
            data-testid="writing-scope-control"
            className="flex items-center gap-1 rounded-full border border-white/[0.08] bg-white/[0.018] p-1"
          >
            {([
              ["single", "本章"],
              ["multi", "连续"],
            ] as const).map(([mode, label]) => (
              <button
                key={mode}
                type="button"
                aria-pressed={writingMode === mode}
                disabled={isWriting}
                onClick={() => onWritingModeChange(mode)}
                className={[
                  "h-8 rounded-full px-3 text-[11px] font-semibold transition disabled:cursor-not-allowed disabled:opacity-60",
                  writingMode === mode
                    ? "bg-white/[0.1] text-foreground"
                    : "text-text-tertiary hover:bg-white/[0.04] hover:text-text-primary",
                ].join(" ")}
              >
                {label}
              </button>
            ))}
          </div>
          {writingMode === "multi" ? (
            <label className="flex h-10 items-center gap-2 rounded-full border border-white/[0.08] bg-white/[0.018] px-3 text-[11px] text-text-tertiary">
              <span>章节</span>
              <input
                data-testid="writing-chapter-count"
                type="number"
                min={2}
                max={10}
                step={1}
                value={writingChapterCount}
                disabled={isWriting}
                onChange={(event) => onWritingChapterCountChange(clampChapterCount(Number(event.target.value)))}
                className="w-10 bg-transparent text-center text-sm font-semibold text-foreground outline-none"
                aria-label="连续写作章节数"
              />
            </label>
          ) : null}
          <button
            type="button"
            onClick={onRequestSerialStart}
            disabled={isWriting}
            data-testid="serial-request-button"
            className="btn-primary h-10 rounded-full px-5 text-xs disabled:cursor-not-allowed disabled:opacity-70"
          >
            {isWriting ? (isAwaitingConfirmation ? "等待确认..." : "写作中...") : "请求写作"}
          </button>
          {isWriting ? (
            <button
              type="button"
              onClick={onCancelWriting}
              data-testid="serial-cancel-button"
              className="h-10 rounded-full border border-[#c45645]/60 bg-[#c45645]/10 px-4 text-xs font-semibold text-[#ffb8aa] transition hover:border-[#e47764] hover:bg-[#c45645]/18 hover:text-[#ffd4cb]"
            >
              取消写作
            </button>
          ) : null}
          {exportControl}
          <div className="relative">
            <button
              type="button"
              aria-label="项目操作"
              title="项目操作"
              aria-expanded={projectMenuOpen}
              onClick={() => setProjectMenuOpen((open) => !open)}
              className="grid h-10 w-10 place-items-center rounded-[8px] border border-white/[0.1] text-lg leading-none text-text-secondary transition hover:border-white/[0.2] hover:bg-white/[0.04] hover:text-text-primary"
            >
              ⋯
            </button>
            {projectMenuOpen ? (
              <div className="absolute right-0 top-[calc(100%+8px)] z-30 w-44 rounded-[8px] border border-white/[0.12] bg-[#071013] p-1.5 shadow-[0_20px_60px_rgba(0,0,0,0.42)]">
                <button
                  type="button"
                  onClick={() => {
                    setProjectMenuOpen(false);
                    onOpenNovelLibrary();
                  }}
                  className="h-9 w-full rounded-[6px] px-3 text-left text-sm font-semibold text-text-secondary transition hover:bg-white/[0.06] hover:text-text-primary"
                >
                  我的小说
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setProjectMenuOpen(false);
                    onResetProject();
                  }}
                  className="h-9 w-full rounded-[6px] px-3 text-left text-sm font-semibold text-[#ffc0b4] transition hover:bg-[#c45645]/14"
                >
                  清空并重新开始
                </button>
              </div>
            ) : null}
          </div>
        </div>
      </div>

      <div className="mt-3 grid gap-3 lg:grid-cols-[minmax(0,1fr)_auto]">
        <div className="min-w-0">
          <div className="flex gap-1 overflow-x-auto rounded-[12px] border border-white/[0.07] bg-white/[0.018] p-1" data-lenis-prevent>
            {stages.map((stage, index) => {
              const selected = index === activeIndex;
              const completed = index < activeIndex;
              return (
                <span
                  key={stage.id}
                  data-active={stage.id === normalizedStage ? "true" : "false"}
                  className={[
                    "whitespace-nowrap rounded-[9px] px-3 py-1.5 text-[11px] font-semibold",
                    selected
                      ? "bg-white/[0.1] text-text-primary"
                      : completed
                        ? "bg-white/[0.045] text-text-secondary"
                        : "text-text-tertiary",
                  ].join(" ")}
                >
                  {stage.label}
                </span>
              );
            })}
          </div>
          <div className="mt-2 h-1.5 overflow-hidden rounded-full bg-white/[0.055]">
            <span
              className="block h-full rounded-full bg-[linear-gradient(90deg,rgba(146,161,167,0.55),#dce7eb)] transition-[width] duration-500"
              style={{ width: `${stageProgress}%` }}
            />
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-text-tertiary">
          {latestJobStatus ? (
            <span data-testid="latest-job-status" className={latestJobError ? "text-red-200" : undefined}>
              最近任务 {latestJobStatus}{latestJobError ? `：${latestJobError}` : ""}
            </span>
          ) : null}
          {latestJob && (latestJob.status === "queued" || latestJob.status === "running") ? (
            <span data-testid="writing-agent-stage">
              {latestJob.status === "queued" ? "任务已排队" : agentLabel(latestJob.currentRole)}
              {latestJob.status === "queued" ? " · 等待 Worker" : " · 执行中"}
            </span>
          ) : null}
          <span>
            章节进度 {chapterCount}/{targetChapters}
          </span>
          <span>
            {totalWords.toLocaleString()} 字
          </span>
          <span>
            预计剩余 {remaining} 章
          </span>
        </div>
      </div>
    </header>
  );
}

function normalizeStage(stage: string) {
  if (stage === "setup_chat") return "setup_dossier";
  if (stage === "outline_review" || stage === "chapter_planning") return "chapter_plan";
  return stages.some((item) => item.id === stage) ? stage : "setup_dossier";
}

function jobStatusLabel(status: string) {
  const labels: Record<string, string> = {
    queued: "排队中",
    running: "写作中",
    completed: "已完成",
    failed: "失败",
    cancelled: "已取消",
    interrupted: "已中断",
    blocked: "等待确认",
  };
  return labels[status] ?? status;
}

function readContextNumber(job: WorkbenchJob | null, key: string) {
  const value = job?.context?.[key];
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function clampChapterCount(value: number) {
  if (!Number.isFinite(value)) return 3;
  return Math.min(10, Math.max(2, Math.round(value)));
}

function agentLabel(agent: string | null | undefined) {
  const labels: Record<string, string> = {
    director: "Director",
    outliner: "大纲",
    writer: "写作",
    auditor: "审校",
    continuity: "连续性",
    series_updater: "长篇记忆",
    polisher: "润色",
  };
  return labels[agent ?? ""] ?? "生产线";
}
