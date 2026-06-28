import { create } from "zustand";

import { translate, type TranslationKey } from "../i18n";

export type SaveState = "saved" | "saving" | "dirty";

export type EditorScene = {
  id: string;
  titleKey: TranslationKey;
  status: "accepted" | "observed" | "blocked" | "locked";
  summaryKey: TranslationKey;
  draftKey: TranslationKey;
};

export const editorScenes: EditorScene[] = [
  {
    id: "00000000-0000-0000-0000-000000000111",
    titleKey: "editor.demo.sceneOne.title",
    status: "accepted",
    summaryKey: "editor.demo.sceneOne.summary",
    draftKey: "editor.demo.sceneOne.draft",
  },
  {
    id: "00000000-0000-0000-0000-000000000112",
    titleKey: "editor.demo.sceneTwo.title",
    status: "observed",
    summaryKey: "editor.demo.sceneTwo.summary",
    draftKey: "editor.demo.sceneTwo.draft",
  },
  {
    id: "00000000-0000-0000-0000-000000000113",
    titleKey: "editor.demo.sceneThree.title",
    status: "blocked",
    summaryKey: "editor.demo.sceneThree.summary",
    draftKey: "editor.demo.sceneThree.draft",
  },
  {
    id: "00000000-0000-0000-0000-000000000114",
    titleKey: "editor.demo.sceneFour.title",
    status: "locked",
    summaryKey: "editor.demo.sceneFour.summary",
    draftKey: "editor.demo.sceneFour.draft",
  },
];

const initialScene = editorScenes[2];
const defaultLanguage = "zh";

function defaultDraftForScene(scene: EditorScene): string {
  return translate(defaultLanguage, scene.draftKey);
}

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
  draft: defaultDraftForScene(initialScene),
  sceneDrafts: Object.fromEntries(editorScenes.map((scene) => [scene.id, defaultDraftForScene(scene)])),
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
        draft: state.sceneDrafts[scene.id] ?? defaultDraftForScene(scene),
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
