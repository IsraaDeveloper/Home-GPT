import type { ChatMessageDto, SessionDto, SendAck, SendInput } from "../lib/types";
import { call, isTauri } from "../lib/ipc";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

/* ------------------------------ Sessions IPC ------------------------------ */

export const sessionsList = () => call<SessionDto[]>("sessions_list");
export const sessionCreate = (title?: string) => call<SessionDto>("session_create", { title: title ?? null });
export const sessionRename = (id: string, title: string) => call<SessionDto>("session_rename", { id, title });
export const sessionDelete = (id: string) => call<void>("session_delete", { id });
export const sessionSetModel = (id: string, modelId: string) => call<SessionDto>("session_set_model", { id, modelId });
export const messagesList = (sessionId: string) => call<ChatMessageDto[]>("messages_list", { sessionId });
export const messageFeedback = (messageId: string, value: number) =>
  call<void>("message_feedback", { messageId, value });
export const chatSend = (input: SendInput) => call<SendAck>("chat_send", { input });
export const chatStop = (sessionId: string) => call<boolean>("chat_stop", { sessionId });
export const chatEditUser = (sessionId: string, messageId: string, text: string) =>
  call<SendAck>("chat_edit_user", { sessionId, messageId, text });

/* ------------------------------ Events stream ----------------------------- */

export interface ChatStartEvent {
  sessionId: string;
  userMessageId: string | null;
  assistantMessageId: string;
  text: string;
  edited?: boolean;
}
export interface ChatDeltaEvent {
  sessionId: string;
  messageId: string;
  text: string;
}
export interface ChatDoneEvent {
  sessionId: string;
  messageId: string;
  inputTokens: number | null;
  outputTokens: number | null;
  cancelled: boolean;
  finishReason: string | null;
}
export interface ChatErrorEvent {
  sessionId: string;
  messageId: string;
  code: string;
  message: string;
  retryable: boolean;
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
}

/** Daftarkan semua listener event chat; mengembalikan fungsi untuk melepas semuanya. */
export async function listenChat(l: ChatListeners): Promise<() => void> {
  const unlisteners = await Promise.all([
    safeListen("chat:start", l.onStart),
    safeListen("chat:delta", l.onDelta),
    safeListen("chat:reasoning", l.onReasoning),
    safeListen("chat:done", l.onDone),
    safeListen("chat:error", l.onError),
  ]);
  return () => unlisteners.forEach((u) => u());
}

export type { ChatMessageDto };
