import { useCallback, useEffect, useState } from "react";
import { ipc, type AccessStatus } from "../lib/ipc";

export type AccessState = { phase: "loading" } | { phase: "ready"; status: AccessStatus };

/**
 * Tracks Full Disk Access. Re-checks whenever the window regains focus
 * (the user just came back from System Settings) — event driven, no polling.
 */
export function useFullDiskAccess() {
  const [state, setState] = useState<AccessState>({ phase: "loading" });

  const recheck = useCallback(async (): Promise<AccessStatus> => {
    const status = await ipc.getFullDiskAccessStatus();
    setState({ phase: "ready", status });
    return status;
  }, []);

  useEffect(() => {
    let active = true;
    const check = () => {
      ipc
        .getFullDiskAccessStatus()
        .then((status) => {
          if (active) setState({ phase: "ready", status });
        })
        .catch(() => {
          if (active) setState({ phase: "ready", status: "unknown" });
        });
    };
    check();
    window.addEventListener("focus", check);
    return () => {
      active = false;
      window.removeEventListener("focus", check);
    };
  }, []);

  return { state, recheck };
}
