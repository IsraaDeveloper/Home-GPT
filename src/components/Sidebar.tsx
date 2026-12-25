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
  const newSession = useChat((s) => s.newSession);
  const renameSession = useChat((s) => s.renameSession);
  const deleteSession = useChat((s) => s.deleteSession);

  const [menuId, setMenuId] = useState<string | null>(null);
  const [renamingId, setRenamingId] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [toDelete, setToDelete] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const menuRef = useRef<HTMLDivElement>(null);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return sessions;
    return sessions.filter((s) => s.title.toLowerCase().includes(q) || (s.lastMessage ?? "").toLowerCase().includes(q));
  }, [sessions, query]);

  useEffect(() => {
    if (!menuId) return;
    const onDown = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) setMenuId(null);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setMenuId(null);
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [menuId]);

  const startRename = (id: string, title: string) => {
    setMenuId(null);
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
          onClick={() => void newSession()}
          title="Mulai percakapan baru"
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

      <div className="min-h-0 flex-1 overflow-y-auto px-2 py-2">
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
                    <div ref={menuId === s.id ? menuRef : undefined} className="absolute right-1 top-1/2 -translate-y-1/2">
                      <button
                        type="button"
                        className="btn btn-ghost btn-icon h-6 w-6 text-text-3 opacity-0 group-hover:opacity-100 focus-visible:opacity-100 data-[open=true]:opacity-100"
                        data-open={menuId === s.id}
                        onClick={(e) => {
                          e.stopPropagation();
                          setMenuId(menuId === s.id ? null : s.id);
                        }}
                        title="Opsi percakapan"
                        aria-label={`Opsi untuk ${s.title}`}
                        aria-haspopup="menu"
                        aria-expanded={menuId === s.id}
                      >
                        <DotsThree size={16} weight="bold" />
                      </button>
                      {menuId === s.id && (
                        <div
                          className="absolute right-0 top-[28px] z-30 w-[150px] rounded-md border border-line bg-surface-3 p-1 shadow-[var(--shadow-pop)]"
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
                              setMenuId(null);
                              setToDelete(s.id);
                            }}
                          >
                            <Trash size={14} />
                            Hapus
                          </button>
                        </div>
                      )}
                    </div>
                  )}
                </li>
              );
            })}
          </ul>
        )}
      </div>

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
