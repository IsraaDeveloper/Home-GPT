import { useState } from "react";
import { CircleNotch, FolderOpen } from "@phosphor-icons/react";
import { Logo } from "../components/Logo";
import { ProviderForm } from "../components/providers/ProviderForm";
import { defaultWorkDir, IpcError, pickFolder, providersSave, settingsSet } from "../lib/ipc";
import type { ProviderInput } from "../lib/types";
import { useProviders } from "../stores/providers";

/**
 * Layar pertama saat belum ada provider. Satu kolom, lebar baca ±680px:
 * pengantar singkat, form provider, folder kerja (di dalam form), lalu tombol simpan.
 */
export function OnboardingPage() {
  const boot = useProviders((s) => s.boot);
  const [workDir, setWorkDir] = useState<string | null>(null);
  const [workDirTouched, setWorkDirTouched] = useState(false);
  const [workDirError, setWorkDirError] = useState<string | null>(null);
  const [resolvingDir, setResolvingDir] = useState(false);

  const handleSubmit = async (input: ProviderInput) => {
    try {
      await providersSave(input);
      let dir = workDir;
      if (!workDirTouched) {
        dir = await defaultWorkDir().catch(() => null);
      }
      if (dir) {
        await settingsSet("work_dir", dir);
      }
      // Onboarding selesai: jangan tampilkan wizard lagi kalau provider sudah ada.
      await settingsSet("onboarded", "1");
      await boot();
    } catch (e) {
      // ProviderForm menampilkan pesan error dari exception ini.
      throw e instanceof IpcError ? e : new IpcError({ code: "error", message: "Gagal menyimpan provider." });
    }
  };

  const browseDir = async () => {
    const picked = await pickFolder("Pilih folder kerja", workDir);
    if (picked) {
      setWorkDir(picked);
      setWorkDirTouched(true);
    }
  };

  const useSuggested = async () => {
    setResolvingDir(true);
    setWorkDirError(null);
    try {
      const suggested = await defaultWorkDir();
      if (suggested) {
        setWorkDir(suggested);
        setWorkDirTouched(false);
      }
    } catch {
      setWorkDirError("Folder bawaan tidak bisa dibaca.");
    } finally {
      setResolvingDir(false);
    }
  };

  return (
    <div className="flex h-full flex-col overflow-hidden bg-bg">
      <div className="drag-region flex h-11 shrink-0 items-center border-b border-line px-4">
        <span className="flex items-center gap-2 text-text-2">
          <Logo size={15} />
          <span className="text-[13px] font-medium text-text">HomeGPT</span>
        </span>
      </div>

      <div className="flex-1 overflow-y-auto">
        <div className="mx-auto w-full max-w-[728px] px-8 py-10">
          <h1 className="text-[24px] font-semibold leading-tight text-text">Hubungkan provider pertamamu</h1>
          <p className="mt-2 max-w-[58ch] text-[14px] leading-relaxed text-text-2">
            Tidak perlu akun. Isi base URL, API key, dan model dari provider yang kamu pakai. Semua
            tersimpan di komputer ini.
          </p>

          <div className="mt-8">
            <ProviderForm
              submitLabel="Simpan & masuk"
              onSubmit={handleSubmit}
              footerNote="API key disimpan terenkripsi di komputer ini"
              beforeSubmit={
                <section className="flex flex-col gap-2 border-t border-line pt-5">
                  <h2 className="text-[14px] font-semibold text-text">Folder kerja</h2>
                  <p className="text-[12px] leading-snug text-text-3">
                    Tempat HomeGPT bebas membaca dan mengubah file lewat tool. Di luar folder ini, dia
                    tetap minta izin sebelum menulis atau menjalankan terminal. Bisa diubah di Pengaturan.
                  </p>
                  <div className="mt-1 flex flex-wrap items-center gap-2">
                    <button type="button" className="btn btn-secondary" onClick={browseDir}>
                      <FolderOpen size={15} />
                      Pilih folder
                    </button>
                    <button type="button" className="btn btn-ghost" onClick={useSuggested} disabled={resolvingDir}>
                      {resolvingDir ? <CircleNotch size={14} className="spin" /> : null}
                      Pakai folder bawaan
                    </button>
                  </div>
                  <span className="mono min-w-0 truncate text-[12px] text-text-2" title={workDir ?? undefined}>
                    {workDir ?? "Belum dipilih, folder bawaan dipakai saat kamu menyimpan"}
                  </span>
                  {workDirError && <p className="text-[12px] text-err">{workDirError}</p>}
                </section>
              }
            />
          </div>
        </div>
      </div>
    </div>
  );
}

/** Layar tunggu singkat saat data provider dimuat dari database. */
export function BootScreen({ error }: { error?: string | null }) {
  return (
    <div className="flex h-full flex-col bg-bg">
      <div className="drag-region flex h-11 shrink-0 items-center border-b border-line px-4">
        <span className="flex items-center gap-2 text-text-2">
          <Logo size={15} />
          <span className="text-[13px] font-medium text-text">HomeGPT</span>
        </span>
      </div>
      <div className="flex flex-1 items-center justify-center px-8">
        {error ? (
          <div className="max-w-[460px]">
            <h1 className="text-[16px] font-semibold text-text">Data tidak bisa dimuat</h1>
            <p className="mt-1.5 selectable text-[13px] leading-relaxed text-text-2">{error}</p>
            <button
              type="button"
              className="btn btn-secondary mt-4"
              onClick={() => void useProviders.getState().boot()}
            >
              Coba lagi
            </button>
          </div>
        ) : (
          <p className="flex items-center gap-2 text-[13px] text-text-2">
            <CircleNotch size={15} className="spin" />
            Memuat data…
          </p>
        )}
      </div>
    </div>
  );
}
