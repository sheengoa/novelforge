import { create } from "zustand";

import type { TranslationKey } from "../i18n";

export type SaveState = "saved" | "saving" | "dirty";

export type EditorScene = {
  id: string;
  titleKey: TranslationKey;
  status: "accepted" | "observed" | "blocked" | "locked";
  summaryKey: TranslationKey;
  draft: string;
};

export const editorScenes: EditorScene[] = [
  {
    id: "00000000-0000-0000-0000-000000000111",
    titleKey: "editor.demo.sceneOne.title",
    status: "accepted",
    summaryKey: "editor.demo.sceneOne.summary",
    draft: "议事钟只响了一声，下院所有弟子都想起哪些债可以说出口。",
  },
  {
    id: "00000000-0000-0000-0000-000000000112",
    titleKey: "editor.demo.sceneTwo.title",
    status: "observed",
    summaryKey: "editor.demo.sceneTwo.summary",
    draft: "梅把回答压得很短。流言能把刀锋送得比证据更远，而今晚她需要空出双手。",
  },
  {
    id: "00000000-0000-0000-0000-000000000113",
    titleKey: "editor.demo.sceneThree.title",
    status: "blocked",
    summaryKey: "editor.demo.sceneThree.summary",
    draft:
      "梅在黄昏后走过灰桥，数着每一盏灯，仿佛整座城也开始记账。烬债仍无人明说，但院中每一道誓言都绕着它弯折。",
  },
  {
    id: "00000000-0000-0000-0000-000000000114",
    titleKey: "editor.demo.sceneFour.title",
    status: "locked",
    summaryKey: "editor.demo.sceneFour.summary",
    draft: "场景四会保持锁定，直到被阻断的知识情节通过审稿。",
  },
];

const initialScene = editorScenes[2];

type EditorState = {
  currentChapterKey: TranslationKey;
  currentSceneId: string;
  currentSceneTitleKey: TranslationKey;
  draft: string;
  sceneDrafts: Record<string, string>;
  saveState: SaveState;
  setCurrentScene: (sceneId: string) => void;
  setDraft: (draft: string) => void;
  markSaved: () => void;
};

export const useEditorStore = create<EditorState>((set) => ({
  currentChapterKey: "editor.demo.chapterSeven.title",
  currentSceneId: initialScene.id,
  currentSceneTitleKey: initialScene.titleKey,
  draft: initialScene.draft,
  sceneDrafts: Object.fromEntries(editorScenes.map((scene) => [scene.id, scene.draft])),
  saveState: "saved",
  setCurrentScene: (sceneId) =>
    set((state) => {
      const scene = editorScenes.find((candidate) => candidate.id === sceneId);

      if (!scene) {
        return state;
      }

      return {
        currentSceneId: scene.id,
        currentSceneTitleKey: scene.titleKey,
        draft: state.sceneDrafts[scene.id] ?? scene.draft,
        saveState: "saved",
      };
    }),
  setDraft: (draft) =>
    set((state) => ({
      draft,
      sceneDrafts: {
        ...state.sceneDrafts,
        [state.currentSceneId]: draft,
      },
      saveState: "dirty",
    })),
  markSaved: () => set({ saveState: "saved" }),
}));
