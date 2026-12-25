import { useUi } from "../stores/ui";
import { Brain, GearSix, ClockCounterClockwise, ChatCircleDots } from "@phosphor-icons/react";

/** Halaman untuk modul yang belum aktif, dengan penjelasan singkat fungsinya. */
export function PlaceholderPage() {
  const view = useUi((s) => s.view);
  const setView = useUi((s) => s.setView);

  const meta = {
    memory: {
      icon: <Brain size={20} />,
      title: "Memori",
      body: "Tempat melihat, mengedit, dan menghapus hal yang diingat HomeGPT tentang kamu. Belum aktif di versi ini.",
    },
    activity: {
      icon: <ClockCounterClockwise size={20} />,
      title: "Aktivitas",
      body: "Catatan setiap file yang dibaca, diubah, dihapus, dan perintah terminal yang dijalankan. Belum aktif di versi ini.",
    },
    settings: {
      icon: <GearSix size={20} />,
      title: "Pengaturan",
      body: "Provider, model, folder yang diizinkan, dan perilaku agent diatur di sini. Belum aktif di versi ini.",
    },
  }[view as "memory" | "activity" | "settings"];

  if (!meta) {
    return (
      <section className="flex flex-1 items-center justify-center">
        <button type="button" className="btn btn-secondary" onClick={() => setView("chat")}>
          <ChatCircleDots size={14} />
          Kembali ke Chat
        </button>
      </section>
    );
  }

  return (
    <section className="flex-1 overflow-y-auto px-8 py-7">
      <div className="mx-auto w-full max-w-[720px]">
        <div className="flex items-center gap-2 text-text-2">
          {meta.icon}
          <h1 className="text-[20px] font-semibold text-text">{meta.title}</h1>
        </div>
        <p className="mt-2 max-w-[60ch] text-[14px] leading-relaxed text-text-2">{meta.body}</p>
      </div>
    </section>
  );
}
