import { AppShell } from "./AppShell";
import { Dashboard } from "../pages/Dashboard";
import { Editor } from "../pages/Editor";
import { PlotLines } from "../pages/PlotLines";
import { Review } from "../pages/Review";
import { Settings } from "../pages/Settings";
import { useSessionStore } from "../stores/sessionStore";

export function App() {
  const currentPage = useSessionStore((state) => state.currentPage);

  const page = {
    dashboard: <Dashboard />,
    "plot-lines": <PlotLines />,
    editor: <Editor />,
    review: <Review />,
    settings: <Settings />,
  }[currentPage];

  return (
    <AppShell>
      {page}
    </AppShell>
  );
}
