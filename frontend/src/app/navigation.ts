import type { WorkbenchPage } from "../stores/sessionStore";

export const OPEN_CREATE_NOVEL_EVENT = "novelforge:open-create-novel";

export function navigateTo(path: string) {
  if (typeof window === "undefined") {
    return;
  }

  const target = path.startsWith("/") ? path : `/${path}`;
  if (`${window.location.pathname}${window.location.search}` !== target) {
    window.history.pushState({}, "", target);
  }
  window.dispatchEvent(new PopStateEvent("popstate"));
}

export function requestCreateNovel() {
  if (typeof window !== "undefined") {
    window.dispatchEvent(new Event(OPEN_CREATE_NOVEL_EVENT));
  }
}

function normalizedPathname(pathname: string): string {
  const normalized = pathname.replace(/\/+$/, "");
  return normalized || "/";
}

export function novelIdFromPath(pathname: string): string | null {
  return pathname.match(/^\/studio\/novel\/([^/]+)(?:\/|$)/)?.[1] ?? null;
}

export function pageFromPath(pathname: string): WorkbenchPage {
  const path = normalizedPathname(pathname);
  if (path === "/projects") return "projects";
  if (path === "/studio/publish") return "publish";
  if (path === "/settings") return "settings";
  if (path === "/review") return "review";
  if (path === "/plot-lines") return "plot-lines";
  if (path === "/world-bible") return "world-bible";
  if (/^\/studio\/novel(?:\/|$)/.test(path)) return "editor";
  return "dashboard";
}

export function pathForPage(page: WorkbenchPage, novelId: string | null): string {
  switch (page) {
    case "projects":
      return "/projects";
    case "publish":
      return "/studio/publish";
    case "settings":
      return "/settings";
    case "review":
      return "/review";
    case "plot-lines":
      return "/plot-lines";
    case "world-bible":
      return "/world-bible";
    case "editor":
      return novelId ? `/studio/novel/${novelId}` : "/studio/novel";
    case "dashboard":
    default:
      return "/dashboard";
  }
}
