import { lazy, Suspense, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  ArrowDown,
  CaretDown,
  Check,
  CircleNotch,
  FolderOpen,
  Plus,
  Warning,
  X,
} from "@phosphor-icons/react";
import { listenApprovals, listenChat, listenCompacted, listenContext } from "../lib/chatIpc";
import { modelsSetDefault, settingsGet } from "../lib/ipc";
import { formatTokensShort } from "../lib/types";
import { pickDefaultModel, useProviders } from "../stores/providers";
import { Composer } from "../components/chat/Composer";
import { TodoPanel } from "../components/chat/TodoPanel";
import { ApprovalDialog } from "../components/chat/ApprovalDialog";
import { ContextBlockedBanner, ContextMeter } from "../components/chat/ContextMeter";
import { useChat } from "../stores/chat";
import { useUi } from "../stores/ui";

// Markdown + highlight.js adalah dependensi terbesar; dimuat saat jawaban pertama tampil.
const MessageItem = lazy(() => import("../components/chat/MessageItem").then((m) => ({ default: m.MessageItem })));

/**
 * Halaman Chat. Model mengikuti sesi aktif (fallback model default), thread di-stream
 * dari event backend, tool call tampil sebagai kartu, composer bisa kirim / stop.
 */
export function ChatPage() {
  const providers = useProviders((s) => s.providers);
  const refreshProviders = useProviders((s) => s.refresh);
  const setView = useUi((s) => s.setView);

  const sessions = useChat((s) => s.sessions);
  const activeSessionId = useChat((s) => s.activeSessionId);
  const messages = useChat((s) => s.messages);
  const messagesLoading = useChat((s) => s.messagesLoading);
  const stream = useChat((s) => s.stream);
  const error = useChat((s) => s.error);
  const todos = useChat((s) => s.todos);
  const approvals = useChat((s) => s.approvals);
  const context = useChat((s) => s.context);
  const compacting = useChat((s) => s.compacting);
  const loadSessions = useChat((s) => s.loadSessions);
  const chooseModel = useChat((s) => s.chooseModel);
  const stop = useChat((s) => s.stop);
  const dismissError = useChat((s) => s.dismissError);

  const [pickerOpen, setPickerOpen] = useState(false);
  const [ctxOpen, setCtxOpen] = useState(false);
  /** Banner konteks penuh bisa disembunyikan sementara ("Nanti") sampai user mencoba kirim lagi. */
  const [bannerDismissed, setBannerDismissed] = useState(false);
  const [defaultWorkDir, setDefaultWorkDir] = useState<string | null>(null);
  const [atBottom, setAtBottom] = useState(true);
  const scrollRef = useRef<HTMLDivElement>(null);

  const activeSession = sessions.find((s) => s.id === activeSessionId) ?? null;
  const workDir = activeSession ? (activeSession.workDir ?? null) : defaultWorkDir;
  const defaultModel = pickDefaultModel(providers);
  const sessionModelPk = activeSession?.modelId ?? defaultModel?.model.id ?? null;
  const selectedModel = (() => {
    for (const p of providers) {
      const m = p.models.find((x) => x.id === sessionModelPk);
      if (m) return { provider: p, model: m };
    }
    return defaultModel;
  })();

  const streamingHere = Boolean(stream && stream.sessionId === activeSessionId);
  const archived = activeSession?.status === "archived";
  const contextBlocked = Boolean(context?.blocked) && !archived;

  /* --------------------------- Event stream sekali -------------------------- */
  // Pendaftaran idempoten terhadap StrictMode: setiap pemasangan punya flag `cancelled`
  // sendiri dan listener dilepas di cleanup, termasuk bila promis listenChat selesai belakangan.
  useEffect(() => {
    let cancelled = false;
    let dispose: (() => void) | undefined;
    let disposeApprovals: (() => void) | undefined;
    void listenChat({
      onStart: useChat.getState().onStart,
      onDelta: (e) => useChat.getState().onDelta(e, "text"),
      onReasoning: (e) => useChat.getState().onDelta(e, "reasoning"),
      onDone: useChat.getState().onDone,
      onError: useChat.getState().onError,
      onStep: useChat.getState().onStep,
      onToolCall: useChat.getState().onToolCall,
      onToolResult: useChat.getState().onToolResult,
      onTodos: useChat.getState().onTodos,
    }).then((fn) => {
      if (cancelled) fn();
      else dispose = fn;
    });
    void listenApprovals(
      (e) => useChat.getState().onApproval(e),
      (e) => useChat.getState().onApprovalDone(e),
    ).then((fn) => {
      if (cancelled) fn();
      else disposeApprovals = fn;
    });
    void loadSessions().then(() => {
      const st = useChat.getState();
      if (!st.activeSessionId && st.sessions.length > 0) {
        void st.openSession(st.sessions[0].id);
      }
    });
    let disposeCtx: (() => void) | undefined;
    let disposeCompacted: (() => void) | undefined;
    void listenContext((e) => useChat.getState().onContextUpdate(e)).then((fn) => {
      if (cancelled) fn();
      else disposeCtx = fn;
    });
    void listenCompacted((e) => useChat.getState().onCompacted(e)).then((fn) => {
      if (cancelled) fn();
      else disposeCompacted = fn;
    });
    return () => {
      cancelled = true;
      dispose?.();
      disposeApprovals?.();
      disposeCtx?.();
      disposeCompacted?.();
    };
  }, [loadSessions]);

  // Sembunyikan banner "penuh" lagi saat konteks turun di bawah 100% (mis. setelah compact).
  useEffect(() => {
    if (context && !context.blocked) setBannerDismissed(false);
  }, [context]);

  // Tutup popover meter saat pindah sesi atau setelah compact selesai.
  const compactTick = useChat((s) => s.compactTick);
  useEffect(() => {
    setCtxOpen(false);
  }, [activeSessionId, compactTick]);

  useEffect(() => {
    settingsGet("work_dir")
      .then(setDefaultWorkDir)
      .catch(() => undefined);
  }, []);

  useEffect(() => {
    if (!pickerOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setPickerOpen(false);
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [pickerOpen]);

  /* ------------------------------- Scroll ---------------------------------- */
  const scrollToBottom = useCallback(() => {
    const el = scrollRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, []);

  useLayoutEffect(() => {
    if (atBottom) scrollToBottom();
  }, [messages, atBottom, scrollToBottom]);

  useLayoutEffect(() => {
    setAtBottom(true);
    const el = scrollRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [activeSessionId]);

  const onScroll = () => {
    const el = scrollRef.current;
    if (!el) return;
    const nearBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 80;
    setAtBottom(nearBottom);
  };

  if (!selectedModel) {
    const addProvider = () => {
      useUi.getState().setSettingsIntent("add-provider");
      setView("settings");
    };
    return (
      <section className="flex h-full min-w-0 flex-1 flex-col bg-bg">
        <div className="flex flex-1 items-center justify-center px-6">
          <div className="w-full max-w-[560px]">
            <h1 className="text-[20px] font-semibold leading-snug text-text">Belum ada model yang terhubung</h1>
            <p className="mt-2 max-w-[52ch] text-[14px] leading-relaxed text-text-2">
              Tambahkan provider, lalu isi base URL, API key, dan model. Setelah itu kamu bisa memilih
              model di sini dan mulai mengirim pesan.
            </p>
            <button type="button" className="btn btn-primary mt-5" onClick={addProvider}>
              <Plus size={14} />
              Tambah provider
            </button>
          </div>
        </div>
      </section>
    );
  }

  const choose = async (modelPk: string) => {
    setPickerOpen(false);
    try {
      await modelsSetDefault(modelPk);
      await refreshProviders();
      if (activeSessionId) {
        await chooseModel(modelPk);
      }
    } catch {
      // pilihan gagal: header tetap menampilkan model sebelumnya
    }
  };

  return (
    <section className="flex h-full min-w-0 flex-1 flex-col bg-bg">
      {/* Header percakapan: pemilih model + folder kerja */}
      <div className="relative flex h-11 shrink-0 items-center gap-2 border-b border-line px-4">
        <button
          type="button"
          className="btn btn-ghost -ml-2 h-8 gap-1.5 px-2 text-text"
          onClick={() => setPickerOpen((o) => !o)}
          aria-haspopup="menu"
          aria-expanded={pickerOpen}
          title="Pilih model untuk percakapan ini"
        >
          <span className="max-w-[260px] truncate text-[13px] font-medium">
            {selectedModel.model.displayName}
          </span>
          <CaretDown size={12} className="text-text-3" />
        </button>

        {activeSession?.status === "archived" && (
          <span className="text-[12px] text-text-3">Diarsipkan</span>
        )}

        {pickerOpen && (
          <>
            <div className="fixed inset-0 z-10" onClick={() => setPickerOpen(false)} />
            <div
              className="absolute left-2 top-[40px] z-20 w-[340px] rounded-md border border-line bg-surface-3 py-1 shadow-[var(--shadow-pop)]"
              role="menu"
              aria-label="Pilih model"
            >
              {providers.map((p) => (
                <div key={p.id} className="py-1">
                  <div className="flex items-center justify-between px-3 pb-1 pt-1.5">
                    <span className="text-[12px] font-medium text-text-3">{p.name}</span>
                    <span className="mono text-[12px] text-text-3">{p.baseUrl.replace(/^https?:\/\//, "")}</span>
                  </div>
                  {p.models.map((m) => {
                    const active = selectedModel.model.id === m.id;
                    return (
                      <button
                        key={m.id}
                        type="button"
                        role="menuitemradio"
                        aria-checked={active}
                        className="row-btn mx-1 w-[calc(100%-8px)] justify-between"
                        onClick={() => void choose(m.id)}
                      >
                        <span className="flex min-w-0 flex-col items-start">
                          <span className="max-w-[250px] truncate text-[13px] text-text">{m.displayName}</span>
                          <span className="text-[12px] text-text-3">
                            {formatTokensShort(m.contextWindow)} context  {formatTokensShort(m.maxOutput)} output
                          </span>
                        </span>
                        {active && <Check size={14} className="shrink-0 text-accent-text" />}
                      </button>
                    );
                  })}
                </div>
              ))}
              <div className="mt-1 border-t border-line px-1 pt-1">
                <button
                  type="button"
                  className="row-btn"
                  onClick={() => {
                    setPickerOpen(false);
                    setView("settings");
                  }}
                >
                  <span className="text-[13px]">Kelola provider & model</span>
                </button>
              </div>
            </div>
          </>
        )}

        <div className="flex-1" />

        <ContextMeter
          context={context}
          compacting={compacting}
          open={ctxOpen}
          archived={archived}
          onToggle={() => setCtxOpen((o) => !o)}
          onCompact={() => {
            setCtxOpen(false);
            void useChat.getState().compact();
          }}
        />
        {ctxOpen && <div className="fixed inset-0 z-10" onClick={() => setCtxOpen(false)} />}

        <button
          type="button"
          className="btn btn-ghost h-8 min-w-0 max-w-[280px] gap-1.5 px-2"
          onClick={() => {
            if (activeSessionId) {
              void (async () => {
                const picked = await (await import("../lib/ipc")).pickFolder("Pilih folder kerja sesi ini", workDir);
                if (picked) void useChat.getState().setSessionWorkDir(picked);
              })();
              return;
            }
            useUi.getState().setSettingsIntent("work-dir");
            setView("settings");
          }}
          title={activeSessionId ? (workDir ? `Folder kerja sesi ini: ${workDir}. Klik untuk mengganti.` : "Pilih folder kerja untuk sesi ini") : "Atur folder kerja default di Pengaturan"}
        >
          <FolderOpen size={14} className="shrink-0 text-text-3" />
          <span className="truncate text-[12px] text-text-2">
            {workDir ? workDir : "Pilih folder kerja sesi"}
          </span>
        </button>
      </div>

      {/* Area pesan */}
      {messages.length === 0 && !messagesLoading ? (
        <div className="flex flex-1 items-center justify-center overflow-y-auto px-6">
          <div className="w-full max-w-[640px]">
            <h1 className="text-[20px] font-semibold leading-snug text-text">Mulai percakapan baru</h1>
            <p className="mt-2 max-w-[56ch] text-[14px] leading-relaxed text-text-2">
              Pilih folder kerja untuk sesi ini, lalu tulis pertanyaan atau minta HomeGPT bekerja dengan file: membaca, membuat,
              mengedit, menghapus, menjalankan perintah terminal, dan mengambil halaman web.
            </p>
            {!workDir && (
              <button
                type="button"
                className="btn btn-secondary mt-4"
                onClick={() => {
                  void (async () => {
                    const picked = await (await import("../lib/ipc")).pickFolder("Pilih folder kerja sesi ini", defaultWorkDir);
                    if (!picked) return;
                    if (activeSessionId) {
                      void useChat.getState().setSessionWorkDir(picked);
                    } else {
                      await useChat.getState().newSession(picked);
                    }
                  })();
                }}
              >
                <FolderOpen size={14} />
                Pilih folder kerja sesi
              </button>
            )}
            <p className="mt-4 text-[12px] text-text-3">
              Model aktif: <span className="text-text-2">{selectedModel.model.displayName}</span> {" "}
              <span className="mono">{formatTokensShort(selectedModel.model.contextWindow)}</span> context
            </p>
          </div>
        </div>
      ) : (
        <div className="relative min-h-0 flex-1">
          <div ref={scrollRef} onScroll={onScroll} className="h-full overflow-y-auto">
            <div className="mx-auto flex w-full max-w-[760px] flex-col gap-6 px-6 py-6">
              {messages.map((m) => (
                <Suspense key={m.id} fallback={<p className="msg-waiting">Memuat pesan</p>}>
                  <MessageItem
                    message={m}
                    streaming={Boolean(stream && stream.messageId === m.id)}
                    activeTool={stream && stream.messageId === m.id ? (stream.activeTool ?? null) : null}
                    workDir={workDir}
                    onRegenerate={() => void useChat.getState().regenerate(m.id)}
                    onEdit={(text: string) => void useChat.getState().editUser(m.id, text)}
                    onFeedback={(v: number, note?: string | null) => void useChat.getState().feedback(m.id, v, note)}
                  />
                </Suspense>
              ))}
              {streamingHere && stream && messages.every((m) => m.id !== stream.messageId) && (
                <div className="msg msg-assistant">
                  <div className="msg-role">HomeGPT</div>
                  <p className="msg-waiting">{stream.activeTool ? `Menjalankan ${stream.activeTool}` : "Menunggu jawaban"}</p>
                </div>
              )}
            </div>
          </div>

          {!atBottom && (
            <button
              type="button"
              className="btn btn-secondary absolute bottom-3 left-1/2 h-8 -translate-x-1/2 px-3 text-[12px]"
              onClick={() => {
                setAtBottom(true);
                scrollToBottom();
              }}
            >
              <ArrowDown size={13} />
              Ke pesan terbaru
            </button>
          )}
        </div>
      )}

      {/* Error di bawah thread */}
      {error && (
        <div className="mx-auto w-full max-w-[760px] px-6 pb-2">
          <div className="flex items-start gap-2 rounded-sm border border-err/40 bg-err-soft px-3 py-2 text-[13px] leading-snug text-text">
            <Warning size={15} className="mt-0.5 shrink-0 text-err" />
            <span className="selectable min-w-0 flex-1">{error.message}</span>
            <button
              type="button"
              className="btn btn-ghost btn-icon h-6 w-6 shrink-0"
              onClick={dismissError}
              aria-label="Tutup pesan error"
              title="Tutup"
            >
              <X size={13} />
            </button>
          </div>
        </div>
      )}

      {/* Banner konteks penuh: input diblokir sampai user melakukan compact (sesi arsip tidak relevan) */}
      {context?.blocked && !archived && !bannerDismissed && !compacting && (
        <ContextBlockedBanner
          context={context}
          compacting={compacting}
          onCompact={() => {
            setCtxOpen(false);
            setBannerDismissed(true);
            void useChat.getState().compact();
          }}
          onDismiss={() => setBannerDismissed(true)}
        />
      )}
      {compacting && (
        <div className="mx-auto w-full max-w-[760px] px-6 pb-2">
          <div className="flex items-center gap-2 rounded-md border border-line bg-surface-1 px-3 py-2.5 text-[13px] text-text-2">
            <CircleNotch size={15} className="spin shrink-0 text-accent-text" />
            Merangkum percakapan dan menyiapkan sesi lanjutan
          </div>
        </div>
      )}

      {/* Daftar tugas + composer */}
      <div className="shrink-0 px-6">
        <TodoPanel todos={todos} />
      </div>
      <Composer
        disabled={archived || contextBlocked}
        disabledHint={
          archived
            ? "Sesi ini diarsipkan. Mulai percakapan baru untuk mengirim pesan."
            : "Context penuh. Klik Compact konteks untuk melanjutkan di sesi baru."
        }
        streaming={streamingHere}
        onStop={() => void stop()}
        onSend={(text) => {
          setBannerDismissed(false);
          void useChat.getState().send(text);
        }}
      />

      {/* Dialog izin tool (pojok kanan bawah, bertumpuk bila lebih dari satu) */}
      <TodoPanel todos={todos} />

      {/* Dialog izin tool (pojok kanan bawah, bertumpuk bila lebih dari satu) */}
      {approvals.length > 0 && (
        <div className="pointer-events-none fixed bottom-4 right-4 z-40 flex w-[380px] max-w-[calc(100vw-32px)] flex-col gap-2">
          {approvals.map((r) => (
            <div key={r.requestId} className="pointer-events-auto">
              <ApprovalDialog request={r} />
            </div>
          ))}
        </div>
      )}
    </section>
  );
}
