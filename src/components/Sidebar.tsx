import { useEffect, useMemo, useRef, useState } from "react";
import { Archive, DotsThree, MagnifyingGlass, PencilSimple, Plus, Trash } from "@phosphor-icons/react";
import { ConfirmDialog } from "./providers/ProviderForm";
import { useChat } from "../stores/chat";

/**
 * Sidebar daftar sesi: tombol Percakapan baru, daftar sesi (judul, potongan pesan
 * terakhir, penanda arsip), menu ubah judul / hapus per item.
 */
export function Sidebar() {
  const sessions = useChat((s) => s.sessions);
  const activeSessionId = useChat((s) => s.activeSessionId);
  const stream = useChat((s) => s.stream);
  const openSession = useChat((s) => s.openSession);
  const renameSession = useChat((s) => s.renameSession);
  const deleteSession = useChat((s) => s.deleteSession);

  const [menu, setMenu] = useState<{ id: string; top: number; left: number } | null>(null);
  const [renamingId, setRenamingId] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [toDelete, setToDelete] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const menuRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLDivElement>(null);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return sessions;
    return sessions.filter((s) => s.title.toLowerCase().includes(q) || (s.lastMessage ?? "").toLowerCase().includes(q));
  }, [sessions, query]);

  useEffect(() => {
    if (!menu) return;
    const listEl = listRef.current;
    const onDown = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) setMenu(null);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setMenu(null);
    };
    const onReposition = () => setMenu(null);
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    window.addEventListener("resize", onReposition);
    listEl?.addEventListener("scroll", onReposition);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
      window.removeEventListener("resize", onReposition);
      listEl?.removeEventListener("scroll", onReposition);
    };
  }, [menu]);

  const startRename = (id: string, title: string) => {
    setMenu(null);
    setRenamingId(id);
    setDraft(title);
  };

  const commitRename = () => {
    if (!renamingId) return;
    const title = draft.trim();
    setRenamingId(null);
    if (title && title !== sessions.find((s) => s.id === renamingId)?.title) {
      void renameSession(renamingId, title);
    }
  };

  const target = toDelete ? sessions.find((s) => s.id === toDelete) : null;

  return (
    <aside className="flex w-[260px] shrink-0 flex-col border-r border-line bg-surface-1">
      <div className="shrink-0 border-b border-line px-3 py-2">
        <button
          type="button"
          className="btn btn-secondary h-8 w-full justify-start gap-2 text-[13px]"
          onClick={() => {
            void (async () => {
              const { pickFolder, settingsGet } = await import("../lib/ipc");
              const def = await settingsGet("work_dir").catch(() => null);
              const picked = await pickFolder("Pilih folder kerja untuk sesi baru", def);
              if (!picked) return;
              await useChat.getState().newSession(picked);
            })();
          }}
          title="Mulai percakapan baru (pilih folder kerja)"
        >
          <Plus size={14} />
          Percakapan baru
        </button>
        <div className="relative mt-2">
          <MagnifyingGlass size={13} className="pointer-events-none absolute left-2 top-1/2 -translate-y-1/2 text-text-3" />
          <input
            className="input h-8 w-full"
            style={{ paddingLeft: 28 }}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Cari percakapan..."
            aria-label="Cari percakapan"
          />
        </div>
      </div>

      <div ref={listRef} className="min-h-0 flex-1 overflow-y-auto px-2 py-2">
        {sessions.length === 0 ? (
          <p className="px-1 pt-1 text-[13px] text-text-2">Belum ada percakapan.</p>
        ) : filtered.length === 0 ? (
          <p className="px-1 pt-1 text-[13px] text-text-2">Tidak ada percakapan yang cocok.</p>
        ) : (
          <ul className="flex flex-col gap-0.5">
            {filtered.map((s) => {
              const active = s.id === activeSessionId;
              const running = stream?.sessionId === s.id;
              const archived = s.status === "archived";
              return (
                <li key={s.id} className="group relative">
                  {renamingId === s.id ? (
                    <div className="px-1 py-0.5">
                      <input
                        autoFocus
                        value={draft}
                        onChange={(e) => setDraft(e.target.value)}
                        onBlur={commitRename}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") commitRename();
                          if (e.key === "Escape") setRenamingId(null);
                        }}
                        className="input h-8 text-[13px]"
                        aria-label="Judul percakapan"
                        maxLength={80}
                      />
                    </div>
                  ) : (
                    <button
                      type="button"
                      className="row-btn flex-col items-start gap-0.5 py-1.5 pl-2 pr-8"
                      data-active={active}
                      onClick={() => void openSession(s.id)}
                      title={s.title}
                    >
                      <span className="flex w-full items-center gap-1.5">
                        <span className={"truncate text-[13px] font-medium " + (archived ? "text-text-2" : "")}>{s.title}</span>
                        {running && <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-accent" title="Sedang menjawab" />}
                        {archived && (
                          <span className="ml-auto flex shrink-0 items-center gap-1 text-[12px] font-normal text-text-3" title="Sudah di-compact — hanya bisa dibaca">
                            <Archive size={12} />
                          </span>
                        )}
                      </span>
                      <span className="w-full truncate text-[12px] text-text-3">
                        {archived ? "Diarsipkan" : (s.lastMessage ?? "Belum ada pesan")}
                      </span>
                    </button>
                  )}

                  {renamingId !== s.id && (
                    <div className="absolute right-1 top-1.5">
                      <button
                        type="button"
                        className="btn btn-ghost btn-icon h-6 w-6 text-text-3 opacity-0 group-hover:opacity-100 focus-visible:opacity-100 data-[open=true]:opacity-100"
                        data-open={menu?.id === s.id}
                        onClick={(e) => {
                          e.stopPropagation();
                          if (menu?.id === s.id) {
                            setMenu(null);
                            return;
                          }
                          const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
                          const menuW = 150;
                          const menuH = 84; // perkiraan 2 item
                          const left = Math.max(8, Math.min(r.right - menuW, window.innerWidth - menuW - 8));
                          const top = Math.max(8, Math.min(r.bottom + 4, window.innerHeight - menuH - 8));
                          setMenu({ id: s.id, top, left });
                        }}
                        title="Opsi percakapan"
                        aria-label={`Opsi untuk ${s.title}`}
                        aria-haspopup="menu"
                        aria-expanded={menu?.id === s.id}
                      >
                        <DotsThree size={16} weight="bold" />
                      </button>
                    </div>
                  )}
                </li>
              );
            })}
          </ul>
        )}
      </div>

      {menu && (() => {
        const s = sessions.find((x) => x.id === menu.id);
        if (!s) return null;
        return (
          <div
            ref={menuRef}
            className="fixed z-50 w-[150px] rounded-md border border-line bg-surface-3 p-1 shadow-[var(--shadow-pop)]"
            style={{ top: menu.top, left: menu.left }}
            role="menu"
          >
            <button
              type="button"
              role="menuitem"
              className="row-btn text-[13px]"
              onClick={() => startRename(s.id, s.title)}
            >
              <PencilSimple size={14} />
              Ubah judul
            </button>
            <button
              type="button"
              role="menuitem"
              className="row-btn text-[13px] hover:text-err"
              onClick={() => {
                setMenu(null);
                setToDelete(s.id);
              }}
            >
              <Trash size={14} />
              Hapus
            </button>
          </div>
        );
      })()}

      {target && (
        <ConfirmDialog
          title={`Hapus "${target.title}"?`}
          body="Pesan di dalam percakapan ini ikut terhapus dan tidak bisa dikembalikan."
          confirmLabel="Hapus percakapan"
          onCancel={() => setToDelete(null)}
          onConfirm={() => {
            void deleteSession(target.id);
            setToDelete(null);
          }}
        />
      )}
    </aside>
  );
}
