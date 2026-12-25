/** Panggilan aman ke backend Tauri; mengembalikan null saat dirender di browser (vite dev). */

type InvokeFn = <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;

async function getInvoke(): Promise<InvokeFn | null> {
  if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) return null;
  const mod = await import("@tauri-apps/api/core");
  return mod.invoke as InvokeFn;
}

export const isTauri = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export async function invokeSafe<T>(cmd: string, args?: Record<string, unknown>): Promise<T | null> {
  const invoke = await getInvoke();
  if (!invoke) return null;
  return invoke<T>(cmd, args);
}

export type WindowAction = "minimize" | "toggle-maximize" | "close";

export async function windowAction(action: WindowAction): Promise<void> {
  await invokeSafe<void>("window_action", { action });
}

export interface AppInfo {
  name: string;
  version: string;
  platform: string;
}

export async function appInfo(): Promise<AppInfo | null> {
  return invokeSafe<AppInfo>("app_info");
}
