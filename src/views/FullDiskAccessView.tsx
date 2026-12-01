import { useState } from "react";
import { Button } from "../components/Button";
import { ipc, toIpcError, type AccessStatus } from "../lib/ipc";

interface Props {
  status: AccessStatus;
  /** Re-check access; resolves with the new status. */
  onRecheck: () => Promise<AccessStatus>;
}

const STEPS = [
  "Click “Open System Settings”.",
  "Turn on TuezClean in the Full Disk Access list (add it with + if missing).",
  "Come back here. TuezClean checks again automatically.",
];

/**
 * First-run screen. TuezClean cannot see sizes of protected folders (Mail, Safari,
 * other apps' data) without Full Disk Access, so the rest of the app waits for it.
 */
export function FullDiskAccessView({ status, onRecheck }: Props) {
  const [error, setError] = useState<string | null>(null);
  const [checking, setChecking] = useState(false);
  const [checkedOnce, setCheckedOnce] = useState(false);

  async function openSettings() {
    setError(null);
    try {
      await ipc.openFullDiskAccessSettings();
    } catch (err) {
      setError(toIpcError(err).message);
    }
  }

  async function recheck() {
    setError(null);
    setChecking(true);
    try {
      await onRecheck();
      setCheckedOnce(true);
    } catch (err) {
      setError(toIpcError(err).message);
    } finally {
      setChecking(false);
    }
  }

  async function relaunch() {
    setError(null);
    try {
      await ipc.relaunchApp();
    } catch (err) {
      setError(toIpcError(err).message);
    }
  }

  return (
    <main className="flex h-full items-center justify-center p-8">
      <section className="w-full max-w-md rounded-xl border border-border bg-surface p-6 shadow-sm">
        <h1 className="text-lg font-semibold">Allow Full Disk Access</h1>
        <p className="mt-2 text-muted">
          TuezClean needs Full Disk Access to measure every folder on your Mac, including hidden
          ones. It only reads file sizes and dates. Nothing is deleted or changed without your click
          and confirmation.
        </p>

        <ol className="mt-4 list-decimal space-y-1 pl-5">
          {STEPS.map((step) => (
            <li key={step}>{step}</li>
          ))}
        </ol>

        {status === "unknown" && (
          <p role="status" className="mt-4 text-review">
            TuezClean could not confirm access on this Mac. Grant it anyway, then check again.
          </p>
        )}

        {checkedOnce && status !== "granted" && (
          <p role="status" className="mt-4 text-muted">
            Still not allowed. If you already turned it on, quit and reopen TuezClean so macOS
            applies the change.
          </p>
        )}

        {error !== null && (
          <p role="alert" className="mt-4 text-keep">
            {error}
          </p>
        )}

        <div className="mt-6 flex flex-wrap gap-2">
          <Button variant="primary" onClick={() => void openSettings()}>
            Open System Settings
          </Button>
          <Button onClick={() => void recheck()} disabled={checking}>
            {checking ? "Checking…" : "Check again"}
          </Button>
          {checkedOnce && status !== "granted" && (
            <Button onClick={() => void relaunch()}>Quit &amp; Reopen</Button>
          )}
        </div>
      </section>
    </main>
  );
}
