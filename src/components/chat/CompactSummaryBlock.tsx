import { useState } from "react";
import { CaretRight } from "@phosphor-icons/react";
import type { ChatMessageDto } from "../../lib/types";
import { Markdown } from "./Markdown";

/**
 * Pesan pembuka sesi lanjutan: berisi konteks ringkasan dari compact.
 * Tampil sebagai blok yang bisa dilipat (default tertutup, 2 baris cuplikan),
 * bukan pesan pengguna biasa — supaya tidak terlihat seolah-olah pengguna menulisnya.
 */
export function CompactSummaryBlock({ message }: { message: ChatMessageDto }) {
  const [open, setOpen] = useState(false);
  const raw = message.parts.filter((p) => p.kind === "text").map((p) => p.content).join("\n\n");
  // Buang header penanda internal; sisakan isi ringkasan.
  const body = raw.replace(/^\[Ringkasan percakapan sebelumnya[^\]]*\]\s*/i, "").trim();
  const preview = body.replace(/[#*_`>\-]/g, "").replace(/\s+/g, " ").slice(0, 140);

  return (
    <div className="compact-block">
      <button
        type="button"
        className="compact-head"
        onClick={() => setOpen((o) => !o)}
        aria-expanded={open}
      >
        <CaretRight size={13} className={`shrink-0 ${open ? "rotate-90" : ""}`} aria-hidden="true" />
        <span className="text-[13px] font-medium text-text">Ringkasan percakapan sebelumnya</span>
        <span className="ml-auto shrink-0 text-[12px] text-text-3">{open ? "Sembunyikan" : "Lihat"}</span>
      </button>
      {!open && preview && <p className="compact-preview">{preview}…</p>}
      {open && (
        <div className="compact-body">
          <Markdown text={body} />
        </div>
      )}
    </div>
  );
}
