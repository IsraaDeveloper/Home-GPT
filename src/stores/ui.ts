import { create } from "zustand";
import { type WindowAction } from "../lib/ipc";

export type View = "chat" | "memory" | "activity" | "settings";

interface UiState {
  view: View;
  sidebarOpen: boolean;
  /** Diisi oleh SettingsWindow saat jendela di-maximize agar ikon tombol berubah. */
  maximized: boolean;
  setView: (view: View) => void;
  toggleSidebar: () => void;
  setMaximized: (value: boolean) => void;
  /** Perintah jendela didelegasikan ke titlebar (satu tempat). */
  windowCommand: ((action: WindowAction) => void) | null;
  setWindowCommand: (fn: ((action: WindowAction) => void) | null) => void;
  /** Niat satu kali saat pindah halaman, mis. "add-provider" membuka form tambah provider. */
  settingsIntent: string | null;
  setSettingsIntent: (intent: string | null) => void;
}

export const useUi = create<UiState>((set) => ({
  view: "chat",
  sidebarOpen: true,
  maximized: false,
  setView: (view) => set({ view }),
  toggleSidebar: () => set((s) => ({ sidebarOpen: !s.sidebarOpen })),
  setMaximized: (maximized) => set({ maximized }),
  windowCommand: null,
  setWindowCommand: (windowCommand) => set({ windowCommand }),
  settingsIntent: null,
  setSettingsIntent: (settingsIntent) => set({ settingsIntent }),
}));
