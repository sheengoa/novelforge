import { Moon, Plus, Sun } from "lucide-react";
import type { ReactNode } from "react";
import { useEffect, useRef, useState } from "react";
import { clsx } from "clsx";

import { createNovel, listNovels, type NovelSummary } from "../api/client";
import { SheengoIcon } from "../components/SheengoIcon";
import { useI18n, type TranslationKey } from "../i18n";
import { useSessionStore, type WorkbenchPage } from "../stores/sessionStore";

type NavigationItem = {
  labelKey: TranslationKey;
  icon: Parameters<typeof SheengoIcon>[0]["name"];
  href: string;
  page?: WorkbenchPage;
  activePage?: WorkbenchPage;
};

const navigationItems: NavigationItem[] = [
  { labelKey: "nav.dashboard", icon: "dashboard", href: "/dashboard", page: "dashboard", activePage: "dashboard" },
  { labelKey: "nav.projects", icon: "project", href: "/projects" },
  { labelKey: "nav.novel", icon: "novel", href: "/studio/novel", page: "editor", activePage: "editor" },
  { labelKey: "nav.music", icon: "music", href: "/studio/music" },
  { labelKey: "nav.comic", icon: "comic", href: "/studio/comic" },
  { labelKey: "nav.commerce", icon: "commerce", href: "/studio/ecom" },
  { labelKey: "nav.publish", icon: "publish", href: "/studio/publish" },
  { labelKey: "nav.settings", icon: "settings", href: "/settings", page: "settings", activePage: "settings" },
];

type AppShellProps = {
  children: ReactNode;
};

function NavigationButton({
  item,
  active,
  label,
  href,
  onNavigate,
}: {
  item: NavigationItem;
  active: boolean;
  label: string;
  href: string;
  onNavigate: (page?: WorkbenchPage) => void;
}) {
  const Icon = item.icon;

  return (
    <a
      href={href}
      onClick={(event) => {
        if (item.page) {
          event.preventDefault();
          onNavigate(item.page);
        }
      }}
      className={clsx(
        "flex items-center gap-3 rounded-[11px] px-3 py-2.5 text-sm transition max-lg:shrink-0",
        "focus-visible:outline focus-visible:outline-2 focus-visible:outline-accent focus-visible:outline-offset-2",
        active
          ? "bg-white/[0.055] text-foreground shadow-[inset_0_1px_0_rgba(255,255,255,0.03)]"
          : "text-text-secondary hover:bg-white/[0.035] hover:text-text-primary",
      )}
    >
      <span className={clsx("flex h-6 w-6 items-center justify-center rounded-md text-[11px]", active ? "bg-white/[0.08] text-text-primary" : "bg-white/[0.035] text-text-tertiary")}>
        <SheengoIcon name={item.icon} className="h-3.5 w-3.5" />
      </span>
      {label}
    </a>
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
  const [progressExpanded, setProgressExpanded] = useState(false);
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const effectCanvasRef = useRef<HTMLCanvasElement>(null);
  const parityProfileName =
    typeof window !== "undefined"
      ? (window as Window & { __NOVEL_PARITY_PROFILE__?: string }).__NOVEL_PARITY_PROFILE__
      : undefined;
  const profileName = parityProfileName || currentNovelName;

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

  const isNovelRoute =
    typeof window !== "undefined" && /\/studio\/novel(?:\/|$)/.test(window.location.pathname);
  const effectiveCurrentPage = isNovelRoute ? "editor" : currentPage;
  useEffect(() => {
    let active = true;

    const routeNovelId = window.location.pathname.match(/\/studio\/novel\/([^/]+)/)?.[1] ?? null;
    if (routeNovelId) {
      const routeNovelName = currentNovelId === routeNovelId ? currentNovelName : "Parity 冻结小说";
      setCurrentNovel(routeNovelId, routeNovelName);
      setCurrentPage("editor");
      setNovels([]);
      setIsLoadingNovels(false);
      return () => {
        active = false;
      };
    }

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
  }, [currentNovelId, currentNovelName, setCurrentNovel]);

  useEffect(() => {
    const canvas = effectCanvasRef.current;
    if (!canvas) return;

    const resize = () => {
      const pixelRatio = window.devicePixelRatio || 1;
      canvas.width = Math.round(window.innerWidth * pixelRatio);
      canvas.height = Math.round(window.innerHeight * pixelRatio);
      canvas.style.width = `${window.innerWidth}px`;
      canvas.style.height = `${window.innerHeight}px`;
    };

    resize();
    window.addEventListener("resize", resize);
    return () => window.removeEventListener("resize", resize);
  }, []);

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

  const showNewNovelEntry = !isNovelRoute && !isLoadingNovels && novels.length === 0;
  const languageLabel = t("language.next");
  const nextTheme = theme === "dark" ? "light" : "dark";

  return (
    <>
    <div className="sg-page min-h-dvh text-text-primary" data-particle-density-from="80" data-particle-density-to="40" data-particle-density-duration-ms="300" data-effect-tier="1">
      {!isNovelRoute ? <a href="#main-content" className="sr-only focus:not-sr-only focus-ring fixed left-3 top-3 z-50 rounded-md bg-surface px-3 py-2 text-sm">跳到主内容</a> : null}
      <div className="sg-effect-field" data-effect-tier="1" data-effect-label="Lv1 静默" data-mouse-glow="false" data-custom-cursor="false" data-page-transition="false" data-particle-mode="full" data-pointer-motion="direct" data-scroll-linked-motion="true" style={{ "--effect-glow-radius": "0px" } as React.CSSProperties} aria-hidden="true">
        <canvas ref={effectCanvasRef} className="sg-effect-canvas" data-particle-count="0" />
      </div>
      <div className="fixed left-0 top-0 z-40 hidden h-dvh w-20 items-center lg:flex" data-sidebar-collapse-hotzone="true">
        <button type="button" aria-label={sidebarCollapsed ? "展开侧栏" : "收起侧栏"} aria-expanded={!sidebarCollapsed} aria-hidden={!sidebarCollapsed} tabIndex={sidebarCollapsed ? 0 : -1} data-sidebar-toggle="true" onClick={() => setSidebarCollapsed((collapsed) => !collapsed)} className={clsx("group relative flex h-14 items-center overflow-hidden rounded-r-2xl border border-l-0 border-white/[0.12] bg-[#061014]/80 text-accent shadow-[0_18px_46px_rgba(0,0,0,0.42),inset_0_1px_0_rgba(255,255,255,0.08)] backdrop-blur-xl transition", sidebarCollapsed ? "pointer-events-auto" : "pointer-events-none")} style={{ width: sidebarCollapsed ? 54 : 44, opacity: sidebarCollapsed ? 0.46 : 0 }}>
          <span className="absolute inset-0 bg-[radial-gradient(circle_at_0%_50%,rgba(220,232,237,0.2),transparent_68%)] opacity-0 transition group-hover:opacity-100 group-focus:opacity-100" />
          <SheengoIcon name="chevronRight" className="relative ml-4 h-4 w-4" />
          <span className="relative ml-2 text-[10px] font-semibold uppercase tracking-[0.18em] text-text-secondary opacity-0 transition group-hover:opacity-100 group-focus:opacity-100">Menu</span>
        </button>
      </div>
      <div className="relative z-10 grid min-h-dvh grid-cols-1 transition-[grid-template-columns] duration-500 ease-out lg:grid-cols-[var(--dashboard-sidebar-width)_minmax(0,1fr)]" data-sidebar-collapsed={String(sidebarCollapsed)} style={{ "--dashboard-sidebar-width": sidebarCollapsed ? "0px" : "230px" } as React.CSSProperties}>
      <aside data-sidebar-panel="true" className={clsx("relative h-dvh w-[230px] overflow-hidden border-r border-white/[0.08] bg-[#020506]/82 p-5 max-lg:h-auto max-lg:w-full max-lg:border-b max-lg:border-r-0 max-lg:p-4", sidebarCollapsed && "pointer-events-none opacity-0")}>
        <div className="mb-8 flex items-center justify-between gap-3 max-lg:mb-0">
          <a href="/" className="flex min-w-0 items-center gap-3">
            <span className="grid h-9 w-9 shrink-0 overflow-hidden rounded-xl bg-[#061017] shadow-[inset_0_1px_0_rgba(255,255,255,0.08),0_0_22px_rgba(226,237,243,0.075)]">
              <img src="/_next/image?url=%2Fsheengo.png&w=96&q=75" srcSet="/_next/image?url=%2Fsheengo.png&w=48&q=75 1x, /_next/image?url=%2Fsheengo.png&w=96&q=75 2x" alt="Sheengo" width={36} height={36} loading="lazy" decoding="async" style={{ color: "transparent", scale: "1.34", transform: "none" }} className="h-full w-full object-cover" />
            </span>
            <span className="truncate text-sm font-semibold">Sheengo</span>
          </a>
          <button type="button" aria-label="收起侧栏" aria-expanded={!sidebarCollapsed} tabIndex={0} data-sidebar-toggle="true" onClick={() => setSidebarCollapsed(true)} className="hidden h-8 w-8 shrink-0 place-items-center rounded-xl border border-white/[0.08] bg-white/[0.018] text-text-tertiary opacity-55 shadow-[inset_0_1px_0_rgba(255,255,255,0.04)] transition hover:border-white/[0.16] hover:bg-white/[0.04] hover:text-text-primary lg:grid">
            <SheengoIcon name="chevronLeft" className="h-4 w-4" />
          </button>
        </div>
        <div className="mb-[18px] rounded-[18px] border border-white/[0.08] bg-white/[0.018] p-4 max-lg:hidden">
          <button type="button" className="mb-3 grid w-full grid-cols-[42px_1fr] items-center gap-3 text-left" aria-expanded={progressExpanded} data-toggle-target="level-summary" onClick={() => setProgressExpanded((expanded) => !expanded)}>
            <div className="flex h-[42px] w-[42px] items-center justify-center rounded-[14px] border border-white/[0.16] bg-[#071015] text-accent shadow-[0_0_22px_rgba(220,232,237,0.08)]" data-effect-tier="1" data-badge-animated="false"><SheengoIcon name="level" className="h-5 w-5" /></div>
            <div><div className="text-sm font-semibold">{profileName}</div><div className="text-xs text-text-tertiary">Lv.{1} · {"星光"}</div></div>
          </button>
          {progressExpanded ? <div id="level-summary" className="overflow-hidden"><div className="mb-2 flex items-center justify-between text-xs"><span className="text-text-tertiary">升级进度</span><span className="text-accent tabular-nums">0 / 100 · 0%</span></div><div className="sg-progress"><span style={{ width: "0%" }} /></div></div> : null}
        </div>
        <div className="mb-[18px] rounded-[18px] border border-white/[0.08] bg-[radial-gradient(circle_at_86%_0%,rgba(211,194,143,0.07),transparent_42%),rgba(255,255,255,0.018)] p-4 max-lg:hidden">
          <div className="flex items-center gap-2 text-2xl font-bold tabular-nums">
            <SheengoIcon name="moonlight" className="h-5 w-5 text-accent" />
            0
          </div>
          <div className="mt-1 text-xs text-text-tertiary">月光余额 · 今日签到 +{2}</div>
          <a href="/settings" className="sg-button-quiet mt-4 h-9 px-4">充值与流水</a>
        </div>
        <nav className="space-y-1 max-lg:mt-4 max-lg:flex max-lg:gap-2 max-lg:overflow-x-auto max-lg:space-y-0">
          {navigationItems.map((item) => (
            <NavigationButton
              key={item.labelKey}
              item={item}
              label={t(item.labelKey)}
              href={item.page === "editor" && currentNovelId ? `/studio/novel/${currentNovelId}` : item.href}
              active={item.activePage === effectiveCurrentPage}
              onNavigate={(page) => { if (page) setCurrentPage(page); }}
            />
          ))}
        </nav>
        {!isNovelRoute ? <div className="absolute bottom-5 left-5 right-5 flex items-center gap-2 border-t border-border pt-4 max-lg:hidden">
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
            <span className="sr-only" />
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
        </div> : null}
      </aside>
      <div className="min-w-0">
      <header data-header-transition-from="landing-transparent" data-header-transition-to="dashboard-solid" className="sticky top-0 z-20 flex h-16 items-center justify-between border-b border-white/[0.08] bg-[#010405]/92 px-8 shadow-[0_16px_58px_rgba(0,0,0,0.2)]">
        <div className="sg-label">Sheengo Creative System</div>
        <a href="https://api.sheengo.com" className="sg-pill transition hover:border-white/[0.16] hover:text-foreground">API 中转站</a>
      </header>

      <main id="main-content" className="p-7 xl:p-9">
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
      </div>
      </div>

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
      <CookieConsentBanner />
    </div>
    <div
      aria-hidden="true"
      data-nextjs-dev-tools="true"
      style={{
        position: "fixed",
        left: 20,
        bottom: 20,
        zIndex: 2147483647,
        width: 36,
        height: 36,
        display: "flex",
        alignItems: "center",
        userSelect: "none",
        cursor: "pointer",
        scale: 1,
        backdropFilter: "blur(48px)",
        borderRadius: 9999,
        overflow: "hidden",
        background: "rgba(0,0,0,0.8)",
        boxShadow: "0 0 0 1px #171717, inset 0 0 0 1px rgba(255,255,255,0.14), 0px 16px 32px -8px rgba(0,0,0,0.24)",
      }}
    >
      <div style={{ display: "flex", alignItems: "center", width: 36, height: 32 }}>
        <button
          type="button"
          aria-label="Open Next.js Dev Tools"
          style={{ display: "flex", alignItems: "center", width: 32, height: 32, margin: "0 2px", padding: 0, border: 0, borderRadius: 9999, background: "transparent" }}
        >
          <svg width="40" height="40" viewBox="0 0 40 40" fill="none" aria-hidden="true" style={{ flexShrink: 0 }}>
            <g transform="translate(8.5, 13)">
              <path d="M13.3 15.2 L2.34 1 V12.6" fill="none" stroke="url(#novelforge-next-logo-0)" strokeWidth="1.86" mask="url(#novelforge-next-mask)" strokeDasharray="29.6" strokeDashoffset="0" />
              <path d="M11.825 1.5 V13.1" strokeWidth="1.86" stroke="url(#novelforge-next-logo-1)" strokeDasharray="11.6" strokeDashoffset="0" />
            </g>
            <defs>
              <linearGradient id="novelforge-next-logo-0" x1="9.95555" y1="11.1226" x2="15.4778" y2="17.9671" gradientUnits="userSpaceOnUse">
                <stop stopColor="white" />
                <stop offset="0.604072" stopColor="white" stopOpacity="0" />
                <stop offset="1" stopColor="white" stopOpacity="0" />
              </linearGradient>
              <linearGradient id="novelforge-next-logo-1" x1="11.8222" y1="1.40039" x2="11.791" y2="9.62542" gradientUnits="userSpaceOnUse">
                <stop stopColor="white" />
                <stop offset="1" stopColor="white" stopOpacity="0" />
              </linearGradient>
              <mask id="novelforge-next-mask">
                <rect width="100%" height="100%" fill="white" />
                <rect width="5" height="1.5" fill="black" />
              </mask>
            </defs>
          </svg>
        </button>
      </div>
    </div>
    </>
  );
}

function CookieConsentBanner() {
  const [visible, setVisible] = useState(false);
  useEffect(() => {
    const timer = window.setTimeout(() => setVisible(localStorage.getItem("sheengo_cookie_consent") === null), 800);
    return () => window.clearTimeout(timer);
  }, []);
  if (!visible) return null;
  return <section aria-label="Cookie 同意横幅" className="cookie-minibar"><p className="min-w-0 text-xs leading-5 text-muted-foreground">必要 Cookie 用于认证和安全。分析 Cookie 与营销 Cookie 默认关闭。<a href="/legal/privacy" className="ml-2 text-foreground underline-offset-4 hover:underline">隐私政策</a></p><div className="sr-only"><label>必要 Cookie<input type="checkbox" defaultChecked disabled aria-label="必要 Cookie 默认开启" /></label><label>分析 Cookie<input type="checkbox" readOnly aria-label="分析 Cookie" /></label><label>营销 Cookie<input type="checkbox" readOnly aria-label="营销 Cookie" /></label></div><button className="rounded-full bg-white px-5 py-2 text-xs font-semibold text-black" onClick={() => { localStorage.setItem("sheengo_cookie_consent", "1"); setVisible(false); }}>同意并保存</button></section>;
}
