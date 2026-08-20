import {
  BarChart3,
  BookOpenText,
  BookOpen,
  Moon,
  FilePenLine,
  LayoutDashboard,
  Plus,
  Settings,
  ShieldAlert,
  Sun,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { useEffect, useRef, useState } from "react";
import { clsx } from "clsx";

import { createNovel, listNovels, type NovelSummary } from "../api/client";
import { useI18n, type TranslationKey } from "../i18n";
import { useSessionStore, type WorkbenchPage } from "../stores/sessionStore";

type NavigationItem = {
  labelKey: TranslationKey;
  icon: LucideIcon;
  page: WorkbenchPage;
};

const navigationItems: NavigationItem[] = [
  { labelKey: "nav.dashboard", icon: LayoutDashboard, page: "dashboard" },
  { labelKey: "nav.plotLines", icon: BarChart3, page: "plot-lines" },
  { labelKey: "nav.worldBible", icon: BookOpen, page: "world-bible" },
  { labelKey: "nav.editor", icon: FilePenLine, page: "editor" },
  { labelKey: "nav.review", icon: ShieldAlert, page: "review" },
  { labelKey: "nav.settings", icon: Settings, page: "settings" },
];

type AppShellProps = {
  children: ReactNode;
};

function NavigationButton({
  item,
  active,
  label,
  onNavigate,
}: {
  item: NavigationItem;
  active: boolean;
  label: string;
  onNavigate: (page: WorkbenchPage) => void;
}) {
  const Icon = item.icon;

  return (
    <button
      type="button"
      aria-label={label}
      aria-current={active ? "page" : undefined}
      onClick={() => onNavigate(item.page)}
      title={label}
      className={clsx(
        "group relative flex h-11 w-11 shrink-0 items-center justify-center gap-3 rounded-md border px-0 text-muted-foreground transition md:w-full md:justify-start md:px-3",
        "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2",
        active
          ? "border-white/[0.04] bg-white/[0.075] text-foreground"
          : "border-transparent hover:border-border hover:bg-surface-raised hover:text-foreground",
      )}
    >
      <Icon aria-hidden="true" className="h-5 w-5" strokeWidth={2} />
      <span
        aria-hidden="true"
        data-label={label}
        className="nav-label hidden text-sm font-medium md:inline"
      />
    </button>
  );
}

export function AppShell({ children }: AppShellProps) {
  const { language, t, toggleLanguage } = useI18n();
  const currentNovelId = useSessionStore((state) => state.currentNovelId);
  const currentNovelName = useSessionStore((state) => state.currentNovelName);
  const currentPage = useSessionStore((state) => state.currentPage);
  const theme = useSessionStore((state) => state.theme);
  const toasts = useSessionStore((state) => state.toasts);
  const setCurrentNovel = useSessionStore((state) => state.setCurrentNovel);
  const setCurrentPage = useSessionStore((state) => state.setCurrentPage);
  const setTheme = useSessionStore((state) => state.setTheme);
  const dismissToast = useSessionStore((state) => state.dismissToast);
  const [novels, setNovels] = useState<NovelSummary[]>([]);
  const [isLoadingNovels, setIsLoadingNovels] = useState(true);
  const dialogRef = useRef<HTMLDivElement>(null);
  const [isCreatingNovel, setIsCreatingNovel] = useState(false);
  const [title, setTitle] = useState("");
  const [targetReader, setTargetReader] = useState("");
  const [longTermPromise, setLongTermPromise] = useState("");

  // Focus-trap the create-novel dialog
  useEffect(() => {
    if (!isCreatingNovel) return;
    const dialog = dialogRef.current;
    if (!dialog) return;

    const previousFocus = document.activeElement as HTMLElement | null;

    // Focus first input on open
    const firstInput = dialog.querySelector<HTMLInputElement>("input, textarea, button");
    firstInput?.focus();

    function handleKeyDown(event: KeyboardEvent) {
      if (event.key !== "Tab") return;
      const focusable = dialog!.querySelectorAll<HTMLElement>(
        "input, textarea, button, [tabindex]:not([tabindex='-1'])",
      );
      if (focusable.length === 0) return;
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    }

    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("keydown", handleKeyDown);
      previousFocus?.focus();
    };
  }, [isCreatingNovel]);

  const activeLabel = t(
    navigationItems.find((item) => item.page === currentPage)?.labelKey ?? "nav.dashboard",
  );

  useEffect(() => {
    let active = true;

    async function loadNovels() {
      setIsLoadingNovels(true);

      try {
        const response = await listNovels();

        if (!active) {
          return;
        }

        setNovels(response.novels);

        const selectedNovel = response.novels.find((novel) => novel.novel_id === currentNovelId);

        if (response.novels.length > 0 && !selectedNovel) {
          const [firstNovel] = response.novels;
          setCurrentNovel(firstNovel.novel_id, firstNovel.title);
        }
      } catch {
        if (active) {
          setNovels([]);
        }
      } finally {
        if (active) {
          setIsLoadingNovels(false);
        }
      }
    }

    void loadNovels();

    return () => {
      active = false;
    };
  }, [currentNovelId, setCurrentNovel]);

  async function handleCreateNovel(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();

    const created = await createNovel({
      title: title.trim(),
      target_reader: targetReader.trim(),
      long_term_promise: longTermPromise.trim(),
    });
    const nextNovel = {
      novel_id: created.novel_id,
      title: created.title,
      genre: "xuanhuan",
      status: "drafting",
    };

    setNovels((current) => [nextNovel, ...current]);
    setCurrentNovel(created.novel_id, created.title);
    setIsCreatingNovel(false);
    setTitle("");
    setTargetReader("");
    setLongTermPromise("");
  }

  const showNewNovelEntry = !isLoadingNovels && novels.length === 0;
  const currentNovelLabel = currentNovelName || t("app.noNovel");
  const languageLabel = t("language.next");
  const nextTheme = theme === "dark" ? "light" : "dark";

  return (
    <div className="min-h-dvh bg-background text-foreground">
      <a
        href="#main-content"
        className="sr-only focus:not-sr-only focus:fixed focus:left-4 focus:top-4 focus:z-50 focus:rounded-md focus:bg-foreground focus:px-4 focus:py-2 focus:text-background"
      >
        {t("app.skip")}
      </a>

      <aside className="fixed inset-y-0 left-0 z-30 hidden w-[230px] flex-col border-r border-border bg-[#000405] px-5 py-5 md:flex">
        <div className="flex h-12 items-center gap-3">
          <div
            aria-label={t("app.name")}
            className="flex h-9 w-9 items-center justify-center rounded-md border border-border bg-surface-raised text-foreground"
          >
            <BookOpenText aria-hidden="true" className="h-4 w-4" />
          </div>
          <span className="text-sm font-semibold">NovelForge</span>
        </div>
        <section className="mt-5 rounded-2xl border border-border bg-surface px-4 py-5">
          <p className="break-words text-sm font-semibold leading-6">项目 · {currentNovelLabel}</p>
          <p className="mt-1 text-xs text-muted-foreground">本地小说项目</p>
        </section>
        <section className="mt-4 rounded-2xl border border-border bg-surface px-4 py-5">
          <p className="text-2xl font-semibold">{novels.length}</p>
          <p className="mt-1 text-xs text-muted-foreground">本地小说 · SQLite</p>
          <button
            type="button"
            aria-label={t("novel.new")}
            tabIndex={-1}
            onClick={() => setIsCreatingNovel(true)}
            className="focus-ring mt-4 inline-flex h-9 items-center justify-center gap-2 rounded-full border border-border px-3 text-xs font-semibold hover:bg-surface-raised"
          >
            <Plus aria-hidden="true" className="h-4 w-4" />
            {t("novel.new")}
          </button>
        </section>
        <nav aria-label={t("app.primary")} className="mt-4 flex flex-1 flex-col gap-1.5">
          {navigationItems.map((item) => (
            <NavigationButton
              key={item.page}
              item={item}
              label={t(item.labelKey)}
              active={item.page === currentPage}
              onNavigate={setCurrentPage}
            />
          ))}
        </nav>
        <div className="flex items-center gap-2 border-t border-border pt-4">
          <button
            type="button"
            aria-label="切换主题"
            title="切换主题"
            onClick={() => setTheme(nextTheme)}
            className="focus-ring flex h-10 w-10 items-center justify-center rounded-full border border-border bg-surface text-muted-foreground transition hover:text-foreground"
          >
            {theme === "dark" ? (
              <Sun aria-hidden="true" className="h-5 w-5" />
            ) : (
              <Moon aria-hidden="true" className="h-5 w-5" />
            )}
          </button>
          <button
            type="button"
            aria-label={languageLabel}
            title={languageLabel}
            onClick={toggleLanguage}
            className="focus-ring flex h-10 w-10 items-center justify-center rounded-full border border-border bg-surface text-xs font-semibold text-muted-foreground transition hover:text-foreground"
          >
            {language === "en" ? "中" : "En"}
          </button>
          <button
            type="button"
            aria-label="快捷入口"
            title="快捷入口"
            onClick={() => setIsCreatingNovel(true)}
            className="focus-ring ml-auto flex h-10 w-10 items-center justify-center rounded-full border border-border bg-surface text-muted-foreground transition hover:text-foreground"
          >
            <Plus aria-hidden="true" className="h-5 w-5" />
          </button>
        </div>
      </aside>

      <div className="fixed left-[230px] right-0 top-0 z-20 hidden h-16 items-center justify-between border-b border-border bg-background/95 px-8 text-xs text-muted-foreground backdrop-blur md:flex">
        <span>NovelForge Creative System</span>
        <span className="rounded-full border border-border px-3 py-1.5">本地工作台</span>
      </div>

      <header className="sticky top-0 z-20 border-b border-border bg-background/95 backdrop-blur md:hidden">
        <div className="flex min-h-16 items-center justify-between gap-3 px-4">
          <div className="flex min-w-0 items-center gap-3">
            <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-md border border-border bg-surface-raised">
              <BookOpenText aria-hidden="true" className="h-5 w-5" />
            </div>
            <div className="min-w-0">
              <p className="truncate text-sm font-semibold">NovelForge</p>
              <p className="truncate text-xs text-muted-foreground">
                {currentNovelLabel} - {activeLabel}
              </p>
            </div>
          </div>
          {showNewNovelEntry ? (
            <button
              type="button"
              aria-label="移动端新建小说"
              onClick={() => setIsCreatingNovel(true)}
              className="focus-ring inline-flex h-10 items-center justify-center gap-2 rounded-md border border-border bg-surface-raised px-3 text-sm font-semibold"
            >
              <Plus aria-hidden="true" className="h-4 w-4" />
              {t("novel.new")}
            </button>
          ) : null}
        </div>
        <nav aria-label={t("app.primary")} className="flex gap-2 overflow-x-auto px-4 pb-3">
          {navigationItems.map((item) => (
            <div key={item.page} className="flex shrink-0 justify-center">
              <NavigationButton
                item={item}
                label={t(item.labelKey)}
                active={item.page === currentPage}
                onNavigate={setCurrentPage}
              />
            </div>
          ))}
        </nav>
      </header>

      <main id="main-content" className="min-w-0 md:pl-[230px] md:pt-16">
        {showNewNovelEntry ? (
          <div className="border-b border-border bg-surface px-4 py-3 md:hidden">
            <button
              type="button"
              onClick={() => setIsCreatingNovel(true)}
              className="focus-ring inline-flex h-10 items-center justify-center gap-2 rounded-md border border-border bg-surface-raised px-3 text-sm font-semibold"
            >
              <Plus aria-hidden="true" className="h-4 w-4" />
              {t("novel.new")}
            </button>
          </div>
        ) : null}
        {children}
      </main>

      {isCreatingNovel ? (
        <div
          ref={dialogRef}
          role="dialog"
          aria-modal="true"
          aria-labelledby="new-novel-title"
          className="fixed inset-0 z-50 flex items-center justify-center bg-background/80 p-4 backdrop-blur"
        >
          <form
            onSubmit={handleCreateNovel}
            className="w-full max-w-md rounded-lg border border-border bg-surface p-5 shadow-panel"
          >
            <h2 id="new-novel-title" className="text-xl font-semibold">
              {t("novel.new")}
            </h2>
            <div className="mt-5 grid gap-4">
              <label className="grid gap-2 text-sm font-medium">
                {t("novel.title")}
                <input
                  aria-label={t("novel.title")}
                  value={title}
                  onChange={(event) => setTitle(event.target.value)}
                  className="focus-ring h-11 rounded-md border border-border bg-background px-3 text-sm"
                  required
                />
              </label>
              <label className="grid gap-2 text-sm font-medium">
                {t("novel.targetReader")}
                <input
                  aria-label={t("novel.targetReader")}
                  value={targetReader}
                  onChange={(event) => setTargetReader(event.target.value)}
                  className="focus-ring h-11 rounded-md border border-border bg-background px-3 text-sm"
                  required
                />
              </label>
              <label className="grid gap-2 text-sm font-medium">
                {t("novel.longTermPromise")}
                <textarea
                  aria-label={t("novel.longTermPromise")}
                  value={longTermPromise}
                  onChange={(event) => setLongTermPromise(event.target.value)}
                  className="focus-ring min-h-24 rounded-md border border-border bg-background px-3 py-2 text-sm"
                  required
                />
              </label>
            </div>
            <div className="mt-5 flex justify-end gap-3">
              <button
                type="button"
                onClick={() => setIsCreatingNovel(false)}
                className="focus-ring inline-flex h-10 items-center justify-center rounded-md border border-border px-3 text-sm font-semibold"
              >
                {t("common.cancel")}
              </button>
              <button
                type="submit"
                className="focus-ring inline-flex h-10 items-center justify-center rounded-md bg-accent px-3 text-sm font-semibold text-accent-foreground"
              >
                {t("common.create")}
              </button>
            </div>
          </form>
        </div>
      ) : null}

      {toasts.length > 0 ? (
        <div
          aria-label="通知"
          className="fixed right-4 top-4 z-50 grid w-[min(24rem,calc(100vw-2rem))] gap-3"
        >
          {toasts.map((toast) => (
            <div
              key={toast.id}
              role="status"
              className={clsx(
                "rounded-md border bg-surface px-4 py-3 text-sm font-semibold shadow-panel",
                toast.tone === "success" && "border-pass/30 text-pass",
                toast.tone === "warning" && "border-risk/30 text-risk-foreground",
                toast.tone === "error" && "border-blocker/30 text-blocker",
              )}
            >
              <div className="flex items-start justify-between gap-3">
                <span>{toast.message}</span>
                <button
                  type="button"
                  aria-label="关闭通知"
                  onClick={() => dismissToast(toast.id)}
                  className="focus-ring -mr-1 inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:text-foreground"
                >
                  ×
                </button>
              </div>
            </div>
          ))}
        </div>
      ) : null}
    </div>
  );
}
