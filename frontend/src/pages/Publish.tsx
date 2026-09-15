import { ArrowLeft, Download, FileText, PackageCheck } from "lucide-react";
import { useEffect, useState } from "react";

import { exportNovel, listChaptersWithFallback, type ChapterResponse, type NovelExportFormat } from "../api/client";
import { formatStatus, useI18n, type TranslationKey } from "../i18n";
import { navigateTo } from "../app/navigation";
import { useSessionStore } from "../stores/sessionStore";

function downloadText(filename: string, content: string, type: string) {
  const url = URL.createObjectURL(new Blob([content], { type }));
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  document.body.appendChild(link);
  link.click();
  link.remove();
  URL.revokeObjectURL(url);
}

const exportLabels: Record<NovelExportFormat, TranslationKey> = {
  md: "publish.export.md",
  txt: "publish.export.txt",
  json: "publish.export.json",
};

export function Publish() {
  const { language, t } = useI18n();
  const currentNovelId = useSessionStore((state) => state.currentNovelId);
  const currentNovelName = useSessionStore((state) => state.currentNovelName);
  const [chapters, setChapters] = useState<ChapterResponse[]>([]);
  const [isLoading, setIsLoading] = useState(false);
  const [exporting, setExporting] = useState<NovelExportFormat | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    if (!currentNovelId) {
      setChapters([]);
      setIsLoading(false);
      return () => {
        active = false;
      };
    }

    setIsLoading(true);
    setChapters([]);
    setError(null);
    // 与 Editor 一致的 legacy 回退：演示种子只写 legacy 章节，v2 列表为空。
    void listChaptersWithFallback(currentNovelId)
      .then((response) => {
        if (active) setChapters(response.chapters);
      })
      .catch((loadError) => {
        if (active) {
          setError(
            loadError instanceof Error
              ? loadError.message
              : language === "zh"
                ? "章节列表暂时不可用。"
                : "Chapter list is temporarily unavailable.",
          );
        }
      })
      .finally(() => {
        if (active) setIsLoading(false);
      });

    return () => {
      active = false;
    };
  }, [currentNovelId, language]);

  async function handleExport(format: NovelExportFormat) {
    if (!currentNovelId || exporting) return;
    setExporting(format);
    setMessage(null);
    setError(null);
    try {
      const result = await exportNovel(currentNovelId, format);
      const content = typeof result === "string" ? result : JSON.stringify(result, null, 2);
      const mime = format === "json" ? "application/json;charset=utf-8" : "text/plain;charset=utf-8";
      downloadText(`${currentNovelName || "novel"}.${format}`, content, mime);
      setMessage(t("publish.exported", { format: format.toUpperCase() }));
    } catch (exportError) {
      setError(exportError instanceof Error ? exportError.message : t("publish.exportFailed"));
    } finally {
      setExporting(null);
    }
  }

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-6 px-4 py-6 sm:px-6 lg:px-8 lg:py-8">
      <section className="flex flex-col gap-4 border-b border-border pb-6 sm:flex-row sm:items-end sm:justify-between">
        <div className="min-w-0">
          <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
            <PackageCheck aria-hidden="true" className="h-4 w-4" />
            {t("publish.kicker")}
          </div>
          <h1 className="mt-2 text-3xl font-semibold leading-tight sm:text-4xl">{t("publish.title")}</h1>
          <p className="mt-3 max-w-2xl text-base leading-7 text-muted-foreground">{t("publish.description")}</p>
        </div>
        {currentNovelId ? (
          <button type="button" onClick={() => navigateTo(`/studio/novel/${currentNovelId}`)} className="focus-ring inline-flex h-11 items-center justify-center gap-2 rounded-md border border-border px-4 text-sm font-semibold hover:bg-surface-raised">
            <ArrowLeft aria-hidden="true" className="h-4 w-4" />
            {t("publish.backToEditor")}
          </button>
        ) : null}
      </section>

      {!currentNovelId ? (
        <section className="workbench-panel rounded-lg p-8 text-center">
          <PackageCheck aria-hidden="true" className="mx-auto h-8 w-8 text-muted-foreground" />
          <h2 className="mt-4 text-xl font-semibold">{t("publish.empty")}</h2>
          <p className="mx-auto mt-2 max-w-lg text-sm leading-6 text-muted-foreground">{t("publish.emptyDetail")}</p>
          <button type="button" onClick={() => navigateTo("/projects")} className="focus-ring mt-5 inline-flex h-11 items-center gap-2 rounded-md bg-accent px-4 text-sm font-semibold text-accent-foreground">
            {t("nav.projects")}
          </button>
        </section>
      ) : (
        <>
          <section className="workbench-panel rounded-lg p-5 sm:p-6">
            <div className="flex flex-col gap-2 sm:flex-row sm:items-end sm:justify-between">
              <div className="min-w-0">
                <p className="text-sm text-muted-foreground">{t("publish.currentNovel")}</p>
                <h2 className="mt-1 truncate text-xl font-semibold">{currentNovelName}</h2>
              </div>
              <span className="text-sm text-muted-foreground">{isLoading ? t("common.loading") : t("publish.chapterCount", { count: chapters.length })}</span>
            </div>
            <div className="mt-5 flex flex-wrap gap-3">
              {(["md", "txt", "json"] as NovelExportFormat[]).map((format) => (
                <button key={format} type="button" onClick={() => void handleExport(format)} disabled={Boolean(exporting)} className="focus-ring inline-flex h-11 items-center gap-2 rounded-md bg-accent px-4 text-sm font-semibold text-accent-foreground disabled:cursor-not-allowed disabled:opacity-60">
                  <Download aria-hidden="true" className="h-4 w-4" />
                  {exporting === format ? t("publish.exporting") : t(exportLabels[format])}
                </button>
              ))}
            </div>
          </section>

          {message ? <p role="status" className="rounded-md border border-pass/30 bg-pass/10 p-4 text-sm font-semibold text-pass">{message}</p> : null}
          {error ? <p role="alert" className="rounded-md border border-blocker/30 bg-blocker/10 p-4 text-sm font-semibold text-blocker">{error}</p> : null}

          <section className="workbench-panel rounded-lg p-5 sm:p-6">
            <div className="flex items-center gap-2 text-sm font-semibold"><FileText aria-hidden="true" className="h-4 w-4 text-muted-foreground" />{t("publish.chapterList")}</div>
            {chapters.length === 0 ? <p className="mt-4 text-sm text-muted-foreground">{t("publish.noChapters")}</p> : (
              <div className="mt-4 divide-y divide-border">
                {chapters.map((chapter) => <div key={chapter.chapter_id} className="flex flex-col gap-2 py-3 sm:flex-row sm:items-center sm:justify-between"><span className="font-medium">{t("publish.chapterLabel", { number: chapter.chapter_number })} · {chapter.title}</span><span className="text-sm text-muted-foreground">{t("publish.wordCount", { count: chapter.word_count })} · {formatStatus(language, chapter.status)}</span></div>)}
              </div>
            )}
          </section>
        </>
      )}
    </div>
  );
}
