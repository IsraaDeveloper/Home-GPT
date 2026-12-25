import { useEffect, useRef, useState } from "react";
import { ArrowUp, Stop } from "@phosphor-icons/react";

interface Props {
  disabled: boolean;
  disabledHint?: string;
  streaming: boolean;
  onSend: (text: string) => void;
  onStop: () => void;
  placeholder?: string;
}

const MAX_HEIGHT = 220;

/**
 * Kotak tulis pesan. Enter mengirim, Shift+Enter baris baru.
 * Saat stream berjalan tombol Kirim berubah menjadi Stop.
 */
export function Composer({ disabled, disabledHint, streaming, onSend, onStop, placeholder }: Props) {
  const [text, setText] = useState("");
  const ref = useRef<HTMLTextAreaElement>(null);

  // Auto-grow textarea tanpa scrollbar sampai batas tinggi.
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, MAX_HEIGHT)}px`;
  }, [text]);

  const canSend = text.trim().length > 0 && !disabled && !streaming;

  const submit = () => {
    if (!canSend) return;
    onSend(text);
    setText("");
    // Fokus kembali supaya bisa langsung mengetik pesan berikutnya.
    requestAnimationFrame(() => ref.current?.focus());
  };

  const onKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault();
      submit();
    }
  };

  return (
    <div className="shrink-0 px-6 pb-4 pt-1">
      <div className="composer-box mx-auto w-full max-w-[760px] rounded-md border border-line bg-surface-1 transition-colors duration-150 ease-[var(--ease)] focus-within:border-line-strong">
        <textarea
          ref={ref}
          rows={1}
          value={text}
          disabled={disabled}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={onKeyDown}
          placeholder={disabled ? (disabledHint ?? "Tidak bisa mengirim pesan") : (placeholder ?? "Tulis pesan…")}
          className="block max-h-[220px] w-full resize-none bg-transparent px-3 pb-1 pt-2.5 text-[14px] leading-relaxed text-text outline-none placeholder:text-text-3 focus-visible:outline-none disabled:cursor-default"
          aria-label="Tulis pesan"
        />
        <div className="flex items-center justify-between px-2 pb-2">
          <span className="pl-1 text-[12px] text-text-3">
            Enter mengirim · Shift+Enter baris baru
          </span>
          {streaming ? (
            <button
              type="button"
              className="btn btn-secondary h-8 gap-1.5 px-2.5 text-[12px]"
              onClick={onStop}
              title="Hentikan jawaban"
            >
              <Stop size={13} weight="fill" />
              Hentikan
            </button>
          ) : (
            <button
              type="button"
              className="btn btn-primary btn-icon h-8 w-8"
              disabled={!canSend}
              onClick={submit}
              title="Kirim (Enter)"
              aria-label="Kirim pesan"
            >
              <ArrowUp size={16} weight="bold" />
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
