import { create } from "zustand";
import * as ipc from "../lib/chatIpc";
import type {
  ChatDoneEvent,
  ChatErrorEvent,
  ChatStartEvent,
  ChatStepEvent,
  ToolCallEvent,
  ToolResultEvent,
} from "../lib/chatIpc";
import type { ApprovalRequest, ChatMessageDto, ContextStatus, SessionDto, TodoItem } from "../lib/types";

/**
 * State chat di frontend.
 *
 * Bentuk data:
 * - `messages` = daftar datar pesan (user/assistant). Satu pesan assistant berisi `parts`
 *   berurutan: reasoning | text | tool_call | tool_result | text lanjutan | ...
 * - Saat streaming, delta `chat:delta` / `chat:reasoning` membawa `textId` = id bagian yang
 *   tumbuh. Frontend meng-update bagian dengan id itu; bila belum ada, dibuat baru.
 * - Tool: `chat:toolcall` membuat bagian tool_call (status running), `chat:toolresult`
 *   membuat bagian tool_result di sebelahnya.
 *
 * Aturan `stream`: hanya menunjuk giliran yang sedang DITAMPILKAN di sesi aktif.
 * Stream sesi lain tetap lanjut di backend, delta-nya diabaikan UI.
 */
export type StreamPhase = "waiting" | "streaming" | "tool";

export interface StreamState {
  sessionId: string;
  messageId: string;
  phase: StreamPhase;
  /** Tool yang sedang berjalan (untuk label "Menjalankan …"). */
  activeTool?: string | null;
}

interface ChatState {
  sessions: SessionDto[];
  sessionsLoaded: boolean;
  activeSessionId: string | null;
  messages: ChatMessageDto[];
  messagesLoading: boolean;
  todos: TodoItem[];

  stream: StreamState | null;
  /** Meter konteks sesi aktif (dihitung backend). */
  context: ContextStatus | null;
  /** Sedang menjalankan compact untuk sesi aktif. */
  compacting: boolean;
  /** Bertambah setiap compact selesai; dipakai UI untuk menutup popover/banner. */
  compactTick: number;
  error: { message: string; code: string; retryable: boolean; assistantMessageId: string | null } | null;
  /** Permintaan izin tool yang menunggu jawaban pengguna. */
  approvals: ApprovalRequest[];

  loadSessions: () => Promise<void>;
  openSession: (id: string | null) => Promise<void>;
  newSession: (workDir?: string | null) => Promise<string | null>;
  setSessionWorkDir: (workDir: string | null) => Promise<void>;
  renameSession: (id: string, title: string) => Promise<void>;
  deleteSession: (id: string) => Promise<void>;
  chooseModel: (modelPk: string) => Promise<void>;

  /** Muat ulang pesan & tugas dari DB (dipakai setelah event selesai). */
  reloadActive: () => Promise<void>;
  /** Muat ulang status konteks sesi aktif dari backend. */
  refreshContext: () => Promise<void>;
  /** Terapkan event `context:update` dari runner. */
  onContextUpdate: (e: { sessionId: string; used: number; total: number; reservedOutput: number; percent: number; blocked: boolean }) => void;
  /** Jalankan compact untuk sesi aktif lalu pindah ke sesi lanjutan. */
  compact: () => Promise<boolean>;
  /** Dipanggil saat event `session:compacted` tiba (dari command atau proses lain). */
  onCompacted: (e: { oldSessionId: string; newSessionId: string; summaryTokens: number; steps: number }) => void;

  send: (text: string) => Promise<void>;
  regenerate: (assistantMessageId: string) => Promise<void>;
  editUser: (messageId: string, text: string) => Promise<void>;
  feedback: (messageId: string, value: number, note?: string | null) => Promise<void>;
  stop: () => Promise<void>;
  dismissError: () => void;

  onStart: (e: ChatStartEvent) => void;
  onDelta: (e: { sessionId: string; messageId: string; textId: string; text: string; done?: boolean }, kind: "text" | "reasoning") => void;
  onStep: (e: ChatStepEvent) => void;
  onToolCall: (e: ToolCallEvent) => void;
  onToolResult: (e: ToolResultEvent) => void;
  onTodos: (e: { sessionId: string; todos: TodoItem[] }) => void;
  onDone: (e: ChatDoneEvent) => void;
  onError: (e: ChatErrorEvent) => void;
  onApproval: (e: ApprovalRequest) => void;
  onApprovalDone: (e: { requestId: string }) => void;
}

function replaceSession(sessions: SessionDto[], updated: SessionDto): SessionDto[] {
  return sessions.map((s) => (s.id === updated.id ? updated : s));
}

function sortSessions(sessions: SessionDto[]): SessionDto[] {
  return [...sessions].sort((a, b) => (a.updatedAt < b.updatedAt ? 1 : a.updatedAt > b.updatedAt ? -1 : 0));
}

/** Update/append satu bagian di pesan assistant berdasarkan id bagian. */
function upsertPart(message: ChatMessageDto, partId: string, kind: "text" | "reasoning", delta: string): ChatMessageDto {
  const idx = message.parts.findIndex((p) => p.id === partId);
  if (idx >= 0) {
    const parts = [...message.parts];
    parts[idx] = { ...parts[idx], content: parts[idx].content + delta, toolStatus: idx === message.parts.length - 1 ? null : parts[idx].toolStatus };
    return { ...message, parts };
  }
  return {
    ...message,
    parts: [...message.parts, { id: partId, kind, content: delta, toolCallId: null, toolName: null, toolStatus: null }],
  };
}

/** Susun ulang bagian tool_result (dari JSON di DB) menjadi bentuk yang dipakai UI. */
function normalizePart(part: ChatMessageDto["parts"][number]): ChatMessageDto["parts"][number] {
  if (part.kind !== "tool_result") return part;
  return { ...part, content: normalizeToolResultContent(part.content) };
}

/** Konten tool_result dari DB berbentuk JSON {output, preview, ok, data}; UI memakai bentuk JSON yang sama. */
function normalizeToolResultContent(content: string): string {
  return content;
}

function hydrate(messages: ChatMessageDto[]): ChatMessageDto[] {
  return messages.map((m) => ({ ...m, parts: m.parts.map(normalizePart) }));
}

export const useChat = create<ChatState>((set, get) => ({
  sessions: [],
  sessionsLoaded: false,
  activeSessionId: null,
  messages: [],
  messagesLoading: false,
  todos: [],
  stream: null,
  context: null,
  compacting: false,
  compactTick: 0,
  error: null,
  approvals: [],

  loadSessions: async () => {
    try {
      const sessions = sortSessions(await ipc.sessionsList());
      set({ sessions, sessionsLoaded: true });
    } catch {
      set({ sessionsLoaded: true });
    }
  },

  refreshContext: async () => {
    const id = get().activeSessionId;
    if (!id) {
      set({ context: null });
      return;
    }
    try {
      const context = await ipc.contextGet(id);
      if (get().activeSessionId === id) set({ context });
    } catch {
      // biarkan nilai terakhir
    }
  },

  onContextUpdate: (e) => {
    if (get().activeSessionId !== e.sessionId) return;
    set((st) => ({
      context: {
        ...(st.context ?? {
          used: 0,
          total: e.total,
          reservedOutput: e.reservedOutput,
          source: "estimate",
          blocked: e.blocked,
          percent: e.percent,
          lastActualInput: null,
          modelId: null,
          encoding: "estimate",
          messageCount: 0,
          summaryTokens: null,
        }),
        used: e.used,
        total: e.total,
        reservedOutput: e.reservedOutput,
        percent: e.percent,
        blocked: e.blocked,
      },
    }));
  },

  compact: async () => {
    const st = get();
    const id = st.activeSessionId;
    if (!id || st.compacting) return false;
    if (st.stream) {
      set({ error: { message: "Tunggu jawaban selesai atau hentikan dulu sebelum compact.", code: "busy", retryable: false, assistantMessageId: null } });
      return false;
    }
    set({ compacting: true, error: null });
    try {
      const ack = await ipc.compactRun(id);
      set((st) => ({ compactTick: st.compactTick + 1 }));
      get().onCompacted({
        oldSessionId: ack.oldSessionId,
        newSessionId: ack.newSessionId,
        summaryTokens: ack.summaryTokens,
        steps: ack.steps,
      });
      return true;
    } catch (e) {
      set({
        error: {
          message: e instanceof Error ? e.message : "Compact gagal.",
          code: "compact",
          retryable: true,
          assistantMessageId: null,
        },
      });
      return false;
    } finally {
      set({ compacting: false });
    }
  },

  /** Sembunyikan popover meter; dinaikkan setelah compact untuk menutup popover/banner. */
  onCompacted: (e) => {
    // Pindahkan UI ke sesi lanjutan dan muat ulang daftar sesi.
    set({ activeSessionId: e.newSessionId, messages: [], todos: [], context: null, stream: null, error: null });
    void get().loadSessions();
    void get().openSession(e.newSessionId);
  },

  reloadActive: async () => {
    const id = get().activeSessionId;
    if (!id) return;
    try {
      const [messages, todos] = await Promise.all([ipc.messagesList(id), ipc.sessionTodos(id)]);
      if (get().activeSessionId === id && !get().stream) {
        set({ messages: hydrate(messages), todos });
      }
    } catch {
      // tetap pakai data yang ada
    }
    void get().refreshContext();
  },

  openSession: async (id) => {
    if (get().activeSessionId === id && get().messages.length > 0) return;
    set({ activeSessionId: id, messages: [], error: null, stream: null, todos: [], context: null, messagesLoading: Boolean(id) });
    if (!id) return;
    try {
      const [messages, todos] = await Promise.all([ipc.messagesList(id), ipc.sessionTodos(id)]);
      if (get().activeSessionId === id) {
        set({ messages: hydrate(messages), todos, messagesLoading: false });
      }
    } catch {
      if (get().activeSessionId === id) set({ messages: [], todos: [], messagesLoading: false });
    }
    void get().refreshContext();
  },

  newSession: async (workDir) => {
    try {
      const s = await ipc.sessionCreate(undefined, workDir ?? null);
      set((st) => ({
        sessions: [s, ...st.sessions.filter((x) => x.id !== s.id)],
        activeSessionId: s.id,
        messages: [],
        todos: [],
        context: null,
        error: null,
        stream: null,
      }));
      return s.id;
    } catch {
      return null;
    }
  },

  setSessionWorkDir: async (workDir) => {
    const id = get().activeSessionId;
    if (!id) return;
    try {
      const s = await ipc.sessionSetWorkDir(id, workDir);
      set((st) => ({ sessions: replaceSession(st.sessions, s) }));
      void get().refreshContext();
    } catch (e) {
      set({
        error: {
          message: e instanceof Error ? e.message : "Gagal mengubah folder kerja sesi.",
          code: "workdir",
          retryable: false,
          assistantMessageId: null,
        },
      });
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
        const streamHere = st.stream?.sessionId === id;
        return {
          sessions,
          activeSessionId: wasActive ? (sessions[0]?.id ?? null) : st.activeSessionId,
          messages: wasActive ? [] : st.messages,
          todos: wasActive ? [] : st.todos,
          stream: streamHere ? null : st.stream,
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
      void get().refreshContext();
    } catch {
      // header tetap menampilkan model sebelumnya
    }
  },

  send: async (text) => {
    const trimmed = text.trim();
    if (!trimmed || get().stream) return;
    let id = get().activeSessionId;
    if (!id) {
      // Sesi baru wajib punya workspace sendiri.
      const { pickFolder, settingsGet } = await import("../lib/ipc");
      const def = await settingsGet("work_dir").catch(() => null);
      const picked = await pickFolder("Pilih folder kerja untuk sesi baru", def);
      if (!picked) return;
      id = await get().newSession(picked);
      if (!id) return;
    } else {
      const active = get().sessions.find((s) => s.id === id);
      if (active && !active.workDir) {
        const { pickFolder, settingsGet } = await import("../lib/ipc");
        const def = await settingsGet("work_dir").catch(() => null);
        const picked = await pickFolder("Pilih folder kerja untuk sesi ini", def);
        if (!picked) return;
        await get().setSessionWorkDir(picked);
      }
    }
    set({ error: null });
    try {
      await ipc.chatSend({ sessionId: id!, text: trimmed });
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

  feedback: async (messageId, value, note) => {
    const prev = get().messages;
    set({
      messages: prev.map((m) =>
        m.id === messageId ? { ...m, feedback: value === 0 ? null : value, feedbackNote: note ?? m.feedbackNote ?? null } : m,
      ),
    });
    try {
      await ipc.messageFeedback(messageId, value, note ?? null);
      // Evaluasi pola feedback di belakang layar (M5) tanpa memblok UI.
      if (value !== 0) void ipc.feedbackEvaluate(get().activeSessionId).catch(() => undefined);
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
      if (st.stream) return {};
      if (st.messages.some((m) => m.id === e.assistantMessageId)) return {};

      let messages = st.messages;
      if (e.edited && e.userMessageId) {
        const idx = messages.findIndex((m) => m.id === e.userMessageId);
        if (idx >= 0) {
          const edited: ChatMessageDto = {
            ...messages[idx],
            parts: messages[idx].parts.map((p) => (p.kind === "text" ? { ...p, content: e.text } : p)),
          };
          messages = [...messages.slice(0, idx), edited];
        }
      } else if (e.userMessageId) {
        const userMsg: ChatMessageDto = {
          id: e.userMessageId,
          sessionId: e.sessionId,
          role: "user",
          createdAt: new Date().toISOString(),
          inputTokens: null,
          outputTokens: null,
          feedback: null,
          feedbackNote: null,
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
        };
        messages = [...messages, userMsg];
      }

      // Regenerate: buang pesan assistant yang diulang beserta semua sesudahnya.
      const regenIdx = messages.findIndex((m) => m.id === e.assistantMessageId);
      if (regenIdx >= 0) {
        messages = messages.slice(0, regenIdx);
      }

      const assistantMsg: ChatMessageDto = {
        id: e.assistantMessageId,
        sessionId: e.sessionId,
        role: "assistant",
        createdAt: new Date().toISOString(),
        inputTokens: null,
        outputTokens: null,
        feedback: null,
        feedbackNote: null,
        parts: [],
      };
      messages = [...messages, assistantMsg];
      return {
        messages,
        stream: { sessionId: e.sessionId, messageId: e.assistantMessageId, phase: "waiting", activeTool: null },
        error: null,
      };
    });
    void get().loadSessions();
  },

  onDelta: (e, kind) => {
    set((st) => {
      if (st.activeSessionId !== e.sessionId) return {};
      if (!st.stream || st.stream.messageId !== e.messageId) return {};
      return {
        stream: { ...st.stream, phase: st.stream.activeTool ? "tool" : "streaming" },
        messages: st.messages.map((m) => (m.id === e.messageId ? upsertPart(m, e.textId, kind, e.text) : m)),
      };
    });
  },

  onStep: (e) => {
    set((st) => {
      if (st.activeSessionId !== e.sessionId || !st.stream || st.stream.messageId !== e.messageId) return {};
      return { stream: { ...st.stream, phase: "waiting", activeTool: null } };
    });
  },

  onToolCall: (e) => {
    set((st) => {
      if (st.activeSessionId !== e.sessionId) return {};
      const messages = st.messages.map((m) => {
        if (m.id !== e.messageId) return m;
        const idx = m.parts.findIndex((p) => p.kind === "tool_call" && p.toolCallId === e.callId);
        if (idx >= 0) {
          const parts = [...m.parts];
          const prev = parts[idx];
          parts[idx] = { ...prev, toolStatus: e.status ?? prev.toolStatus, content: JSON.stringify(e.args ?? prev.content) };
          return { ...m, parts };
        }
        return {
          ...m,
          parts: [
            ...m.parts,
            {
              id: e.partId,
              kind: "tool_call" as const,
              content: JSON.stringify(e.args ?? {}),
              toolCallId: e.callId,
              toolName: e.tool,
              toolStatus: e.status ?? "running",
            },
          ],
        };
      });
      const isCurrent = st.stream && st.stream.messageId === e.messageId;
      return {
        messages,
        stream: isCurrent ? { ...st.stream!, phase: "tool", activeTool: e.tool } : st.stream,
      };
    });
  },

  onToolResult: (e) => {
    set((st) => {
      if (st.activeSessionId !== e.sessionId) return {};
      const messages = st.messages.map((m) => {
        if (m.id !== e.messageId) return m;
        // Tandai tool_call terkait selesai (status ok/error/cancelled).
        let parts = m.parts.map((p) =>
          p.kind === "tool_call" && p.toolCallId === e.callId ? { ...p, toolStatus: e.status } : p,
        );
        // tool_result dari DB berisi JSON yang sama dengan event; simpan sebagai JSON {output, preview, ok, data}.
        const resultContent = JSON.stringify({
          output: e.output,
          preview: e.preview,
          ok: e.ok,
          data: e.data ?? null,
          status: e.status,
          cancelled: e.cancelled,
        });
        const existing = parts.findIndex((p) => p.kind === "tool_result" && p.toolCallId === e.callId);
        if (existing >= 0) {
          parts = parts.map((p, i) => (i === existing ? { ...p, content: resultContent, toolStatus: e.status } : p));
        } else {
          parts = [
            ...parts,
            {
              id: e.resultPartId,
              kind: "tool_result" as const,
              content: resultContent,
              toolCallId: e.callId,
              toolName: e.tool,
              toolStatus: e.status,
            },
          ];
        }
        return { ...m, parts };
      });
      const isCurrent = st.stream && st.stream.messageId === e.messageId;
      return {
        messages,
        stream: isCurrent ? { ...st.stream!, phase: "tool", activeTool: null } : st.stream,
      };
    });
  },

  onTodos: (e) => {
    if (get().activeSessionId === e.sessionId) set({ todos: e.todos });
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
    // Muat ulang dari DB agar semua bagian (termasuk hasil tool) persis sama dengan yang tersimpan.
    if (get().activeSessionId === e.sessionId) {
      void get().reloadActive();
    }
    void get().loadSessions();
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
    if (get().activeSessionId === e.sessionId) {
      void get().reloadActive();
      if (e.code === "context_full") {
        set((st) => ({
          context: st.context ? { ...st.context, blocked: true, percent: Math.max(st.context.percent, 98) } : st.context,
        }));
      }
    }
  },

  onApproval: (e) => {
    set((st) => ({ approvals: [...st.approvals.filter((a) => a.requestId !== e.requestId), e] }));
  },

  onApprovalDone: (e) => {
    set((st) => ({ approvals: st.approvals.filter((a) => a.requestId !== e.requestId) }));
  },
}));
