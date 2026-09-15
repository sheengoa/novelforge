import { FolderOpen, Plus, RefreshCw } from "lucide-react";
import { useEffect, useState } from "react";

import { listNovels, type NovelSummary } from "../api/client";
import { formatGenre, formatStatus, useI18n } from "../i18n";
import { navigateTo, requestCreateNovel } from "../app/navigation";
import { useSessionStore } from "../stores/sessionStore";

export function Projects() {
  const { language, t } = useI18n();
  const currentNovelId = useSessionStore((state) => state.currentNovelId);
  const setCurrentNovel = useSessionStore((state) => state.setCurrentNovel);
  const [novels, setNovels] = useState<NovelSummary[]>([]);
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);

  useEffect(() => {
    let active = true;

    async function loadProjects() {
      setIsLoading(true);
      setError(null);
      try {
        const response = await listNovels();
        if (active) setNovels(response.novels);
      } catch (loadError) {
        if (active) {
          setError(
            loadError instanceof Error
              ? loadError.message
              : language === "zh"
                ? "项目列表暂时不可用。"
                : "Projects are temporarily unavailable.",
          );
        }
      } finally {
        if (active) setIsLoading(false);
      }
    }

    void loadProjects();
    return () => {
      active = false;
    };
  }, [language, reloadKey]);

  function refreshProjects() {
    setReloadKey((current) => current + 1);
  }

  function openNovel(novel: NovelSummary) {
    setCurrentNovel(novel.novel_id, novel.title);
    navigateTo(`/studio/novel/${novel.novel_id}`);
  }

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-6 px-4 py-6 sm:px-6 lg:px-8 lg:py-8">
      <section className="flex flex-col gap-4 border-b border-border pb-6 sm:flex-row sm:items-end sm:justify-between">
        <div className="min-w-0">
          <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
            <FolderOpen aria-hidden="true" className="h-4 w-4" />
            {t("projects.kicker")}
          </div>
          <h1 className="mt-2 text-3xl font-semibold leading-tight sm:text-4xl">
            {t("projects.title")}
          </h1>
          <p className="mt-3 max-w-2xl text-base leading-7 text-muted-foreground">
            {t("projects.description")}
          </p>
        </div>
        <div className="flex flex-wrap gap-3">
          <button
            type="button"
            onClick={requestCreateNovel}
            className="focus-ring inline-flex h-11 items-center justify-center gap-2 rounded-md bg-accent px-4 text-sm font-semibold text-accent-foreground"
          >
            <Plus aria-hidden="true" className="h-4 w-4" />
            {t("novel.new")}
          </button>
          <button
            type="button"
            onClick={refreshProjects}
            aria-label={t("projects.refresh")}
            title={t("projects.refresh")}
            className="focus-ring inline-flex h-11 w-11 items-center justify-center rounded-md border border-border bg-surface text-muted-foreground hover:text-foreground"
          >
            <RefreshCw aria-hidden="true" className="h-4 w-4" />
          </button>
        </div>
      </section>

      {error ? (
        <section role="alert" className="flex flex-wrap items-center justify-between gap-3 rounded-md border border-blocker/30 bg-blocker/10 p-4 text-sm font-semibold text-blocker">
          <span>{error}</span>
          <button type="button" onClick={refreshProjects} className="focus-ring rounded-md border border-blocker/30 px-3 py-2">
            {t("common.retry")}
          </button>
        </section>
      ) : null}

      {isLoading ? (
        <section className="workbench-panel rounded-lg p-6 text-sm text-muted-foreground">
          {t("projects.loading")}
        </section>
      ) : novels.length === 0 ? (
        <section className="workbench-panel rounded-lg p-8 text-center">
          <FolderOpen aria-hidden="true" className="mx-auto h-8 w-8 text-muted-foreground" />
          <h2 className="mt-4 text-xl font-semibold">{t("projects.empty")}</h2>
          <p className="mx-auto mt-2 max-w-lg text-sm leading-6 text-muted-foreground">
            {t("projects.emptyDetail")}
          </p>
          <button type="button" onClick={requestCreateNovel} className="focus-ring mt-5 inline-flex h-11 items-center gap-2 rounded-md bg-accent px-4 text-sm font-semibold text-accent-foreground">
            <Plus aria-hidden="true" className="h-4 w-4" />
            {t("novel.new")}
          </button>
        </section>
      ) : (
        <section className="grid gap-4 md:grid-cols-2 xl:grid-cols-3">
          {novels.map((novel) => (
            <article key={novel.novel_id} className="workbench-panel flex min-h-52 flex-col rounded-lg p-5">
              <div className="flex items-start justify-between gap-4">
                <div className="min-w-0">
                  <p className="truncate text-lg font-semibold">{novel.title}</p>
                  {/* 题材原始 key（如 xuanhuan）转中文标签，未知 key 回退显示原值。 */}
                  <p className="mt-2 text-sm text-muted-foreground">{novel.genre ? formatGenre(language, novel.genre) : t("projects.unknownGenre")}</p>
                </div>
                <span className="shrink-0 rounded-md border border-border bg-surface-raised px-2 py-1 text-xs text-muted-foreground">
                  {novel.status ? formatStatus(language, novel.status) : t("common.unknown")}
                </span>
              </div>
              <div className="mt-auto flex items-center justify-between gap-3 pt-8">
                <span className="truncate text-xs text-muted-foreground">
                  {currentNovelId === novel.novel_id ? t("projects.current") : t("projects.available")}
                </span>
                <button type="button" onClick={() => openNovel(novel)} className="focus-ring inline-flex h-10 items-center gap-2 rounded-md border border-border px-3 text-sm font-semibold hover:bg-surface-raised">
                  {t("projects.open")}
                </button>
              </div>
            </article>
          ))}
        </section>
      )}
    </div>
  );
}
