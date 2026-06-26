import { create } from "zustand";

export type SaveState = "saved" | "saving" | "dirty";

type EditorState = {
  currentChapter: string;
  currentScene: string;
  draft: string;
  saveState: SaveState;
  setCurrentScene: (scene: string) => void;
  setDraft: (draft: string) => void;
  markSaved: () => void;
};

const initialDraft =
  "Mei crossed the ash bridge after dusk, counting each lantern as if the city itself had begun keeping score. The ember debt remained unspoken, but every oath in the courtyard bent around it.";

export const useEditorStore = create<EditorState>((set) => ({
  currentChapter: "Chapter 7: The Debt Furnace",
  currentScene: "Scene three",
  draft: initialDraft,
  saveState: "saved",
  setCurrentScene: (currentScene) => set({ currentScene }),
  setDraft: (draft) => set({ draft, saveState: "dirty" }),
  markSaved: () => set({ saveState: "saved" }),
}));
