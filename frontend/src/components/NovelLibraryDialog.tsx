import { useEffect, useRef, useState } from "react";

import { createNovel, listNovels, type NovelSummary } from "../api/client";
import { replaceNovelPath } from "../app/navigation";
import { useSessionStore } from "../stores/sessionStore";

type NovelLibraryDialogProps = {
  currentNovelId: string | null;
  onClose: () => void;
};

/**
 * 我的小说：工作台内新建与切换小说的唯一入口（多页面导航移除后，
 * 这是用户到达其他小说的途径）。切换与新建都直接更新当前小说并同步地址。
 */
export function NovelLibraryDialog({ currentNovelId, onClose }: NovelLibraryDialogProps) {
  const setCurrentNovel = useSessionStore((state) => state.setCurrentNovel);
  const [novels, setNovels] = useState<NovelSummary[]>([]);
  const [isLoading, setIsLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [isCreating, setIsCreating] = useState(false);
  const [createError, setCreateError] = useState<string | null>(null);
  const [title, setTitle] = useState("");
  const [targetReader, setTargetReader] = useState("");
  const [longTermPromise, setLongTermPromise] = useState("");
  const dialogRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let active = true;
    setIsLoading(true);
    void listNovels()
      .then((response) => {
        if (active) {
          setNovels(response.novels);
        }
      })
      .catch((error: unknown) => {
        if (active) {
          setLoadError(error instanceof Error ? error.message : "小说列表加载失败。");
        }
      })
      .finally(() => {
        if (active) {
          setIsLoading(false);
        }
      });
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    const dialog = dialogRef.current;
    dialog?.querySelector<HTMLInputElement>("input, button")?.focus();

    function handleKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape") {
        onClose();
      }
    }
    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [onClose]);

  function applyNovel(novelId: string, novelTitle: string) {
    setCurrentNovel(novelId, novelTitle);
    replaceNovelPath(novelId);
    onClose();
  }

  async function handleCreate(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setIsCreating(true);
    setCreateError(null);
    try {
      const created = await createNovel({
        title: title.trim(),
        target_reader: targetReader.trim(),
        long_term_promise: longTermPromise.trim(),
      });
      applyNovel(created.novel_id, created.title);
    } catch (error) {
      setCreateError(error instanceof Error ? error.message : "小说创建失败，请重试。");
    } finally {
      setIsCreating(false);
    }
  }

  return (
    <div
      ref={dialogRef}
      className="fixed inset-0 z-50 grid place-items-center bg-black/60 p-4"
      role="dialog"
      aria-modal="true"
      aria-labelledby="novel-library-title"
    >
      <section className="w-full max-w-md rounded-[16px] border border-white/[0.1] bg-[#071013] p-5 shadow-[0_28px_100px_rgba(0,0,0,0.48)]">
        <h2 id="novel-library-title" className="text-base font-semibold text-foreground">
          我的小说
        </h2>

        <div className="mt-4 max-h-56 overflow-y-auto" data-testid="novel-library-list">
          {isLoading ? (
            <p className="py-3 text-sm text-muted-foreground">加载中...</p>
          ) : loadError ? (
            <p role="alert" className="py-3 text-sm text-blocker">
              {loadError}
            </p>
          ) : novels.length === 0 ? (
            <p className="py-3 text-sm text-muted-foreground">还没有小说，先创建一本。</p>
          ) : (
            <ul className="grid gap-1.5">
              {novels.map((novel) => {
                const active = novel.novel_id === currentNovelId;
                return (
                  <li key={novel.novel_id}>
                    <button
                      type="button"
                      data-testid={`novel-library-item-${novel.novel_id}`}
                      aria-current={active ? "true" : undefined}
                      onClick={() => applyNovel(novel.novel_id, novel.title)}
                      className={[
                        "h-10 w-full rounded-[10px] border px-3 text-left text-sm font-semibold transition",
                        active
                          ? "border-white/[0.16] bg-white/[0.07] text-foreground"
                          : "border-transparent text-text-secondary hover:border-white/[0.1] hover:bg-white/[0.04] hover:text-text-primary",
                      ].join(" ")}
                    >
                      <span className="block truncate">{novel.title}</span>
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
        </div>

        <form onSubmit={handleCreate} className="mt-5 border-t border-white/[0.08] pt-4">
          <p className="text-xs font-semibold uppercase tracking-[0.14em] text-text-tertiary">
            新建小说
          </p>
          <div className="mt-3 grid gap-3">
            <input
              aria-label="书名"
              value={title}
              onChange={(event) => setTitle(event.target.value)}
              className="focus-ring h-10 rounded-[10px] border border-white/[0.1] bg-white/[0.02] px-3 text-sm text-foreground"
              maxLength={120}
              placeholder="书名（必填）"
              required
            />
            <input
              aria-label="目标读者"
              value={targetReader}
              onChange={(event) => setTargetReader(event.target.value)}
              className="focus-ring h-10 rounded-[10px] border border-white/[0.1] bg-white/[0.02] px-3 text-sm text-foreground"
              maxLength={500}
              placeholder="目标读者（可选，之后 Director 会追问）"
            />
            <textarea
              aria-label="长期承诺"
              value={longTermPromise}
              onChange={(event) => setLongTermPromise(event.target.value)}
              className="focus-ring min-h-16 rounded-[10px] border border-white/[0.1] bg-white/[0.02] px-3 py-2 text-sm text-foreground"
              maxLength={1000}
              placeholder="长期承诺（可选）"
            />
          </div>
          {createError ? (
            <p role="alert" className="mt-3 rounded-[8px] border border-blocker/30 bg-blocker/10 px-3 py-2 text-sm text-blocker">
              {createError}
            </p>
          ) : null}
          <div className="mt-4 flex justify-end gap-2">
            <button
              type="button"
              onClick={onClose}
              className="focus-ring h-9 rounded-full border border-white/[0.1] px-4 text-xs font-semibold text-muted-foreground transition hover:text-foreground"
            >
              关闭
            </button>
            <button
              type="submit"
              disabled={isCreating || !title.trim()}
              className="focus-ring h-9 rounded-full bg-accent px-4 text-xs font-semibold text-accent-foreground disabled:cursor-not-allowed disabled:opacity-60"
            >
              {isCreating ? "创建中..." : "创建并打开"}
            </button>
          </div>
        </form>
      </section>
    </div>
  );
}
