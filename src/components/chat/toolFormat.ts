/** Pembaca konten tool_result (JSON {output, preview, ok, data}) dengan aman. */
export interface ToolResultPayload {
  output: string;
  preview: string;
  ok: boolean;
  status: "ok" | "error" | "cancelled";
  data: Record<string, unknown> | null;
}

export function parseToolResult(raw: string): ToolResultPayload {
  try {
    const v = JSON.parse(raw) as Record<string, unknown>;
    const status = typeof v.status === "string" ? v.status : v.ok === true ? "ok" : "error";
    // Data error tidak terstruktur (mis. {kind:"error", code}) bukan hasil tool yang berhasil:
    // jangan diperlakukan sebagai diff/exit code.
    const dataObj = v.data && typeof v.data === "object" ? (v.data as Record<string, unknown>) : null;
    const data = dataObj && dataObj.kind === "error" ? null : dataObj;
    return {
      output: typeof v.output === "string" ? v.output : raw,
      preview: typeof v.preview === "string" ? v.preview : "",
      ok: v.ok === true,
      status: status === "ok" || status === "cancelled" ? status : "error",
      data,
    };
  } catch {
    return { output: raw, preview: "", ok: true, status: "ok", data: null };
  }
}

/** Path yang ditampilkan singkat: relatif terhadap folder kerja bila memungkinkan. */
export function shortPath(p: string, workDir: string | null): string {
  if (!workDir) return p;
  const norm = (s: string) => s.replace(/\//g, "\\").replace(/\\+$/, "");
  const w = norm(workDir);
  const x = norm(p);
  if (x.toLowerCase().startsWith(w.toLowerCase() + "\\")) return x.slice(w.length + 1);
  if (x.toLowerCase() === w.toLowerCase()) return ".";
  return x;
}

/** Angka byte → teks singkat. */
export function humanSize(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}
