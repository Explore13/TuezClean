import { useEffect, useState, type ReactNode } from "react";
import { formatBytes, formatCount } from "../lib/format";
import { ipc, toIpcError, type DeletePlan, type DeleteResult } from "../lib/ipc";
import { Button } from "./Button";
import { ExplanationPanel, type ExplainState } from "./ExplanationPanel";
import { Modal } from "./Modal";

const CONFIRM_WORD = "DELETE";

interface Props {
  paths: string[];
  /** Called when the flow ends. `result` is set when something was actually run. */
  onClose: (result: DeleteResult | null) => void;
}

type Step =
  | { kind: "loading" }
  | { kind: "review"; plan: DeletePlan }
  | { kind: "confirm"; plan: DeletePlan }
  | { kind: "running"; plan: DeletePlan }
  | { kind: "done"; result: DeleteResult }
  | { kind: "error"; message: string };

/**
 * Every delete goes through here: review (modal 1) → confirm (modal 2) → result.
 * Cancel is always the default focus; Enter never confirms. Protected items are never removed.
 */
export function ConfirmDeleteFlow({ paths, onClose }: Props) {
  const [permanent, setPermanent] = useState(false);
  const [step, setStep] = useState<Step>({ kind: "loading" });
  const [typed, setTyped] = useState("");

  useEffect(() => {
    let stale = false;
    ipc
      .prepareDelete(paths, permanent)
      .then((plan) => {
        if (!stale) setStep({ kind: "review", plan });
      })
      .catch((err: unknown) => {
        if (!stale) setStep({ kind: "error", message: toIpcError(err).message });
      });
    return () => {
      stale = true;
    };
  }, [paths, permanent]);

  const cancel = () => {
    onClose(null);
  };

  if (step.kind === "loading") {
    return (
      <Modal
        key="loading"
        title="Checking items…"
        onClose={cancel}
        footer={
          <Button data-autofocus onClick={cancel}>
            Cancel
          </Button>
        }
      >
        <p className="text-muted" role="status">
          Measuring sizes and checking that nothing important is included.
        </p>
      </Modal>
    );
  }

  if (step.kind === "error") {
    return (
      <Modal
        key="error"
        title="Could not continue"
        tone="danger"
        onClose={cancel}
        footer={
          <Button data-autofocus onClick={cancel}>
            Close
          </Button>
        }
      >
        <p role="alert">{step.message}</p>
      </Modal>
    );
  }

  if (step.kind === "done") {
    return (
      <ResultModal
        result={step.result}
        onClose={() => {
          onClose(step.result);
        }}
      />
    );
  }

  const plan = step.plan;
  const blocked = plan.items.filter((i) => i.blocked !== null);
  const allowed = plan.items.filter((i) => i.blocked === null);
  const verb = plan.permanent ? "Delete permanently" : "Move to Trash";

  // Everything selected is protected: show the protection alert instead of a delete.
  if (step.kind === "review" && plan.allowedCount === 0) {
    return (
      <Modal
        key="protected"
        title="Protected — not deleted"
        tone="danger"
        onClose={cancel}
        footer={
          <Button data-autofocus onClick={cancel}>
            OK
          </Button>
        }
      >
        <p className="mb-3">
          {blocked.length === 1 ? "This item is protected:" : "These items are protected:"}
        </p>
        <BlockedList items={blocked} />
      </Modal>
    );
  }

  if (step.kind === "review") {
    return (
      <Modal
        key="review"
        title="Review before deleting"
        onClose={cancel}
        footer={
          <>
            <Button data-autofocus onClick={cancel}>
              Cancel
            </Button>
            <Button
              variant="primary"
              onClick={() => {
                setTyped("");
                setStep({ kind: "confirm", plan });
              }}
            >
              Continue
            </Button>
          </>
        }
      >
        {plan.dryRun && <DryRunNote />}
        <p className="mb-2 font-medium">
          {formatCount(allowed.length)} {allowed.length === 1 ? "item" : "items"} ·{" "}
          {formatBytes(plan.totalSize)}
        </p>
        <ul
          className="mb-3 max-h-64 overflow-auto rounded-md border border-border"
          aria-label="Items to delete"
        >
          {allowed.map((item) => (
            <li key={item.path} className="border-b border-border px-3 py-1.5 last:border-b-0">
              <Explainable path={item.path} name={item.name} size={item.size}>
                <div className="min-w-0 flex-1">
                  <span className="block truncate font-medium">{item.name}</span>
                  <span
                    className="selectable block truncate text-[11px] text-muted"
                    title={item.path}
                  >
                    {item.path}
                  </span>
                </div>
                <span className="shrink-0 tabular-nums">{formatBytes(item.size)}</span>
              </Explainable>
            </li>
          ))}
        </ul>
        {blocked.length > 0 && (
          <div className="mb-3">
            <p className="mb-1 font-medium text-keep">
              {formatCount(blocked.length)} protected {blocked.length === 1 ? "item" : "items"} will
              be kept:
            </p>
            <BlockedList items={blocked} />
          </div>
        )}
        <label className="flex items-center gap-2">
          <input
            type="checkbox"
            checked={permanent}
            onChange={(e) => {
              setStep({ kind: "loading" });
              setPermanent(e.target.checked);
            }}
          />
          Delete permanently instead of moving to the Trash (cannot be undone)
        </label>
      </Modal>
    );
  }

  // Confirm (modal 2) and running share one dialog.
  const running = step.kind === "running";
  const typedOk = !plan.requiresTypedConfirmation || typed === CONFIRM_WORD;
  return (
    <Modal
      key="confirm"
      title={plan.permanent ? "Delete permanently?" : "Move to Trash?"}
      tone="danger"
      onClose={running ? () => undefined : cancel}
      footer={
        <>
          <Button data-autofocus onClick={cancel} disabled={running}>
            Cancel
          </Button>
          <Button
            variant="destructive"
            disabled={!typedOk || running}
            onClick={() => {
              setStep({ kind: "running", plan });
              ipc
                .executeDelete(plan.id, plan.requiresTypedConfirmation ? typed : null)
                .then((result) => {
                  setStep({ kind: "done", result });
                })
                .catch((err: unknown) => {
                  setStep({ kind: "error", message: toIpcError(err).message });
                });
            }}
          >
            {running ? "Working…" : verb}
          </Button>
        </>
      }
    >
      {plan.dryRun && <DryRunNote />}
      <p className="font-medium">
        {verb} {formatCount(plan.allowedCount)} {plan.allowedCount === 1 ? "item" : "items"} (
        {formatBytes(plan.totalSize)})?
      </p>
      <p className="mt-1 text-muted">
        {plan.permanent
          ? "They will be removed immediately and cannot be put back."
          : "You can put them back from History or the Trash for 30 days."}
      </p>
      {plan.requiresTypedConfirmation && (
        <label className="mt-4 block">
          <span className="mb-1 block">
            Type <strong>{CONFIRM_WORD}</strong> to confirm
            {plan.permanent ? "" : " (large selection)"}:
          </span>
          <input
            aria-label={`Type ${CONFIRM_WORD} to confirm`}
            className="selectable h-8 w-48 rounded-md border border-border bg-surface px-2 font-mono"
            value={typed}
            autoComplete="off"
            spellCheck={false}
            disabled={running}
            onChange={(e) => {
              setTyped(e.target.value);
            }}
            onKeyDown={(e) => {
              // Enter must never confirm a destructive action.
              if (e.key === "Enter") e.preventDefault();
            }}
          />
        </label>
      )}
    </Modal>
  );
}

function DryRunNote() {
  return (
    <p role="note" className="mb-3 rounded-md border border-review/50 px-3 py-1.5 text-review">
      Test build: deletes are simulated. Nothing will be removed.
    </p>
  );
}

/**
 * A row with an "Explain" toggle: what the item is, what deleting it risks, what could break.
 * Fetched once on first open.
 */
function Explainable({
  path,
  name,
  size,
  children,
}: {
  path: string;
  name: string;
  size: number | null;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const [state, setState] = useState<ExplainState | null>(null);
  return (
    <>
      <div className="flex items-center gap-3">
        {children}
        <button
          type="button"
          className="shrink-0 rounded px-2 py-0.5 text-[12px] text-muted hover:bg-border hover:text-text"
          aria-expanded={open}
          aria-label={`${open ? "Hide explanation for" : "Explain"} ${name}`}
          onClick={() => {
            const next = !open;
            setOpen(next);
            if (next && state === null) {
              setState({ status: "loading" });
              ipc
                .explainItem(path, size)
                .then((data) => {
                  setState({ status: "done", data });
                })
                .catch((err: unknown) => {
                  setState({ status: "error", message: toIpcError(err).message });
                });
            }
          }}
        >
          {open ? "Hide" : "Explain"}
        </button>
      </div>
      {open && state && (
        <div className="mt-1.5 mb-1">
          <ExplanationPanel state={state} />
        </div>
      )}
    </>
  );
}

function BlockedList({ items }: { items: DeletePlan["items"] }) {
  return (
    <ul className="space-y-2" aria-label="Protected items">
      {items.map((item) => (
        <li key={item.path} className="rounded-md border border-keep/40 px-3 py-2">
          <Explainable path={item.path} name={item.name} size={null}>
            <div className="min-w-0 flex-1">
              <span className="selectable block truncate font-medium" title={item.path}>
                {item.path}
              </span>
              <span className="block text-[12px]">{item.blocked?.reason}</span>
            </div>
          </Explainable>
        </li>
      ))}
    </ul>
  );
}

function ResultModal({ result, onClose }: { result: DeleteResult; onClose: () => void }) {
  const done = result.results.filter((r) => r.outcome === "trashed" || r.outcome === "deleted");
  const simulated = result.results.filter((r) => r.outcome === "simulated");
  const problems = result.results.filter((r) => r.outcome === "skipped" || r.outcome === "failed");
  return (
    <Modal
      key="done"
      title="Done"
      onClose={onClose}
      footer={
        <Button data-autofocus variant="primary" onClick={onClose}>
          Close
        </Button>
      }
    >
      {simulated.length > 0 && (
        <p className="mb-2">
          Simulated {formatCount(simulated.length)} {simulated.length === 1 ? "item" : "items"}{" "}
          (test build). Nothing was removed.
        </p>
      )}
      {done.length > 0 && (
        <p className="mb-2 font-medium">
          Freed {formatBytes(result.freed)} · {formatCount(done.length)}{" "}
          {done.length === 1 ? "item" : "items"}
          {done.some((r) => r.outcome === "trashed") && " moved to the Trash (undo in History)"}
        </p>
      )}
      {problems.length > 0 && (
        <div>
          <p className="mb-1 font-medium text-review">Not removed:</p>
          <ul className="space-y-1" aria-label="Not removed">
            {problems.map((r) => (
              <li key={r.path} className="text-[12px]">
                <span className="selectable block truncate font-medium">{r.path}</span>
                {r.message}
              </li>
            ))}
          </ul>
        </div>
      )}
    </Modal>
  );
}
