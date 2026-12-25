import { useEffect } from "react";
import { useUi } from "./stores/ui";
import { useProviders } from "./stores/providers";
import { windowAction } from "./lib/ipc";
import { Titlebar } from "./components/Titlebar";
import { Rail } from "./components/Rail";
import { Sidebar } from "./components/Sidebar";
import { ChatPage } from "./pages/ChatPage";
import { MemoryPage } from "./pages/MemoryPage";
import { ActivityPage } from "./pages/ActivityPage";
import { SettingsPage } from "./pages/SettingsPage";
import { BootScreen, OnboardingPage } from "./pages/OnboardingPage";

export function App() {
  const view = useUi((s) => s.view);
  const sidebarOpen = useUi((s) => s.sidebarOpen);
  const toggleSidebar = useUi((s) => s.toggleSidebar);
  const setWindowCommand = useUi((s) => s.setWindowCommand);
  const phase = useProviders((s) => s.phase);
  const boot = useProviders((s) => s.boot);
  const loadError = useProviders((s) => s.loadError);

  useEffect(() => {
    setWindowCommand(windowAction);
    return () => setWindowCommand(null);
  }, [setWindowCommand]);

  useEffect(() => {
    void boot();
  }, [boot]);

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

  if (phase === "loading") {
    return <BootScreen error={loadError} />;
  }
  if (phase === "onboarding") {
    return <OnboardingPage />;
  }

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
          {view === "memory" && <MemoryPage />}
          {view === "activity" && <ActivityPage />}
          {view === "settings" && <SettingsPage />}
        </div>
      </div>
    </div>
  );
}
