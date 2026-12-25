import { useEffect, useState } from "react";
import { Check, CircleNotch } from "@phosphor-icons/react";
import { IpcError, settingsGet, settingsSet } from "../../lib/ipc";

/**
 * Tab Perilaku: opsi agent. "Konfirmasi aksi berbahaya" menambah dialog izin
 * untuk hapus file & terminal, di atas aturan folder kerja yang sudah ada.
 */
export function BehaviorTab() {
  const [confirmDangerous, setConfirmDangerous] = useState(false);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    settingsGet("confirm_dangerous")
      .then((v) => setConfirmDangerous(v === "1" || v === "true"))
      .catch(() => undefined)
      .finally(() => setLoaded(true));
  }, []);

  const toggle = async (next: boolean) => {
    setSaving(true);
    setError(null);
    const prev = confirmDangerous;
    setConfirmDangerous(next);
    try {
      await settingsSet("confirm_dangerous", next ? "1" : "0");
    } catch (e) {
      setConfirmDangerous(prev);
      setError(e instanceof IpcError ? e.message : "Gagal menyimpan pengaturan.");
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="flex max-w-[660px] flex-col gap-7">
      <section>
        <h2 className="text-[18px] font-semibold text-text">Perilaku agent</h2>
        <p className="mt-1 text-[13px] leading-relaxed text-text-2">
          HomeGPT menjalankan tool secara penuh di dalam folder kerja. Aturan izin di bawah ini
          berlaku untuk semua percakapan.
        </p>
      </section>

      <section>
        <label className="flex cursor-pointer items-start gap-3">
          <input
            type="checkbox"
            className="mt-0.5 h-3.5 w-3.5 accent-[var(--accent)]"
            checked={confirmDangerous}
            disabled={!loaded || saving}
            onChange={(e) => void toggle(e.target.checked)}
          />
          <span className="min-w-0">
            <span className="block text-[14px] font-medium text-text">
              Minta konfirmasi sebelum menghapus file & menjalankan terminal
            </span>
            <span className="mt-0.5 block text-[12px] leading-snug text-text-3">
              Tanpa opsi ini, hapus file (ke Recycle Bin) dan perintah terminal di dalam folder kerja
              langsung dijalankan. Dengan opsi ini, setiap hapus dan perintah terminal memunculkan
              dialog izin satu klik, seperti akses di luar folder kerja. Baca, tulis, dan edit file
              di dalam folder kerja tidak terpengaruh.
            </span>
          </span>
        </label>
        {saving && (
          <p className="mt-2 flex items-center gap-1.5 text-[12px] text-text-3">
            <CircleNotch size={12} className="spin" /> Menyimpan…
          </p>
        )}
        {loaded && !saving && !error && (
          <p className="mt-2 flex items-center gap-1.5 text-[12px] text-text-3">
            <Check size={12} className="text-ok" />
            Tersimpan otomatis
          </p>
        )}
        {error && <p className="mt-2 text-[12px] text-err">{error}</p>}
        <p className="text-[12px] leading-relaxed text-text-3">
          Memori otomatis (simpan fakta/preferensi lintas sesi) diatur dari halaman <span className="text-text-2">Memori</span>.
        </p>
      </section>

      <section className="border-t border-line pt-6">
        <h3 className="text-[14px] font-semibold text-text">Cara kerja izin</h3>
        <ul className="mt-2 flex list-disc flex-col gap-1.5 pl-5 text-[13px] leading-relaxed text-text-2 marker:text-text-3">
          <li>
            <span className="text-text">Di dalam folder kerja</span>: baca, tulis, edit, buat folder,
            pindah, hapus (ke Recycle Bin), dan terminal langsung jalan.
          </li>
          <li>
            <span className="text-text">Di luar folder kerja</span>: membaca file di folder pengguna
            boleh; menulis, menghapus, memindahkan, atau terminal meminta izin satu klik. Bila tidak
            dijawab dalam 5 menit, dianggap ditolak.
          </li>
          <li>
            <span className="text-text">Selalu ditolak</span>: folder sistem Windows, Program Files,
            ProgramData, Registry, dan folder data HomeGPT sendiri. Tidak bisa diizinkan.
          </li>
          <li>
            Semua tool yang dijalankan tercatat di halaman <span className="text-text">Aktivitas</span>.
          </li>
        </ul>
      </section>
    </div>
  );
}
