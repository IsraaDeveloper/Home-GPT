import { useState } from "react";
import { CheckSquare, CaretDown, Circle, CircleNotch, Square } from "@phosphor-icons/react";
import type { TodoItem } from "../../lib/types";

/**
 * Panel daftar tugas (dari tool set_todos) yang menempel di atas composer.
 * Bisa dilipat; status in_progress disorot dengan aksen.
 */
export function TodoPanel({ todos }: { todos: TodoItem[] }) {
  const [open, setOpen] = useState(true);
  if (todos.length === 0) return null;
  const done = todos.filter((t) => t.status === "done").length;
  const current = todos.find((t) => t.status === "in_progress") ?? todos.find((t) => t.status === "pending");

  return (
    <div className="mx-auto mb-2 w-full max-w-[760px] rounded-md border border-line bg-surface-1">
      <button
        type="button"
        className="flex h-9 w-full items-center gap-2 px-3 text-left"
        onClick={() => setOpen((o) => !o)}
        aria-expanded={open}
      >
        <CheckSquare size={15} className="shrink-0 text-text-2" />
        <span className="text-[13px] font-medium text-text">Tugas</span>
        <span className="mono text-[12px] text-text-3">
          {done}/{todos.length}
        </span>
        {!open && current && (
          <span className="min-w-0 flex-1 truncate text-[12px] text-text-2" title={current.text}>
            {current.text}
          </span>
        )}
        <span className="flex-1" />
        <CaretDown size={13} className={`shrink-0 text-text-3 ${open ? "rotate-180" : ""}`} />
      </button>
      {open && (
        <ul className="border-t border-line px-3 py-2">
          {todos.map((t, i) => (
            <li key={i} className="flex items-start gap-2 py-1 text-[13px] leading-snug">
              <span className="mt-[2px] shrink-0" aria-hidden="true">
                {t.status === "done" ? (
                  <CheckSquare size={15} className="text-ok" />
                ) : t.status === "in_progress" ? (
                  <CircleNotch size={15} className="text-accent-text" />
                ) : t.status === "cancelled" ? (
                  <Square size={15} className="text-text-3" />
                ) : (
                  <Circle size={15} className="text-text-3" />
                )}
              </span>
              <span
                className={
                  t.status === "done"
                    ? "text-text-2 line-through decoration-line-strong"
                    : t.status === "cancelled"
                      ? "text-text-3 line-through"
                      : t.status === "in_progress"
                        ? "font-medium text-text"
                        : "text-text-2"
                }
              >
                {t.text}
              </span>
              <span className="sr-only">
                {t.status === "done" ? "selesai" : t.status === "in_progress" ? "sedang dikerjakan" : t.status === "cancelled" ? "dibatalkan" : "menunggu"}
              </span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
