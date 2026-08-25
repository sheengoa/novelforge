import { useEffect, useMemo, useRef, useState } from "react";

import type { WorkbenchChapter } from "./SeriesWorkbench";

type ExportMode = "current" | "selected" | "all";

type NovelChapterExportControlProps = {
  chapters: WorkbenchChapter[];
  currentChapterId: string | null;
  isExporting?: boolean;
  onExport: (chapters: WorkbenchChapter[]) => void;
};

const exportModes: Array<{ key: ExportMode; label: string }> = [
  { key: "current", label: "当前章节" },
  { key: "selected", label: "选择章节" },
  { key: "all", label: "全部已写章节" },
];

export function NovelChapterExportControl({
  chapters,
  currentChapterId,
  isExporting = false,
  onExport,
}: NovelChapterExportControlProps) {
  const popoverRef = useRef<HTMLDivElement | null>(null);
  const [open, setOpen] = useState(false);
  const [mode, setMode] = useState<ExportMode>("current");
  const [selectedChapterIds, setSelectedChapterIds] = useState<Set<string>>(
    () => new Set(),
  );
  const sortedChapters = useMemo(
    () => [...chapters].sort((left, right) => (left.index ?? 0) - (right.index ?? 0)),
    [chapters],
  );
  const selectedChapters = useMemo(() => {
    if (mode === "current") {
      return sortedChapters.filter((chapter) => chapter.id === currentChapterId).slice(0, 1);
    }
    if (mode === "selected") {
      return sortedChapters.filter((chapter) => selectedChapterIds.has(chapter.id));
    }
    return sortedChapters.filter((chapter) => (chapter.content ?? "").trim().length > 0);
  }, [currentChapterId, mode, selectedChapterIds, sortedChapters]);

  useEffect(() => {
    if (!open) {
      return undefined;
    }
    function closeOnOutsidePointer(event: PointerEvent) {
      if (!popoverRef.current?.contains(event.target as Node)) {
        setOpen(false);
      }
    }
    function closeOnEscape(event: KeyboardEvent) {
      if (event.key === "Escape") {
        setOpen(false);
      }
    }
    document.addEventListener("pointerdown", closeOnOutsidePointer);
    document.addEventListener("keydown", closeOnEscape);
    return () => {
      document.removeEventListener("pointerdown", closeOnOutsidePointer);
      document.removeEventListener("keydown", closeOnEscape);
    };
  }, [open]);

  function openExportPopover() {
    const initialId = currentChapterId ?? sortedChapters[0]?.id;
    setMode("current");
    setSelectedChapterIds(initialId ? new Set([initialId]) : new Set());
    setOpen(true);
  }

  function toggleChapter(chapterId: string) {
    setSelectedChapterIds((current) => {
      const next = new Set(current);
      if (next.has(chapterId)) next.delete(chapterId);
      else next.add(chapterId);
      return next;
    });
  }

  function confirmExport() {
    if (!selectedChapters.length || isExporting) return;
    onExport(selectedChapters);
    setOpen(false);
  }

  const confirmLabel =
    mode === "current"
      ? "导出当前章节"
      : mode === "selected"
        ? `导出已选 ${selectedChapters.length} 章`
        : "导出全部已写章节";

  return (
    <div ref={popoverRef} className="relative">
      <button
        type="button"
        onClick={open ? () => setOpen(false) : openExportPopover}
        disabled={isExporting}
        data-testid="novel-export-button"
        className="inline-flex h-10 items-center gap-2 rounded-full border border-white/[0.1] bg-white/[0.018] px-4 text-xs font-semibold text-text-secondary transition hover:border-white/[0.18] hover:bg-white/[0.04] hover:text-text-primary disabled:cursor-not-allowed disabled:opacity-60"
      >
        <svg aria-hidden="true" viewBox="0 0 24 24" className="h-3.5 w-3.5" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
          <path d="M12 3v11" />
          <path d="m7 10 5 5 5-5" />
          <path d="M5 17v2a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-2" />
        </svg>
        {isExporting ? "导出中..." : "导出章节"}
      </button>

      {open ? (
        <div
          data-testid="chapter-export-popover"
          className="absolute left-1/2 top-[calc(100%+10px)] z-30 w-[calc(100vw-32px)] max-w-[340px] -translate-x-1/2 rounded-[16px] border border-white/[0.1] bg-[#071013] p-4 text-left shadow-[0_24px_80px_rgba(0,0,0,0.42)] sm:left-auto sm:right-0 sm:translate-x-0"
        >
          <div className="flex items-center justify-between gap-3">
            <div>
              <p className="text-sm font-semibold text-foreground">导出章节</p>
              <p className="mt-1 text-xs text-muted-foreground">Markdown · 当前工作台章节</p>
            </div>
            <span className="rounded-full border border-white/[0.08] px-2.5 py-1 text-[11px] text-muted-foreground">
              {sortedChapters.length} 章
            </span>
          </div>

          <div className="mt-4 grid grid-cols-3 gap-1.5">
            {exportModes.map((item) => (
              <button
                key={item.key}
                type="button"
                onClick={() => setMode(item.key)}
                data-testid={`chapter-export-mode-${item.key}`}
                className={`h-9 rounded-full border px-2 text-[11px] font-semibold transition ${mode === item.key ? "border-white/[0.2] bg-white/[0.1] text-foreground" : "border-white/[0.075] bg-white/[0.016] text-muted-foreground hover:border-white/[0.16]"}`}
              >
                {item.label}
              </button>
            ))}
          </div>

          {sortedChapters.length === 0 ? (
            <p className="mt-4 rounded-[12px] border border-white/[0.08] bg-white/[0.018] px-3 py-4 text-sm text-muted-foreground">
              暂无可导出的章节
            </p>
          ) : null}

          {mode === "selected" && sortedChapters.length > 0 ? (
            <div className="mt-4 max-h-52 space-y-2 overflow-auto pr-1">
              {sortedChapters.map((chapter, index) => (
                <label
                  key={chapter.id}
                  className="flex cursor-pointer items-center gap-3 rounded-[12px] border border-white/[0.07] bg-white/[0.014] px-3 py-2.5 text-xs"
                >
                  <input
                    type="checkbox"
                    checked={selectedChapterIds.has(chapter.id)}
                    onChange={() => toggleChapter(chapter.id)}
                    data-testid={`chapter-export-checkbox-${chapter.id}`}
                    className="h-4 w-4 accent-accent"
                  />
                  <span className="min-w-0 flex-1 truncate font-semibold text-muted-foreground">
                    第{chapter.index ?? index + 1}章 · {chapter.title.replace(/^第\d+章\s*[·：:]?\s*/, "")}
                  </span>
                </label>
              ))}
            </div>
          ) : null}

          <div className="mt-4 flex items-center justify-between gap-3">
            <span className="text-xs text-muted-foreground">
              已选 {selectedChapters.length} / {sortedChapters.length} 章
            </span>
            <button
              type="button"
              onClick={confirmExport}
              disabled={selectedChapters.length === 0 || isExporting}
              data-testid="chapter-export-confirm-button"
              className="h-9 rounded-full bg-accent px-4 text-xs font-semibold text-accent-foreground disabled:cursor-not-allowed disabled:opacity-60"
            >
              {confirmLabel}
            </button>
          </div>
        </div>
      ) : null}
    </div>
  );
}
