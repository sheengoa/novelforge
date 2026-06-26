import {
  BarChart3,
  BookOpenText,
  FilePenLine,
  LayoutDashboard,
  Settings,
  ShieldAlert,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { clsx } from "clsx";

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
  const currentNovelName = useSessionStore((state) => state.currentNovelName);
  const currentPage = useSessionStore((state) => state.currentPage);
  const setCurrentPage = useSessionStore((state) => state.setCurrentPage);
  const activeLabel = navigationItems.find((item) => item.page === currentPage)?.label ?? "Dashboard";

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
                {currentNovelName} - {activeLabel}
              </p>
            </div>
          </div>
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
        {children}
      </main>
    </div>
  );
}
