import { useCallback, useEffect, useState } from "react";
import { Button } from "../components/Button";
import { ConfirmCommandFlow } from "../components/ConfirmCommandFlow";
import { ConfirmDeleteFlow } from "../components/ConfirmDeleteFlow";
import { ExplainButton, useExplain } from "../components/ExplainDialog";
import { formatBytes } from "../lib/format";
import { ipc, toIpcError, type DevCleanup, type ToolRun } from "../lib/ipc";

type Pending =
  | {
      kind: "command";
      title: string;
      description: string;
      command: string;
      run: () => Promise<ToolRun>;
    }
  | { kind: "paths"; paths: string[] };

/** Developer caches: tool commands (npm, pnpm, Docker…), developer folders, and Ollama models. */
export function DevToolsPanel() {
  const [data, setData] = useState<DevCleanup | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState<Pending | null>(null);
  const explainer = useExplain();

  const load = useCallback(
    () =>
      ipc
        .getDevCleanup()
        .then((d) => {
          setData(d);
          setError(null);
        })
        .catch((err: unknown) => {
          setError(toIpcError(err).message);
        }),
    [],
  );

  useEffect(() => {
    void load();
  }, [load]);

  const refresh = () => {
    setLoading(true);
    void load().finally(() => {
      setLoading(false);
    });
  };

  const close = (changed: boolean) => {
    setPending(null);
    if (changed) refresh();
  };

  return (
    <div className="max-w-3xl space-y-4">
      <div className="flex items-center gap-2">
        <p className="text-muted">
          Caches from developer tools. Commands are the tools’ own cleanup commands; folders go to
          the Trash.
        </p>
        <Button className="ml-auto shrink-0" onClick={refresh} disabled={loading || data === null}>
          {loading ? "Measuring…" : "Refresh"}
        </Button>
      </div>
      {error !== null && (
        <p role="alert" className="text-keep">
          {error}
        </p>
      )}
      {data === null ? (
        <p className="text-muted" role="status">
          Checking installed tools and measuring caches…
        </p>
      ) : (
        <>
          <section aria-label="Tool caches" className="space-y-2">
            <h2 className="font-semibold">Tool caches</h2>
            {data.tools.map((t) => (
              <div
                key={t.id}
                className="flex items-start gap-3 rounded-lg border border-border bg-surface p-3"
              >
                <div className="min-w-0 flex-1">
                  <div className="flex items-baseline gap-2">
                    <span className="font-medium">{t.title}</span>
                    {t.size !== null && <span className="text-muted">{formatBytes(t.size)}</span>}
                  </div>
                  <p className="text-[12px] text-muted">{t.description}</p>
                  {!t.available && <p className="text-[12px] text-review">{t.unavailableReason}</p>}
                </div>
                <Button
                  disabled={!t.available}
                  onClick={() => {
                    setPending({
                      kind: "command",
                      title: `Clean ${t.title}`,
                      description: t.description,
                      command: t.command,
                      run: () => ipc.runToolCleaner(t.id),
                    });
                  }}
                >
                  Clean…
                </Button>
              </div>
            ))}
          </section>

          <section aria-label="Developer folders" className="space-y-2">
            <h2 className="font-semibold">Developer folders</h2>
            {data.paths.length === 0 ? (
              <p className="text-muted">None found.</p>
            ) : (
              data.paths.map((d) => (
                <div
                  key={d.path}
                  className="flex items-start gap-3 rounded-lg border border-border bg-surface p-3"
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex items-baseline gap-2">
                      <span className="font-medium">{d.title}</span>
                      <span className="text-muted">{formatBytes(d.size)}</span>
                    </div>
                    <span
                      className="selectable block truncate text-[11px] text-muted"
                      title={d.path}
                    >
                      {d.path}
                    </span>
                    <p className="text-[12px] text-muted">{d.note}</p>
                  </div>
                  <ExplainButton
                    name={d.title}
                    onClick={() => {
                      explainer.open({ path: d.path, name: d.title, size: d.size });
                    }}
                  />
                  <Button
                    onClick={() => {
                      setPending({ kind: "paths", paths: [d.path] });
                    }}
                  >
                    Move to Trash…
                  </Button>
                </div>
              ))
            )}
          </section>

          <section aria-label="Ollama models" className="space-y-2">
            <h2 className="font-semibold">Ollama models</h2>
            {!data.ollama.available ? (
              <p className="text-muted">{data.ollama.unavailableReason}</p>
            ) : data.ollama.models.length === 0 ? (
              <p className="text-muted">No models installed.</p>
            ) : (
              data.ollama.models.map((m) => (
                <div
                  key={m.name}
                  className="flex items-center gap-3 rounded-lg border border-border bg-surface px-3 py-2"
                >
                  <span className="min-w-0 flex-1 truncate font-medium">{m.name}</span>
                  <span className="text-muted">{m.sizeText}</span>
                  <span className="w-28 text-[12px] text-muted">{m.modified}</span>
                  <Button
                    onClick={() => {
                      setPending({
                        kind: "command",
                        title: `Remove model ${m.name}`,
                        description:
                          "The model is deleted. You can download it again with ollama pull.",
                        command: `ollama rm ${m.name}`,
                        run: () => ipc.removeOllamaModel(m.name),
                      });
                    }}
                  >
                    Remove…
                  </Button>
                </div>
              ))
            )}
          </section>
        </>
      )}

      {explainer.dialog}
      {pending?.kind === "command" && (
        <ConfirmCommandFlow
          title={pending.title}
          description={pending.description}
          command={pending.command}
          run={pending.run}
          onClose={close}
        />
      )}
      {pending?.kind === "paths" && (
        <ConfirmDeleteFlow
          paths={pending.paths}
          onClose={(result) => {
            close(result !== null);
          }}
        />
      )}
    </div>
  );
}
