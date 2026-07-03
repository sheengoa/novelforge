import { BookOpen } from "lucide-react";
import { useEffect, useState } from "react";

import {
  getWorldBible,
  upsertWorldBible,
  type WorldBibleResponse,
} from "../api/client";
import { WorldBibleEditor } from "../components/WorldBibleEditor";
import { formatErrorDetail, translate, useI18n } from "../i18n";
import { useSessionStore } from "../stores/sessionStore";

function upsertWorldBibleEntry<T>(entries: T[], index: number, value: T): T[] {
  if (index >= entries.length) {
    return [...entries, value];
  }

  return entries.map((item, itemIndex) => (itemIndex === index ? value : item));
}

export function WorldBible() {
  const { language } = useI18n();
  const currentNovelId = useSessionStore((state) => state.currentNovelId);
  const [worldBible, setWorldBible] = useState<WorldBibleResponse | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);

  useEffect(() => {
    let active = true;

    async function loadWorldBible() {
      if (!currentNovelId) {
        setWorldBible(null);
        setLoadError(null);
        return;
      }

      try {
        const response = await getWorldBible(currentNovelId);
        if (active) {
          setWorldBible(response);
          setLoadError(null);
        }
      } catch (error) {
        if (active) {
          const detail = formatErrorDetail(error);
          setLoadError(
            detail
              ? translate(language, "plot.unavailableWithMessage", { message: detail })
              : translate(language, "plot.unavailable"),
          );
        }
      }
    }

    void loadWorldBible();

    return () => {
      active = false;
    };
  }, [currentNovelId, language, reloadKey]);

  async function saveWorldBible(
    next: (currentWorld: WorldBibleResponse) => Pick<WorldBibleResponse, "settings" | "rules" | "locations" | "timeline">,
  ) {
    if (!currentNovelId) {
      return;
    }

    const currentWorld = worldBible ?? {
      novel_id: currentNovelId,
      settings: [],
      rules: [],
      locations: [],
      timeline: [],
      version: 0,
    };
    const updated = await upsertWorldBible(currentNovelId, next(currentWorld));
    setWorldBible(updated);
  }

  return (
    <div className="mx-auto flex w-full max-w-7xl flex-col gap-6 px-4 py-6 sm:px-6 lg:px-8 lg:py-8">
      <section className="border-b border-border pb-6">
        <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
          <BookOpen aria-hidden="true" className="h-4 w-4" />
          世界观设定
        </div>
        <h1 className="mt-2 text-3xl font-semibold leading-tight sm:text-4xl">世界观</h1>
        <p className="mt-3 max-w-2xl text-base leading-7 text-muted-foreground">
          管理世界规则、地点势力、设定类别和历史时间线。
        </p>
      </section>

      {!currentNovelId ? (
        <div className="rounded-md border border-border bg-surface-raised p-4 text-sm font-semibold text-muted-foreground">
          {translate(language, "empty.selectNovel")}
        </div>
      ) : null}

      {loadError ? (
        <div
          role="alert"
          className="flex flex-col gap-3 rounded-md border border-blocker/30 bg-blocker/10 p-4 text-sm font-semibold text-blocker sm:flex-row sm:items-center sm:justify-between"
        >
          <span>{loadError}</span>
          <button
            type="button"
            onClick={() => setReloadKey((key) => key + 1)}
            className="focus-ring inline-flex h-10 items-center justify-center rounded-md border border-blocker/30 px-3 text-sm font-semibold"
          >
            {translate(language, "common.retry")}
          </button>
        </div>
      ) : null}

      {currentNovelId ? (
        <WorldBibleEditor
          worldBible={worldBible}
          onSubmitSetting={(setting) =>
            void saveWorldBible((currentWorld) => ({
              settings: [...currentWorld.settings, setting],
              rules: currentWorld.rules,
              locations: currentWorld.locations,
              timeline: currentWorld.timeline,
            }))
          }
          onSubmitRule={(rule) =>
            void saveWorldBible((currentWorld) => ({
              settings: currentWorld.settings,
              rules: [...currentWorld.rules, rule],
              locations: currentWorld.locations,
              timeline: currentWorld.timeline,
            }))
          }
          onSubmitLocation={(location) =>
            void saveWorldBible((currentWorld) => ({
              settings: currentWorld.settings,
              rules: currentWorld.rules,
              locations: [...currentWorld.locations, location],
              timeline: currentWorld.timeline,
            }))
          }
          onSubmitTimelineEvent={(event) =>
            void saveWorldBible((currentWorld) => ({
              settings: currentWorld.settings,
              rules: currentWorld.rules,
              locations: currentWorld.locations,
              timeline: [...currentWorld.timeline, event],
            }))
          }
          onDeleteEntry={(section, index) =>
            void saveWorldBible((currentWorld) => ({
              settings:
                section === "settings"
                  ? currentWorld.settings.filter((_, itemIndex) => itemIndex !== index)
                  : currentWorld.settings,
              rules:
                section === "rules"
                  ? currentWorld.rules.filter((_, itemIndex) => itemIndex !== index)
                  : currentWorld.rules,
              locations:
                section === "locations"
                  ? currentWorld.locations.filter((_, itemIndex) => itemIndex !== index)
                  : currentWorld.locations,
              timeline:
                section === "timeline"
                  ? currentWorld.timeline.filter((_, itemIndex) => itemIndex !== index)
                  : currentWorld.timeline,
            }))
          }
          onUpdateEntry={(section, index, value) =>
            void saveWorldBible((currentWorld) => ({
              settings:
                section === "settings"
                  ? upsertWorldBibleEntry(currentWorld.settings, index, value)
                  : currentWorld.settings,
              rules:
                section === "rules"
                  ? upsertWorldBibleEntry(currentWorld.rules, index, value)
                  : currentWorld.rules,
              locations:
                section === "locations"
                  ? upsertWorldBibleEntry(currentWorld.locations, index, value)
                  : currentWorld.locations,
              timeline:
                section === "timeline"
                  ? upsertWorldBibleEntry(currentWorld.timeline, index, value)
                  : currentWorld.timeline,
            }))
          }
        />
      ) : null}
    </div>
  );
}
