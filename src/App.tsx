import { useEffect } from "react";
import { useUi } from "./stores/ui";
import { windowAction } from "./lib/ipc";
import { Titlebar } from "./components/Titlebar";
import { Rail } from "./components/Rail";
import { Sidebar } from "./components/Sidebar";
import { ChatPage } from "./pages/ChatPage";
import { PlaceholderPage } from "./pages/PlaceholderPage";

export function App() {
  const view = useUi((s) => s.view);
  const sidebarOpen = useUi((s) => s.sidebarOpen);
  const toggleSidebar = useUi((s) => s.toggleSidebar);
  const setWindowCommand = useUi((s) => s.setWindowCommand);

  useEffect(() => {
    setWindowCommand(windowAction);
    return () => setWindowCommand(null);
  }, [setWindowCommand]);

  // Ctrl+B: buka/tutup sidebar. Ctrl+,: pengaturan.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!e.ctrlKey || e.altKey || e.metaKey) return;
      if (e.key.toLowerCase() === "b") {
        e.preventDefault();
        toggleSidebar();
      } else if (e.key === ",") {
        e.preventDefault();
        useUi.getState().setView("settings");
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [toggleSidebar]);

  return (
    <div className="flex h-full flex-col overflow-hidden bg-bg text-text">
      <Titlebar />
      <div className="flex min-h-0 flex-1">
        <Rail />
        <div className="flex min-w-0 flex-1">
          {view === "chat" && (
            <>
              {sidebarOpen && <Sidebar />}
              <ChatPage />
            </>
          )}
          {view !== "chat" && <PlaceholderPage />}
        </div>
      </div>
    </div>
  );
}
