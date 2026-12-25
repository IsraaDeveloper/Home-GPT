import { useEffect, useState } from "react";
import { ArrowUp, CaretDown, Check, FolderOpen, Plus } from "@phosphor-icons/react";
import { modelsSetDefault, settingsGet } from "../lib/ipc";
import { formatTokensShort } from "../lib/types";
import { pickDefaultModel, useProviders } from "../stores/providers";
import { useUi } from "../stores/ui";

/**
 * Halaman Chat. M1: pemilih model (grup per provider, model default dipilih) dan
 * folder kerja sudah memakai data nyata. Thread dan streaming hadir di M2.
 */
export function ChatPage() {
  const providers = useProviders((s) => s.providers);
  const refresh = useProviders((s) => s.refresh);
  const setView = useUi((s) => s.setView);
  const [pickerOpen, setPickerOpen] = useState(false);
  const [workDir, setWorkDir] = useState<string | null>(null);

  const selected = pickDefaultModel(providers);

  useEffect(() => {
    settingsGet("work_dir")
      .then(setWorkDir)
      .catch(() => undefined);
  }, []);

  useEffect(() => {
    if (!pickerOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setPickerOpen(false);
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [pickerOpen]);

  // Tanpa model, satu-satunya langkah berguna adalah menambah provider.
  if (!selected) {
    const addProvider = () => {
      useUi.getState().setSettingsIntent("add-provider");
      setView("settings");
    };
    return (
      <section className="flex h-full min-w-0 flex-1 flex-col bg-bg">
        <div className="flex flex-1 items-center justify-center px-6">
          <div className="w-full max-w-[560px]">
            <h1 className="text-[20px] font-semibold leading-snug text-text">Belum ada model yang terhubung</h1>
            <p className="mt-2 max-w-[52ch] text-[14px] leading-relaxed text-text-2">
              Tambahkan provider, lalu isi base URL, API key, dan model. Setelah itu kamu bisa memilih
              model di sini dan mulai mengirim pesan.
            </p>
            <button type="button" className="btn btn-primary mt-5" onClick={addProvider}>
              <Plus size={14} />
              Tambah provider
            </button>
          </div>
        </div>
      </section>
    );
  }

  const choose = async (modelPk: string) => {
    await modelsSetDefault(modelPk).catch(() => undefined);
    await refresh();
    setPickerOpen(false);
  };

  return (
    <section className="flex h-full min-w-0 flex-1 flex-col bg-bg">
      {/* Header percakapan: pemilih model + folder kerja */}
      <div className="relative flex h-11 shrink-0 items-center gap-2 border-b border-line px-4">
        <button
          type="button"
          className="btn btn-ghost -ml-2 h-8 gap-1.5 px-2 text-text"
          onClick={() => setPickerOpen((o) => !o)}
          aria-haspopup="menu"
          aria-expanded={pickerOpen}
          title="Pilih model untuk percakapan ini"
        >
          <span className="max-w-[260px] truncate text-[13px] font-medium">
            {selected.model.displayName}
          </span>
          <CaretDown size={12} className="text-text-3" />
        </button>

        {pickerOpen && (
          <>
            <div className="fixed inset-0 z-10" onClick={() => setPickerOpen(false)} />
            <div
              className="absolute left-2 top-[40px] z-20 w-[340px] rounded-md border border-line bg-surface-3 py-1 shadow-[var(--shadow-pop)]"
              role="menu"
              aria-label="Pilih model"
            >
              {providers.map((p) => (
                <div key={p.id} className="py-1">
                  <div className="flex items-center justify-between px-3 pb-1 pt-1.5">
                    <span className="text-[12px] font-medium text-text-3">{p.name}</span>
                    <span className="mono text-[12px] text-text-3">{p.baseUrl.replace(/^https?:\/\//, "")}</span>
                  </div>
                  {p.models.map((m) => {
                    const active = selected.model.id === m.id;
                    return (
                      <button
                        key={m.id}
                        type="button"
                        role="menuitemradio"
                        aria-checked={active}
                        className="row-btn mx-1 w-[calc(100%-8px)] justify-between"
                        onClick={() => void choose(m.id)}
                      >
                        <span className="flex min-w-0 flex-col items-start">
                          <span className="max-w-[250px] truncate text-[13px] text-text">{m.displayName}</span>
                          <span className="text-[12px] text-text-3">
                            {formatTokensShort(m.contextWindow)} context · {formatTokensShort(m.maxOutput)} output
                          </span>
                        </span>
                        {active && <Check size={14} className="shrink-0 text-accent-text" />}
                      </button>
                    );
                  })}
                </div>
              ))}
              <div className="mt-1 border-t border-line px-1 pt-1">
                <button
                  type="button"
                  className="row-btn"
                  onClick={() => {
                    setPickerOpen(false);
                    setView("settings");
                  }}
                >
                  <span className="text-[13px]">Kelola provider & model</span>
                </button>
              </div>
            </div>
          </>
        )}

        <div className="flex-1" />

        <span
          className="flex min-w-0 items-center gap-1.5 text-[12px] text-text-3"
          title={workDir ? `Folder kerja: ${workDir}` : "Atur folder kerja di Pengaturan"}
        >
          <FolderOpen size={14} className="shrink-0" />
          <span className="max-w-[280px] truncate text-text-2">
            {workDir ? workDir : "Folder kerja belum diatur"}
          </span>
        </span>
      </div>

      {/* Area pesan */}
      <div className="flex flex-1 items-center justify-center overflow-y-auto px-6">
        <div className="w-full max-w-[640px]">
          <h1 className="text-[20px] font-semibold leading-snug text-text">Mulai percakapan baru</h1>
          <p className="mt-2 max-w-[52ch] text-[14px] leading-relaxed text-text-2">
            Tulis pertanyaan, tempel kode, atau minta HomeGPT membaca file di folder kerja. Jawaban
            akan muncul di sini.
          </p>
        </div>
      </div>

      {/* Composer (aktif di M2) */}
      <div className="shrink-0 px-6 pb-4">
        <div className="mx-auto w-full max-w-[760px] rounded-md border border-line bg-surface-1">
          <textarea
            rows={2}
            disabled
            placeholder="Pengiriman pesan aktif di tahap berikutnya"
            className="block w-full resize-none bg-transparent px-3 pt-2.5 text-[14px] leading-relaxed text-text outline-none placeholder:text-text-3 disabled:cursor-default"
          />
          <div className="flex items-center justify-between px-2 pb-2">
            <span className="mono pl-1 text-[12px] text-text-3">0 / 0 token</span>
            <button
              type="button"
              className="btn btn-primary btn-icon h-8 w-8"
              disabled
              title="Kirim"
              aria-label="Kirim"
            >
              <ArrowUp size={16} weight="bold" />
            </button>
          </div>
        </div>
      </div>
    </section>
  );
}
