import { useEffect, useState } from "react";
import { ShieldCheck, X } from "@phosphor-icons/react";
import { toolApprove } from "../../lib/chatIpc";
import type { ApprovalRequest } from "../../lib/types";

const ACTION_DESCRIPTION: Record<string, string> = {
  Baca: "HomeGPT ingin membaca file di luar folder kerja.",
  Ubah: "HomeGPT ingin mengubah file di luar folder kerja.",
  Jalankan: "HomeGPT ingin menjalankan terminal di luar folder kerja.",
  "Hapus permanen": "Pengaturan keamanan meminta konfirmasi sebelum menghapus.",
  "Terminal di folder": "HomeGPT ingin menjalankan perintah terminal di folder ini.",
  "Terminal menyentuh path": "Perintah terminal menyebut path di luar folder kerja.",
  "Proses latar di folder": "HomeGPT ingin menjalankan proses latar di folder ini.",
  "Proses latar menyentuh path": "Proses latar menyebut path di luar folder kerja.",
};

/**
 * Dialog izin satu klik untuk tool yang menyentuh lokasi di luar folder kerja.
 * Tidak bisa ditutup dengan Esc tanpa jawaban: memilih Tolak akan membatalkan tool.
 * Tampil di pojok kanan bawah agar tidak memblokir percakapan.
 */
export function ApprovalDialog({ request }: { request: ApprovalRequest }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Reset state saat request berbeda datang.
  useEffect(() => {
    setBusy(false);
    setError(null);
  }, [request.requestId]);

  const answer = async (approved: boolean) => {
    setBusy(true);
    setError(null);
    try {
      await toolApprove(request.requestId, approved);
    } catch {
      setError("Jawaban tidak terkirim. Coba lagi.");
      setBusy(false);
    }
  };

  return (
    <div
      className="approval"
      role="alertdialog"
      aria-modal="false"
      aria-labelledby="approval-title"
      aria-describedby="approval-desc"
    >
      <div className="flex items-start gap-2">
        <ShieldCheck size={17} className="mt-0.5 shrink-0 text-accent-text" />
        <div className="min-w-0 flex-1">
          <h2 id="approval-title" className="text-[13px] font-semibold text-text">
            Izin: {request.action}
          </h2>
          <p id="approval-desc" className="mt-0.5 text-[12px] leading-snug text-text-2">
            {ACTION_DESCRIPTION[request.action] ?? "HomeGPT meminta izin untuk mengakses lokasi ini."}
          </p>
        </div>
        <button
          type="button"
          className="btn btn-ghost btn-icon h-6 w-6 shrink-0"
          onClick={() => void answer(false)}
          aria-label="Tolak"
          title="Tolak"
          disabled={busy}
        >
          <X size={13} />
        </button>
      </div>
      <p className="tool-target mono mt-2 break-all rounded-sm border border-line bg-surface-2 px-2 py-1.5 text-[12px] leading-snug text-text">
        {request.target}
      </p>
      {error && <p className="mt-2 text-[12px] text-err">{error}</p>}
      <div className="mt-3 flex justify-end gap-2">
        <button type="button" className="btn btn-secondary h-8" onClick={() => void answer(false)} disabled={busy}>
          Tolak
        </button>
        <button type="button" className="btn btn-primary h-8" onClick={() => void answer(true)} disabled={busy} autoFocus>
          Izinkan
        </button>
      </div>
    </div>
  );
}
