import { useCallback, useEffect, useMemo, useState } from "react";
import { Button } from "../components/Button";
import { ConfirmDeleteFlow } from "../components/ConfirmDeleteFlow";
import { ExplainButton, useExplain, type ExplainTarget } from "../components/ExplainDialog";
import { canSelect, selectAllButOldest } from "../lib/duplicateSelection";
import { formatBytes, formatCount, formatDate } from "../lib/format";
import {
  ipc,
  toIpcError,
  type Confidence,
  type DriveReport,
  type DuplicateFile,
  type DuplicatesReport,
} from "../lib/ipc";

type Tab = "drive" | "duplicates";
/** Groups/matches rendered at once; the rest are summarised (keeps the screen light). */
const MAX_SHOWN = 200;

const LOCATION: Record<DuplicateFile["location"], { label: string; className: string }> = {
  local: { label: "This Mac", className: "border-border text-muted" },
  google_drive: { label: "Google Drive", className: "border-accent text-accent" },
  icloud: { label: "iCloud", className: "border-accent text-accent" },
  other_cloud: { label: "Cloud folder", className: "border-accent text-accent" },
};

const CONFIDENCE: Record<Confidence, { label: string; detail: string }> = {
  exact: { label: "Identical", detail: "Same bytes as the copy in Drive." },
  likely: {
    label: "Likely",
    detail: "Same name and size. The Drive copy is online-only, so its contents were not compared.",
  },
  possible: { label: "Possible", detail: "Same size, different name. Check before removing." },
};

export function DuplicatesView() {
  const [tab, setTab] = useState<Tab>("drive");
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [deleting, setDeleting] = useState<string[] | null>(null);
  /** Bumped after a delete so the active tab reloads. */
  const [version, setVersion] = useState(0);
  const explainer = useExplain();

  const toggle = useCallback((paths: string[], on: boolean) => {
    setSelected((s) => {
      const next = new Set(s);
      for (const p of paths) {
        if (on) next.add(p);
        else next.delete(p);
      }
      return next;
    });
  }, []);

  return (
    <main className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-3 p-3 pb-2">
        <h1 className="text-lg font-semibold">Duplicates</h1>
        <div role="tablist" className="flex gap-1">
          {(
            [
              ["drive", "Also in Google Drive"],
              ["duplicates", "Duplicate files"],
            ] as const
          ).map(([key, label]) => (
            <button
              key={key}
              type="button"
              role="tab"
              aria-selected={tab === key}
              className={`rounded-md px-2.5 py-1 ${tab === key ? "bg-border font-medium" : "text-muted hover:text-text"}`}
              onClick={() => {
                setTab(key);
                setSelected(new Set());
              }}
            >
              {label}
            </button>
          ))}
        </div>
      </div>
      <div className="min-h-0 flex-1 overflow-auto px-3 pb-3">
        {tab === "drive" ? (
          <DrivePanel
            key={`d${version}`}
            selected={selected}
            toggle={toggle}
            explain={explainer.open}
          />
        ) : (
          <DuplicatePanel
            key={`p${version}`}
            selected={selected}
            toggle={toggle}
            explain={explainer.open}
          />
        )}
      </div>
      {selected.size > 0 && (
        <div
          role="region"
          aria-label="Selection"
          className="flex items-center gap-3 border-t border-border bg-surface px-4 py-2"
        >
          <span className="font-medium">Selected {formatCount(selected.size)}</span>
          <Button
            className="ml-auto"
            onClick={() => {
              setSelected(new Set());
            }}
          >
            Clear
          </Button>
          <Button
            variant="destructive"
            onClick={() => {
              setDeleting([...selected]);
            }}
          >
            Remove selected…
          </Button>
        </div>
      )}
      {explainer.dialog}
      {deleting && (
        <ConfirmDeleteFlow
          paths={deleting}
          onClose={(result) => {
            setDeleting(null);
            if (result) {
              setSelected(new Set());
              setVersion((v) => v + 1);
            }
          }}
        />
      )}
    </main>
  );
}

interface PanelProps {
  selected: Set<string>;
  toggle: (paths: string[], on: boolean) => void;
  explain: (target: ExplainTarget) => void;
}

/** Loads a cached report; `recheck` asks the core to compute it again. */
function useReport<T>(load: (refresh: boolean) => Promise<T | null>) {
  /** undefined = loading, null = no scan. */
  const [report, setReport] = useState<T | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  useEffect(() => {
    let stale = false;
    load(round > 0)
      .then((r) => {
        if (!stale) setReport(r);
      })
      .catch((err: unknown) => {
        if (!stale) setError(toIpcError(err).message);
      });
    return () => {
      stale = true;
    };
  }, [load, round]);
  const recheck = () => {
    setReport(undefined);
    setError(null);
    setRound((r) => r + 1);
  };
  return { report, error, recheck };
}

function CheckAgain({ onClick }: { onClick: () => void }) {
  return (
    <Button className="ml-auto shrink-0" onClick={onClick}>
      Check again
    </Button>
  );
}

function Status({
  error,
  loading,
  noScan,
}: {
  error: string | null;
  loading: string;
  noScan: boolean;
}) {
  if (error !== null)
    return (
      <p role="alert" className="text-keep">
        {error}
      </p>
    );
  if (noScan) return <p className="text-muted">Run a scan in Overview first.</p>;
  return (
    <p role="status" className="text-muted">
      {loading}
    </p>
  );
}

function DrivePanel({ selected, toggle, explain }: PanelProps) {
  const load = useCallback((refresh: boolean) => ipc.findDriveMatches(refresh), []);
  const { report, error, recheck } = useReport<DriveReport>(load);
  if (!report)
    return (
      <Status
        error={error}
        noScan={report === null}
        loading="Comparing your files with the Google Drive folder…"
      />
    );
  if (report.accounts.length === 0)
    return (
      <p className="text-muted">
        Google Drive for desktop is not set up on this Mac, so there is nothing to compare. (Signing
        in to Google directly may be added later.)
      </p>
    );
  return (
    <div className="space-y-4">
      <div className="flex items-start gap-3">
        <p className="text-muted">
          Compared with {formatCount(report.driveFiles)} files in your Drive folder. Only copies
          outside the Drive folder are listed — removing them does not touch Drive.
        </p>
        <CheckAgain onClick={recheck} />
      </div>
      <section aria-label="Already in Google Drive" className="space-y-1">
        <h2 className="font-semibold">
          On this Mac and in Drive ({formatCount(report.matches.length)})
        </h2>
        {report.matches.length === 0 && <p className="text-muted">No matches.</p>}
        {report.matches.slice(0, MAX_SHOWN).map((m) => (
          <label
            key={m.localPath}
            className="flex items-start gap-3 rounded-md border border-border bg-surface px-3 py-2"
          >
            <input
              type="checkbox"
              className="mt-1"
              aria-label={`Select ${m.localPath}`}
              checked={selected.has(m.localPath)}
              onChange={(e) => {
                toggle([m.localPath], e.target.checked);
              }}
            />
            <span className="min-w-0 flex-1">
              <span className="flex items-baseline gap-2">
                <span className="truncate font-medium">{m.localName}</span>
                <span
                  title={CONFIDENCE[m.confidence].detail}
                  className={`rounded border px-1 text-[11px] ${m.confidence === "exact" ? "border-safe text-safe" : m.confidence === "likely" ? "border-review text-review" : "border-border text-muted"}`}
                >
                  {CONFIDENCE[m.confidence].label}
                </span>
              </span>
              <span
                className="selectable block truncate text-[11px] text-muted"
                title={m.localPath}
              >
                {m.localPath}
              </span>
              <span
                className="selectable block truncate text-[11px] text-muted"
                title={m.drivePath}
              >
                In Drive: {m.drivePath}
              </span>
            </span>
            <ExplainButton
              name={m.localName}
              onClick={() => {
                explain({ path: m.localPath, name: m.localName, size: m.size });
              }}
            />
            <span className="shrink-0 tabular-nums">{formatBytes(m.size)}</span>
          </label>
        ))}
        {report.matches.length > MAX_SHOWN && (
          <p className="text-muted">
            Showing the first {MAX_SHOWN} of {formatCount(report.matches.length)}.
          </p>
        )}
      </section>
      {report.downloaded.length > 0 && (
        <section aria-label="Downloaded Drive files" className="space-y-1">
          <h2 className="font-semibold">Drive files stored on this Mac</h2>
          <p className="text-muted">
            These stay in Drive. To free the space but keep them in Drive, select them in Finder,
            right-click, and choose “Remove Download”.
          </p>
          {report.downloaded.slice(0, MAX_SHOWN).map((d) => (
            <div
              key={d.path}
              className="flex items-center gap-3 rounded-md border border-border bg-surface px-3 py-1.5"
            >
              <span className="selectable min-w-0 flex-1 truncate" title={d.path}>
                {d.path}
              </span>
              <span className="shrink-0 tabular-nums">{formatBytes(d.size)}</span>
              <ExplainButton
                name={d.path.split("/").pop() ?? d.path}
                onClick={() => {
                  explain({ path: d.path, name: d.path.split("/").pop() ?? d.path, size: d.size });
                }}
              />
              <button
                type="button"
                className="rounded px-2 py-0.5 text-[12px] text-muted hover:bg-border hover:text-text"
                aria-label={`Reveal ${d.path} in Finder`}
                onClick={() => {
                  ipc.revealPath(d.path).catch(() => undefined);
                }}
              >
                Reveal
              </button>
            </div>
          ))}
        </section>
      )}
    </div>
  );
}

function DuplicatePanel({ selected, toggle, explain }: PanelProps) {
  const load = useCallback((refresh: boolean) => ipc.findDuplicates(refresh), []);
  const { report, error, recheck } = useReport<DuplicatesReport>(load);
  const total = useMemo(() => report?.groups.reduce((s, g) => s + g.reclaimable, 0) ?? 0, [report]);
  if (!report)
    return (
      <Status
        error={error}
        noScan={report === null}
        loading="Comparing files with the same size (this reads them, so it can take a while)…"
      />
    );
  if (report.groups.length === 0)
    return (
      <div className="flex items-start gap-3">
        <p className="text-muted">No duplicate files of 1 MB or more.</p>
        <CheckAgain onClick={recheck} />
      </div>
    );
  return (
    <div className="space-y-3">
      <div className="flex items-start gap-3">
        <p className="text-muted">
          {formatCount(report.groups.length)} sets of identical files · up to {formatBytes(total)}{" "}
          can be freed. One copy of each always stays.
          {report.partial &&
            " Stopped early to limit disk reading; the largest files were checked first."}
        </p>
        <CheckAgain onClick={recheck} />
      </div>
      {report.groups.slice(0, MAX_SHOWN).map((g) => (
        <section
          key={g.files.map((f) => f.path).join("|")}
          aria-label={`${g.files[0]?.name ?? "Duplicate"} copies`}
          className="rounded-lg border border-border bg-surface"
        >
          <div className="flex items-center gap-2 border-b border-border px-3 py-1.5">
            <span className="font-medium">{g.files[0]?.name}</span>
            <span className="text-muted">
              {formatCount(g.files.length)} copies · {formatBytes(g.size)} each
            </span>
            <button
              type="button"
              className="ml-auto rounded px-2 py-0.5 text-[12px] text-muted hover:bg-border hover:text-text"
              onClick={() => {
                toggle(
                  g.files.map((f) => f.path),
                  false,
                );
                toggle(selectAllButOldest(g), true);
              }}
            >
              Keep oldest, select others
            </button>
          </div>
          {g.files.map((f) => {
            const allowed = canSelect(g, f.path, selected);
            return (
              <label key={f.path} className="flex items-center gap-3 px-3 py-1.5">
                <input
                  type="checkbox"
                  aria-label={`Select ${f.path}`}
                  checked={selected.has(f.path)}
                  disabled={!allowed}
                  onChange={(e) => {
                    toggle([f.path], e.target.checked);
                  }}
                />
                <span className="min-w-0 flex-1">
                  <span className="selectable block truncate" title={f.path}>
                    {f.path}
                  </span>
                  <span className="flex items-center gap-1.5 text-[11px] text-muted">
                    <span className={`rounded border px-1 ${LOCATION[f.location].className}`}>
                      {LOCATION[f.location].label}
                    </span>
                    Modified {formatDate(f.modified)}
                    {f.protected && " · protected, stays"}
                  </span>
                </span>
                <ExplainButton
                  name={f.name}
                  onClick={() => {
                    explain({ path: f.path, name: f.name, size: g.size });
                  }}
                />
              </label>
            );
          })}
        </section>
      ))}
      {report.groups.length > MAX_SHOWN && (
        <p className="text-muted">
          Showing the largest {MAX_SHOWN} of {formatCount(report.groups.length)}.
        </p>
      )}
    </div>
  );
}
