import { useCallback, useEffect, useMemo, useState } from "react";
import { ConfirmDeleteFlow } from "../components/ConfirmDeleteFlow";
import { FileTable, type ColumnKey } from "../components/FileTable";
import {
  KIND_LABELS,
  groupRows,
  rowFromRecent,
  sortRows,
  type FileRow,
  type SortKey,
} from "../lib/fileRows";
import { formatCount } from "../lib/format";
import {
  ipc,
  toIpcError,
  type FileKind,
  type Level,
  type RecentsGroup,
  type RecentsResult,
  type RecentsSort,
  type Settings,
} from "../lib/ipc";

const COLUMNS: readonly ColumnKey[] = ["lastOpened", "modified", "size", "kind"];
const RANGE_PRESETS = [
  { days: 1, label: "Today" },
  { days: 7, label: "7 days" },
  { days: 30, label: "30 days" },
  { days: 90, label: "90 days" },
  { days: 365, label: "1 year" },
] as const;
const SORT_OPTIONS: { value: RecentsSort; label: string }[] = [
  { value: "last_opened", label: "Last opened" },
  { value: "modified", label: "Date modified" },
  { value: "created", label: "Date created" },
  { value: "added", label: "Date added" },
  { value: "name", label: "Name" },
  { value: "size", label: "Size" },
  { value: "kind", label: "Kind" },
];
const GROUP_OPTIONS: { value: RecentsGroup; label: string }[] = [
  { value: "none", label: "No grouping" },
  { value: "day", label: "By day" },
  { value: "kind", label: "By type" },
  { value: "folder", label: "By folder" },
];

const SORT_TO_KEY: Record<RecentsSort, SortKey> = {
  last_opened: "lastOpened",
  modified: "modified",
  created: "created",
  added: "added",
  name: "name",
  size: "size",
  kind: "kind",
};
const KEY_TO_SORT: Record<SortKey, RecentsSort> = {
  lastOpened: "last_opened",
  modified: "modified",
  created: "created",
  added: "added",
  name: "name",
  size: "size",
  kind: "kind",
};

interface Props {
  settings: Settings;
  updateSettings: (change: (s: Settings) => Settings) => Promise<void>;
}

/** Everything recently opened, created, modified, or downloaded — sortable, filterable, groupable. */
export function RecentsView({ settings, updateSettings }: Props) {
  const [result, setResult] = useState<RecentsResult | null>(null);
  const [home, setHome] = useState<string | null>(null);
  const [kind, setKind] = useState<FileKind | "all">("all");
  const [location, setLocation] = useState("all");
  const [loading, setLoading] = useState(false);
  const [levels, setLevels] = useState<Record<string, Level>>({});
  const [deleting, setDeleting] = useState<string[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const prefs = settings.recents;

  const report = useCallback((err: unknown) => {
    setError(toIpcError(err).message);
  }, []);

  const load = useCallback(
    () =>
      ipc
        .getRecents(prefs.rangeDays, settings.showHidden)
        .then((r) => {
          setResult(r);
          setError(null);
          ipc
            .classifyPaths(r.items.map((i) => i.path))
            .then(setLevels)
            .catch(() => undefined);
        })
        .catch(report),
    [prefs.rangeDays, settings.showHidden, report],
  );

  const refresh = () => {
    setLoading(true);
    void load().finally(() => {
      setLoading(false);
    });
  };

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    ipc
      .getLocations()
      .then((l) => {
        setHome(l[0]?.path ?? null);
      })
      .catch(() => undefined);
  }, []);

  // Live: refresh when files change (FSEvents) or the window regains focus.
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let active = true;
    const reload = () => {
      void load();
    };
    ipc.startRecentsWatch().catch(() => undefined);
    void ipc.onRecentsChanged(reload).then((un) => {
      if (active) unlisten = un;
      else un();
    });
    window.addEventListener("focus", reload);
    return () => {
      active = false;
      unlisten?.();
      window.removeEventListener("focus", reload);
      ipc.stopRecentsWatch().catch(() => undefined);
    };
  }, [load]);

  const topFolder = useCallback(
    (path: string) => {
      if (home === null || !path.startsWith(`${home}/`)) return "Other";
      return path.slice(home.length + 1).split("/")[0] ?? "Other";
    },
    [home],
  );

  const allRows = useMemo(() => (result ? result.items.map(rowFromRecent) : []), [result]);

  const locationOptions = useMemo(
    () => [...new Set(allRows.map((r) => topFolder(r.path)))].sort((a, b) => a.localeCompare(b)),
    [allRows, topFolder],
  );
  const kindOptions = useMemo(() => [...new Set(allRows.map((r) => r.kind))].sort(), [allRows]);

  const groups = useMemo(() => {
    const filtered = allRows.filter(
      (r) =>
        (kind === "all" || r.kind === kind) &&
        (location === "all" || topFolder(r.path) === location),
    );
    const sorted = sortRows(filtered, {
      key: SORT_TO_KEY[prefs.sort],
      descending: prefs.descending,
    });
    return groupRows(sorted, prefs.group);
  }, [allRows, kind, location, topFolder, prefs.sort, prefs.descending, prefs.group]);

  const shown = groups.reduce((n, g) => n + g.rows.length, 0);
  const setPrefs = (change: Partial<Settings["recents"]>) => {
    void updateSettings((s) => ({ ...s, recents: { ...s.recents, ...change } }));
  };
  const isPreset = RANGE_PRESETS.some((p) => p.days === prefs.rangeDays);

  const open = (row: FileRow) => {
    // Folders open in Finder from Recents; Files is for browsing.
    ipc.openPath(row.path).catch(report);
  };

  return (
    <main className="flex h-full min-h-0 flex-col">
      <div className="flex flex-wrap items-center gap-2 p-3 pb-2 text-[12px]">
        <h1 className="mr-2 text-lg font-semibold">Recents</h1>
        <Select
          label="Time range"
          value={isPreset ? String(prefs.rangeDays) : "custom"}
          onChange={(v) => {
            if (v !== "custom") setPrefs({ rangeDays: Number(v) });
            else setPrefs({ rangeDays: 14 });
          }}
          options={[
            ...RANGE_PRESETS.map((p) => ({ value: String(p.days), label: p.label })),
            { value: "custom", label: "Custom…" },
          ]}
        />
        {!isPreset && (
          <CustomDays
            days={prefs.rangeDays}
            onCommit={(days) => {
              setPrefs({ rangeDays: days });
            }}
          />
        )}
        <Select
          label="Type"
          value={kind}
          onChange={(v) => {
            setKind(v === "all" ? "all" : (v as FileKind));
          }}
          options={[
            { value: "all", label: "All types" },
            ...kindOptions.map((k) => ({ value: k, label: KIND_LABELS[k] })),
          ]}
        />
        <Select
          label="Location"
          value={location}
          onChange={setLocation}
          options={[
            { value: "all", label: "All locations" },
            ...locationOptions.map((l) => ({ value: l, label: l })),
          ]}
        />
        <Select
          label="Sort by"
          value={prefs.sort}
          onChange={(v) => {
            setPrefs({ sort: v as RecentsSort });
          }}
          options={SORT_OPTIONS}
        />
        <button
          type="button"
          className="h-7 rounded-md border border-border bg-surface px-2"
          aria-label={
            prefs.descending ? "Sorted newest or largest first" : "Sorted oldest or smallest first"
          }
          onClick={() => {
            setPrefs({ descending: !prefs.descending });
          }}
        >
          {prefs.descending ? "↓" : "↑"}
        </button>
        <Select
          label="Group"
          value={prefs.group}
          onChange={(v) => {
            setPrefs({ group: v as RecentsGroup });
          }}
          options={GROUP_OPTIONS}
        />
        <button
          type="button"
          className="h-7 rounded-md px-2 text-muted hover:bg-border hover:text-text"
          onClick={refresh}
          disabled={loading}
        >
          {loading ? "Refreshing…" : "Refresh"}
        </button>
        <span className="ml-auto text-muted" role="status">
          {result &&
            (result.truncated
              ? `Newest ${formatCount(result.items.length)} of ${formatCount(result.total)}`
              : `${formatCount(shown)} items`)}
        </span>
      </div>

      {error !== null && (
        <p
          role="alert"
          className="mx-3 mb-2 rounded-md border border-keep/40 px-3 py-1.5 text-keep"
        >
          {error}
        </p>
      )}

      <div className="min-h-0 flex-1 border-t border-border bg-surface">
        {result === null ? (
          <p className="p-4 text-muted">Loading recent items…</p>
        ) : (
          <FileTable
            label="Recent items"
            groups={groups}
            columns={COLUMNS}
            sortKey={SORT_TO_KEY[prefs.sort]}
            descending={prefs.descending}
            onSort={(key) => {
              const sortValue = KEY_TO_SORT[key];
              setPrefs(
                sortValue === prefs.sort
                  ? { descending: !prefs.descending }
                  : { sort: sortValue, descending: key !== "name" && key !== "kind" },
              );
            }}
            showPath
            emptyText="Nothing used in this time range."
            onOpen={open}
            onReveal={(r) => {
              ipc.revealPath(r.path).catch(report);
            }}
            onTerminal={(r) => {
              ipc.openInTerminal(r.path).catch(report);
            }}
            onQuickLook={(r) => {
              ipc.quickLook(r.path).catch(report);
            }}
            onTrash={(r) => {
              setDeleting([r.path]);
            }}
            levels={levels}
          />
        )}
      </div>
      {deleting && (
        <ConfirmDeleteFlow
          paths={deleting}
          onClose={(result) => {
            setDeleting(null);
            if (result) void load();
          }}
        />
      )}
    </main>
  );
}

/**
 * Number of days for a custom range. Keeps its own draft so the field can be cleared and
 * retyped; only valid values (1–366) are saved.
 */
function CustomDays({ days, onCommit }: { days: number; onCommit: (days: number) => void }) {
  const [draft, setDraft] = useState(String(days));
  const value = Number(draft);
  const valid = Number.isInteger(value) && value >= 1 && value <= 366;
  return (
    <label className="flex items-center gap-1">
      Last
      <input
        type="number"
        min={1}
        max={366}
        aria-label="Custom days"
        aria-invalid={!valid}
        className={`h-7 w-16 rounded-md border bg-surface px-1.5 ${valid ? "border-border" : "border-keep"}`}
        value={draft}
        onChange={(e) => {
          setDraft(e.target.value);
          const next = Number(e.target.value);
          if (Number.isInteger(next) && next >= 1 && next <= 366) onCommit(next);
        }}
      />
      days
    </label>
  );
}

function Select({
  label,
  value,
  onChange,
  options,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  options: readonly { value: string; label: string }[];
}) {
  return (
    <select
      aria-label={label}
      className="h-7 rounded-md border border-border bg-surface px-1.5"
      value={value}
      onChange={(e) => {
        onChange(e.target.value);
      }}
    >
      {options.map((o) => (
        <option key={o.value} value={o.value}>
          {o.label}
        </option>
      ))}
    </select>
  );
}
