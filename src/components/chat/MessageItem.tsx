import { useState } from "react";
import { ArrowClockwise, Check, Copy, PencilSimple, ThumbsDown, ThumbsUp } from "@phosphor-icons/react";
import type { ChatMessageDto } from "../../lib/types";
import { Markdown } from "./Markdown";

interface Props {
  message: ChatMessageDto;
  streaming: boolean;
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

/**
 * Satu pesan. User: blok datar dengan label "Kamu", bisa diedit. Assistant: teks langsung
 * tanpa kotak, dengan aksi kecil di bawah (salin, ulangi, feedback).
 */
export function MessageItem({ message, streaming, onRegenerate, onEdit, onFeedback }: Props) {
  const isUser = message.role === "user";
  const text = plainText(message);
  const reasoning = message.parts
    .filter((p) => p.kind === "reasoning")
    .map((p) => p.content)
    .join("\n");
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

  return (
    <div className="msg msg-assistant">
      <div className="msg-role">HomeGPT</div>
      {reasoning && (
        <details className="md-thinking">
          <summary>Pikiran model</summary>
          <div className="md selectable">{reasoning}</div>
        </details>
      )}
      {text ? (
        <div className="msg-body">
          <Markdown text={text} />
          {streaming && <span className="stream-cursor" aria-hidden="true" />}
        </div>
      ) : streaming ? (
        <p className="msg-waiting">Menunggu jawaban…</p>
      ) : (
        <p className="msg-empty">Jawaban kosong.</p>
      )}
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
