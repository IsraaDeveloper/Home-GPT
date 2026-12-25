import { useState } from "react";
import { ArrowClockwise, Check, Copy, PencilSimple, ThumbsDown, ThumbsUp } from "@phosphor-icons/react";
import type { ChatMessageDto, PartDto } from "../../lib/types";
import { Markdown } from "./Markdown";
import { ToolCard } from "./ToolCard";
import { CompactSummaryBlock } from "./CompactSummaryBlock";

interface Props {
  message: ChatMessageDto;
  streaming: boolean;
  /** Label langkah yang sedang berjalan (mis. "Menjalankan run_command…"). */
  activeTool?: string | null;
  workDir: string | null;
  onRegenerate: () => void;
  onEdit: (text: string) => void;
  onFeedback: (value: number) => void;
}

async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

function plainText(message: ChatMessageDto): string {
  return message.parts
    .filter((p) => p.kind === "text")
    .map((p) => p.content)
    .join("\n\n");
}

/** Pisahkan bagian menjadi item render berurutan: teks (digabung per blok), reasoning, tool call (+hasil). */
type Item =
  | { kind: "text"; key: string; text: string }
  | { kind: "reasoning"; key: string; text: string }
  | { kind: "tool"; key: string; call: PartDto; result?: PartDto };

function groupParts(parts: PartDto[]): Item[] {
  const items: Item[] = [];
  for (let i = 0; i < parts.length; i++) {
    const p = parts[i];
    if (p.kind === "reasoning") {
      let text = p.content;
      while (i + 1 < parts.length && parts[i + 1].kind === "reasoning") {
        i++;
        text += parts[i].content;
      }
      if (text.trim()) items.push({ kind: "reasoning", key: p.id, text });
    } else if (p.kind === "text") {
      // Bagian teks yang berdekatan (dari langkah berbeda tanpa tool di antaranya) digabung.
      const last = items[items.length - 1];
      if (last && last.kind === "text") {
        last.text = last.text ? `${last.text}\n\n${p.content}` : p.content;
      } else if (p.content.length > 0 || p.toolStatus === "streaming") {
        items.push({ kind: "text", key: p.id, text: p.content });
      }
    } else if (p.kind === "tool_call") {
      const res = parts.slice(i + 1).find((q) => q.kind === "tool_result" && q.toolCallId === p.toolCallId);
      items.push({ kind: "tool", key: p.id, call: p, result: res });
    }
    // tool_result tanpa tool_call pasangannya tidak ditampilkan terpisah
  }
  return items;
}

/**
 * Satu pesan. User: blok datar dengan label "Kamu", bisa diedit. Assistant: teks langsung
 * tanpa kotak, berisi blok Markdown, "Pikiran model", dan kartu tool call sesuai urutan.
 */
export function MessageItem({ message, streaming, activeTool, workDir, onRegenerate, onEdit, onFeedback }: Props) {
  const isUser = message.role === "user";
  const text = plainText(message);
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(text);
  const [copied, setCopied] = useState(false);

  const doCopy = async () => {
    if (await copyText(text)) {
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1400);
    }
  };

  if (isUser) {
    // Sesi lanjutan compact: pesan user pertama berisi konteks ringkasan (bukan tulisan pengguna).
    if (message.parts.some((p) => p.toolStatus === "compact" || p.toolName === "__compact_summary__")) {
      return <CompactSummaryBlock message={message} />;
    }
    return (
      <div className="msg msg-user">
        <div className="msg-role">Kamu</div>
        {editing ? (
          <div className="msg-edit">
            <textarea
              autoFocus
              rows={Math.min(10, Math.max(2, draft.split("\n").length))}
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              className="msg-edit-area"
            />
            <div className="msg-actions">
              <button
                type="button"
                className="btn btn-primary h-7"
                onClick={() => {
                  setEditing(false);
                  onEdit(draft);
                }}
              >
                Kirim ulang
              </button>
              <button
                type="button"
                className="btn btn-ghost h-7"
                onClick={() => {
                  setDraft(text);
                  setEditing(false);
                }}
              >
                Batal
              </button>
            </div>
          </div>
        ) : (
          <>
            <div className="msg-body selectable">{text}</div>
            {!streaming && (
              <div className="msg-actions">
                <ActionIcon label="Edit pesan" onClick={() => { setDraft(text); setEditing(true); }}>
                  <PencilSimple size={14} />
                </ActionIcon>
                <ActionIcon label={copied ? "Tersalin" : "Salin pesan"} onClick={doCopy}>
                  {copied ? <Check size={14} className="text-ok" /> : <Copy size={14} />}
                </ActionIcon>
              </div>
            )}
          </>
        )}
      </div>
    );
  }

  const items = groupParts(message.parts);
  const lastItem = items[items.length - 1];
  const awaitingFirst = streaming && items.length === 0;

  return (
    <div className="msg msg-assistant">
      <div className="msg-role">HomeGPT</div>

      {items.map((item) => {
        if (item.kind === "reasoning") {
          const running = streaming && item === lastItem;
          return (
            <details key={item.key} className="md-thinking" open={running || undefined}>
              <summary>{running ? "Sedang berpikir…" : "Pikiran model"}</summary>
              <div className="md selectable">{item.text}</div>
            </details>
          );
        }
        if (item.kind === "text") {
          const isLast = item === lastItem;
          return (
            <div key={item.key} className="msg-body">
              <Markdown text={item.text} />
              {streaming && isLast && <span className="stream-cursor" aria-hidden="true" />}
            </div>
          );
        }
        return <ToolCard key={item.key} call={item.call} result={item.result} workDir={workDir} />;
      })}

      {awaitingFirst && (
        <p className="msg-waiting">{activeTool ? `Menjalankan ${activeTool}…` : "Menunggu jawaban…"}</p>
      )}
      {!awaitingFirst && streaming && lastItem?.kind === "tool" && !lastItem.result && (
        <p className="msg-waiting mono">{activeTool ? `Menjalankan ${activeTool}…` : "Memproses hasil tool…"}</p>
      )}
      {!streaming && items.length === 0 && <p className="msg-empty">Jawaban kosong.</p>}

      {!streaming && (
        <div className="msg-actions">
          <ActionIcon label={copied ? "Tersalin" : "Salin jawaban"} onClick={doCopy}>
            {copied ? <Check size={14} className="text-ok" /> : <Copy size={14} />}
          </ActionIcon>
          <ActionIcon label="Ulangi jawaban" onClick={onRegenerate}>
            <ArrowClockwise size={14} />
          </ActionIcon>
          <ActionIcon
            label="Jawaban bagus"
            active={message.feedback === 1}
            onClick={() => onFeedback(message.feedback === 1 ? 0 : 1)}
          >
            <ThumbsUp size={14} weight={message.feedback === 1 ? "fill" : "regular"} />
          </ActionIcon>
          <ActionIcon
            label="Jawaban kurang bagus"
            active={message.feedback === -1}
            onClick={() => onFeedback(message.feedback === -1 ? 0 : -1)}
          >
            <ThumbsDown size={14} weight={message.feedback === -1 ? "fill" : "regular"} />
          </ActionIcon>
        </div>
      )}
    </div>
  );
}

function ActionIcon({
  label,
  onClick,
  active = false,
  children,
}: {
  label: string;
  onClick: () => void;
  active?: boolean;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      className="msg-action"
      data-active={active}
      onClick={onClick}
      title={label}
      aria-label={label}
    >
      {children}
    </button>
  );
}
