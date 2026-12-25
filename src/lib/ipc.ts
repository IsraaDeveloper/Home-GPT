import type {
  AppErrorShape,
  ConnectionInput,
  MemoryDto,
  MemoryInput,
  ProfileDto,
  ProfileVersionDto,
  ProviderDto,
  ProviderInput,
  ProviderStatus,
  TestInput,
  TestResult,
} from "./types";

type InvokeFn = <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;

async function getInvoke(): Promise<InvokeFn | null> {
  if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) return null;
  const mod = await import("@tauri-apps/api/core");
  return mod.invoke as InvokeFn;
}

export const isTauri = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export function toAppError(e: unknown): AppErrorShape {
  if (e && typeof e === "object" && "message" in e) {
    const obj = e as { code?: unknown; message?: unknown };
    return {
      code: typeof obj.code === "string" ? obj.code : "error",
      message: typeof obj.message === "string" ? obj.message : String(obj.message),
    };
  }
  return { code: "error", message: typeof e === "string" ? e : "Terjadi kesalahan yang tidak diketahui." };
}

export class IpcError extends Error implements AppErrorShape {
  code: string;
  constructor(e: AppErrorShape) {
    super(e.message);
    this.code = e.code;
  }
}

/** Panggil command Tauri; melempar IpcError({code, message}) saat gagal. */
export async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const invoke = await getInvoke();
  if (!invoke) {
    throw new IpcError({ code: "no_tauri", message: "Backend Tauri tidak tersedia di jendela ini." });
  }
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    throw new IpcError(toAppError(e));
  }
}

/** Versi aman: null di luar Tauri (mis. saat halaman dibuka di browser). */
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

/* ----------------------------- Provider & model ---------------------------- */

export const providersList = () => call<ProviderDto[]>("providers_list");
export const providersStatus = () => call<ProviderStatus>("providers_status");
export const providersSave = (input: ProviderInput) => call<ProviderDto>("providers_save", { input });
export const providersDelete = (id: string) => call<void>("providers_delete", { id });
export const modelsSetDefault = (id: string) => call<void>("models_set_default", { id });
export const providersTest = (input: TestInput) => call<TestResult>("providers_test", { input });
export const providersListModels = (input: ConnectionInput) =>
  call<string[]>("providers_list_models", { input });

export const defaultWorkDir = () => call<string | null>("default_work_dir");

/* --------------------------------- Memori --------------------------------- */

export const memoriesList = () => call<MemoryDto[]>("memories_list");
export const memorySave = (input: MemoryInput) => call<MemoryDto>("memory_save", { input });
export const memoryDelete = (id: string) => call<void>("memory_delete", { id });
export const memoryPin = (id: string, pinned: boolean) => call<MemoryDto>("memory_pin", { id, pinned });
export const memorySearch = (query: string) =>
  call<{ items: MemoryDto[] }>("memory_search", { query });
export const profileGet = () => call<ProfileDto>("profile_get");
export const profileSet = (body: string, reason?: string | null) =>
  call<ProfileDto>("profile_set", { body, reason: reason ?? null });
export const profileVersions = () => call<ProfileVersionDto[]>("profile_versions");
export const profileRollback = (versionId: number) => call<ProfileDto>("profile_rollback", { versionId });

/* ---------------------------------- Data ---------------------------------- */

export interface DataImportResult {
  providersAdded: number;
  sessionsAdded: number;
  messagesAdded: number;
  memoriesAdded: number;
  profileImported: boolean;
}

export const dataExportFile = (path: string) => call<string>("data_export_file", { path });
export const dataImportFile = (path: string) => call<DataImportResult>("data_import_file", { path });
export const dataReset = (scope: "conversations" | "memory" | "all") => call<{ ok: boolean }>("data_reset", { scope });

/* --------------------------------- Settings -------------------------------- */

export const settingsGet = (key: string) => call<string | null>("settings_get", { key });
export const settingsSet = (key: string, value: string) => call<void>("settings_set", { key, value });

/** Buka URL di browser default. Hanya http/https yang diteruskan. */
export async function openExternal(url: string): Promise<void> {
  if (!/^https?:\/\//i.test(url)) return;
  try {
    const mod = await import("@tauri-apps/plugin-opener");
    await mod.openUrl(url);
  } catch {
    window.open(url, "_blank", "noopener,noreferrer");
  }
}

/** Buka dialog pilih folder native. Mengembalikan null jika dibatalkan. */
export async function pickFolder(title: string, defaultPath?: string | null): Promise<string | null> {
  if (!isTauri()) return null;
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const picked = await open({ directory: true, multiple: false, title, defaultPath: defaultPath ?? undefined });
    return typeof picked === "string" ? picked : null;
  } catch {
    return null;
  }
}
