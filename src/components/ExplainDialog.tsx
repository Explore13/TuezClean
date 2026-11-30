import { useCallback, useState, type ReactNode } from "react";
import { ipc, toIpcError } from "../lib/ipc";
import { Button } from "./Button";
import { ExplanationPanel, type ExplainState } from "./ExplanationPanel";
import { Modal } from "./Modal";

export interface ExplainTarget {
  path: string;
  name: string;
  /** Bytes, when known (helps the explanation). */
  size: number | null;
}

/**
 * One shared "Explain" dialog for any file or folder. Usage:
 *   const explain = useExplain();
 *   <button onClick={() => explain.open({ path, name, size })}>Explain</button>
 *   {explain.dialog}
 */
export function useExplain(): { open: (target: ExplainTarget) => void; dialog: ReactNode } {
  const [current, setCurrent] = useState<{ target: ExplainTarget; state: ExplainState } | null>(
    null,
  );

  const open = useCallback((target: ExplainTarget) => {
    setCurrent({ target, state: { status: "loading" } });
    ipc
      .explainItem(target.path, target.size)
      .then((data) => {
        setCurrent((cur) =>
          cur?.target.path === target.path ? { target, state: { status: "done", data } } : cur,
        );
      })
      .catch((err: unknown) => {
        setCurrent((cur) =>
          cur?.target.path === target.path
            ? { target, state: { status: "error", message: toIpcError(err).message } }
            : cur,
        );
      });
  }, []);

  const close = () => {
    setCurrent(null);
  };

  const dialog = current && (
    <Modal
      key="explain"
      title={`What is ${current.target.name}?`}
      onClose={close}
      footer={
        <Button data-autofocus onClick={close}>
          Close
        </Button>
      }
    >
      <p className="selectable mb-2 truncate text-[12px] text-muted" title={current.target.path}>
        {current.target.path}
      </p>
      <ExplanationPanel state={current.state} />
    </Modal>
  );

  return { open, dialog };
}

/** Small "Explain" text button used in list rows. */
export function ExplainButton({ name, onClick }: { name: string; onClick: () => void }) {
  return (
    <button
      type="button"
      className="shrink-0 rounded px-2 py-0.5 text-[12px] text-muted hover:bg-border hover:text-text"
      aria-label={`Explain ${name}`}
      onClick={(e) => {
        e.preventDefault();
        e.stopPropagation();
        onClick();
      }}
    >
      Explain
    </button>
  );
}
