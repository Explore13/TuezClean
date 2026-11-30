import { useEffect, useMemo, useState } from "react";
import { ConfirmDeleteFlow } from "../components/ConfirmDeleteFlow";
import { useExplain } from "../components/ExplainDialog";
import { FileTable, type ColumnKey } from "../components/FileTable";
import { KIND_LABELS, sortRows, type FileRow, type SortKey } from "../lib/fileRows";
import { formatCount } from "../lib/format";
import { ipc, toIpcError, type FileKind, type Level, type SearchHit } from "../lib/ipc";

const COLUMNS: readonly ColumnKey[] = ["size", "modified", "kind"];
const DEBOUNCE_MS = 300;
const DAY = 86_400;

const SIZES = [
  { value: "", label: "Any size" },
  { value: "10000000", label: "10 MB or more" },
  { value: "100000000", label: "100 MB or more" },
  { value: "1000000000", label: "1 GB or more" },
] as const;

const AGES = [
  { value: "", label: "Any date" },
  { value: "new7", label: "Changed in the last 7 days" },
  { value: "old180", label: "Not changed for 6 months" },
  { value: "old365", label: "Not changed for a year" },
] as const;

function toRow(h: SearchHit): FileRow {
  return {
    key: h.path,
    name: h.name,
    path: h.path,
    isDir: h.isDir,
    isPackage: h.isDir && h.kind !== "folder",
    size: h.size,
    lastOpened: null,
    modified: h.modified,
    created: h.created,
    added: null,
    kind: h.kind,
    badges: [h.summarized ? "Cache" : "", h.dataless ? "In cloud" : ""].filter((b) => b !== ""),
  };
}

/** Find any file or folder from the last scan, including hidden ones Finder does not show. */
export function SearchView() {
  const [text, setText] = useState("");
  const [kind, setKind] = useState<FileKind | "">("");
  const [minSize, setMinSize] = useState("");
  const [age, setAge] = useState("");
  const [includeFolders, setIncludeFolders] = useState(false);
  /** undefined = nothing searched yet, null = no scan. */
  const [hits, setHits] = useState<SearchHit[] | null | undefined>(undefined);
  const [levels, setLevels] = useState<Record<string, Level>>({});
  const [sort, setSort] = useState<{ key: SortKey; descending: boolean }>({
    key: "size",
    descending: true,
  });
  const [error, setError] = useState<string | null>(null);
  const [deleting, setDeleting] = useState<string[] | null>(null);
  const explain = useExplain();
  const [version, setVersion] = useState(0);

  useEffect(() => {
    if (text.trim() === "") return;
    let stale = false;
    const timer = window.setTimeout(() => {
      // Date filters are relative to when the search runs.
      const now = Math.floor(Date.now() / 1000);
      ipc
        .searchFiles({
          text,
          includeFolders,
          minSize: minSize === "" ? null : Number(minSize),
          modifiedAfter: age === "new7" ? now - 7 * DAY : null,
          modifiedBefore:
            age === "old180" ? now - 180 * DAY : age === "old365" ? now - 365 * DAY : null,
          kind: kind === "" ? null : kind,
        })
        .then((result) => {
          if (stale) return;
          setHits(result);
          setError(null);
          if (result && result.length > 0) {
            ipc
              .classifyPaths(result.map((h) => h.path))
              .then((lv) => {
                if (!stale) setLevels(lv);
              })
              .catch(() => undefined);
          }
        })
        .catch((err: unknown) => {
          if (!stale) setError(toIpcError(err).message);
        });
    }, DEBOUNCE_MS);
    return () => {
      stale = true;
      window.clearTimeout(timer);
    };
  }, [text, kind, minSize, age, includeFolders, version]);

  const groups = useMemo(() => {
    const rows = (hits ?? []).map(toRow);
    return [{ label: "", rows: sortRows(rows, sort) }];
  }, [hits, sort]);

  const searching = text.trim() !== "";
  const report = (err: unknown) => {
    setError(toIpcError(err).message);
  };

  return (
    <main className="flex h-full min-h-0 flex-col">
      <div className="flex flex-wrap items-center gap-2 p-3 pb-2 text-[12px]">
        <h1 className="mr-2 text-lg font-semibold">Search</h1>
        <input
          type="search"
          autoFocus
          aria-label="Search names"
          placeholder="Part of a name, or a pattern like *.psd"
          className="selectable h-7 min-w-64 flex-1 rounded-md border border-border bg-surface px-2 text-[13px]"
          value={text}
          onChange={(e) => {
            setText(e.target.value);
          }}
        />
        <select
          aria-label="Type"
          className="h-7 rounded-md border border-border bg-surface px-1.5"
          value={kind}
          onChange={(e) => {
            setKind(e.target.value as FileKind | "");
          }}
        >
          <option value="">All types</option>
          {(Object.keys(KIND_LABELS) as FileKind[]).map((k) => (
            <option key={k} value={k}>
              {KIND_LABELS[k]}
            </option>
          ))}
        </select>
        <select
          aria-label="Size"
          className="h-7 rounded-md border border-border bg-surface px-1.5"
          value={minSize}
          onChange={(e) => {
            setMinSize(e.target.value);
          }}
        >
          {SIZES.map((s) => (
            <option key={s.value} value={s.value}>
              {s.label}
            </option>
          ))}
        </select>
        <select
          aria-label="Date"
          className="h-7 rounded-md border border-border bg-surface px-1.5"
          value={age}
          onChange={(e) => {
            setAge(e.target.value);
          }}
        >
          {AGES.map((a) => (
            <option key={a.value} value={a.value}>
              {a.label}
            </option>
          ))}
        </select>
        <label className="flex items-center gap-1.5">
          <input
            type="checkbox"
            checked={includeFolders}
            onChange={(e) => {
              setIncludeFolders(e.target.checked);
            }}
          />
          Include folders
        </label>
        {searching && hits && (
          <span className="ml-auto text-muted" role="status">
            {hits.length >= 1000 ? "First 1,000 results" : `${formatCount(hits.length)} results`}
          </span>
        )}
      </div>
      {error !== null && (
        <p role="alert" className="mx-3 mb-2 text-keep">
          {error}
        </p>
      )}
      <div className="min-h-0 flex-1 border-t border-border bg-surface">
        {!searching ? (
          <p className="p-4 text-muted">
            Searches every file from the last scan, including hidden folders. Words can be in any
            order; * and ? are wildcards. Contents of cache folders like node_modules are not
            listed.
          </p>
        ) : hits === null ? (
          <p className="p-4 text-muted">Run a scan in Overview first.</p>
        ) : (
          <FileTable
            label="Search results"
            groups={groups}
            columns={COLUMNS}
            sortKey={sort.key}
            descending={sort.descending}
            onSort={(key) => {
              setSort((s) =>
                s.key === key
                  ? { key, descending: !s.descending }
                  : { key, descending: key !== "name" && key !== "kind" },
              );
            }}
            showPath
            emptyText={hits === undefined ? "Searching…" : "Nothing found."}
            levels={levels}
            onOpen={(r) => {
              ipc.openPath(r.path).catch(report);
            }}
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
            onExplain={(r) => {
              explain.open({ path: r.path, name: r.name, size: r.size });
            }}
          />
        )}
      </div>
      {explain.dialog}
      {deleting && (
        <ConfirmDeleteFlow
          paths={deleting}
          onClose={(result) => {
            setDeleting(null);
            if (result) setVersion((v) => v + 1);
          }}
        />
      )}
    </main>
  );
}
