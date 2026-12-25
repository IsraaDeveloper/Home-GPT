import { ClockCounterClockwise } from "@phosphor-icons/react";

/** Halaman Aktivitas (aktif di M3). */
export function ActivityPage() {
  return (
    <section className="flex-1 overflow-y-auto px-8 py-7">
      <div className="mx-auto w-full max-w-[760px]">
        <div className="flex items-center gap-2 text-text-2">
          <ClockCounterClockwise size={20} />
          <h1 className="text-[24px] font-semibold leading-tight text-text">Aktivitas</h1>
        </div>
        <p className="mt-2 max-w-[62ch] text-[14px] leading-relaxed text-text-2">
          Catatan setiap file yang dibaca, diubah, dihapus, dan perintah terminal yang dijalankan
          HomeGPT. Halaman ini aktif di M3.
        </p>
      </div>
    </section>
  );
}
