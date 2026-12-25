import { create } from "zustand";
import * as ipc from "../lib/ipc";
import type { ProviderDto, ProviderStatus } from "../lib/types";

export type BootPhase = "loading" | "onboarding" | "ready";

interface ProvidersState {
  phase: BootPhase;
  providers: ProviderDto[];
  status: ProviderStatus | null;
  loadError: string | null;
  /** Muat ulang daftar provider dan status dari backend. */
  refresh: () => Promise<void>;
  /** Dipanggil setelah provider disimpan/dihapus. */
  boot: () => Promise<void>;
}

export const useProviders = create<ProvidersState>((set) => ({
  phase: "loading",
  providers: [],
  status: null,
  loadError: null,

  refresh: async () => {
    try {
      const [providers, status] = await Promise.all([ipc.providersList(), ipc.providersStatus()]);
      set({ providers, status, loadError: null });
      return;
    } catch (e) {
      const message = e instanceof Error ? e.message : "Gagal memuat provider.";
      set({ loadError: message });
    }
  },

  boot: async () => {
    set({ phase: "loading", loadError: null });
    try {
      const [providers, status, onboarded] = await Promise.all([
        ipc.providersList(),
        ipc.providersStatus(),
        ipc.settingsGet("onboarded"),
      ]);
      // Wizard hanya untuk pemakai baru: butuh provider DAN belum pernah menyelesaikan onboarding.
      const isNewUser = !status.hasProvider && onboarded !== "1";
      set({
        providers,
        status,
        phase: isNewUser ? "onboarding" : "ready",
        loadError: null,
      });
    } catch (e) {
      const message = e instanceof Error ? e.message : "Gagal memuat data.";
      set({ loadError: message, phase: "onboarding" });
    }
  },
}));

/** Model default pertama dari semua provider (untuk label di UI). */
export function pickDefaultModel(providers: ProviderDto[]) {
  for (const p of providers) {
    const m = p.models.find((x) => x.isDefault) ?? p.models[0];
    if (m) return { provider: p, model: m };
  }
  return null;
}

