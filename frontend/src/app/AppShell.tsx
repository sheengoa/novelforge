import {
  BarChart3,
  BookOpenText,
  FilePenLine,
  LayoutDashboard,
  Plus,
  Settings,
  ShieldAlert,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { useEffect, useState } from "react";
import { clsx } from "clsx";

import { createNovel, listNovels, type NovelSummary } from "../api/client";
import { useSessionStore, type WorkbenchPage } from "../stores/sessionStore";

type NavigationItem = {
  label: string;
  icon: LucideIcon;
  page: WorkbenchPage;
};

const navigationItems: NavigationItem[] = [
  { label: "Dashboard", icon: LayoutDashboard, page: "dashboard" },
  { label: "Plot lines", icon: BarChart3, page: "plot-lines" },
  { label: "Editor", icon: FilePenLine, page: "editor" },
  { label: "Review", icon: ShieldAlert, page: "review" },
  { label: "Settings", icon: Settings, page: "settings" },
];

type AppShellProps = {
  children: ReactNode;
};

function NavigationButton({
  item,
  active,
  onNavigate,
}: {
  item: NavigationItem;
  active: boolean;
  onNavigate: (page: WorkbenchPage) => void;
}) {
  const Icon = item.icon;

  return (
    <button
      type="button"
      aria-label={item.label}
      aria-current={active ? "page" : undefined}
      onClick={() => onNavigate(item.page)}
      title={item.label}
      className={clsx(
        "group relative flex h-11 w-11 shrink-0 items-center justify-center rounded-md border text-muted-foreground transition",
        "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent focus-visible:ring-offset-2 focus-visible:ring-offset-background",
        active
          ? "border-accent bg-accent text-accent-foreground"
          : "border-transparent hover:border-border hover:bg-surface-raised hover:text-foreground",
      )}
    >
      <Icon aria-hidden="true" className="h-5 w-5" strokeWidth={2} />
      {active ? (
        <span className="absolute -right-3 hidden h-6 w-1 rounded-full bg-accent md:block" />
      ) : null}
    </button>
  );
}

export function AppShell({ children }: AppShellProps) {
  const currentNovelId = useSessionStore((state) => state.currentNovelId);
  const currentNovelName = useSessionStore((state) => state.currentNovelName);
  const currentPage = useSessionStore((state) => state.currentPage);
  const setCurrentNovel = useSessionStore((state) => state.setCurrentNovel);
  const setCurrentPage = useSessionStore((state) => state.setCurrentPage);
  const [novels, setNovels] = useState<NovelSummary[]>([]);
  const [isLoadingNovels, setIsLoadingNovels] = useState(true);
  const [isCreatingNovel, setIsCreatingNovel] = useState(false);
  const [title, setTitle] = useState("");
  const [targetReader, setTargetReader] = useState("");
  const [longTermPromise, setLongTermPromise] = useState("");
  const activeLabel = navigationItems.find((item) => item.page === currentPage)?.label ?? "Dashboard";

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
  const currentNovelLabel = currentNovelName || "No novel selected";

  return (
    <div className="min-h-dvh bg-background text-foreground">
      <a
        href="#main-content"
        className="sr-only focus:not-sr-only focus:fixed focus:left-4 focus:top-4 focus:z-50 focus:rounded-md focus:bg-foreground focus:px-4 focus:py-2 focus:text-background"
      >
        Skip to main content
      </a>

      <aside className="fixed inset-y-0 left-0 z-30 hidden w-20 border-r border-border bg-surface md:flex md:flex-col md:items-center">
        <div className="flex h-20 w-full items-center justify-center border-b border-border">
          <div
            aria-label="NovelForge"
            className="flex h-11 w-11 items-center justify-center rounded-md border border-border bg-surface-raised text-foreground"
          >
            <BookOpenText aria-hidden="true" className="h-5 w-5" />
          </div>
        </div>
        <nav aria-label="Primary" className="flex flex-1 flex-col items-center gap-3 px-4 py-6">
          {navigationItems.map((item) => (
            <NavigationButton
              key={item.label}
              item={item}
              active={item.page === currentPage}
              onNavigate={setCurrentPage}
            />
          ))}
        </nav>
        <div className="border-t border-border p-4">
          <button
            type="button"
            aria-label="New novel"
            title="New novel"
            onClick={() => setIsCreatingNovel(true)}
            className="focus-ring flex h-11 w-11 items-center justify-center rounded-md border border-border bg-surface-raised text-muted-foreground transition hover:border-accent hover:text-foreground"
          >
            <Plus aria-hidden="true" className="h-5 w-5" />
          </button>
        </div>
      </aside>

      <header className="sticky top-0 z-20 border-b border-border bg-surface/95 backdrop-blur md:hidden">
        <div className="flex min-h-16 items-center justify-between gap-3 px-4">
          <div className="flex min-w-0 items-center gap-3">
            <div className="flex h-11 w-11 shrink-0 items-center justify-center rounded-md border border-border bg-surface-raised">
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
              onClick={() => setIsCreatingNovel(true)}
              className="focus-ring inline-flex h-10 items-center justify-center gap-2 rounded-md border border-border bg-surface-raised px-3 text-sm font-semibold"
            >
              <Plus aria-hidden="true" className="h-4 w-4" />
              New novel
            </button>
          ) : null}
        </div>
        <nav aria-label="Primary" className="grid grid-cols-5 gap-2 px-4 pb-3">
          {navigationItems.map((item) => (
            <div key={item.label} className="flex min-w-0 justify-center">
              <NavigationButton
                item={item}
                active={item.page === currentPage}
                onNavigate={setCurrentPage}
              />
            </div>
          ))}
        </nav>
      </header>

      <main id="main-content" className="min-w-0 md:pl-20">
        {showNewNovelEntry ? (
          <div className="border-b border-border bg-surface px-4 py-3 md:hidden">
            <button
              type="button"
              onClick={() => setIsCreatingNovel(true)}
              className="focus-ring inline-flex h-10 items-center justify-center gap-2 rounded-md border border-border bg-surface-raised px-3 text-sm font-semibold"
            >
              <Plus aria-hidden="true" className="h-4 w-4" />
              New novel
            </button>
          </div>
        ) : null}
        {children}
      </main>

      {isCreatingNovel ? (
        <div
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
              New novel
            </h2>
            <div className="mt-5 grid gap-4">
              <label className="grid gap-2 text-sm font-medium">
                Title
                <input
                  value={title}
                  onChange={(event) => setTitle(event.target.value)}
                  className="focus-ring h-11 rounded-md border border-border bg-background px-3 text-sm"
                  required
                />
              </label>
              <label className="grid gap-2 text-sm font-medium">
                Target reader
                <input
                  value={targetReader}
                  onChange={(event) => setTargetReader(event.target.value)}
                  className="focus-ring h-11 rounded-md border border-border bg-background px-3 text-sm"
                  required
                />
              </label>
              <label className="grid gap-2 text-sm font-medium">
                Long-term promise
                <textarea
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
                Cancel
              </button>
              <button
                type="submit"
                className="focus-ring inline-flex h-10 items-center justify-center rounded-md bg-accent px-3 text-sm font-semibold text-accent-foreground"
              >
                Create
              </button>
            </div>
          </form>
        </div>
      ) : null}
    </div>
  );
}
