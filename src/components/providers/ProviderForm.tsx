import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  Check,
  CircleNotch,
  Eye,
  EyeSlash,
  Minus,
  Plus,
  Trash,
  Warning,
  X,
} from "@phosphor-icons/react";
import { IpcError, providersListModels, providersTest } from "../../lib/ipc";
import {
  formatNumber,
  PROTOCOL_LABEL,
  type ConnectionInput,
  type ModelInput,
  type Protocol,
  type ProviderDto,
  type ProviderInput,
  type TestResult,
} from "../../lib/types";

/* -------------------------------------------------------------------------- */
/*  Primitif field                                                            */
/* -------------------------------------------------------------------------- */

export function Field({
  label,
  hint,
  htmlFor,
  children,
}: {
  label: string;
  hint?: string;
  htmlFor?: string;
  children: ReactNode;
}) {
  return (
    <div className="field">
      <label className="field-label" htmlFor={htmlFor}>
        {label}
      </label>
      {children}
      {hint && <p className="text-[12px] leading-snug text-text-3">{hint}</p>}
    </div>
  );
}

export function TextInput(props: React.InputHTMLAttributes<HTMLInputElement> & { mono?: boolean }) {
  const { mono, className = "", ...rest } = props;
  return <input {...rest} className={`input w-full ${mono ? "font-mono" : ""} ${className}`} />;
}

/** Input API key dengan tombol lihat/sembunyikan (ikon Phosphor). */
export function SecretInput({
  value,
  onChange,
  placeholder,
  id,
}: {
  value: string;
  onChange: (v: string) => void;
  placeholder?: string;
  id?: string;
}) {
  const [show, setShow] = useState(false);
  return (
    <div className="relative">
      <input
        id={id}
        type={show ? "text" : "password"}
        className="input w-full pr-9 font-mono"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder={placeholder}
        autoComplete="off"
        spellCheck={false}
      />
      <button
        type="button"
        className="btn btn-ghost btn-icon absolute right-0 top-0 h-8 w-8 text-text-2"
        onClick={() => setShow((s) => !s)}
        title={show ? "Sembunyikan API key" : "Tampilkan API key"}
        aria-label={show ? "Sembunyikan API key" : "Tampilkan API key"}
      >
        {show ? <EyeSlash size={16} /> : <Eye size={16} />}
      </button>
    </div>
  );
}

export function ErrorNote({ message }: { message: string | null }) {
  if (!message) return null;
  return (
    <div className="flex items-start gap-2 rounded-sm border border-err/40 bg-err-soft px-3 py-2 text-[13px] leading-snug text-text">
      <Warning size={15} className="mt-0.5 shrink-0 text-err" />
      <span className="selectable">{message}</span>
    </div>
  );
}

export function SuccessNote({ children }: { children: ReactNode }) {
  return (
    <div className="flex items-start gap-2 rounded-sm border border-ok/40 bg-ok-soft px-3 py-2 text-[13px] leading-snug text-text">
      <Check size={15} className="mt-0.5 shrink-0 text-ok" />
      <span className="selectable">{children}</span>
    </div>
  );
}

/* -------------------------------------------------------------------------- */
/*  Form provider                                                             */
/* -------------------------------------------------------------------------- */

interface ModelDraft {
  key: string;
  id: string | null;
  modelId: string;
  displayName: string;
  contextWindow: string;
  maxOutput: string;
  supportsVision: boolean;
}

let keyCounter = 0;
const nextKey = () => `m${++keyCounter}`;

function toDraft(m?: ModelInput & { id?: string | null }): ModelDraft {
  return {
    key: nextKey(),
    id: m?.id ?? null,
    modelId: m?.modelId ?? "",
    displayName: m?.displayName ?? "",
    contextWindow: m ? String(m.contextWindow) : "128000",
    maxOutput: m ? String(m.maxOutput) : "8192",
    supportsVision: m?.supportsVision ?? false,
  };
}

function fromProvider(p: ProviderDto): ModelDraft[] {
  return p.models.map((m) =>
    toDraft({
      id: m.id,
      modelId: m.modelId,
      displayName: m.displayName,
      contextWindow: m.contextWindow,
      maxOutput: m.maxOutput,
      supportsVision: m.supportsVision,
    }),
  );
}

const PROTOCOL_HINT: Record<Protocol, string> = {
  openai: "OpenAI, OpenRouter, Ollama, Groq, DeepSeek, dan server yang memakai /chat/completions.",
  anthropic: "Claude API atau proxy yang memakai /v1/messages. Max output token wajib diisi.",
};

export function ProviderForm({
  initial,
  submitLabel,
  onSubmit,
  onCancel,
  footerNote,
  beforeSubmit,
}: {
  initial?: ProviderDto;
  submitLabel: string;
  onSubmit: (input: ProviderInput) => Promise<void>;
  onCancel?: () => void;
  footerNote?: ReactNode;
  /** Konten tambahan di dalam form, tepat di atas tombol simpan. */
  beforeSubmit?: ReactNode;
}) {
  const editing = Boolean(initial);
  const [name, setName] = useState(initial?.name ?? "");
  const [protocol, setProtocol] = useState<Protocol>(initial?.protocol ?? "openai");
  const [baseUrl, setBaseUrl] = useState(initial?.baseUrl ?? "");
  const [apiKey, setApiKey] = useState("");
  const [models, setModels] = useState<ModelDraft[]>(() => (initial ? fromProvider(initial) : [toDraft()]));
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  // Tes koneksi
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<TestResult | null>(null);
  const [testError, setTestError] = useState<string | null>(null);

  // Daftar model dari provider
  const [fetching, setFetching] = useState(false);
  const [fetched, setFetched] = useState<string[] | null>(null);
  const [fetchError, setFetchError] = useState<string | null>(null);
  const [pickerOpen, setPickerOpen] = useState(false);
  const [pickerFilter, setPickerFilter] = useState("");
  const pickerRef = useRef<HTMLDivElement>(null);

  const hasStoredKey = Boolean(initial?.hasApiKey);

  useEffect(() => {
    if (!pickerOpen) return;
    const onDown = (e: MouseEvent) => {
      if (pickerRef.current && !pickerRef.current.contains(e.target as Node)) setPickerOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setPickerOpen(false);
      }
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey, true);
    };
  }, [pickerOpen]);

  const updateModel = (key: string, patch: Partial<ModelDraft>) =>
    setModels((list) => list.map((m) => (m.key === key ? { ...m, ...patch } : m)));

  const addModel = () => setModels((list) => [...list, toDraft()]);
  const removeModel = (key: string) => setModels((list) => list.filter((m) => m.key !== key));

  const connection = (): ConnectionInput => ({
    providerId: initial?.id ?? null,
    protocol,
    baseUrl: baseUrl.trim(),
    apiKey: apiKey.trim() ? apiKey.trim() : null,
  });

  const validateClient = (): string | null => {
    if (!name.trim()) return "Nama provider wajib diisi.";
    if (!baseUrl.trim()) return "Base URL wajib diisi.";
    if (!editing || apiKey.trim()) {
      if (!apiKey.trim() && !hasStoredKey) return "API key wajib diisi.";
    }
    const cleaned = models.map((m) => ({ ...m, modelId: m.modelId.trim() }));
    if (cleaned.length === 0) return "Tambahkan minimal satu model.";
    for (const m of cleaned) {
      if (!m.modelId) return "Semua baris model harus punya ID model.";
      const ctx = Number(m.contextWindow);
      const max = Number(m.maxOutput);
      if (!Number.isFinite(ctx) || ctx < 1000) return `Context window untuk "${m.modelId}" minimal 1.000.`;
      if (!Number.isFinite(max) || max < 1) return `Max output untuk "${m.modelId}" minimal 1.`;
      if (max > ctx) return `Max output "${m.modelId}" tidak boleh melebihi context window.`;
    }
    return null;
  };

  const buildInput = (): ProviderInput => ({
    id: initial?.id ?? null,
    name: name.trim(),
    protocol,
    baseUrl: baseUrl.trim(),
    apiKey: apiKey.trim() ? apiKey.trim() : null,
    models: models.map<ModelInput>((m) => ({
      id: m.id,
      modelId: m.modelId.trim(),
      displayName: m.displayName.trim() || null,
      contextWindow: Number(m.contextWindow),
      maxOutput: Number(m.maxOutput),
      supportsVision: m.supportsVision,
    })),
  });

  const handleTest = async () => {
    setTestError(null);
    setTestResult(null);
    if (!baseUrl.trim()) {
      setTestError("Isi base URL terlebih dahulu.");
      return;
    }
    if (!apiKey.trim() && !hasStoredKey) {
      setTestError("Isi API key terlebih dahulu.");
      return;
    }
    const first = models[0];
    if (!first || !first.modelId.trim()) {
      setTestError("Isi ID model pada baris pertama untuk tes koneksi.");
      return;
    }
    setTesting(true);
    try {
      const res = await providersTest({
        ...connection(),
        modelId: first.modelId.trim(),
        maxOutput: Math.min(Number(first.maxOutput) || 16, 16),
      });
      setTestResult(res);
    } catch (e) {
      setTestError(e instanceof IpcError ? e.message : "Tes koneksi gagal.");
    } finally {
      setTesting(false);
    }
  };

  const handleFetchModels = async () => {
    setFetchError(null);
    if (!baseUrl.trim()) {
      setFetchError("Isi base URL terlebih dahulu.");
      return;
    }
    if (!apiKey.trim() && !hasStoredKey) {
      setFetchError("Isi API key terlebih dahulu.");
      return;
    }
    setFetching(true);
    try {
      const ids = await providersListModels(connection());
      setFetched(ids);
      setPickerOpen(true);
      setPickerFilter("");
    } catch (e) {
      setFetchError(e instanceof IpcError ? e.message : "Gagal mengambil daftar model.");
    } finally {
      setFetching(false);
    }
  };

  const addFetchedModel = (modelId: string) => {
    setModels((list) => {
      if (list.some((m) => m.modelId.trim() === modelId)) return list;
      // Ganti baris kosong pertama bila ada
      const emptyIdx = list.findIndex((m) => !m.modelId.trim() && !m.displayName.trim());
      if (emptyIdx >= 0) {
        return list.map((m, i) => (i === emptyIdx ? { ...m, modelId, displayName: modelId } : m));
      }
      return [...list, { ...toDraft(), modelId, displayName: modelId }];
    });
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    const msg = validateClient();
    if (msg) {
      setError(msg);
      return;
    }
    setSaving(true);
    try {
      await onSubmit(buildInput());
    } catch (err) {
      setError(err instanceof IpcError ? err.message : "Gagal menyimpan provider.");
    } finally {
      setSaving(false);
    }
  };

  const filteredFetched = fetched
    ? fetched.filter((id) => id.toLowerCase().includes(pickerFilter.trim().toLowerCase()))
    : [];
  const alreadyAdded = new Set(models.map((m) => m.modelId.trim()));

  return (
    <form onSubmit={handleSubmit} className="flex flex-col gap-6" noValidate>
      {/* Format & identitas */}
      <section className="flex flex-col gap-4">
        <Field label="Format API">
          <div className="grid grid-cols-2 gap-2" role="radiogroup" aria-label="Format API">
            {(["openai", "anthropic"] as Protocol[]).map((p) => {
              const active = protocol === p;
              return (
                <button
                  key={p}
                  type="button"
                  role="radio"
                  aria-checked={active}
                  onClick={() => {
                    setProtocol(p);
                    setTestResult(null);
                    setTestError(null);
                    setFetched(null);
                    setFetchError(null);
                  }}
                  className={
                    "flex items-center justify-between gap-2 rounded-md border px-3 py-2.5 text-left transition-colors duration-150 ease-[var(--ease)] " +
                    (active
                      ? "border-accent bg-surface-2"
                      : "border-line bg-surface-1 hover:border-line-strong hover:bg-surface-hover")
                  }
                >
                  <span className="text-[13px] font-medium text-text">{PROTOCOL_LABEL[p]}</span>
                  {active && <Check size={14} className="shrink-0 text-accent-text" />}
                </button>
              );
            })}
          </div>
          <p className="text-[12px] leading-snug text-text-3">{PROTOCOL_HINT[protocol]}</p>
        </Field>

        <div className="grid grid-cols-[1fr_1.6fr] gap-4">
          <Field label="Nama provider" htmlFor="pf-name">
            <TextInput
              id="pf-name"
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="OpenAI, OpenRouter, Claude…"
              autoComplete="off"
            />
          </Field>
          <Field label="Base URL" htmlFor="pf-base">
            <TextInput
              id="pf-base"
              mono
              value={baseUrl}
              onChange={(e) => {
                setBaseUrl(e.target.value);
                setTestResult(null);
              }}
              placeholder={protocol === "openai" ? "https://api.openai.com/v1" : "https://api.anthropic.com"}
              autoComplete="off"
              spellCheck={false}
            />
          </Field>
        </div>

        <Field
          label="API key"
          htmlFor="pf-key"
          hint={
            hasStoredKey
              ? `Tersimpan ${initial?.apiKeyHint ?? ""}. Kosongkan untuk mempertahankan API key lama.`
              : "Disimpan terenkripsi di komputer ini dan hanya dipakai backend untuk request ke provider."
          }
        >
          <SecretInput
            id="pf-key"
            value={apiKey}
            onChange={(v) => {
              setApiKey(v);
              setTestResult(null);
            }}
            placeholder={hasStoredKey ? "••••••••••••  (tidak diubah)" : "sk-…"}
          />
        </Field>
      </section>

      {/* Model */}
      <section className="flex flex-col gap-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-end gap-3">
            <h2 className="text-[14px] font-semibold leading-none text-text">Model</h2>
            <p className="text-[12px] leading-none text-text-3">
              Context window dan max output menentukan batas percakapan dan panjang jawaban.
            </p>
          </div>
          <div className="flex items-center gap-2">
            <div className="relative" ref={pickerRef}>
              <button
                type="button"
                className="btn btn-secondary"
                onClick={handleFetchModels}
                disabled={fetching}
                title={
                  protocol === "anthropic"
                    ? "Ambil daftar model dari endpoint /v1/models provider"
                    : "Ambil daftar model dari endpoint /models provider"
                }
              >
                {fetching ? <CircleNotch size={14} className="spin" /> : null}
                {fetching ? "Mengambil…" : "Ambil daftar model"}
              </button>
              {pickerOpen && fetched && (
                <div className="absolute right-0 top-[34px] z-20 w-[340px] rounded-md border border-line bg-surface-3 shadow-[var(--shadow-pop)]">
                  <div className="flex items-center gap-2 border-b border-line px-2 py-1.5">
                    <input
                      autoFocus
                      value={pickerFilter}
                      onChange={(e) => setPickerFilter(e.target.value)}
                      placeholder={`Cari di ${fetched.length} model…`}
                      className="h-7 min-w-0 flex-1 bg-transparent px-1 text-[13px] text-text outline-none placeholder:text-text-3"
                    />
                    <button
                      type="button"
                      className="btn btn-ghost btn-icon h-7 w-7"
                      onClick={() => setPickerOpen(false)}
                      aria-label="Tutup daftar model"
                    >
                      <X size={14} />
                    </button>
                  </div>
                  <div className="max-h-[260px] overflow-y-auto p-1">
                    {filteredFetched.length === 0 && (
                      <p className="px-2 py-3 text-[13px] text-text-3">Tidak ada model yang cocok.</p>
                    )}
                    {filteredFetched.map((id) => {
                      const added = alreadyAdded.has(id);
                      return (
                        <button
                          key={id}
                          type="button"
                          disabled={added}
                          onClick={() => addFetchedModel(id)}
                          className="row-btn justify-between font-mono text-[12px] disabled:cursor-default disabled:opacity-50"
                          title={added ? "Sudah ditambahkan" : "Tambahkan model ini"}
                        >
                          <span className="truncate">{id}</span>
                          {added ? <Check size={13} className="shrink-0 text-ok" /> : <Plus size={13} className="shrink-0" />}
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}
            </div>
            <button type="button" className="btn btn-secondary" onClick={addModel}>
              <Plus size={14} />
              Model
            </button>
          </div>
        </div>

        {fetchError && <ErrorNote message={fetchError} />}

        <div className="overflow-hidden rounded-md border border-line">
          <div className="grid grid-cols-[1.5fr_1.2fr_104px_104px_76px_32px] items-center gap-2 border-b border-line bg-surface-1 px-3 py-2 text-[12px] font-medium text-text-2">
            <span>ID model</span>
            <span>Nama tampilan</span>
            <span>Context window</span>
            <span>Max output</span>
            <span title="Model bisa membaca gambar">Gambar</span>
            <span />
          </div>

          {models.length === 0 && (
            <p className="px-3 py-4 text-[13px] text-text-3">
              Belum ada model. Klik "Model" atau "Ambil daftar model".
            </p>
          )}

          {models.map((m, idx) => (
            <div
              key={m.key}
              className="grid grid-cols-[1.5fr_1.2fr_104px_104px_76px_32px] items-center gap-2 border-b border-line px-3 py-2 last:border-b-0"
            >
              <TextInput
                mono
                aria-label="ID model"
                value={m.modelId}
                onChange={(e) => {
                  updateModel(m.key, { modelId: e.target.value });
                  setTestResult(null);
                }}
                placeholder={protocol === "openai" ? "gpt-4o-mini" : "claude-sonnet-4-5"}
                autoComplete="off"
                spellCheck={false}
              />
              <TextInput
                aria-label="Nama tampilan"
                value={m.displayName}
                onChange={(e) => updateModel(m.key, { displayName: e.target.value })}
                placeholder="opsional"
                autoComplete="off"
              />
              <TextInput
                mono
                inputMode="numeric"
                aria-label="Context window"
                value={m.contextWindow}
                onChange={(e) => updateModel(m.key, { contextWindow: e.target.value.replace(/[^\d]/g, "") })}
              />
              <TextInput
                mono
                inputMode="numeric"
                aria-label="Max output"
                value={m.maxOutput}
                onChange={(e) => updateModel(m.key, { maxOutput: e.target.value.replace(/[^\d]/g, "") })}
              />
              <label className="flex h-8 items-center gap-2 text-[12px] text-text-2">
                <input
                  type="checkbox"
                  checked={m.supportsVision}
                  onChange={(e) => updateModel(m.key, { supportsVision: e.target.checked })}
                  className="h-3.5 w-3.5 accent-[var(--accent)]"
                  aria-label={`Model ${idx + 1} mendukung gambar`}
                />
                Ya
              </label>
              <button
                type="button"
                className="btn btn-ghost btn-icon h-8 w-8 text-text-3 hover:text-text"
                onClick={() => removeModel(m.key)}
                title="Hapus model"
                aria-label="Hapus model"
                disabled={models.length === 1 && !m.id}
              >
                <Minus size={14} />
              </button>
            </div>
          ))}
        </div>

        <p className="text-[12px] leading-snug text-text-3">
          Contoh umum: context window {formatNumber(128000)}, max output {formatNumber(8192)}. Isi sesuai
          batas model dari provider kamu.
        </p>
      </section>

      {/* Tes koneksi */}
      <section className="flex flex-col gap-3">
        <div className="flex items-center gap-3">
          <button type="button" className="btn btn-secondary" onClick={handleTest} disabled={testing}>
            {testing && <CircleNotch size={14} className="spin" />}
            {testing ? "Menghubungi provider…" : "Tes koneksi"}
          </button>
          <span className="text-[12px] text-text-3">
            Mengirim satu pesan singkat ke model pada baris pertama.
          </span>
        </div>
        {testResult && (
          <SuccessNote>
            Terhubung dalam {formatNumber(testResult.latencyMs)} ms.
            {testResult.reply ? (
              <>
                {" "}
                Balasan model: <span className="font-mono text-[12px]">{testResult.reply}</span>
              </>
            ) : null}
          </SuccessNote>
        )}
        {testError && <ErrorNote message={testError} />}
      </section>

      {error && <ErrorNote message={error} />}

      {beforeSubmit}

      <div className="flex items-center gap-2 border-t border-line pt-4">
        <button type="submit" className="btn btn-primary" disabled={saving}>
          {saving && <CircleNotch size={14} className="spin" />}
          {saving ? "Menyimpan…" : submitLabel}
        </button>
        {onCancel && (
          <button type="button" className="btn btn-ghost" onClick={onCancel} disabled={saving}>
            Batal
          </button>
        )}
        {footerNote && <div className="ml-auto text-[12px] text-text-3">{footerNote}</div>}
      </div>
    </form>
  );
}

/** Dialog konfirmasi hapus (bukan window.confirm bawaan). */
export function ConfirmDialog({
  title,
  body,
  confirmLabel,
  danger,
  onConfirm,
  onCancel,
}: {
  title: string;
  body: string;
  confirmLabel: string;
  danger?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onCancel();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [onCancel]);

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-6"
      role="dialog"
      aria-modal="true"
      aria-label={title}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onCancel();
      }}
    >
      <div className="w-full max-w-[420px] rounded-lg border border-line bg-surface-3 p-5 shadow-[var(--shadow-modal)]">
        <div className="flex items-start gap-2.5">
          <Trash size={18} className="mt-0.5 shrink-0 text-err" />
          <div className="min-w-0">
            <h2 className="text-[15px] font-semibold text-text">{title}</h2>
            <p className="mt-1.5 text-[13px] leading-relaxed text-text-2">{body}</p>
          </div>
        </div>
        <div className="mt-5 flex justify-end gap-2">
          <button type="button" className="btn btn-ghost" onClick={onCancel} autoFocus>
            Batal
          </button>
          <button type="button" className={"btn " + (danger ? "btn-danger" : "btn-primary")} onClick={onConfirm}>
            {confirmLabel}
          </button>
        </div>
      </div>
    </div>
  );
}

/** Teks pendek jumlah model untuk daftar provider. */
export function modelCountLabel(count: number): string {
  return count === 1 ? "1 model" : `${count} model`;
}
