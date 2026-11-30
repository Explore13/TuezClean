import { useEffect, useId, useRef, type ReactNode } from "react";

interface Props {
  title: string;
  children: ReactNode;
  /** Buttons; the one with `data-autofocus` gets focus (Cancel for destructive dialogs). */
  footer: ReactNode;
  onClose: () => void;
  tone?: "default" | "danger";
}

/**
 * Accessible modal dialog: focus moves inside, Escape closes, Tab stays within the dialog.
 */
export function Modal({ title, children, footer, onClose, tone = "default" }: Props) {
  const titleId = useId();
  const ref = useRef<HTMLDivElement>(null);

  // Re-run when the dialog changes step (title), so focus always returns to the safe default.
  useEffect(() => {
    const dialog = ref.current;
    const preferred = dialog?.querySelector<HTMLElement>("[data-autofocus]");
    (preferred ?? dialog)?.focus();
  }, [title]);

  function onKeyDown(e: React.KeyboardEvent<HTMLDivElement>) {
    if (e.key === "Escape") {
      e.stopPropagation();
      onClose();
      return;
    }
    if (e.key !== "Tab" || ref.current === null) return;
    const focusable = [
      ...ref.current.querySelectorAll<HTMLElement>(
        "button:not([disabled]), input:not([disabled]), [tabindex]:not([tabindex='-1'])",
      ),
    ];
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    if (!first || !last) return;
    if (e.shiftKey && document.activeElement === first) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && document.activeElement === last) {
      e.preventDefault();
      first.focus();
    }
  }

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/30 p-6">
      <div
        ref={ref}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
        onKeyDown={onKeyDown}
        className="flex max-h-full w-full max-w-xl flex-col rounded-xl border border-border bg-surface shadow-xl outline-none"
      >
        <h2
          id={titleId}
          className={`border-b border-border px-5 py-3 text-base font-semibold ${tone === "danger" ? "text-keep" : ""}`}
        >
          {title}
        </h2>
        <div className="min-h-0 flex-1 overflow-auto px-5 py-4">{children}</div>
        <div className="flex justify-end gap-2 border-t border-border px-5 py-3">{footer}</div>
      </div>
    </div>
  );
}
