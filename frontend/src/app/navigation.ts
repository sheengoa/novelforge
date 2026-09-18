/** 应用只有一个工作台页面：路由仅用于承载当前小说 id（/studio/novel/:id）。 */

export function novelIdFromPath(pathname: string): string | null {
  return pathname.match(/^\/studio\/novel\/([^/]+)(?:\/|$)/)?.[1] ?? null;
}

/** 用 replaceState 同步地址栏小说 id，不产生多余的历史记录。 */
export function replaceNovelPath(novelId: string) {
  if (typeof window === "undefined") {
    return;
  }

  const target = `/studio/novel/${encodeURIComponent(novelId)}`;
  if (window.location.pathname !== target) {
    window.history.replaceState({}, "", target);
  }
}
