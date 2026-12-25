import { useEffect, useState } from "react";
import { CaretDown, FolderOpen, PencilSimple, Plus, Trash } from "@phosphor-icons/react";
import {
  ConfirmDialog,
  ErrorNote,
  ProviderForm,
  modelCountLabel,
} from "../../components/providers/ProviderForm";
import {
  IpcError,
  modelsSetDefault,
  pickFolder,
  providersDelete,
  providersSave,
  settingsGet,
  settingsSet,
} from "../../lib/ipc";
import {
  formatNumber,
  PROTOCOL_LABEL,
  type ProviderDto,
  type ProviderInput,
} from "../../lib/types";
import { pickDefaultModel, useProviders } from "../../stores/providers";
import { useUi } from "../../stores/ui";

type Mode = { kind: "list" } | { kind: "add" } | { kind: "edit"; provider: ProviderDto };

/** Pengaturan → tab Provider & model. */
export function ProvidersTab({ highlightWorkDir = false }: { highlightWorkDir?: boolean }) {
  const providers = useProviders((s) => s.providers);
  const refresh = useProviders((s) => s.refresh);
  const settingsIntent = useUi((s) => s.settingsIntent);
  const setSettingsIntent = useUi((s) => s.setSettingsIntent);
  const [mode, setMode] = useState<Mode>({ kind: "list" });
  const [openId, setOpenId] = useState<string | null>(null);
  const [toDelete, setToDelete] = useState<ProviderDto | null>(null);
  const [pageError, setPageError] = useState<string | null>(null);

  useEffect(() => {
    if (settingsIntent === "add-provider") {
      setMode({ kind: "add" });
      setSettingsIntent(null);
    }
  }, [settingsIntent, setSettingsIntent]);

  const save = async (input: ProviderInput) => {
    await providersSave(input);
    await refresh();
    setMode({ kind: "list" });
    setPageError(null);
  };

  const confirmDelete = async () => {
    if (!toDelete) return;
    try {
      await providersDelete(toDelete.id);
      await refresh();
    } catch (e) {
      setPageError(e instanceof IpcError ? e.message : "Gagal menghapus provider.");
    } finally {
      setToDelete(null);
    }
  };

  const makeDefault = async (id: string) => {
    try {
      await modelsSetDefault(id);
      await refresh();
    } catch (e) {
      setPageError(e instanceof IpcError ? e.message : "Gagal mengubah model default.");
    }
  };

  if (mode.kind === "add" || mode.kind === "edit") {
    return (
      <div className="flex flex-col gap-5">
        <div>
          <h2 className="text-[18px] font-semibold text-text">
            {mode.kind === "add" ? "Tambah provider" : `Ubah ${mode.provider.name}`}
          </h2>
          <p className="mt-1 text-[13px] text-text-2">
            {mode.kind === "add"
              ? "Provider baru langsung tersedia di pemilih model pada halaman Chat."
              : "Kosongkan API key bila tidak ingin menggantinya."}
          </p>
        </div>
        <ProviderForm
          initial={mode.kind === "edit" ? mode.provider : undefined}
          submitLabel="Simpan provider"
          onSubmit={save}
          onCancel={() => setMode({ kind: "list" })}
        />
      </div>
    );
  }

  const def = pickDefaultModel(providers);

  return (
    <div className="flex flex-col gap-5">
      <div className="flex items-end justify-between gap-4">
        <div>
          <h2 className="text-[18px] font-semibold text-text">Provider & model</h2>
          <p className="mt-1 max-w-[60ch] text-[13px] leading-relaxed text-text-2">
            Semua model dari semua provider muncul di pemilih model saat chat. Pilih satu sebagai
            model default.
          </p>
        </div>
        <button
          type="button"
          className="btn btn-primary"
          onClick={() => {
            setPageError(null);
            setMode({ kind: "add" });
          }}
        >
          <Plus size={14} />
          Tambah provider
        </button>
      </div>

      {pageError && <ErrorNote message={pageError} />}

      {providers.length === 0 ? (
        <p className="text-[13px] text-text-2">Belum ada provider.</p>
      ) : (
        <div className="flex flex-col gap-3">
          {providers.map((p) => {
            const open = openId === p.id;
            return (
              <div key={p.id} className="rounded-md border border-line bg-surface-1">
                <div className="flex items-center gap-3 px-3 py-2.5">
                  <button
                    type="button"
                    className="btn btn-ghost btn-icon h-7 w-7 text-text-2"
                    onClick={() => setOpenId(open ? null : p.id)}
                    aria-expanded={open}
                    aria-label={open ? `Tutup detail ${p.name}` : `Lihat model ${p.name}`}
                    title={open ? "Tutup" : "Lihat model"}
                  >
                    <CaretDown size={14} className={open ? "rotate-180" : ""} />
                  </button>
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <span className="truncate text-[14px] font-medium text-text">{p.name}</span>
                      <span className="shrink-0 text-[12px] text-text-2">{PROTOCOL_LABEL[p.protocol]}</span>
                    </div>
                    <div className="mt-0.5 flex items-center gap-2 text-[12px] text-text-3">
                      <span className="mono truncate" title={p.baseUrl}>
                        {p.baseUrl}
                      </span>
                      <span aria-hidden="true">·</span>
                      <span className="shrink-0">{modelCountLabel(p.models.length)}</span>
                      {p.apiKeyHint && (
                        <>
                          <span aria-hidden="true">·</span>
                          <span className="mono shrink-0" title="4 karakter terakhir API key">
                            {p.apiKeyHint}
                          </span>
                        </>
                      )}
                    </div>
                  </div>
                  <button
                    type="button"
                    className="btn btn-ghost btn-icon h-8 w-8"
                    onClick={() => {
                      setPageError(null);
                      setMode({ kind: "edit", provider: p });
                    }}
                    title={`Ubah ${p.name}`}
                    aria-label={`Ubah ${p.name}`}
                  >
                    <PencilSimple size={15} />
                  </button>
                  <button
                    type="button"
                    className="btn btn-ghost btn-icon h-8 w-8 hover:text-err"
                    onClick={() => setToDelete(p)}
                    title={`Hapus ${p.name}`}
                    aria-label={`Hapus ${p.name}`}
                  >
                    <Trash size={15} />
                  </button>
                </div>

                {open && (
                  <div className="border-t border-line px-3 py-1.5">
                    <table className="w-full text-left text-[12px]">
                      <thead className="text-text-2">
                        <tr className="border-b border-line">
                          <th className="py-1.5 pr-2 font-medium">Model</th>
                          <th className="py-1.5 pr-2 font-medium">ID</th>
                          <th className="py-1.5 pr-2 text-right font-medium">Context</th>
                          <th className="py-1.5 pr-2 text-right font-medium">Max output</th>
                          <th className="py-1.5 text-right font-medium">Default</th>
                        </tr>
                      </thead>
                      <tbody>
                        {p.models.map((m) => (
                          <tr key={m.id} className="border-b border-line last:border-b-0">
                            <td className="py-1.5 pr-2 text-text">
                              {m.displayName}
                              {m.supportsVision && <span className="ml-2 text-text-3">gambar</span>}
                            </td>
                            <td className="mono max-w-[220px] truncate py-1.5 pr-2 text-text-2" title={m.modelId}>
                              {m.modelId}
                            </td>
                            <td className="mono py-1.5 pr-2 text-right text-text-2">{formatNumber(m.contextWindow)}</td>
                            <td className="mono py-1.5 pr-2 text-right text-text-2">{formatNumber(m.maxOutput)}</td>
                            <td className="py-1.5 text-right">
                              {m.isDefault ? (
                                <span className="text-text">Ya</span>
                              ) : (
                                <button
                                  type="button"
                                  className="text-accent-text hover:underline"
                                  onClick={() => void makeDefault(m.id)}
                                >
                                  Jadikan default
                                </button>
                              )}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}

      <WorkDirSection highlight={highlightWorkDir} />

      {def && (
        <p className="text-[12px] text-text-3">
          Model default saat ini: <span className="text-text-2">{def.provider.name}</span> ·{" "}
          <span className="mono">{def.model.modelId}</span>
        </p>
      )}

      {toDelete && (
        <ConfirmDialog
          title={`Hapus provider ${toDelete.name}?`}
          body={`Provider ini punya ${modelCountLabel(toDelete.models.length)}. API key tersimpan dan daftar modelnya ikut terhapus.`}
          confirmLabel={`Hapus ${toDelete.name}`}
          onCancel={() => setToDelete(null)}
          onConfirm={confirmDelete}
        />
      )}
    </div>
  );
}

/** Folder kerja untuk izin tool. Dipakai di Pengaturan. */
export function WorkDirSection({ highlight = false }: { highlight?: boolean }) {
  const [dir, setDir] = useState<string | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    settingsGet("work_dir")
      .then((v) => {
        if (!cancelled) setDir(v);
      })
      .catch(() => undefined)
      .finally(() => {
        if (!cancelled) setLoaded(true);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const choose = async () => {
    setErr(null);
    const picked = await pickFolder("Pilih folder kerja", dir);
    if (picked) {
      setDir(picked);
      try {
        await settingsSet("work_dir", picked);
      } catch (e) {
        setErr(e instanceof IpcError ? e.message : "Gagal menyimpan folder kerja.");
      }
    }
  };

  return (
    <section className={"border-t border-line pt-5 transition-colors duration-200 ease-[var(--ease)] " + (highlight ? "rounded-sm bg-surface-1 px-3 pb-3 outline outline-1 outline-accent" : "")}>
      <h3 className="text-[14px] font-semibold text-text">Folder kerja</h3>
      <p className="mt-0.5 max-w-[62ch] text-[12px] leading-snug text-text-3">
        HomeGPT bebas membaca dan mengubah file di dalam folder ini. Di luar folder ini, dia tetap minta
        izin sebelum menulis atau menjalankan terminal.
      </p>
      <div className="mt-3 flex items-center gap-2">
        <button type="button" className="btn btn-secondary" onClick={choose}>
          <FolderOpen size={15} />
          Pilih folder
        </button>
        <span className="mono min-w-0 flex-1 truncate text-[12px] text-text-2">
          {loaded ? (dir ?? "Belum diatur") : "Memuat…"}
        </span>
      </div>
      {err && <p className="mt-2 text-[12px] text-err">{err}</p>}
    </section>
  );
}
