import { useCallback, useEffect, useRef, useState } from "react";
import {
  CaretDown,
  CaretRight,
  Check,
  FileText,
  FolderOpen,
  Globe,
  ListChecks,
  MagnifyingGlass,
  PencilSimple,
  Play,
  Stop,
  Terminal,
  Trash,
  Warning,
} from "@phosphor-icons/react";
import { activityClear, activityList, activityTools, listenActivity } from "../lib/chatIpc";
import { IpcError } from "../lib/ipc";
import type { ActivityDto } from "../lib/types";
import { ConfirmDialog } from "../components/providers/ProviderForm";
import { shortPath } from "../components/chat/toolFormat";

const TOOL_ICON: Record<string, React.ReactNode> = {
  read_file: <FileText size={15} />,
  write_file: <FileText size={15} />,
  edit_file: <PencilSimple size={15} />,
  list_dir: <FolderOpen size={15} />,
  glob: <MagnifyingGlass size={15} />,
  grep: <MagnifyingGlass size={15} />,
  create_dir: <FolderOpen size={15} />,
  move_path: <PencilSimple size={15} />,
  delete_path: <Trash size={15} />,
  run_command: <Terminal size={15} />,
  start_process: <Play size={15} />,
  kill_process: <Stop size={15} />,
  fetch_url: <Globe size={15} />,
  set_todos: <ListChecks size={15} />,
};

const TOOL_LABEL: Record<string, string> = {
  read_file: "Baca file",
  write_file: "Tulis file",
  edit_file: "Edit file",
  list_dir: "Lihat folder",
  glob: "Cari file",
  grep: "Cari teks",
  create_dir: "Buat folder",
  move_path: "Pindah",
  delete_path: "Hapus",
  run_command: "Perintah terminal",
  start_process: "Mulai proses",
  kill_process: "Hentikan proses",
  fetch_url: "Ambil URL",
};

function useWorkDir(): string | null {
  const [workDir, setWorkDir] = useState<string | null>(null);
  useEffect(() => {
    import("../lib/ipc").then((m) => m.settingsGet("work_dir")).then(setWorkDir).catch(() => undefined);
  }, []);
  return workDir;
}

function targetOf(a: ActivityDto, workDir: string | null): string {
  try {
    const args = JSON.parse(a.argsJson) as Record<string, unknown>;
    const s = (k: string) => (typeof args[k] === "string" ? (args[k] as string) : "");
    switch (a.tool) {
      case "read_file":
      case "write_file":
      case "edit_file":
      case "list_dir":
      case "create_dir":
      case "delete_path":
        return shortPath(s("path") || ".", workDir);
      case "move_path":
        return `${shortPath(s("from"), workDir)} → ${shortPath(s("to"), workDir)}`;
      case "glob":
        return s("pattern");
      case "grep":
        return `/${s("pattern")}/`;
      case "run_command":
      case "start_process":
        return s("command").split("\n")[0];
      case "fetch_url":
        return s("url");
      default:
        return "";
    }
  } catch {
    return "";
  }
}

function relativeTime(iso: string): string {
  const t = new Date(iso).getTime();
  if (Number.isNaN(t)) return "";
  const diff = Date.now() - t;
  const m = Math.floor(diff / 60000);
  if (m < 1) return "baru saja";
  if (m < 60) return `${m} menit lalu`;
  const h = Math.floor(m / 60);
  if (h < 24) return `${h} jam lalu`;
  const d = new Date(t);
  return `${d.getDate()}/${d.getMonth() + 1}/${d.getFullYear()} ${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

function fullTime(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleString("id-ID", { dateStyle: "medium", timeStyle: "medium" });
}

/**
 * Halaman Aktivitas: catatan semua tool yang menyentuh file & terminal.
 * Filter per tool, expand detail per baris, kosongkan log dengan konfirmasi.
 */
export function ActivityPage() {
  const workDir = useWorkDir();
  const [items, setItems] = useState<ActivityDto[]>([]);
  const [tools, setTools] = useState<string[]>([]);
  const [toolFilter, setToolFilter] = useState<string>("");
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [confirmClear, setConfirmClear] = useState(false);
  const requestId = useRef(0);

  const load = useCallback(async () => {
    const mine = ++requestId.current;
    try {
      const [list, meta] = await Promise.all([
        activityList({ tool: toolFilter || null, limit: 300 }),
        activityTools(),
      ]);
      if (mine !== requestId.current) return;
      setItems(list);
      setTools(meta.tools);
      setError(null);
    } catch (e) {
      if (mine !== requestId.current) return;
      setError(e instanceof IpcError ? e.message : "Gagal memuat aktivitas.");
    } finally {
      if (mine === requestId.current) setLoaded(true);
    }
  }, [toolFilter]);

  useEffect(() => {
    void load();
  }, [load]);

  // Muat ulang saat ada tool baru dijalankan (dari event), dengan debounce.
  useEffect(() => {
    let dispose: (() => void) | undefined;
    let timer: number | undefined;
    void listenActivity(() => {
      window.clearTimeout(timer);
      timer = window.setTimeout(() => void load(), 250);
    }).then((fn) => {
      dispose = fn;
    });
    return () => {
      window.clearTimeout(timer);
      dispose?.();
    };
  }, [load]);

  const clear = async () => {
    setConfirmClear(false);
    try {
      await activityClear();
      await load();
    } catch (e) {
      setError(e instanceof IpcError ? e.message : "Gagal mengosongkan log.");
    }
  };

  return (
    <section className="flex-1 overflow-y-auto">
      <div className="mx-auto w-full max-w-[900px] px-8 pb-12 pt-7">
        <div className="flex items-end justify-between gap-4">
          <div>
            <h1 className="text-[24px] font-semibold leading-tight text-text">Aktivitas</h1>
            <p className="mt-1.5 max-w-[62ch] text-[13px] leading-relaxed text-text-2">
              Catatan setiap file yang dibaca, diubah, dihapus, dan perintah terminal yang dijalankan
              HomeGPT. Klik baris untuk melihat detail.
            </p>
          </div>
          {items.length > 0 && (
            <button type="button" className="btn btn-secondary shrink-0" onClick={() => setConfirmClear(true)}>
              <Trash size={14} />
              Kosongkan log
            </button>
          )}
        </div>

        <div className="mt-5 flex items-center gap-2 border-b border-line pb-3">
          <label htmlFor="act-tool" className="text-[12px] text-text-2">
            Tool
          </label>
          <div className="relative">
            <select
              id="act-tool"
              className="input h-8 w-[220px] pr-8"
              value={toolFilter}
              onChange={(e) => setToolFilter(e.target.value)}
            >
              <option value="">Semua tool</option>
              {tools.map((t) => (
                <option key={t} value={t}>
                  {TOOL_LABEL[t] ?? t}
                </option>
              ))}
            </select>
            <CaretDown size={12} className="pointer-events-none absolute right-2.5 top-1/2 -translate-y-1/2 text-text-3" />
          </div>
          <span className="whitespace-nowrap text-[12px] text-text-3">
            {loaded ? `${items.length} catatan` : "Memuat…"}
          </span>
        </div>

        {error && (
          <div className="mt-4 flex items-start gap-2 rounded-sm border border-err/40 bg-err-soft px-3 py-2 text-[13px] text-text">
            <Warning size={15} className="mt-0.5 shrink-0 text-err" />
            <span>{error}</span>
          </div>
        )}

        {loaded && items.length === 0 && !error ? (
          <div className="pt-8">
            <p className="text-[14px] font-medium text-text">Belum ada aktivitas</p>
            <p className="mt-1 max-w-[56ch] text-[13px] leading-relaxed text-text-2">
              {toolFilter
                ? "Tidak ada catatan untuk tool ini."
                : "Saat HomeGPT membaca atau mengubah file dan menjalankan perintah terminal lewat chat, semuanya tercatat di sini."}
            </p>
          </div>
        ) : (
          <ul className="mt-4 flex flex-col">
            {items.map((a) => (
              <ActivityRow key={a.id} item={a} workDir={workDir} />
            ))}
          </ul>
        )}
      </div>

      {confirmClear && (
        <ConfirmDialog
          title="Kosongkan log aktivitas?"
          body={`${items.length} catatan aktivitas akan dihapus dari riwayat. File dan percakapanmu tidak ikut terhapus.`}
          confirmLabel="Kosongkan log"
          onCancel={() => setConfirmClear(false)}
          onConfirm={() => void clear()}
        />
      )}
    </section>
  );
}

function ActivityRow({ item, workDir }: { item: ActivityDto; workDir: string | null }) {
  const [open, setOpen] = useState(false);
  const target = targetOf(item, workDir);
  let argsPretty = item.argsJson;
  try {
    argsPretty = JSON.stringify(JSON.parse(item.argsJson), null, 2);
  } catch {
    // biarkan apa adanya
  }

  return (
    <li className="border-b border-line">
      <button
        type="button"
        className="flex w-full items-center gap-3 px-1 py-2.5 text-left transition-colors duration-150 ease-[var(--ease)] hover:bg-surface-hover"
        onClick={() => setOpen((o) => !o)}
        aria-expanded={open}
      >
        <span className="shrink-0 text-text-2" aria-hidden="true">
          {TOOL_ICON[item.tool] ?? <Terminal size={15} />}
        </span>
        <span className="w-[150px] shrink-0 truncate text-[13px] font-medium text-text">
          {TOOL_LABEL[item.tool] ?? item.tool}
        </span>
        <span className="mono min-w-0 flex-1 truncate text-[12px] text-text-2" title={target}>
          {target || "—"}
        </span>
        <span className="w-[210px] shrink-0 truncate text-[12px] text-text-3" title={item.sessionTitle ?? undefined}>
          {item.sessionTitle ?? "Tanpa sesi"}
        </span>
        <span className="mono w-[92px] shrink-0 text-right text-[12px] text-text-3" title={fullTime(item.ts)}>
          {relativeTime(item.ts)}
        </span>
        <span
          className="flex w-[92px] shrink-0 items-center justify-end gap-1 text-[12px]"
          title={item.ok ? "Berhasil" : "Gagal / ditolak"}
        >
          {item.ok ? <Check size={13} className="text-ok" /> : <Warning size={13} className="text-err" />}
          <span className={item.ok ? "text-text-2" : "text-text"}>{item.ok ? "berhasil" : "gagal"}</span>
        </span>
        <CaretRight size={12} className={`shrink-0 text-text-3 ${open ? "rotate-90" : ""}`} />
      </button>
      {open && (
        <div className="flex flex-col gap-2 px-1 pb-3 pl-7">
          <p className="text-[12px] text-text-2">{item.summary}</p>
          <div>
            <p className="mb-1 text-[12px] font-medium text-text-2">Argumen</p>
            <pre className="tool-output mono selectable max-h-[220px]">{argsPretty}</pre>
          </div>
          <p className="mono text-[12px] text-text-3">
            {fullTime(item.ts)}
            {item.durationMs > 0 ? ` · ${item.durationMs.toLocaleString("id-ID")} ms` : ""}
          </p>
        </div>
      )}
    </li>
  );
}
