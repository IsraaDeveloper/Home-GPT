import { useEffect, useRef } from "react";
import { CircleNotch } from "@phosphor-icons/react";
import type { ContextStatus } from "../../lib/types";

/**
 * Meter konteks sesi: ring kecil + angka `terpakai / total`.
 * Warna mengikuti level pemakaian tapi tidak pernah menjadi satu-satunya penanda:
 * angka & teks status (mis. "penuh") selalu ada.
 * Klik membuka popover detail (encoding, sumber angka, reservasi output).
 */
export function ContextMeter({
  context,
  compacting,
  open,
  archived,
  onToggle,
  onCompact,
}: {
  context: ContextStatus | null;
  compacting: boolean;
  open: boolean;
  /** Sesi arsip hanya bisa dibaca: tombol Compact diganti keterangan. */
  archived: boolean;
  onToggle: () => void;
  onCompact: () => void;
}) {
  if (!context) {
    return (
      <span className="ctx-meter" title="Memuat pemakaian konteks…">
        <span className="mono text-[12px] text-text-3">— / —</span>
      </span>
    );
  }
  const pct = Math.max(0, Math.min(100, context.percent));
  const level: "ok" | "warn" | "full" = context.blocked || pct >= 100 ? "full" : pct >= 80 ? "warn" : "ok";
  const r = 7;
  const c = 2 * Math.PI * r;
  const dash = (pct / 100) * c;

  return (
    <div className="relative">
      <button
        type="button"
        className="ctx-meter"
        data-level={level}
        onClick={onToggle}
        aria-expanded={open}
        aria-haspopup="dialog"
        title="Pemakaian konteks. Klik untuk detail."
      >
        <svg width="18" height="18" viewBox="0 0 18 18" aria-hidden="true" className="shrink-0">
          <circle cx="9" cy="9" r={r} fill="none" stroke="var(--line-strong)" strokeWidth="2.5" />
          <circle
            cx="9"
            cy="9"
            r={r}
            fill="none"
            stroke="currentColor"
            strokeWidth="2.5"
            strokeDasharray={`${dash} ${c - dash}`}
            strokeLinecap="butt"
            transform="rotate(-90 9 9)"
          />
        </svg>
        <span className="mono whitespace-nowrap text-[12px]">
          {fmt(context.used)} / {fmt(context.total)}
        </span>
        {(level === "full" || level === "warn") && (
          <span className="text-[12px] font-medium">{level === "full" ? "penuh" : "hampir penuh"}</span>
        )}
      </button>
      {open && (
        <ContextPopover context={context} compacting={compacting} archived={archived} onCompact={onCompact} level={level} />
      )}
    </div>
  );
}

function fmt(n: number): string {
  if (n < 1000) return String(n);
  const k = n / 1000;
  if (k >= 1000) return `${(k / 1000).toFixed(1).replace(".", ",")}M`;
  return `${k >= 100 ? Math.round(k) : k.toFixed(1).replace(".", ",")}k`;
}

function ContextPopover({
  context,
  compacting,
  archived,
  onCompact,
  level,
}: {
  context: ContextStatus;
  compacting: boolean;
  archived: boolean;
  onCompact: () => void;
  level: "ok" | "warn" | "full";
}) {
  // Tutup dengan Esc atau klik di luar.
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        const btn = ref.current?.previousElementSibling as HTMLButtonElement | null;
        btn?.click();
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, []);

  return (
    <div
      ref={ref}
      className="ctx-pop"
      role="dialog"
      aria-label="Detail pemakaian konteks"
    >
      <div className="flex items-baseline justify-between gap-3">
        <span className="text-[13px] font-medium text-text">Konteks</span>
        <span className="mono text-[12px] text-text-2">
          {context.percent.toLocaleString("id-ID", { maximumFractionDigits: 1 })}%
        </span>
      </div>
      <div className="mt-2 h-[6px] w-full rounded-sm bg-surface-2" aria-hidden="true">
        <div
          className="ctx-bar"
          data-level={level}
          style={{ width: `${Math.max(2, Math.min(100, context.percent))}%` }}
        />
      </div>
      <dl className="mt-3 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5 text-[12px]">
        <dt className="text-text-3">Terpakai</dt>
        <dd className="mono text-right text-text">
          {context.used.toLocaleString("id-ID")} token
        </dd>
        <dt className="text-text-3">Ringkasan compact</dt>
        <dd className="mono text-right text-text-2">
          {context.summaryTokens != null ? `${context.summaryTokens.toLocaleString("id-ID")} token` : "—"}
        </dd>
        <dt className="text-text-3">Context window</dt>
        <dd className="mono text-right text-text">{context.total.toLocaleString("id-ID")} token</dd>
        <dt className="text-text-3">Direservasi untuk jawaban</dt>
        <dd className="mono text-right text-text">{context.reservedOutput.toLocaleString("id-ID")} token</dd>
        <dt className="text-text-3">Total untuk request berikutnya</dt>
        <dd className="mono text-right text-text">
          {(context.used + context.reservedOutput).toLocaleString("id-ID")} token
        </dd>
        <dt className="text-text-3">Sumber angka</dt>
        <dd className="text-right text-text-2">
          {context.source === "usage" ? "usage provider" : "estimasi tokenizer"} ({context.encoding})
        </dd>
        <dt className="text-text-3">Pesan di sesi</dt>
        <dd className="mono text-right text-text">{context.messageCount}</dd>
        {context.lastActualInput != null && (
          <>
            <dt className="text-text-3">Input aktual terakhir</dt>
            <dd className="mono text-right text-text-2">{context.lastActualInput.toLocaleString("id-ID")}</dd>
          </>
        )}
      </dl>
      {archived ? (
        <p className="mt-3 text-[12px] leading-snug text-text-3">
          Sesi ini sudah diarsipkan dan hanya bisa dibaca. Percakapan berlanjut di sesi lanjutan.
        </p>
      ) : context.blocked ? (
        <p className="mt-3 text-[12px] leading-snug text-text">
          Prompt berikutnya tidak muat lagi di context window. Compact untuk merangkum percakapan ini dan melanjutkan di
          sesi baru.
        </p>
      ) : (
        <p className="mt-3 text-[12px] leading-snug text-text-3">
          Bila sisa konteks tidak cukup untuk jawaban berikutnya, chat diblokir dan kamu perlu menjalankan Compact.
        </p>
      )}
      {!archived && (
        <div className="mt-3">
          <button type="button" className="btn btn-secondary h-8 w-full" onClick={onCompact} disabled={compacting}>
            {compacting && <CircleNotch size={13} className="spin" />}
            {compacting ? "Merangkum…" : "Compact konteks"}
          </button>
        </div>
      )}
    </div>
  );
}

/** Banner yang muncul saat konteks penuh dan input diblokir. */
export function ContextBlockedBanner({
  context,
  compacting,
  onCompact,
  onDismiss,
}: {
  context: ContextStatus;
  compacting: boolean;
  onCompact: () => void;
  onDismiss?: () => void;
}) {
  return (
    <div className="mx-auto w-full max-w-[760px] px-6 pb-2">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2 rounded-md border border-warn/50 bg-warn-soft px-3 py-2.5">
        <div className="min-w-0 flex-1 basis-[320px]">
          <p className="text-[13px] font-medium text-text">Context penuh — percakapan tidak bisa dilanjutkan di sesi ini</p>
          <p className="mt-0.5 text-[12px] leading-snug text-text-2">
            Prompt berikutnya {context.used.toLocaleString("id-ID")} token + cadangan jawaban{" "}
            {context.reservedOutput.toLocaleString("id-ID")} token melebihi context window{" "}
            {context.total.toLocaleString("id-ID")} token. Compact akan merangkum percakapan ini lalu membuka sesi baru
            berisi ringkasannya.
          </p>
        </div>
        <button type="button" className="btn btn-primary h-8 shrink-0" onClick={onCompact} disabled={compacting}>
          {compacting && <CircleNotch size={13} className="spin" />}
          {compacting ? "Merangkum…" : "Compact konteks"}
        </button>
        {onDismiss && (
          <button type="button" className="btn btn-ghost h-8 shrink-0" onClick={onDismiss}>
            Nanti
          </button>
        )}
      </div>
    </div>
  );
}
