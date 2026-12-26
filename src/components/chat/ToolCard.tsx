import { useState } from "react";
import {
  CaretRight,
  Check,
  CircleNotch,
  FilePlus,
  FileText,
  FolderOpen,
  FolderPlus,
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
import type { PartDto } from "../../lib/types";
import { parseToolResult, shortPath } from "./toolFormat";

interface Props {
  call: PartDto;
  result?: PartDto;
  workDir: string | null;
}

type Args = Record<string, unknown>;

function parseArgs(raw: string): Args {
  try {
    const v = JSON.parse(raw);
    return v && typeof v === "object" ? (v as Args) : {};
  } catch {
    return {};
  }
}

function str(a: Args, key: string): string {
  const v = a[key];
  return typeof v === "string" ? v : "";
}

/** Ringkasan satu baris tool call: ikon + judul + target. */
function summarize(tool: string, args: Args, workDir: string | null): { icon: React.ReactNode; action: string; target: string } {
  const sp = (p: string) => shortPath(p, workDir);
  switch (tool) {
    case "read_file": {
      const range = args.offset || args.limit ? ` (baris ${args.offset ?? 1}\u2013${Number(args.offset ?? 1) + Number(args.limit) - 1})` : "";
      return { icon: <FileText size={15} />, action: "Baca file", target: sp(str(args, "path")) + range };
    }
    case "write_file":
      return { icon: <FilePlus size={15} />, action: "Tulis file", target: sp(str(args, "path")) };
    case "edit_file":
      return { icon: <PencilSimple size={15} />, action: "Edit file", target: sp(str(args, "path")) };
    case "list_dir":
      return { icon: <FolderOpen size={15} />, action: "Lihat folder", target: sp(str(args, "path") || ".") };
    case "glob":
      return { icon: <MagnifyingGlass size={15} />, action: "Cari file", target: str(args, "pattern") };
    case "grep":
      return { icon: <MagnifyingGlass size={15} />, action: "Cari teks", target: `/${str(args, "pattern")}/` + (args.include ? ` di ${str(args, "include")}` : "") };
    case "create_dir":
      return { icon: <FolderPlus size={15} />, action: "Buat folder", target: sp(str(args, "path")) };
    case "move_path":
      return { icon: <PencilSimple size={15} />, action: "Pindah", target: `${sp(str(args, "from"))} -> ${sp(str(args, "to"))}` };
    case "delete_path":
      return { icon: <Trash size={15} />, action: "Hapus", target: sp(str(args, "path")) };
    case "file_info":
      return { icon: <FileText size={15} />, action: "Info file", target: sp(str(args, "path")) };
    case "run_command":
      return { icon: <Terminal size={15} />, action: "Jalankan perintah", target: firstLine(str(args, "command")) };
    case "start_process":
      return { icon: <Play size={15} />, action: "Mulai proses", target: firstLine(str(args, "command")) };
    case "poll_process":
      return { icon: <CircleNotch size={15} />, action: "Cek proses", target: str(args, "process_id") };
    case "kill_process":
      return { icon: <Stop size={15} />, action: "Hentikan proses", target: str(args, "process_id") };
    case "fetch_url":
      return { icon: <Globe size={15} />, action: "Ambil URL", target: str(args, "url") };
    case "set_todos":
      return { icon: <ListChecks size={15} />, action: "Perbarui tugas", target: "" };
    default:
      return { icon: <Terminal size={15} />, action: tool, target: "" };
  }
}

function firstLine(s: string): string {
  const line = s.split("\n")[0] ?? "";
  return line.length > 80 ? `${line.slice(0, 78)}\u2026` : line;
}

interface DiffLine {
  kind: string;
  text: string;
}

/**
 * Kartu tool di dalam alur chat. Satu baris ringkas (ikon, aksi, target, status),
 * bisa di-expand untuk melihat output / diff / checklist. Tanpa kartu bersarang.
 */
export function ToolCard({ call, result, workDir }: Props) {
  const args = parseArgs(call.content);
  const running = call.toolStatus === "running" && !result;
  const failed = call.toolStatus === "error" || (result && !parseToolResult(result.content).ok && call.toolStatus !== "cancelled");
  const [open, setOpen] = useState(false);
  const { icon, action, target } = summarize(call.toolName ?? "", args, workDir);
  const payload = result ? parseToolResult(result.content) : null;
  const data = payload?.data ?? null;
  const name = call.toolName ?? "";
  const isCommand = name === "run_command" || name === "start_process";
  const isFetch = name === "fetch_url";

  // Ringkasan status di kanan.
  let statusText = "";
  if (running) statusText = isCommand ? "menjalankan..." : isFetch ? "mengambil..." : "berjalan...";
  else if (call.toolStatus === "cancelled") statusText = "dihentikan";
  else if (payload) {
    if (call.toolName === "run_command" && typeof data?.exitCode === "number") {
      statusText = data.exitCode === 0 ? "selesai" : `exit ${data.exitCode}`;
    } else if (call.toolName === "edit_file" && data && typeof data.added === "number") {
      statusText = `+${data.added} \u2212${data.removed}`;
    } else if (call.toolName === "glob" && payload.preview) {
      statusText = payload.preview;
    } else if (call.toolName === "grep" && payload.preview) {
      statusText = payload.preview;
    } else if (payload.ok) {
      statusText = payload.preview && payload.preview.length <= 40 ? payload.preview : "selesai";
    } else {
      statusText = "gagal";
    }
  }

  const command = isCommand ? (str(args, "command") || target) : "";
  // Untuk command/fetch, detail disembunyikan dari thread agar tidak memenuhi chat.
  // Detail tetap tersedia di halaman Aktivitas.
  const showDetails = !isCommand && !isFetch;
  const hasDetails = showDetails && Boolean(result) && (payload!.output.length > 0 || Boolean(data?.diff));
  const diff = data && Array.isArray(data.diff) ? (data.diff as DiffLine[]) : null;

  return (
    <div className="tool" data-state={running ? "running" : failed ? "error" : "ok"}>
      <button
        type="button"
        className="tool-head"
        onClick={() => hasDetails && setOpen((o) => !o)}
        aria-expanded={hasDetails ? open : undefined}
        disabled={!hasDetails}
        title={hasDetails ? (open ? "Tutup detail" : "Lihat detail") : undefined}
      >
        <span className="tool-icon" aria-hidden="true">
          {running ? <CircleNotch size={15} className="spin" /> : icon}
        </span>
        <span className="tool-action">{action}</span>
        {isCommand ? (
          <span className="tool-target tool-target-command mono" title={command}>
            <span className="tool-prompt" aria-hidden="true">&gt;_</span>
            <span className="truncate">{command}</span>
          </span>
        ) : target ? (
          <span className="tool-target mono" title={target}>
            {target}
          </span>
        ) : null}
        <span className="tool-status">
          {failed && <Warning size={13} className="text-err" />}
          {!running && !failed && payload?.ok && call.toolStatus === "ok" && <Check size={13} className="text-ok" />}
          <span className="truncate">{statusText}</span>
        </span>
        {hasDetails && (
          <CaretRight size={12} className={`tool-caret shrink-0 ${open ? "rotate-90" : ""}`} aria-hidden="true" />
        )}
      </button>

      {open && result && payload && (
        <div className="tool-body">
          {diff && call.toolName === "edit_file" ? (
            <pre className="tool-diff mono">
              {diff.map((d, i) => (
                <div key={i} className="tool-diff-line" data-kind={d.kind}>
                  <span className="tool-diff-mark">{d.kind === " " ? " " : d.kind}</span>
                  <span>{d.text || " "}</span>
                </div>
              ))}
            </pre>
          ) : (
            <pre className="tool-output mono selectable">{payload.output || "(tidak ada output)"}</pre>
          )}
          <ToolMeta tool={call.toolName ?? ""} data={data} />
        </div>
      )}

      {/* Tanpa result tapi failed (mis. ditolak sebelum jalan): tampilkan alasan singkat. */}
      {!result && call.toolStatus === "error" && !showDetails && (
        <p className="tool-meta">{payload?.output || "Tool tidak dijalankan."}</p>
      )}
      {!result && call.toolStatus === "error" && showDetails && (
        <pre className="tool-output mono selectable">{payload ? payload.output : "Tool tidak dijalankan."}</pre>
      )}
    </div>
  );
}

function ToolMeta({ tool, data }: { tool: string; data: Record<string, unknown> | null }) {
  if (!data) return null;
  const bits: string[] = [];
  // Path folder & durasi sudah tercantum di output (baris "[exit code: … | … ms]"); hanya tambah bila belum.
  if (typeof data.cwd === "string" && tool === "run_command") bits.push(`di ${data.cwd}`);
  if (typeof data.timedOut === "boolean" && data.timedOut) bits.push("timeout");
  if (tool === "start_process" && typeof data.processId === "string") bits.push(`id ${data.processId}`);
  if (tool === "fetch_url" && typeof data.status === "number") bits.push(`HTTP ${data.status}`);
  if (bits.length === 0) return null;
  return <p className="tool-meta mono">{bits.join(" \u00b7 ")}</p>;
}

