import { create } from "zustand";
import * as ipc from "../lib/chatIpc";
import type { ChatDoneEvent, ChatErrorEvent, ChatStartEvent } from "../lib/chatIpc";
import type { ChatMessageDto, SessionDto } from "../lib/types";

/**
 * State chat di frontend.
 *
 * Aturan penting: `stream` hanya menunjuk stream yang SEDANG DITAMPILKAN di sesi aktif.
 * Stream untuk sesi lain tetap berjalan di backend, tetapi delta-nya diabaikan UI
 * (saat sesi itu dibuka lagi, transkrip diambil dari DB). Karena itu:
 * - Mengganti sesi saat streaming = set `stream: null` (tidak menghapus apa pun di backend).
 * - onStart hanya diterima bila tidak ada stream aktif di sesi ini (mencegah duplikat
 *   akibat event ganda atau pendaftaran listener ganda saat React StrictMode).
 */
export type StreamPhase = "waiting" | "streaming";

interface ChatState {
  sessions: SessionDto[];
  sessionsLoaded: boolean;
  activeSessionId: string | null;
  messages: ChatMessageDto[];
  messagesLoading: boolean;

  stream: { sessionId: string; messageId: string; phase: StreamPhase } | null;
  error: { message: string; code: string; retryable: boolean; assistantMessageId: string | null } | null;

  loadSessions: () => Promise<void>;
  openSession: (id: string | null) => Promise<void>;
  newSession: () => Promise<string | null>;
  renameSession: (id: string, title: string) => Promise<void>;
  deleteSession: (id: string) => Promise<void>;
  chooseModel: (modelPk: string) => Promise<void>;

  send: (text: string) => Promise<void>;
  regenerate: (assistantMessageId: string) => Promise<void>;
  editUser: (messageId: string, text: string) => Promise<void>;
  feedback: (messageId: string, value: number) => Promise<void>;
  stop: () => Promise<void>;
  dismissError: () => void;

  onStart: (e: ChatStartEvent) => void;
  onDelta: (e: { sessionId: string; messageId: string; text: string }, kind: "text" | "reasoning") => void;
  onDone: (e: ChatDoneEvent) => void;
  onError: (e: ChatErrorEvent) => void;
}

function replaceSession(sessions: SessionDto[], updated: SessionDto): SessionDto[] {
  return sessions.map((s) => (s.id === updated.id ? updated : s));
}

export const useChat = create<ChatState>((set, get) => ({
  sessions: [],
  sessionsLoaded: false,
  activeSessionId: null,
  messages: [],
  messagesLoading: false,
  stream: null,
  error: null,

  loadSessions: async () => {
    try {
      const sessions = await ipc.sessionsList();
      set({ sessions, sessionsLoaded: true });
    } catch {
      set({ sessionsLoaded: true });
    }
  },

  openSession: async (id) => {
    if (get().activeSessionId === id && get().messages.length > 0) return;
    // Pindah sesi saat stream berjalan: lepaskan tampilan stream (stream backend tetap jalan).
    set({
      activeSessionId: id,
      messages: [],
      error: null,
      stream: null,
      messagesLoading: Boolean(id),
    });
    if (!id) return;
    try {
      const messages = await ipc.messagesList(id);
      // Abaikan hasil bila pengguna sudah pindah sesi lagi.
      if (get().activeSessionId === id) {
        set({ messages, messagesLoading: false });
      }
    } catch {
      if (get().activeSessionId === id) set({ messages: [], messagesLoading: false });
    }
  },

  newSession: async () => {
    try {
      const s = await ipc.sessionCreate();
      set((st) => ({
        sessions: [s, ...st.sessions.filter((x) => x.id !== s.id)],
        activeSessionId: s.id,
        messages: [],
        error: null,
        stream: null,
      }));
      return s.id;
    } catch {
      return null;
    }
  },

  renameSession: async (id, title) => {
    try {
      const s = await ipc.sessionRename(id, title);
      set((st) => ({ sessions: replaceSession(st.sessions, s) }));
    } catch {
      // biarkan judul lama
    }
  },

  deleteSession: async (id) => {
    try {
      await ipc.sessionDelete(id);
      set((st) => {
        const sessions = st.sessions.filter((s) => s.id !== id);
        const wasActive = st.activeSessionId === id;
        return {
          sessions,
          activeSessionId: wasActive ? (sessions[0]?.id ?? null) : st.activeSessionId,
          messages: wasActive ? [] : st.messages,
          stream: wasActive && st.stream?.sessionId === id ? null : st.stream,
        };
      });
      const active = get().activeSessionId;
      if (active) await get().openSession(active);
    } catch {
      // abaikan; daftar tetap
    }
  },

  chooseModel: async (modelPk) => {
    const id = get().activeSessionId;
    if (!id) return;
    try {
      const s = await ipc.sessionSetModel(id, modelPk);
      set((st) => ({ sessions: replaceSession(st.sessions, s) }));
    } catch {
      // header tetap menampilkan model sebelumnya
    }
  },

  send: async (text) => {
    const trimmed = text.trim();
    if (!trimmed || get().stream) return;
    let id = get().activeSessionId;
    if (!id) {
      id = await get().newSession();
      if (!id) return;
    }
    set({ error: null });
    try {
      await ipc.chatSend({ sessionId: id, text: trimmed });
    } catch (e) {
      set({
        error: {
          message: e instanceof Error ? e.message : "Pesan gagal dikirim.",
          code: "send",
          retryable: false,
          assistantMessageId: null,
        },
      });
    }
  },

  regenerate: async (assistantMessageId) => {
    const id = get().activeSessionId;
    if (!id || get().stream) return;
    set({ error: null });
    try {
      await ipc.chatSend({ sessionId: id, regenerateFrom: assistantMessageId });
    } catch (e) {
      set({
        error: {
          message: e instanceof Error ? e.message : "Gagal mengulang jawaban.",
          code: "send",
          retryable: false,
          assistantMessageId: null,
        },
      });
    }
  },

  editUser: async (messageId, text) => {
    const id = get().activeSessionId;
    if (!id || get().stream) return;
    const trimmed = text.trim();
    if (!trimmed) return;
    set({ error: null });
    try {
      await ipc.chatEditUser(id, messageId, trimmed);
    } catch (e) {
      set({
        error: {
          message: e instanceof Error ? e.message : "Gagal mengirim ulang pesan.",
          code: "send",
          retryable: false,
          assistantMessageId: null,
        },
      });
    }
  },

  feedback: async (messageId, value) => {
    // Optimistis: ubah di UI dulu, kembalikan bila backend menolak.
    const prev = get().messages;
    set({
      messages: prev.map((m) => (m.id === messageId ? { ...m, feedback: value === 0 ? null : value } : m)),
    });
    try {
      await ipc.messageFeedback(messageId, value);
    } catch {
      set({ messages: prev });
    }
  },

  stop: async () => {
    const s = get().stream;
    if (!s) return;
    try {
      await ipc.chatStop(s.sessionId);
    } catch {
      // stream mungkin sudah selesai
    }
  },

  dismissError: () => set({ error: null }),

  onStart: (e) => {
    set((st) => {
      if (st.activeSessionId !== e.sessionId) return {};
      // Stream sedang berjalan di sesi ini: abaikan start kedua.
      if (st.stream) return {};
      if (st.messages.some((m) => m.id === e.assistantMessageId)) return {};

      let messages = st.messages;
      if (e.edited && e.userMessageId) {
        // Edit: pesan user yang sama sudah ada di daftar; ganti teksnya dan buang sisanya.
        const idx = messages.findIndex((m) => m.id === e.userMessageId);
        if (idx >= 0) {
          const edited = {
            ...messages[idx],
            parts: messages[idx].parts.map((p) => (p.kind === "text" ? { ...p, content: e.text } : p)),
          };
          messages = [...messages.slice(0, idx), edited];
        }
      } else if (e.userMessageId) {
        messages = [
          ...messages,
          {
            id: e.userMessageId,
            sessionId: e.sessionId,
            role: "user",
            createdAt: new Date().toISOString(),
            inputTokens: null,
            outputTokens: null,
            feedback: null,
            parts: [
              {
                id: `${e.userMessageId}-text`,
                kind: "text",
                content: e.text,
                toolCallId: null,
                toolName: null,
                toolStatus: null,
              },
            ],
          },
        ];
      }

      // Regenerate: buang pesan assistant yang diulang beserta semua pesan sesudahnya.
      const regenIdx = messages.findIndex((m) => m.id === e.assistantMessageId);
      if (regenIdx >= 0) {
        messages = messages.slice(0, regenIdx);
      }

      messages = [
        ...messages,
        {
          id: e.assistantMessageId,
          sessionId: e.sessionId,
          role: "assistant",
          createdAt: new Date().toISOString(),
          inputTokens: null,
          outputTokens: null,
          feedback: null,
          parts: [],
        },
      ];
      return {
        messages,
        stream: { sessionId: e.sessionId, messageId: e.assistantMessageId, phase: "waiting" },
        error: null,
      };
    });
    // Sinkronkan sidebar (judul otomatis, urutan terakhir dipakai).
    void ipc
      .sessionsList()
      .then((sessions) => set({ sessions }))
      .catch(() => undefined);
  },

  onDelta: (e, kind) => {
    set((st) => {
      if (st.activeSessionId !== e.sessionId) return {};
      if (!st.stream || st.stream.messageId !== e.messageId) return {};
      return {
        stream: { ...st.stream, phase: "streaming" },
        messages: st.messages.map((m) => {
          if (m.id !== e.messageId) return m;
          const last = m.parts[m.parts.length - 1];
          if (last && last.kind === kind) {
            const parts = m.parts.slice(0, -1);
            parts.push({ ...last, content: last.content + e.text });
            return { ...m, parts };
          }
          return {
            ...m,
            parts: [
              ...m.parts,
              {
                id: `${e.messageId}-${kind}-${m.parts.length}`,
                kind,
                content: e.text,
                toolCallId: null,
                toolName: null,
                toolStatus: null,
              },
            ],
          };
        }),
      };
    });
  },

  onDone: (e) => {
    const current = get().stream;
    const isCurrent = Boolean(current && current.messageId === e.messageId);
    if (isCurrent) {
      set({
        stream: null,
        messages: get().messages.map((m) =>
          m.id === e.messageId ? { ...m, inputTokens: e.inputTokens, outputTokens: e.outputTokens } : m,
        ),
      });
    }
    // Muat ulang dari DB agar teks final persis sama dengan yang tersimpan.
    if (get().activeSessionId === e.sessionId) {
      void ipc
        .messagesList(e.sessionId)
        .then((messages) => {
          const st = get();
          if (st.activeSessionId === e.sessionId && st.stream === null) set({ messages });
        })
        .catch(() => undefined);
    }
    void ipc
      .sessionsList()
      .then((sessions) => set({ sessions }))
      .catch(() => undefined);
  },

  onError: (e) => {
    set((st) => {
      const isCurrent = st.stream?.messageId === e.messageId;
      return {
        stream: isCurrent ? null : st.stream,
        error: { message: e.message, code: e.code, retryable: e.retryable, assistantMessageId: e.messageId },
        messages: st.messages.filter((m) => m.id !== e.messageId),
      };
    });
  },
}));
