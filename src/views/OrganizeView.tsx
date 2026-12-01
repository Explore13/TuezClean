import { useCallback, useEffect, useMemo, useState } from "react";
import { Button } from "../components/Button";
import { ConfirmDeleteFlow } from "../components/ConfirmDeleteFlow";
import { ExplainButton, useExplain, type ExplainTarget } from "../components/ExplainDialog";
import { Modal } from "../components/Modal";
import { VirtualRows } from "../components/VirtualRows";
import { formatBytes, formatCount } from "../lib/format";
import { ipc, toIpcError, type MoveResult, type OrganizePlan, type ProposedMove } from "../lib/ipc";

const ROW = 40;

type Pending =
  | { kind: "moves"; label: string; moves: ProposedMove[] }
  | { kind: "results"; results: MoveResult[] }
  | { kind: "trash"; paths: string[] };

/** Tidy-up suggestions: previewed first, applied only after confirmation, undoable in History. */
export function OrganizeView() {
  const [plan, setPlan] = useState<OrganizePlan | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [pending, setPending] = useState<Pending | null>(null);
  const [running, setRunning] = useState(false);
  const explainer = useExplain();

  const load = useCallback(
    () =>
      ipc
        .getOrganizePlan()
        .then((p) => {
          setPlan(p);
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

  const toggle = (keys: string[], on: boolean) => {
    setSelected((s) => {
      const next = new Set(s);
      for (const k of keys) {
        if (on) next.add(k);
        else next.delete(k);
      }
      return next;
    });
  };

  const reveal = (path: string) => {
    ipc.revealPath(path).catch((err: unknown) => {
      setError(toIpcError(err).message);
    });
  };

  if (plan === null) {
    return (
      <main className="mx-auto max-w-3xl p-4">
        <h1 className="mb-2 text-lg font-semibold">Organize</h1>
        {error !== null ? (
          <p role="alert" className="text-keep">
            {error}
          </p>
        ) : (
          <p role="status" className="text-muted">
            Looking for things to tidy…
          </p>
        )}
      </main>
    );
  }

  const nothing =
    plan.tidy.length === 0 &&
    plan.emptyFolders.length === 0 &&
    plan.outsideProjects.length === 0 &&
    plan.nested.length === 0;

  return (
    <main className="h-full overflow-auto p-4">
      <div className="mx-auto max-w-3xl">
        <h1 className="mb-1 text-lg font-semibold">Organize</h1>
        <p className="mb-3 text-muted">
          Suggestions only. Nothing changes until you confirm, and every move can be put back from
          History.
        </p>
        {error !== null && (
          <p role="alert" className="mb-3 text-keep">
            {error}
          </p>
        )}
        {nothing && <p className="text-muted">Everything looks tidy.</p>}

        <div className="space-y-4">
          {plan.tidy.map((group) => (
            <TidyCard
              key={group.root}
              label={group.label}
              moves={group.moves}
              selected={selected}
              toggle={toggle}
              onExplain={explainer.open}
              onApply={(moves) => {
                setPending({ kind: "moves", label: group.label, moves });
              }}
            />
          ))}

          {plan.emptyFolders.length > 0 && (
            <section
              aria-label="Empty folders"
              className="rounded-lg border border-border bg-surface"
            >
              <div className="flex items-center gap-2 border-b border-border px-3 py-2">
                <h2 className="font-semibold">
                  Empty folders ({formatCount(plan.emptyFolders.length)})
                </h2>
                <Button
                  className="ml-auto"
                  disabled={!plan.emptyFolders.some((p) => selected.has(p))}
                  onClick={() => {
                    setPending({
                      kind: "trash",
                      paths: plan.emptyFolders.filter((p) => selected.has(p)),
                    });
                  }}
                >
                  Move to Trash…
                </Button>
              </div>
              <VirtualRows
                label="Empty folder list"
                items={plan.emptyFolders}
                rowHeight={ROW}
                height={280}
                getKey={(p) => p}
                renderRow={(p) => (
                  <label className="flex h-full items-center gap-3 border-b border-border px-3">
                    <input
                      type="checkbox"
                      aria-label={`Select ${p}`}
                      checked={selected.has(p)}
                      onChange={(e) => {
                        toggle([p], e.target.checked);
                      }}
                    />
                    <span className="selectable min-w-0 flex-1 truncate" title={p}>
                      {p}
                    </span>
                    <ExplainButton
                      name={p.split("/").pop() ?? p}
                      onClick={() => {
                        explainer.open({ path: p, name: p.split("/").pop() ?? p, size: null });
                      }}
                    />
                  </label>
                )}
              />
            </section>
          )}

          {plan.outsideProjects.length > 0 && (
            <InfoList
              title="Code projects outside Workspace"
              note="TuezClean never moves code projects. Move them yourself if you want them in ~/Workspace."
              items={plan.outsideProjects.map((p) => ({ path: p, detail: "" }))}
              onReveal={reveal}
              onExplain={explainer.open}
            />
          )}

          {plan.nested.length > 0 && (
            <InfoList
              title="Deeply nested folders"
              note="Folders that only contain one more folder, several levels deep. Flattening them makes files easier to find."
              items={plan.nested.map((n) => ({ path: n.path, detail: `${n.depth} levels` }))}
              onReveal={reveal}
              onExplain={explainer.open}
            />
          )}
        </div>

        {explainer.dialog}
        {pending?.kind === "moves" && (
          <Modal
            key="confirm-moves"
            title={`Move ${formatCount(pending.moves.length)} ${pending.moves.length === 1 ? "file" : "files"}?`}
            onClose={() => {
              if (!running) setPending(null);
            }}
            footer={
              <>
                <Button
                  data-autofocus
                  disabled={running}
                  onClick={() => {
                    setPending(null);
                  }}
                >
                  Cancel
                </Button>
                <Button
                  variant="primary"
                  disabled={running}
                  onClick={() => {
                    setRunning(true);
                    ipc
                      .applyMoves(pending.moves.map((m) => ({ from: m.from, to: m.to })))
                      .then((results) => {
                        setPending({ kind: "results", results });
                        setSelected(new Set());
                        return load();
                      })
                      .catch((err: unknown) => {
                        setPending(null);
                        setError(toIpcError(err).message);
                      })
                      .finally(() => {
                        setRunning(false);
                      });
                  }}
                >
                  {running ? "Moving…" : "Move"}
                </Button>
              </>
            }
          >
            <p>
              They go into type folders inside {pending.label}. Nothing is deleted or overwritten,
              and you can put them back from History.
            </p>
          </Modal>
        )}
        {pending?.kind === "results" && (
          <ResultsModal
            results={pending.results}
            onClose={() => {
              setPending(null);
            }}
          />
        )}
        {pending?.kind === "trash" && (
          <ConfirmDeleteFlow
            paths={pending.paths}
            onClose={(result) => {
              setPending(null);
              if (result) {
                setSelected(new Set());
                void load();
              }
            }}
          />
        )}
      </div>
    </main>
  );
}

function TidyCard({
  label,
  moves,
  selected,
  toggle,
  onApply,
  onExplain,
}: {
  label: string;
  moves: ProposedMove[];
  selected: Set<string>;
  toggle: (keys: string[], on: boolean) => void;
  onApply: (moves: ProposedMove[]) => void;
  onExplain: (target: ExplainTarget) => void;
}) {
  const chosen = useMemo(() => moves.filter((m) => selected.has(m.from)), [moves, selected]);
  const all = chosen.length === moves.length;
  const byFolder = useMemo(() => {
    const counts = new Map<string, number>();
    for (const m of moves) counts.set(m.folder, (counts.get(m.folder) ?? 0) + 1);
    return [...counts].map(([f, n]) => `${f} (${formatCount(n)})`).join(" · ");
  }, [moves]);
  return (
    <section aria-label={`Tidy ${label}`} className="rounded-lg border border-border bg-surface">
      <div className="flex items-center gap-2 border-b border-border px-3 py-2">
        <input
          type="checkbox"
          aria-label={`Select all in ${label}`}
          checked={all}
          onChange={(e) => {
            toggle(
              moves.map((m) => m.from),
              e.target.checked,
            );
          }}
        />
        <div className="min-w-0 flex-1">
          <h2 className="font-semibold">
            Tidy {label} ({formatCount(moves.length)} loose files)
          </h2>
          <p className="truncate text-[12px] text-muted">Into: {byFolder}</p>
        </div>
        <Button
          variant="primary"
          disabled={chosen.length === 0}
          onClick={() => {
            onApply(chosen);
          }}
        >
          Move selected…
        </Button>
      </div>
      <VirtualRows
        label={`${label} moves`}
        items={moves}
        rowHeight={ROW}
        height={280}
        getKey={(m) => m.from}
        renderRow={(m) => (
          <label className="flex h-full items-center gap-3 border-b border-border px-3">
            <input
              type="checkbox"
              aria-label={`Select ${m.name}`}
              checked={selected.has(m.from)}
              onChange={(e) => {
                toggle([m.from], e.target.checked);
              }}
            />
            <span className="min-w-0 flex-1 truncate" title={m.from}>
              {m.name}
            </span>
            <span className="shrink-0 text-[12px] text-muted" title={m.to}>
              → {m.folder}/
            </span>
            <span className="w-20 shrink-0 text-right tabular-nums">{formatBytes(m.size)}</span>
            <ExplainButton
              name={m.name}
              onClick={() => {
                onExplain({ path: m.from, name: m.name, size: m.size });
              }}
            />
          </label>
        )}
      />
    </section>
  );
}

function InfoList({
  title,
  note,
  items,
  onReveal,
  onExplain,
}: {
  title: string;
  note: string;
  items: { path: string; detail: string }[];
  onReveal: (path: string) => void;
  onExplain: (target: ExplainTarget) => void;
}) {
  return (
    <section aria-label={title} className="rounded-lg border border-border bg-surface p-3">
      <h2 className="font-semibold">{title}</h2>
      <p className="mb-2 text-[12px] text-muted">{note}</p>
      <ul className="space-y-1">
        {items.slice(0, 200).map((i) => (
          <li key={i.path} className="flex items-center gap-2">
            <span className="selectable min-w-0 flex-1 truncate" title={i.path}>
              {i.path}
            </span>
            {i.detail !== "" && <span className="text-[12px] text-muted">{i.detail}</span>}
            <ExplainButton
              name={i.path.split("/").pop() ?? i.path}
              onClick={() => {
                onExplain({ path: i.path, name: i.path.split("/").pop() ?? i.path, size: null });
              }}
            />
            <button
              type="button"
              className="rounded px-2 py-0.5 text-[12px] text-muted hover:bg-border hover:text-text"
              aria-label={`Reveal ${i.path}`}
              onClick={() => {
                onReveal(i.path);
              }}
            >
              Reveal
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

function ResultsModal({ results, onClose }: { results: MoveResult[]; onClose: () => void }) {
  const moved = results.filter((r) => r.outcome === "moved").length;
  const simulated = results.filter((r) => r.outcome === "simulated").length;
  const problems = results.filter((r) => r.outcome === "skipped" || r.outcome === "failed");
  return (
    <Modal
      key="move-results"
      title="Done"
      onClose={onClose}
      footer={
        <Button data-autofocus variant="primary" onClick={onClose}>
          Close
        </Button>
      }
    >
      {moved > 0 && (
        <p className="mb-2 font-medium">
          Moved {formatCount(moved)} {moved === 1 ? "file" : "files"}. Put them back from History if
          needed.
        </p>
      )}
      {simulated > 0 && (
        <p className="mb-2">
          Test build: {formatCount(simulated)} moves simulated. Nothing changed.
        </p>
      )}
      {problems.length > 0 && (
        <ul aria-label="Not moved" className="space-y-1">
          {problems.map((r) => (
            <li key={r.from} className="text-[12px]">
              <span className="selectable block truncate font-medium">{r.from}</span>
              {r.message}
            </li>
          ))}
        </ul>
      )}
    </Modal>
  );
}
