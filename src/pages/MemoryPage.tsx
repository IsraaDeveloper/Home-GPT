import { useEffect, useMemo, useState } from "react";
import {
  Brain,
  MagnifyingGlass,
  PencilSimple,
  PushPin,
  Plus,
  Trash,
  ArrowCounterClockwise,
  FloppyDisk,
} from "@phosphor-icons/react";
import type { MemoryDto, MemoryKind, ProfileDto, ProfileVersionDto } from "../lib/types";
import { memoriesList, memoryDelete, memoryPin, memorySave, memorySearch, profileGet, profileRollback, profileSet, profileVersions, settingsGet, settingsSet } from "../lib/ipc";
import { IpcError } from "../lib/ipc";

type Tab = "memories" | "profile";

const KIND_LABEL: Record<MemoryKind, string> = {
  fact: "Fakta",
  preference: "Preferensi",
  correction: "Koreksi",
  project: "Proyek",
};

function formatWhen(iso: string): string {
  try {
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return iso;
    return d.toLocaleString("id-ID", { day: "2-digit", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit" });
  } catch {
    return iso;
  }
}

export function MemoryPage() {
  const [tab, setTab] = useState<Tab>("memories");
  const [autoMemory, setAutoMemory] = useState(true);
  const [autoLoaded, setAutoLoaded] = useState(false);
  const [autoSaving, setAutoSaving] = useState(false);

  const [items, setItems] = useState<MemoryDto[]>([]);
  const [loading, setLoading] = useState(true);
  const [query, setQuery] = useState("");
  const [searching, setSearching] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  const [editing, setEditing] = useState<MemoryDto | null>(null);
  const [creating, setCreating] = useState(false);
  const [draftKind, setDraftKind] = useState<MemoryKind>("fact");
  const [draftContent, setDraftContent] = useState("");
  const [draftPinned, setDraftPinned] = useState(false);
  const [saving, setSaving] = useState(false);

  const [profile, setProfile] = useState<ProfileDto | null>(null);
  const [profileDraft, setProfileDraft] = useState("");
  const [profileReason, setProfileReason] = useState("");
  const [profileSaving, setProfileSaving] = useState(false);
  const [versions, setVersions] = useState<ProfileVersionDto[]>([]);
  const [profileMsg, setProfileMsg] = useState<string | null>(null);

  const loadAll = async () => {
    setLoading(true);
    setErr(null);
    try {
      const [mems, prof, vers, auto] = await Promise.all([
        memoriesList(),
        profileGet(),
        profileVersions(),
        settingsGet("memory_auto"),
      ]);
      setItems(mems);
      setProfile(prof);
      setProfileDraft(prof.body);
      setVersions(vers);
      setAutoMemory(auto !== "0" && auto !== "false");
    } catch (e) {
      setErr(e instanceof IpcError ? e.message : "Gagal memuat memori.");
    } finally {
      setLoading(false);
      setAutoLoaded(true);
    }
  };

  useEffect(() => { void loadAll(); }, []);

  const visible = useMemo(() => items, [items]);

  const refreshMemories = async () => {
    try {
      if (query.trim()) {
        setSearching(true);
        const res = await memorySearch(query.trim());
        setItems(res.items);
      } else {
        const mems = await memoriesList();
        setItems(mems);
      }
    } catch (e) {
      setErr(e instanceof IpcError ? e.message : "Gagal memuat memori.");
    } finally {
      setSearching(false);
    }
  };

  useEffect(() => {
    const t = window.setTimeout(() => { void refreshMemories(); }, 220);
    return () => window.clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [query]);

  const toggleAuto = async (next: boolean) => {
    const prev = autoMemory;
    setAutoMemory(next);
    setAutoSaving(true);
    try {
      await settingsSet("memory_auto", next ? "1" : "0");
    } catch {
      setAutoMemory(prev);
    } finally {
      setAutoSaving(false);
    }
  };

  const openCreate = () => {
    setEditing(null);
    setDraftKind("fact");
    setDraftContent("");
    setDraftPinned(false);
    setCreating(true);
  };

  const openEdit = (m: MemoryDto) => {
    setCreating(false);
    setEditing(m);
    setDraftKind(m.kind);
    setDraftContent(m.content);
    setDraftPinned(m.pinned);
  };

  const closeEditor = () => { setCreating(false); setEditing(null); };

  const saveDraft = async () => {
    const content = draftContent.trim();
    if (!content) return;
    setSaving(true);
    setErr(null);
    try {
      await memorySave({ id: editing?.id ?? null, kind: draftKind, content, pinned: draftPinned });
      closeEditor();
      await refreshMemories();
    } catch (e) {
      setErr(e instanceof IpcError ? e.message : "Gagal menyimpan memori.");
    } finally {
      setSaving(false);
    }
  };

  const remove = async (m: MemoryDto) => {
    if (!window.confirm(`Hapus memori ini?\n\n${m.content}`)) return;
    try {
      await memoryDelete(m.id);
      await refreshMemories();
    } catch (e) {
      setErr(e instanceof IpcError ? e.message : "Gagal menghapus memori.");
    }
  };

  const togglePin = async (m: MemoryDto) => {
    try {
      await memoryPin(m.id, !m.pinned);
      await refreshMemories();
    } catch (e) {
      setErr(e instanceof IpcError ? e.message : "Gagal mengubah pin memori.");
    }
  };

  const saveProfile = async () => {
    setProfileSaving(true);
    setProfileMsg(null);
    try {
      const saved = await profileSet(profileDraft, profileReason.trim() || "Diedit manual");
      setProfile(saved);
      setProfileDraft(saved.body);
      setProfileReason("");
      setVersions(await profileVersions());
      setProfileMsg("Profil disimpan.");
    } catch (e) {
      setProfileMsg(e instanceof IpcError ? e.message : "Gagal menyimpan profil.");
    } finally {
      setProfileSaving(false);
    }
  };

  const doRollback = async (v: ProfileVersionDto) => {
    if (!window.confirm(`Kembalikan profil ke versi #${v.id}?`)) return;
    try {
      const saved = await profileRollback(v.id);
      setProfile(saved);
      setProfileDraft(saved.body);
      setVersions(await profileVersions());
      setProfileMsg(`Profil dikembalikan ke versi #${v.id}.`);
    } catch (e) {
      setProfileMsg(e instanceof IpcError ? e.message : "Gagal rollback profil.");
    }
  };

  return (
    <section className="flex-1 overflow-y-auto px-8 py-7">
      <div className="mx-auto w-full max-w-[860px]">
        <div className="flex items-center gap-2 text-text-2">
          <Brain size={20} />
          <h1 className="text-[24px] font-semibold leading-tight text-text">Memori</h1>
        </div>
        <p className="mt-2 max-w-[68ch] text-[13px] leading-relaxed text-text-2">
          Hal yang HomeGPT ingat tentang kamu lintas sesi. Kamu bisa menambah, mengedit, menyematkan, atau menghapus memori. Profil adalah ringkasan cara kamu bekerja yang dipakai di semua percakapan.
        </p>

        <div className="mt-5 flex items-center justify-between gap-4 border border-line bg-surface-1 px-4 py-3" style={{ borderRadius: 6 }}>
          <label className="flex cursor-pointer items-start gap-3">
            <input
              type="checkbox"
              className="mt-0.5 h-3.5 w-3.5 accent-[var(--accent)]"
              checked={autoMemory}
              disabled={!autoLoaded || autoSaving}
              onChange={(e) => void toggleAuto(e.target.checked)}
            />
            <span>
              <span className="block text-[13px] font-medium text-text">Izinkan HomeGPT menulis memori otomatis</span>
              <span className="mt-0.5 block text-[12px] leading-snug text-text-3">Saat aktif, HomeGPT bisa menyimpan fakta/preferensi stabil lewat tool memori. Kamu tetap bisa menghapusnya di sini.</span>
            </span>
          </label>
          <span className="shrink-0 text-[12px] text-text-3">{autoSaving ? "Menyimpan…" : autoLoaded ? "Tersimpan" : ""}</span>
        </div>

        <div className="mt-6 flex items-center gap-6 border-b border-line" role="tablist">
          {([
            ["memories", `Memori (${items.length})`] as const,
            ["profile", "Profil"] as const,
          ]).map(([id, label]) => (
            <button key={id} type="button" role="tab" aria-selected={tab === id} data-active={tab === id} className="tab" onClick={() => setTab(id)}>
              {label}
            </button>
          ))}
        </div>

        {err && <p className="mt-4 text-[13px] text-err">{err}</p>}

        {tab === "memories" && (
          <div className="pt-5">
            <div className="flex items-center gap-2">
              <div className="relative min-w-0 flex-1">
                <MagnifyingGlass size={14} className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-text-3" />
                <input className="input w-full" style={{ paddingLeft: 30 }} placeholder="Cari memori..." value={query} onChange={(e) => setQuery(e.target.value)} />
              </div>
              <button type="button" className="btn btn-primary" onClick={openCreate}>
                <Plus size={14} /> Tambah memori
              </button>
            </div>

            {(creating || editing) && (
              <div className="mt-4 border border-line bg-surface-1 p-4" style={{ borderRadius: 6 }}>
                <div className="text-[13px] font-medium text-text">{editing ? "Edit memori" : "Memori baru"}</div>
                <div className="mt-3 flex flex-wrap items-center gap-3">
                  <label className="flex items-center gap-2 text-[12px] text-text-2">
                    Jenis
                    <select className="input h-8" value={draftKind} onChange={(e) => setDraftKind(e.target.value as MemoryKind)}>
                      {Object.entries(KIND_LABEL).map(([k, v]) => <option key={k} value={k}>{v}</option>)}
                    </select>
                  </label>
                  <label className="flex items-center gap-2 text-[12px] text-text-2">
                    <input type="checkbox" className="h-3.5 w-3.5 accent-[var(--accent)]" checked={draftPinned} onChange={(e) => setDraftPinned(e.target.checked)} />
                    Penting (selalu diingat)
                  </label>
                </div>
                <textarea
                  className="input mt-3 w-full"
                  style={{ height: 96, padding: "8px 10px", resize: "vertical" }}
                  value={draftContent}
                  onChange={(e) => setDraftContent(e.target.value)}
                  placeholder="Satu fakta singkat, mis. “Lebih suka jawaban singkat dalam bahasa Indonesia.”"
                />
                <div className="mt-3 flex items-center gap-2">
                  <button type="button" className="btn btn-primary" disabled={saving || !draftContent.trim()} onClick={() => void saveDraft()}>
                    <FloppyDisk size={14} /> {saving ? "Menyimpan…" : "Simpan"}
                  </button>
                  <button type="button" className="btn btn-ghost" onClick={closeEditor}>Batal</button>
                </div>
              </div>
            )}

            <div className="mt-4">
              {loading ? (
                <p className="text-[13px] text-text-3">Memuat memori…</p>
              ) : visible.length === 0 ? (
                <div className="border border-line bg-surface-1 px-4 py-6 text-[13px] text-text-2" style={{ borderRadius: 6 }}>
                  {query.trim() ? "Tidak ada memori yang cocok." : "Belum ada memori. Kamu bisa menambah manual, atau minta HomeGPT mengingat sesuatu."}
                </div>
              ) : (
                <ul className="flex flex-col">
                  {visible.map((m) => (
                    <li key={m.id} className="flex items-start gap-3 border-b border-line py-3">
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="text-[11px] text-text-3">{KIND_LABEL[m.kind]}</span>
                          {m.pinned && <span className="text-[11px] text-accent">Penting</span>}
                          <span className="text-[11px] text-text-3">{m.source === "user" ? "manual" : m.source === "eval" ? "dari umpan balik" : "oleh HomeGPT"}</span>
                          <span className="text-[11px] text-text-3">{formatWhen(m.updatedAt)}</span>
                        </div>
                        <p className="mt-1 whitespace-pre-wrap text-[13px] leading-relaxed text-text">{m.content}</p>
                      </div>
                      <div className="flex shrink-0 items-center gap-1">
                        <button type="button" className="btn btn-ghost btn-icon" title={m.pinned ? "Lepas pin" : "Sematkan"} aria-label={m.pinned ? "Lepas pin" : "Sematkan"} onClick={() => void togglePin(m)}>
                          <PushPin size={15} weight={m.pinned ? "fill" : "regular"} className={m.pinned ? "text-accent" : ""} />
                        </button>
                        <button type="button" className="btn btn-ghost btn-icon" title="Edit" aria-label="Edit memori" onClick={() => openEdit(m)}>
                          <PencilSimple size={15} />
                        </button>
                        <button type="button" className="btn btn-ghost btn-icon" title="Hapus" aria-label="Hapus memori" onClick={() => void remove(m)}>
                          <Trash size={15} />
                        </button>
                      </div>
                    </li>
                  ))}
                </ul>
              )}
              {searching && <p className="mt-2 text-[12px] text-text-3">Mencari…</p>}
            </div>
          </div>
        )}

        {tab === "profile" && (
          <div className="pt-5">
            <p className="max-w-[68ch] text-[13px] leading-relaxed text-text-2">
              Dokumen singkat tentang cara kamu bekerja dan gaya jawaban yang kamu sukai. HomeGPT bisa memperbaruinya otomatis dari pola umpan balik (bila jelas), dan kamu bisa edit manual. Versi lama disimpan untuk rollback.
            </p>
            <div className="mt-4">
              <textarea
                className="input w-full"
                style={{ height: 260, padding: "10px 12px", resize: "vertical", lineHeight: 1.6, fontFamily: "var(--font-sans)" }}
                value={profileDraft}
                onChange={(e) => setProfileDraft(e.target.value)}
                placeholder={"Contoh:\n- Suka jawaban singkat dan langsung ke inti\n- Bahasa Indonesia\n- Lebih suka contoh kode daripada penjelasan panjang"}
              />
              <div className="mt-3 flex flex-wrap items-center gap-2">
                <input className="input min-w-[220px] flex-1" value={profileReason} onChange={(e) => setProfileReason(e.target.value)} placeholder="Alasan perubahan (opsional)" />
                <button type="button" className="btn btn-primary" disabled={profileSaving} onClick={() => void saveProfile()}>
                  <FloppyDisk size={14} /> {profileSaving ? "Menyimpan…" : "Simpan profil"}
                </button>
              </div>
              <div className="mt-2 flex items-center gap-3 text-[12px] text-text-3">
                <span>{profile?.updatedAt ? `Diperbarui: ${formatWhen(profile.updatedAt)}` : "Belum pernah disimpan"}</span>
                {profileMsg && <span className={profileMsg.startsWith("Gagal") ? "text-err" : "text-ok"}>{profileMsg}</span>}
              </div>
            </div>

            <div className="mt-8">
              <h2 className="text-[14px] font-semibold text-text">Riwayat versi</h2>
              <p className="mt-1 text-[12px] text-text-3">Versi sebelumnya disimpan saat profil berubah. Kamu bisa mengembalikannya.</p>
              {versions.length === 0 ? (
                <p className="mt-3 text-[13px] text-text-3">Belum ada riwayat.</p>
              ) : (
                <ul className="mt-3 flex flex-col">
                  {versions.map((v) => (
                    <li key={v.id} className="border-b border-line py-3">
                      <div className="flex items-start justify-between gap-3">
                        <div className="min-w-0">
                          <div className="flex flex-wrap items-center gap-2 text-[12px] text-text-3">
                            <span className="text-text-2">Versi #{v.id}</span>
                            <span>{formatWhen(v.createdAt)}</span>
                            <span>{v.source === "ai" ? "oleh HomeGPT" : v.source === "eval" ? "dari evaluasi" : "manual"}</span>
                          </div>
                          <p className="mt-1 text-[12px] text-text-2">{v.reason || "(tanpa alasan)"}</p>
                          <pre className="mt-2 max-h-28 overflow-auto whitespace-pre-wrap text-[12px] leading-relaxed text-text-3" style={{ fontFamily: "var(--font-mono)" }}>
                            {v.body.trim() || "(kosong)"}
                          </pre>
                        </div>
                        <button type="button" className="btn btn-ghost h-7 shrink-0" onClick={() => void doRollback(v)} title="Kembalikan profil ke versi ini">
                          <ArrowCounterClockwise size={14} /> Rollback
                        </button>
                      </div>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </div>
        )}
      </div>
    </section>
  );
}
