import { ArrowUp, CaretDown, FolderOpen, Plus } from "@phosphor-icons/react";

/**
 * Halaman Chat. M0: kerangka layout (header model, area thread kosong, composer).
 * Streaming dan session hadir di M2.
 */
export function ChatPage() {
  return (
    <section className="flex h-full min-w-0 flex-1 flex-col bg-bg">
      {/* Header percakapan: model picker + folder kerja */}
      <div className="flex h-11 shrink-0 items-center gap-2 border-b border-line px-4">
        <button
          type="button"
          className="btn btn-ghost -ml-2 h-8 gap-1.5 px-2 text-text"
          disabled
          title="Pilih model (aktif setelah provider ditambahkan)"
        >
          <span className="text-[13px] font-medium">Belum ada model</span>
          <CaretDown size={12} className="text-text-3" />
        </button>

        <div className="flex-1" />

        <span
          className="flex items-center gap-1.5 text-[12px] text-text-3"
          title="Folder kerja untuk izin tool"
        >
          <FolderOpen size={14} />
          <span>Folder kerja belum dipilih</span>
        </span>
      </div>

      {/* Area pesan */}
      <div className="flex flex-1 items-center justify-center overflow-y-auto px-6">
        <div className="w-full max-w-[640px]">
          <h1 className="text-[20px] font-semibold leading-snug text-text">
            Mulai dengan menambahkan provider
          </h1>
          <p className="mt-2 max-w-[52ch] text-[14px] leading-relaxed text-text-2">
            HomeGPT terhubung langsung ke API provider pilihanmu. Tambahkan base URL,
            API key, dan model, lalu kirim pesan pertamamu.
          </p>
          <button type="button" className="btn btn-primary mt-5">
            <Plus size={14} />
            Tambah provider
          </button>
        </div>
      </div>

      {/* Composer */}
      <div className="shrink-0 px-6 pb-4">
        <div className="mx-auto w-full max-w-[760px] rounded-md border border-line bg-surface-1">
          <textarea
            rows={2}
            disabled
            placeholder="Tambah provider dulu untuk mulai mengirim pesan"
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
