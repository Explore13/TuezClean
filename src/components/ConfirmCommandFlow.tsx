import { useState } from "react";
import { formatBytes } from "../lib/format";
import { toIpcError, type ToolRun } from "../lib/ipc";
import { Button } from "./Button";
import { Modal } from "./Modal";

interface Props {
  title: string;
  description: string;
  /** Exact command shown before it runs. */
  command: string;
  run: () => Promise<ToolRun>;
  /** `ran` is true when the command was executed (or simulated). */
  onClose: (ran: boolean) => void;
}

type Step =
  | { kind: "confirm" }
  | { kind: "running" }
  | { kind: "done"; result: ToolRun }
  | { kind: "error"; message: string };

/** Show the exact command, confirm (Cancel focused), run, then show the result and output. */
export function ConfirmCommandFlow({ title, description, command, run, onClose }: Props) {
  const [step, setStep] = useState<Step>({ kind: "confirm" });

  if (step.kind === "done" || step.kind === "error") {
    const result = step.kind === "done" ? step.result : null;
    const ok = result?.success ?? false;
    return (
      <Modal
        key="result"
        title={ok ? "Done" : "The command did not finish cleanly"}
        tone={ok ? "default" : "danger"}
        onClose={() => {
          onClose(result !== null);
        }}
        footer={
          <Button
            data-autofocus
            variant="primary"
            onClick={() => {
              onClose(result !== null);
            }}
          >
            Close
          </Button>
        }
      >
        {step.kind === "error" && <p role="alert">{step.message}</p>}
        {result && (
          <>
            {result.simulated ? (
              <p className="mb-2">Test build: the command was not run.</p>
            ) : result.freed !== null ? (
              <p className="mb-2 font-medium">Freed {formatBytes(result.freed)}.</p>
            ) : null}
            {result.output !== "" && (
              <pre
                aria-label="Command output"
                className="selectable max-h-56 overflow-auto rounded-md border border-border bg-bg p-2 font-mono text-[11px] whitespace-pre-wrap"
              >
                {result.output}
              </pre>
            )}
          </>
        )}
      </Modal>
    );
  }

  const running = step.kind === "running";
  return (
    <Modal
      key="confirm"
      title={`${title}?`}
      tone="danger"
      onClose={
        running
          ? () => undefined
          : () => {
              onClose(false);
            }
      }
      footer={
        <>
          <Button
            data-autofocus
            disabled={running}
            onClick={() => {
              onClose(false);
            }}
          >
            Cancel
          </Button>
          <Button
            variant="destructive"
            disabled={running}
            onClick={() => {
              setStep({ kind: "running" });
              run()
                .then((result) => {
                  setStep({ kind: "done", result });
                })
                .catch((err: unknown) => {
                  setStep({ kind: "error", message: toIpcError(err).message });
                });
            }}
          >
            {running ? "Running…" : "Run"}
          </Button>
        </>
      }
    >
      <p className="mb-3">{description}</p>
      <p className="mb-1 text-[12px] text-muted">DiskPilot will run exactly this command:</p>
      <code
        aria-label="Command"
        className="selectable block rounded-md border border-border bg-bg p-2 font-mono text-[12px] break-all"
      >
        {command}
      </code>
    </Modal>
  );
}
