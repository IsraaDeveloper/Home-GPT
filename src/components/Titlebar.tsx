import { useEffect } from "react";
import { ArrowLeft, Minus, Square, Copy, X } from "@phosphor-icons/react";
import { useUi } from "../stores/ui";
import { isTauri } from "../lib/ipc";
import { Logo } from "./Logo";

/**
 * Titlebar kustom (window frameless) sekaligus topbar app.
 * Kiri: toggle sidebar (saat tertutup) + logo + label halaman.
 * Kanan: kontrol jendela asli (minimize, maximize/restore, close).
 *
 * Drag dan double click ditangani skrip bawaan Tauri lewat atribut
 * `data-tauri-drag-region`; elemen interaktif (button, input) otomatis mengecualikan diri.
 */
export function Titlebar() {
  const sidebarOpen = useUi((s) => s.sidebarOpen);
  const toggleSidebar = useUi((s) => s.toggleSidebar);
  const view = useUi((s) => s.view);
  const maximized = useUi((s) => s.maximized);
  const windowCommand = useUi((s) => s.windowCommand);
  const setMaximized = useUi((s) => s.setMaximized);

  useEffect(() => {
    if (!isTauri()) return;
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    (async () => {
      try {
        const { getCurrentWindow } = await import("@tauri-apps/api/window");
        const win = getCurrentWindow();
        setMaximized(await win.isMaximized());
        const stop = await win.onResized(async () => {
          if (!cancelled) setMaximized(await win.isMaximized());
        });
        unlisten = () => stop();
      } catch {
        // bukan lingkungan Tauri
      }
    })();
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [setMaximized]);

  return (
    <header
      className="flex h-11 shrink-0 items-stretch border-b border-line bg-bg"
      data-tauri-drag-region="deep"
    >
      <div className="flex items-center gap-2 pl-3 pr-1" data-tauri-drag-region="deep">
        {!sidebarOpen && (
          <button
            type="button"
            className="btn btn-ghost btn-icon h-7 w-7"
            onClick={toggleSidebar}
            title="Tampilkan sidebar (Ctrl+B)"
            aria-label="Tampilkan sidebar"
          >
            <ArrowLeft size={16} />
          </button>
        )}
        <Logo size={15} className="text-text-2" />
      </div>

      <div className="flex min-w-0 flex-1 items-center pl-2" data-tauri-drag-region="deep">
        <span className="truncate text-[13px] font-medium text-text">{viewTitle(view)}</span>
      </div>

      <div className="flex items-stretch" data-no-drag>
        <WindowButton label="Minimize" onClick={() => windowCommand?.("minimize")}>
          <Minus size={14} />
        </WindowButton>
        <WindowButton
          label={maximized ? "Restore" : "Maximize"}
          onClick={() => windowCommand?.("toggle-maximize")}
        >
          {maximized ? <Copy size={13} /> : <Square size={12} />}
        </WindowButton>
        <WindowButton label="Close" danger onClick={() => windowCommand?.("close")}>
          <X size={14} />
        </WindowButton>
      </div>
    </header>
  );
}

function viewTitle(view: string): string {
  switch (view) {
    case "chat":
      return "Chat";
    case "memory":
      return "Memori";
    case "activity":
      return "Aktivitas";
    case "settings":
      return "Pengaturan";
    default:
      return "HomeGPT";
  }
}

function WindowButton({
  children,
  label,
  onClick,
  danger = false,
}: {
  children: React.ReactNode;
  label: string;
  onClick: () => void;
  danger?: boolean;
}) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      onClick={onClick}
      className={
        "flex h-full w-11 items-center justify-center transition-colors duration-150 ease-[var(--ease)] " +
        (danger
          ? "text-text-2 hover:bg-[#c0392b] hover:text-white"
          : "text-text-2 hover:bg-surface-hover hover:text-text")
      }
    >
      {children}
    </button>
  );
}
