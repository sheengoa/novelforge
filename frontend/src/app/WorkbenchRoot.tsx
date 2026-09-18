import { useEffect, useRef, useState, type ReactNode } from "react";
import { clsx } from "clsx";

import { createNovel, listNovels } from "../api/client";
import { useI18n } from "../i18n";
import { useSessionStore } from "../stores/sessionStore";
import { novelIdFromPath, replaceNovelPath } from "./navigation";

type BootPhase =
  | { phase: "resolving" }
  | { phase: "ready" }
  | { phase: "failed"; message: string };

/**
 * 启动外壳：应用只有一个工作台页面，这里负责在首屏前确定"当前小说"——
 * URL 带 id 直接采用；否则沿用最近打开的小说；一本都没有时自动创建
 * 默认小说（由工作台内的 Director 对话引导开书方式）。
 */
export function WorkbenchRoot({ children }: { children: ReactNode }) {
  const { t } = useI18n();
  const translateRef = useRef(t);
  translateRef.current = t;
  const [boot, setBoot] = useState<BootPhase>({ phase: "resolving" });
  const [retryToken, setRetryToken] = useState(0);

  useEffect(() => {
    const routeNovelId = novelIdFromPath(window.location.pathname);
    if (routeNovelId) {
      // URL 已指明小说：沿用旧路由语义直接采用，小说不存在时由页面内接口错误呈现。
      const { currentNovelId, currentNovelName, setCurrentNovel } =
        useSessionStore.getState();
      setCurrentNovel(
        routeNovelId,
        currentNovelId === routeNovelId ? currentNovelName : "NovelForge",
      );
      replaceNovelPath(routeNovelId);
      setBoot({ phase: "ready" });
      return;
    }

    let active = true;
    void (async () => {
      try {
        const target = await resolveWorkbenchNovel(translateRef.current);
        if (!active) {
          return;
        }
        useSessionStore.getState().setCurrentNovel(target.novel_id, target.title);
        replaceNovelPath(target.novel_id);
        setBoot({ phase: "ready" });
      } catch (error) {
        if (active) {
          setBoot({
            phase: "failed",
            message: error instanceof Error ? error.message : "",
          });
        }
      }
    })();

    return () => {
      active = false;
    };
  }, [retryToken]);

  if (boot.phase === "resolving") {
    return (
      <div className="sg-page grid min-h-dvh place-items-center text-text-primary">
        <div role="status" aria-live="polite" className="text-sm text-muted-foreground">
          {t("common.loading")}
        </div>
        <ToastHost />
      </div>
    );
  }

  if (boot.phase === "failed") {
    return (
      <div className="sg-page grid min-h-dvh place-items-center text-text-primary">
        <div role="alert" className="max-w-md px-4 text-center">
          <p className="text-sm text-blocker">{boot.message || t("boot.failed")}</p>
          <button
            type="button"
            onClick={() => {
              setBoot({ phase: "resolving" });
              setRetryToken((token) => token + 1);
            }}
            className="focus-ring mt-4 inline-flex h-10 items-center justify-center rounded-md bg-accent px-4 text-sm font-semibold text-accent-foreground"
          >
            {t("common.retry")}
          </button>
        </div>
        <ToastHost />
      </div>
    );
  }

  return (
    <div className="sg-page min-h-dvh text-text-primary">
      {children}
      <ToastHost />
    </div>
  );
}

/** 取最近打开的小说；列表为空时自动创建默认小说（后端仅要求书名非空）。 */
async function resolveWorkbenchNovel(
  translate: (key: "novel.untitled") => string,
): Promise<{ novel_id: string; title: string }> {
  const { novels } = await listNovels();
  if (novels.length === 0) {
    const created = await createNovel({
      title: translate("novel.untitled"),
      target_reader: "",
      long_term_promise: "",
    });
    return { novel_id: created.novel_id, title: created.title };
  }
  const persisted = useSessionStore.getState();
  return (
    novels.find((novel) => novel.novel_id === persisted.currentNovelId) ?? novels[0]
  );
}

function ToastHost() {
  const toasts = useSessionStore((state) => state.toasts);
  const dismissToast = useSessionStore((state) => state.dismissToast);
  const { t } = useI18n();

  if (toasts.length === 0) {
    return null;
  }

  return (
    <div
      aria-label={t("app.notifications")}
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
              aria-label={t("app.dismissNotification")}
              onClick={() => dismissToast(toast.id)}
              className="focus-ring -mr-1 inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:text-foreground"
            >
              ×
            </button>
          </div>
        </div>
      ))}
    </div>
  );
}
