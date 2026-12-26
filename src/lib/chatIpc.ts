import type {
  ActivityDto,
  ApprovalRequest,
  ChatMessageDto,
  CompactAck,
  ContextStatus,
  SendAck,
  SendInput,
  SessionDto,
  TodoItem,
} from "../lib/types";
import { call, isTauri } from "../lib/ipc";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

/* ------------------------------ Sessions IPC ------------------------------ */

export const sessionsList = () => call<SessionDto[]>("sessions_list");
export const sessionCreate = (title?: string, workDir?: string | null) => call<SessionDto>("session_create", { title: title ?? null, workDir: workDir ?? null });
export const sessionSetWorkDir = (id: string, workDir: string | null) => call<SessionDto>("session_set_work_dir", { id, workDir });
export const sessionRename = (id: string, title: string) => call<SessionDto>("session_rename", { id, title });
export const sessionDelete = (id: string) => call<void>("session_delete", { id });
export const sessionSetModel = (id: string, modelId: string) => call<SessionDto>("session_set_model", { id, modelId });
export const sessionTodos = (sessionId: string) => call<TodoItem[]>("session_todos", { sessionId });
export const messagesList = (sessionId: string) => call<ChatMessageDto[]>("messages_list", { sessionId });
export const messageFeedback = (messageId: string, value: number, note?: string | null) =>
  call<void>("message_feedback", { messageId, value, note: note ?? null });
export const feedbackEvaluate = (sessionId?: string | null) =>
  call<import("../lib/types").EvalAck>("feedback_evaluate", { sessionId: sessionId ?? null });
export const chatSend = (input: SendInput) => call<SendAck>("chat_send", { input });
export const chatStop = (sessionId: string) => call<boolean>("chat_stop", { sessionId });
export const chatEditUser = (sessionId: string, messageId: string, text: string) =>
  call<SendAck>("chat_edit_user", { sessionId, messageId, text });

/* ------------------------------ Tools & activity --------------------------- */

export const toolApprove = (requestId: string, approved: boolean) =>
  call<boolean>("tool_approve", { requestId, approved });
export const activityList = (filter?: { sessionId?: string | null; tool?: string | null; limit?: number }) =>
  call<ActivityDto[]>("activity_list", {
    sessionId: filter?.sessionId ?? null,
    tool: filter?.tool ?? null,
    limit: filter?.limit ?? 200,
  });
export const activityClear = () => call<void>("activity_clear");
export const activityTools = () => call<{ tools: string[] }>("activity_tools");

export const contextGet = (sessionId: string) => call<ContextStatus | null>("context_get", { sessionId });
export const compactRun = (sessionId: string) => call<CompactAck>("compact_run", { sessionId });

export interface ContextUpdateEvent {
  sessionId: string;
  used: number;
  total: number;
  reservedOutput: number;
  percent: number;
  blocked: boolean;
}

export interface CompactedEvent {
  oldSessionId: string;
  newSessionId: string;
  summaryTokens: number;
  steps: number;
}

/** Berlangganan update meter konteks dari runner (dipancarkan tiap langkah model). */
export async function listenContext(onUpdate: (e: ContextUpdateEvent) => void): Promise<() => void> {
  return safeListen("context:update", onUpdate);
}

export async function listenCompacted(onCompacted: (e: CompactedEvent) => void): Promise<() => void> {
  return safeListen("session:compacted", onCompacted);
}

/* ------------------------------ Events stream ----------------------------- */

export interface ChatStartEvent {
  sessionId: string;
  userMessageId: string | null;
  assistantMessageId: string;
  text: string;
  edited?: boolean;
}
/** Delta teks/reasoning. `textId` menunjuk bagian (part) yang sedang tumbuh; `done` menandai selesai. */
export interface ChatDeltaEvent {
  sessionId: string;
  messageId: string;
  textId: string;
  text: string;
  done?: boolean;
}
export interface ChatDoneEvent {
  sessionId: string;
  messageId: string;
  inputTokens: number | null;
  outputTokens: number | null;
  cancelled: boolean;
  finishReason: string | null;
  iterations: number;
}
export interface ChatErrorEvent {
  sessionId: string;
  messageId: string;
  code: string;
  message: string;
  retryable: boolean;
}
export interface ChatStepEvent {
  sessionId: string;
  messageId: string;
  step: number;
}
export interface ToolCallEvent {
  sessionId: string;
  messageId: string;
  partId: string;
  callId: string;
  tool: string;
  args: unknown;
  /** "running" saat mulai; "ok" | "error" | "cancelled" saat selesai. */
  status?: string;
}
export interface ToolResultEvent {
  sessionId: string;
  messageId: string;
  resultPartId: string;
  callPartId: string;
  callId: string;
  tool: string;
  status: "ok" | "error" | "cancelled";
  ok: boolean;
  cancelled: boolean;
  preview: string;
  output: string;
  data: unknown;
}
export interface TodosEvent {
  sessionId: string;
  todos: TodoItem[];
}

async function safeListen<T>(event: string, handler: (payload: T) => void): Promise<UnlistenFn> {
  if (!isTauri()) return () => undefined;
  return listen<T>(event, (e) => handler(e.payload));
}

export interface ChatListeners {
  onStart: (e: ChatStartEvent) => void;
  onDelta: (e: ChatDeltaEvent) => void;
  onReasoning: (e: ChatDeltaEvent) => void;
  onDone: (e: ChatDoneEvent) => void;
  onError: (e: ChatErrorEvent) => void;
  onStep: (e: ChatStepEvent) => void;
  onToolCall: (e: ToolCallEvent) => void;
  onToolResult: (e: ToolResultEvent) => void;
  onTodos: (e: TodosEvent) => void;
}

/** Daftar semua listener event chat; mengembalikan fungsi untuk melepas semuanya. */
export async function listenChat(l: ChatListeners): Promise<() => void> {
  const unlisteners = await Promise.all([
    safeListen("chat:start", l.onStart),
    safeListen("chat:delta", l.onDelta),
    safeListen("chat:reasoning", l.onReasoning),
    safeListen("chat:done", l.onDone),
    safeListen("chat:error", l.onError),
    safeListen("chat:step", l.onStep),
    safeListen("chat:toolcall", l.onToolCall),
    safeListen("chat:toolresult", l.onToolResult),
    safeListen("chat:todos", l.onTodos),
  ]);
  return () => unlisteners.forEach((u) => u());
}

/** Listener permintaan izin tool + jawaban selesai. */
export async function listenApprovals(
  onRequest: (e: ApprovalRequest) => void,
  onDone: (e: { requestId: string }) => void,
): Promise<() => void> {
  const unlisteners = await Promise.all([
    safeListen("tool:approve", onRequest),
    safeListen("tool:approve:done", onDone),
  ]);
  return () => unlisteners.forEach((u) => u());
}

/** Berlangganan perubahan log aktivitas. */
export async function listenActivity(onChange: () => void): Promise<() => void> {
  return safeListen("activity:changed", onChange);
}

export type { ChatMessageDto };
