import { create } from "zustand";

export type SaveState = "saved" | "saving" | "dirty";

export type EditorScene = {
  id: string;
  title: string;
  status: "accepted" | "observed" | "blocked" | "locked";
  summary: string;
  draft: string;
};

export const editorScenes: EditorScene[] = [
  {
    id: "00000000-0000-0000-0000-000000000111",
    title: "Scene one",
    status: "accepted",
    summary: "Outer sect pressure and debt terms land cleanly.",
    draft:
      "The council bell sounded once, and every disciple in the lower yard remembered which debts could be spoken aloud.",
  },
  {
    id: "00000000-0000-0000-0000-000000000112",
    title: "Scene two",
    status: "observed",
    summary: "Observer marks a tone drift but no fatal conflict.",
    draft:
      "Mei kept her answer brief. Rumor could carry a blade farther than proof, and tonight she needed both hands free.",
  },
  {
    id: "00000000-0000-0000-0000-000000000113",
    title: "Scene three",
    status: "blocked",
    summary: "Knowledge leak requires rewrite or accepted evidence.",
    draft:
      "Mei crossed the ash bridge after dusk, counting each lantern as if the city itself had begun keeping score. The ember debt remained unspoken, but every oath in the courtyard bent around it.",
  },
  {
    id: "00000000-0000-0000-0000-000000000114",
    title: "Scene four",
    status: "locked",
    summary: "Waiting for scene three arbitration.",
    draft: "Scene four is locked until the blocked knowledge beat clears review.",
  },
];

const initialScene = editorScenes[2];

type EditorState = {
  currentChapter: string;
  currentSceneId: string;
  currentScene: string;
  draft: string;
  sceneDrafts: Record<string, string>;
  saveState: SaveState;
  setCurrentScene: (sceneId: string) => void;
  setDraft: (draft: string) => void;
  markSaved: () => void;
};

export const useEditorStore = create<EditorState>((set) => ({
  currentChapter: "Chapter 7: The Debt Furnace",
  currentSceneId: initialScene.id,
  currentScene: initialScene.title,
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
        currentScene: scene.title,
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
