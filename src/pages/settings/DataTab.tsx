import { useState } from "react";
import { DownloadSimple, UploadSimple, Trash, WarningCircle } from "@phosphor-icons/react";
import { save, open } from "@tauri-apps/plugin-dialog";
import { dataExportFile, dataImportFile, dataReset, IpcError } from "../../lib/ipc";
import { useProviders } from "../../stores/providers";
import { useChat } from "../../stores/chat";
import { ConfirmDialog } from "../../components/providers/ProviderForm";

type ResetScope = "conversations" | "memory" | "all";

export function DataTab() {
  const [busy, setBusy] = useState<string | null>(null);
  const [msg, setMsg] = useState<{ kind: "ok" | "err"; text: string } | null>(null);
  const [confirmReset, setConfirmReset] = useState<ResetScope | null>(null);
  const refreshProviders = useProviders((s) => s.refresh);
  const loadSessions = useChat((s) => s.loadSessions);
  const openSession = useChat((s) => s.openSession);

  const afterChange = async () => {
    await refreshProviders();
    await loadSessions();
    await openSession(null);
  };

  const doExport = async () => {
    setBusy("export");
    setMsg(null);
    try {
      const path = await save({
        title: "Export data HomeGPT",
        defaultPath: "homegpt-export.homegpt.json",
        filters: [{ name: "HomeGPT export", extensions: ["json"] }],
      });
      if (!path) return;
      await dataExportFile(path);
      setMsg({ kind: "ok", text: `Data diekspor ke ${path}` });
    } catch (e) {
      setMsg({ kind: "err", text: e instanceof IpcError ? e.message : "Gagal mengekspor data." });
    } finally {
      setBusy(null);
    }
  };

  const doImport = async () => {
    setBusy("import");
    setMsg(null);
    try {
      const picked = await open({
        title: "Import data HomeGPT",
        multiple: false,
        directory: false,
        filters: [{ name: "HomeGPT export", extensions: ["json"] }],
      });
      const path = typeof picked === "string" ? picked : null;
      if (!path) return;
      const r = await dataImportFile(path);
      await afterChange();
      setMsg({
        kind: "ok",
        text: `Import selesai: ${r.providersAdded} provider, ${r.sessionsAdded} percakapan, ${r.memoriesAdded} memori ditambahkan${r.profileImported ? ", profil diperbarui" : ""}.`,
      });
    } catch (e) {
      setMsg({ kind: "err", text: e instanceof IpcError ? e.message : "Gagal mengimpor data." });
    } finally {
      setBusy(null);
    }
  };

  const doReset = async (scope: ResetScope) => {
    setConfirmReset(null);
    setBusy(`reset-${scope}`);
    setMsg(null);
    try {
      await dataReset(scope);
      await afterChange();
      const label = scope === "conversations" ? "Percakapan" : scope === "memory" ? "Memori & profil" : "Semua data lokal";
      setMsg({ kind: "ok", text: `${label} dihapus.` });
    } catch (e) {
      setMsg({ kind: "err", text: e instanceof IpcError ? e.message : "Gagal menghapus data." });
    } finally {
      setBusy(null);
    }
  };

  const resetLabel: Record<ResetScope, { title: string; body: string; confirm: string }> = {
    conversations: {
      title: "Hapus semua percakapan?",
      body: "Semua sesi chat, pesan, todo, dan log aktivitas akan dihapus. Provider, memori, dan profil tetap ada.",
      confirm: "Hapus percakapan",
    },
    memory: {
      title: "Hapus memori & profil?",
      body: "Semua memori dan profil (termasuk riwayat versi) akan dihapus. Percakapan dan provider tetap ada.",
      confirm: "Hapus memori & profil",
    },
    all: {
      title: "Hapus semua data lokal?",
      body: "Semua percakapan, memori, profil, pengaturan, dan provider akan dihapus. API key yang tersimpan juga ikut terhapus. Aplikasi kembali ke kondisi awal.",
      confirm: "Hapus semua data",
    },
  };

  return (
    <div className="flex max-w-[660px] flex-col gap-7">
      <section>
        <h2 className="text-[18px] font-semibold text-text">Data</h2>
        <p className="mt-1 text-[13px] leading-relaxed text-text-2">
          Export dan import data lokal. File export tidak menyertakan API key.
        </p>
      </section>

      <section className="flex flex-col gap-3">
        <h3 className="text-[14px] font-semibold text-text">Export & import</h3>
        <div className="flex flex-wrap items-center gap-2">
          <button type="button" className="btn btn-secondary" disabled={busy !== null} onClick={() => void doExport()}>
            <DownloadSimple size={15} />
            {busy === "export" ? "Mengekspor..." : "Export data"}
          </button>
          <button type="button" className="btn btn-secondary" disabled={busy !== null} onClick={() => void doImport()}>
            <UploadSimple size={15} />
            {busy === "import" ? "Mengimpor..." : "Import data"}
          </button>
        </div>
        <p className="text-[12px] leading-relaxed text-text-3">
          Export berisi provider (tanpa API key), percakapan, memori, dan profil. Import menggabungkan data dengan ID baru; data yang sudah ada tidak ditimpa.
        </p>
      </section>

      <section className="border-t border-line pt-6">
        <h3 className="text-[14px] font-semibold text-text">Hapus data</h3>
        <p className="mt-1 text-[12px] leading-relaxed text-text-3">
          Tindakan ini permanen dan tidak bisa dibatalkan.
        </p>
        <div className="mt-3 flex flex-col gap-2">
          <ResetRow
            label="Hapus semua percakapan"
            desc="Sesi chat, pesan, todo, dan log aktivitas."
            busy={busy === "reset-conversations"}
            disabled={busy !== null}
            onClick={() => setConfirmReset("conversations")}
          />
          <ResetRow
            label="Hapus memori & profil"
            desc="Memori, profil, dan riwayat versi profil."
            busy={busy === "reset-memory"}
            disabled={busy !== null}
            onClick={() => setConfirmReset("memory")}
          />
          <ResetRow
            label="Hapus semua data lokal"
            desc="Kembali ke kondisi awal. Termasuk provider dan API key."
            busy={busy === "reset-all"}
            disabled={busy !== null}
            danger
            onClick={() => setConfirmReset("all")}
          />
        </div>
      </section>

      {msg && (
        <p className={"flex items-start gap-2 text-[13px] " + (msg.kind === "err" ? "text-err" : "text-ok")}>
          {msg.kind === "err" ? <WarningCircle size={15} className="mt-0.5 shrink-0" /> : null}
          <span className="break-all">{msg.text}</span>
        </p>
      )}

      {confirmReset && (
        <ConfirmDialog
          title={resetLabel[confirmReset].title}
          body={resetLabel[confirmReset].body}
          confirmLabel={resetLabel[confirmReset].confirm}
          danger
          onCancel={() => setConfirmReset(null)}
          onConfirm={() => void doReset(confirmReset)}
        />
      )}
    </div>
  );
}

function ResetRow({
  label,
  desc,
  busy,
  disabled,
  danger,
  onClick,
}: {
  label: string;
  desc: string;
  busy: boolean;
  disabled: boolean;
  danger?: boolean;
  onClick: () => void;
}) {
  return (
    <div className="flex items-center justify-between gap-4 border border-line bg-surface-1 px-3 py-2.5" style={{ borderRadius: 6 }}>
      <div className="min-w-0">
        <div className="text-[13px] text-text">{label}</div>
        <div className="mt-0.5 text-[12px] text-text-3">{desc}</div>
      </div>
      <button type="button" className={"btn h-8 shrink-0 " + (danger ? "btn-danger" : "btn-secondary")} disabled={disabled} onClick={onClick}>
        <Trash size={14} />
        {busy ? "Menghapus..." : "Hapus"}
      </button>
    </div>
  );
}
