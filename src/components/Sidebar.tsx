import { useUi } from "../stores/ui";

/**
 * Sidebar daftar sesi. Di M0 masih kerangka; daftar sesi baru hadir di M2.
 */
export function Sidebar() {
  const setView = useUi((s) => s.setView);

  return (
    <aside className="flex w-[260px] shrink-0 flex-col border-r border-line bg-surface-1">
      <div className="flex h-11 items-center justify-between border-b border-line px-3">
        <span className="text-[12px] font-medium text-text-2">Sesi</span>
      </div>

      <div className="flex flex-1 flex-col items-start gap-1 px-3 pt-3">
        <p className="text-[13px] text-text-2">Belum ada sesi.</p>
        <button
          type="button"
          className="text-[13px] font-medium text-accent-text hover:underline"
          onClick={() => setView("chat")}
        >
          Buka halaman Chat
        </button>
      </div>
    </aside>
  );
}
