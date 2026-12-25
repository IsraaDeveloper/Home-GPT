import { Brain } from "@phosphor-icons/react";

/** Halaman Memori (aktif di M5). */
export function MemoryPage() {
  return (
    <section className="flex-1 overflow-y-auto px-8 py-7">
      <div className="mx-auto w-full max-w-[760px]">
        <div className="flex items-center gap-2 text-text-2">
          <Brain size={20} />
          <h1 className="text-[24px] font-semibold leading-tight text-text">Memori</h1>
        </div>
        <p className="mt-2 max-w-[62ch] text-[14px] leading-relaxed text-text-2">
          Tempat melihat, mengedit, dan menghapus hal yang diingat HomeGPT tentang kamu. HomeGPT
          menyimpan fakta dan preferensi lewat tool memori saat dia menilai itu berguna untuk sesi
          berikutnya. Halaman ini aktif di M5.
        </p>
      </div>
    </section>
  );
}
