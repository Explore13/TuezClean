import { useCallback, useEffect, useState } from "react";
import { VirtualRows } from "../components/VirtualRows";
import { formatBytes, formatDate } from "../lib/format";
import { ipc, toIpcError, type HistoryEntry } from "../lib/ipc";

const METHOD_LABEL: Record<HistoryEntry["method"], string> = {
  trash: "Moved to Trash",
  permanent: "Deleted permanently",
  command: "Cleaned with tool",
  move: "Moved by Organize",
};

/** Everything TuezClean removed in the last 30 days, with undo for Trash moves. */
export function HistoryView() {
  const [entries, setEntries] = useState<HistoryEntry[] | null>(null);
  const [message, setMessage] = useState<{ text: string; error: boolean } | null>(null);

  const load = useCallback(
    () =>
      ipc
        .getHistory()
        .then(setEntries)
        .catch((err: unknown) => {
          setMessage({ text: toIpcError(err).message, error: true });
        }),
    [],
  );

  useEffect(() => {
    void load();
  }, [load]);

  const undo = (entry: HistoryEntry) => {
    ipc
      .undoAction(entry.id)
      .then(() => {
        setMessage({ text: `Put back ${entry.originalPath}`, error: false });
        return load();
      })
      .catch((err: unknown) => {
        setMessage({ text: toIpcError(err).message, error: true });
      });
  };

  return (
    <main className="flex h-full min-h-0 flex-col">
      <div className="p-3 pb-2">
        <h1 className="text-lg font-semibold">History</h1>
        <p className="text-muted">
          Everything removed in the last 30 days. Items moved to the Trash can be put back.
        </p>
      </div>
      {message && (
        <p
          role={message.error ? "alert" : "status"}
          className={`mx-3 mb-2 ${message.error ? "text-keep" : "text-safe"}`}
        >
          {message.text}
        </p>
      )}
      <div className="min-h-0 flex-1 border-t border-border bg-surface">
        {entries === null ? (
          <p className="p-4 text-muted">Loading…</p>
        ) : entries.length === 0 ? (
          <p className="p-4 text-muted">Nothing removed yet.</p>
        ) : (
          <VirtualRows
            label="Removed items"
            items={entries}
            rowHeight={48}
            height="fill"
            getKey={(e) => String(e.id)}
            renderRow={(e) => (
              <div className="flex h-full items-center gap-3 border-b border-border px-3">
                <div className="min-w-0 flex-1">
                  <span className="selectable block truncate font-medium" title={e.originalPath}>
                    {e.originalPath}
                  </span>
                  <span className="block text-[11px] text-muted">
                    {METHOD_LABEL[e.method]} · {formatDate(e.time)}
                    {e.undone && " · put back"}
                    {e.detail !== null && ` · ${e.detail}`}
                  </span>
                </div>
                <span className="w-20 shrink-0 text-right tabular-nums">{formatBytes(e.size)}</span>
                <span className="w-20 shrink-0 text-right">
                  {e.canUndo && (
                    <button
                      type="button"
                      className="rounded px-2 py-0.5 text-[12px] text-accent hover:bg-border"
                      aria-label={`Put back ${e.originalPath}`}
                      onClick={() => {
                        undo(e);
                      }}
                    >
                      Put back
                    </button>
                  )}
                </span>
              </div>
            )}
          />
        )}
      </div>
    </main>
  );
}
