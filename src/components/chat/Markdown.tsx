import { memo, useState, type ReactNode } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import rehypeHighlight from "rehype-highlight";
import { Check, Copy } from "@phosphor-icons/react";
import { openExternal } from "../../lib/ipc";

/** Ambil bahasa dari className `language-xxx` milik <code>. */
function languageOf(children: ReactNode): string {
  const child = Array.isArray(children) ? children[0] : children;
  const props = (child as { props?: { className?: string } } | null)?.props;
  const cls = props?.className ?? "";
  const m = /language-([\w+#-]+)/.exec(cls);
  return m ? m[1] : "";
}

function textOf(node: ReactNode): string {
  if (node == null || typeof node === "boolean") return "";
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (Array.isArray(node)) return node.map(textOf).join("");
  const el = node as { props?: { children?: ReactNode } };
  return textOf(el.props?.children);
}

function CodeBlock({ children }: { children?: ReactNode }) {
  const [copied, setCopied] = useState(false);
  const lang = languageOf(children);
  const raw = textOf(children);

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(raw);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1400);
    } catch {
      // clipboard tidak tersedia
    }
  };

  return (
    <div className="md-code">
      <div className="md-code-head">
        <span className="md-code-lang">{lang || "teks"}</span>
        <button type="button" className="md-code-copy" onClick={copy} title="Salin kode" aria-label="Salin kode">
          {copied ? <Check size={13} className="text-ok" /> : <Copy size={13} />}
          <span>{copied ? "Tersalin" : "Salin"}</span>
        </button>
      </div>
      <pre>{children}</pre>
    </div>
  );
}

/**
 * Renderer Markdown untuk pesan assistant. GFM (tabel, task list, strikethrough),
 * blok kode dengan highlight + tombol salin, link eksternal dibuka di browser.
 */
export const Markdown = memo(function Markdown({ text }: { text: string }) {
  return (
    <div className="md selectable">
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        rehypePlugins={[[rehypeHighlight, { detect: false, ignoreMissing: true }]]}
        components={{
          pre({ children }) {
            return <CodeBlock>{children}</CodeBlock>;
          },
          a({ href, children }) {
            return (
              <a
                href={href}
                onClick={(e) => {
                  e.preventDefault();
                  if (href) void openExternal(href);
                }}
              >
                {children}
              </a>
            );
          },
          table({ children }) {
            return (
              <div className="md-table-wrap">
                <table>{children}</table>
              </div>
            );
          },
        }}
      >
        {text}
      </ReactMarkdown>
    </div>
  );
});
