import { useState } from "react";
import { ProvidersTab } from "./settings/ProvidersTab";

type Tab = "providers" | "behavior" | "data";

const TABS: { id: Tab; label: string }[] = [
  { id: "providers", label: "Provider & model" },
  { id: "behavior", label: "Perilaku" },
  { id: "data", label: "Data" },
];

/** Halaman Pengaturan. M1: tab Provider & model aktif; tab lain menyusul. */
export function SettingsPage() {
  const [tab, setTab] = useState<Tab>("providers");

  return (
    <section className="flex-1 overflow-y-auto">
      <div className="mx-auto w-full max-w-[860px] px-8 pb-12 pt-7">
        <h1 className="text-[24px] font-semibold leading-tight text-text">Pengaturan</h1>

        <div className="mt-5 flex items-center gap-6 border-b border-line" role="tablist">
          {TABS.map((t) => (
            <button
              key={t.id}
              type="button"
              role="tab"
              aria-selected={tab === t.id}
              data-active={tab === t.id}
              className="tab"
              onClick={() => setTab(t.id)}
            >
              {t.label}
            </button>
          ))}
        </div>

        <div className="pt-6">
          {tab === "providers" && <ProvidersTab />}
          {tab === "behavior" && (
            <div className="max-w-[62ch]">
              <h2 className="text-[18px] font-semibold text-text">Perilaku</h2>
              <p className="mt-1 text-[13px] leading-relaxed text-text-2">
                Pengaturan izin tool (konfirmasi sebelum hapus dan terminal) hadir bersama agent di M3,
                disusul memori otomatis dan preferensi tampilan.
              </p>
            </div>
          )}
          {tab === "data" && (
            <div className="max-w-[62ch]">
              <h2 className="text-[18px] font-semibold text-text">Data</h2>
              <p className="mt-1 text-[13px] leading-relaxed text-text-2">
                Export, import, dan reset data tersedia setelah sesi dan memori aktif.
              </p>
            </div>
          )}
        </div>
      </div>
    </section>
  );
}
