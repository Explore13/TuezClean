import { useCallback, useEffect, useState } from "react";
import { ipc, toIpcError, type Settings } from "../lib/ipc";

/** Load settings once; `update` saves a change and applies the saved result. */
export function useSettings() {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    ipc
      .getSettings()
      .then((s) => {
        if (active) setSettings(s);
      })
      .catch((err: unknown) => {
        if (active) setError(toIpcError(err).message);
      });
    return () => {
      active = false;
    };
  }, []);

  const update = useCallback(
    async (change: (current: Settings) => Settings) => {
      if (settings === null) return;
      const next = change(settings);
      setSettings(next); // optimistic
      try {
        setSettings(await ipc.saveSettings(next));
        setError(null);
      } catch (err) {
        setSettings(settings); // roll back
        setError(toIpcError(err).message);
      }
    },
    [settings],
  );

  /** Use a version already saved by the core (e.g. snooze, login item). */
  const replace = useCallback((next: Settings) => {
    setSettings(next);
    setError(null);
  }, []);

  return { settings, update, replace, error };
}
