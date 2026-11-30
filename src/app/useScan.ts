import { useCallback, useEffect, useState } from "react";
import { ipc, toIpcError, type ScanFinished, type ScanProgress } from "../lib/ipc";

export interface ScanController {
  running: boolean;
  progress: ScanProgress | null;
  /** Result of the most recent scan started in this session, if any. */
  lastResult: ScanFinished | null;
  error: string | null;
  start: () => Promise<void>;
  cancel: () => Promise<void>;
}

/**
 * Scan lifecycle driven by backend events. Picks up a scan already running
 * (e.g. window reopened mid-scan). `onCompleted` fires after a successful scan.
 */
export function useScan(onCompleted: () => void): ScanController {
  const [running, setRunning] = useState(false);
  const [progress, setProgress] = useState<ScanProgress | null>(null);
  const [lastResult, setLastResult] = useState<ScanFinished | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    const unlisteners: (() => void)[] = [];

    void ipc
      .getScanState()
      .then((state) => {
        if (!active) return;
        setRunning(state.running);
        setProgress(state.progress);
      })
      .catch(() => undefined);

    void ipc
      .onScanProgress((p) => {
        if (!active) return;
        setRunning(true);
        setProgress(p);
      })
      .then((un) => {
        if (active) unlisteners.push(un);
        else un();
      });

    void ipc
      .onScanFinished((finished) => {
        if (!active) return;
        setRunning(false);
        setProgress(null);
        setLastResult(finished);
        if (finished.status === "completed") onCompleted();
      })
      .then((un) => {
        if (active) unlisteners.push(un);
        else un();
      });

    return () => {
      active = false;
      for (const un of unlisteners) un();
    };
  }, [onCompleted]);

  const start = useCallback(async () => {
    setError(null);
    setLastResult(null);
    try {
      await ipc.startScan();
      setRunning(true);
    } catch (err) {
      setError(toIpcError(err).message);
    }
  }, []);

  const cancel = useCallback(async () => {
    try {
      await ipc.cancelScan();
    } catch (err) {
      setError(toIpcError(err).message);
    }
  }, []);

  return { running, progress, lastResult, error, start, cancel };
}
