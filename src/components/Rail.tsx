import { ChatCircleDots, Brain, ClockCounterClockwise, GearSix } from "@phosphor-icons/react";
import { useUi, type View } from "../stores/ui";

interface NavItem {
  view: View;
  label: string;
  icon: React.ReactNode;
}

const NAV: NavItem[] = [
  { view: "chat", label: "Chat", icon: <ChatCircleDots size={19} /> },
  { view: "memory", label: "Memori", icon: <Brain size={19} /> },
  { view: "activity", label: "Aktivitas", icon: <ClockCounterClockwise size={19} /> },
];

/**
 * Rail ikon 48px di kiri. Satu tombol per halaman utama, Pengaturan di bawah.
 * Icon polos tanpa wadah berwarna; state aktif ditandai surface + teks terang.
 */
export function Rail() {
  const view = useUi((s) => s.view);
  const setView = useUi((s) => s.setView);

  return (
    <nav
      className="flex w-12 shrink-0 flex-col items-center gap-1 border-r border-line bg-surface-1 py-2"
      aria-label="Navigasi utama"
    >
      {NAV.map((item) => (
        <RailButton
          key={item.view}
          label={item.label}
          active={view === item.view}
          onClick={() => setView(item.view)}
        >
          {item.icon}
        </RailButton>
      ))}
      <div className="flex-1" />
      <RailButton
        label="Pengaturan"
        active={view === "settings"}
        onClick={() => setView("settings")}
      >
        <GearSix size={19} />
      </RailButton>
    </nav>
  );
}

function RailButton({
  label,
  active,
  onClick,
  children,
}: {
  label: string;
  active: boolean;
  onClick: () => void;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      aria-current={active ? "page" : undefined}
      data-active={active}
      onClick={onClick}
      className="row-btn h-9 w-9 justify-center p-0 data-[active=true]:bg-surface-active data-[active=true]:text-text"
    >
      {children}
    </button>
  );
}
