import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ConfirmDeleteFlow } from "../components/ConfirmDeleteFlow";
import { useExplain } from "../components/ExplainDialog";
import { FileTable, type ColumnKey } from "../components/FileTable";
import { PathBar } from "../components/PathBar";
import { isBrowsable, rowFromEntry, sortRows, type FileRow, type SortKey } from "../lib/fileRows";
import { formatCount } from "../lib/format";
import {
  ipc,
  toIpcError,
  type DirListing,
  type Level,
  type Location,
  type Settings,
} from "../lib/ipc";

const COLUMNS: readonly ColumnKey[] = ["size", "modified", "created", "lastOpened", "kind"];

interface Props {
  settings: Settings;
  updateSettings: (change: (s: Settings) => Settings) => Promise<void>;
}

/** Minimal file browser: locations, always-visible path, sortable columns, hidden-files toggle. */
export function FilesView({ settings, updateSettings }: Props) {
  const [locations, setLocations] = useState<Location[]>([]);
  const [history, setHistory] = useState<{ stack: string[]; index: number }>({
    stack: [],
    index: -1,
  });
  const [listing, setListing] = useState<DirListing | null>(null);
  const [lastOpened, setLastOpened] = useState<Record<string, number>>({});
  const [levels, setLevels] = useState<Record<string, Level>>({});
  const [deleting, setDeleting] = useState<string[] | null>(null);
  const explain = useExplain();
  const [filter, setFilter] = useState("");
  const [sort, setSort] = useState<{ key: SortKey; descending: boolean }>({
    key: "name",
    descending: false,
  });
  const [error, setError] = useState<string | null>(null);
  const filterRef = useRef<HTMLInputElement>(null);

  const currentPath = history.stack[history.index] ?? null;
  const showHidden = settings.showHidden;

  const report = useCallback((err: unknown) => {
    setError(toIpcError(err).message);
  }, []);

  useEffect(() => {
    ipc
      .getLocations()
      .then((locs) => {
        setLocations(locs);
        const home = locs[0]?.path;
        if (home !== undefined) setHistory({ stack: [home], index: 0 });
      })
      .catch(report);
  }, [report]);

  const load = useCallback(
    (path: string) => {
      let stale = false;
      ipc
        .listDirectory(path, showHidden)
        .then((l) => {
          if (stale) return;
          setListing(l);
          setError(null);
          // Last-opened dates come from Spotlight; fill them in when ready.
          const paths = l.entries.slice(0, 5000).map((e) => e.path);
          ipc
            .getLastOpened(paths)
            .then((dates) => {
              if (!stale) setLastOpened(dates);
            })
            .catch(() => undefined);
          ipc
            .classifyPaths(paths)
            .then((lv) => {
              if (!stale) setLevels(lv);
            })
            .catch(() => undefined);
        })
        .catch((err: unknown) => {
          if (!stale) report(err);
        });
      return () => {
        stale = true;
      };
    },
    [showHidden, report],
  );

  useEffect(() => {
    if (currentPath === null) return;
    return load(currentPath);
  }, [currentPath, load]);

  // Coming back to the window: refresh the folder (files may have changed).
  useEffect(() => {
    if (currentPath === null) return;
    let cancel: (() => void) | undefined;
    const onFocus = () => {
      cancel?.();
      cancel = load(currentPath);
    };
    window.addEventListener("focus", onFocus);
    return () => {
      window.removeEventListener("focus", onFocus);
      cancel?.();
    };
  }, [currentPath, load]);

  // ⌘F focuses the filter.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey && e.key.toLowerCase() === "f") {
        e.preventDefault();
        filterRef.current?.focus();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
    };
  }, []);

  const navigate = useCallback((path: string) => {
    setFilter("");
    setHistory((h) => {
      if (h.stack[h.index] === path) return h;
      const stack = [...h.stack.slice(0, h.index + 1), path];
      return { stack, index: stack.length - 1 };
    });
  }, []);

  const goUp = useCallback(() => {
    if (listing?.parent) navigate(listing.parent);
  }, [listing, navigate]);

  const rows = useMemo<FileRow[]>(() => {
    if (!listing) return [];
    const needle = filter.trim().toLowerCase();
    const all = listing.entries.map((e) => rowFromEntry(e, lastOpened[e.path] ?? null));
    const visible = needle === "" ? all : all.filter((r) => r.name.toLowerCase().includes(needle));
    return sortRows(visible, { ...sort, foldersFirst: true });
  }, [listing, lastOpened, filter, sort]);

  const groups = useMemo(() => [{ label: "", rows }], [rows]);
  const pinned = currentPath !== null && settings.pinnedFolders.includes(currentPath);
  const missingFolderSizes = listing?.entries.some((e) => e.isDir && e.size === null) ?? false;

  const onSort = (key: SortKey) => {
    setSort((s) =>
      s.key === key
        ? { key, descending: !s.descending }
        : { key, descending: key !== "name" && key !== "kind" },
    );
  };

  const open = (row: FileRow) => {
    if (isBrowsable(row)) navigate(row.path);
    else ipc.openPath(row.path).catch(report);
  };

  return (
    <main className="flex h-full min-h-0">
      <aside
        className="w-40 shrink-0 overflow-auto border-r border-border p-2"
        aria-label="Locations"
      >
        <SideList title="Locations" items={locations} current={currentPath} onSelect={navigate} />
        {settings.pinnedFolders.length > 0 && (
          <SideList
            title="Pinned"
            items={settings.pinnedFolders.map((p) => ({ label: p.split("/").pop() ?? p, path: p }))}
            current={currentPath}
            onSelect={navigate}
            onRemove={(path) => {
              void updateSettings((s) => ({
                ...s,
                pinnedFolders: s.pinnedFolders.filter((p) => p !== path),
              }));
            }}
          />
        )}
      </aside>

      <section className="flex min-w-0 flex-1 flex-col">
        <div className="flex items-center gap-1.5 p-2">
          <NavButton
            label="Back"
            symbol="‹"
            disabled={history.index <= 0}
            onClick={() => {
              setFilter("");
              setHistory((h) => ({ ...h, index: Math.max(0, h.index - 1) }));
            }}
          />
          <NavButton
            label="Forward"
            symbol="›"
            disabled={history.index >= history.stack.length - 1}
            onClick={() => {
              setFilter("");
              setHistory((h) => ({ ...h, index: Math.min(h.stack.length - 1, h.index + 1) }));
            }}
          />
          <NavButton label="Up" symbol="↑" disabled={!listing?.parent} onClick={goUp} />
          {currentPath !== null && (
            <PathBar
              path={currentPath}
              onNavigate={navigate}
              onSubmit={async (input) => {
                try {
                  navigate(await ipc.resolvePath(input));
                  return null;
                } catch (err) {
                  return toIpcError(err).message;
                }
              }}
            />
          )}
        </div>

        <div className="flex items-center gap-3 px-3 pb-2 text-[12px]">
          <input
            ref={filterRef}
            type="search"
            aria-label="Filter by name"
            placeholder="Filter  ⌘F"
            className="h-7 w-48 rounded-md border border-border bg-surface px-2"
            value={filter}
            onChange={(e) => {
              setFilter(e.target.value);
            }}
          />
          <label className="flex items-center gap-1.5">
            <input
              type="checkbox"
              checked={showHidden}
              onChange={(e) => {
                const value = e.target.checked;
                void updateSettings((s) => ({ ...s, showHidden: value }));
              }}
            />
            Show hidden
          </label>
          {currentPath !== null && (
            <button
              type="button"
              className="rounded px-2 py-0.5 text-muted hover:bg-border hover:text-text"
              onClick={() => {
                void updateSettings((s) => ({
                  ...s,
                  pinnedFolders: pinned
                    ? s.pinnedFolders.filter((p) => p !== currentPath)
                    : [...s.pinnedFolders, currentPath],
                }));
              }}
            >
              {pinned ? "Unpin folder" : "Pin folder"}
            </button>
          )}
          <span className="ml-auto text-muted" role="status">
            {listing && `${formatCount(rows.length)} items`}
            {listing && listing.hiddenCount > 0 && ` · ${formatCount(listing.hiddenCount)} hidden`}
            {listing?.truncated && " · list cut at 50,000"}
            {missingFolderSizes && " · scan in Overview for folder sizes"}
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
          <FileTable
            label="Files"
            groups={groups}
            columns={COLUMNS}
            sortKey={sort.key}
            descending={sort.descending}
            onSort={onSort}
            showPath={false}
            emptyText={filter === "" ? "This folder is empty." : "No names match the filter."}
            onExtraKey={(e) => {
              if (e.metaKey && e.key === "ArrowUp") {
                goUp();
                return true;
              }
              return false;
            }}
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
            onExplain={(r) => {
              explain.open({ path: r.path, name: r.name, size: r.size });
            }}
            levels={levels}
          />
        </div>
      </section>
      {explain.dialog}
      {deleting && (
        <ConfirmDeleteFlow
          paths={deleting}
          onClose={(result) => {
            setDeleting(null);
            if (result && currentPath !== null) load(currentPath);
          }}
        />
      )}
    </main>
  );
}

function SideList({
  title,
  items,
  current,
  onSelect,
  onRemove,
}: {
  title: string;
  items: Location[];
  current: string | null;
  onSelect: (path: string) => void;
  onRemove?: (path: string) => void;
}) {
  return (
    <div className="mb-3">
      <p className="px-2 pb-1 text-[11px] font-semibold text-muted uppercase">{title}</p>
      {items.map((l) => (
        <div key={l.path} className="group flex items-center">
          <button
            type="button"
            title={l.path}
            aria-current={l.path === current ? "location" : undefined}
            className={`min-w-0 flex-1 truncate rounded-md px-2 py-0.5 text-left ${l.path === current ? "bg-border font-medium" : "hover:bg-border"}`}
            onClick={() => {
              onSelect(l.path);
            }}
          >
            {l.label}
          </button>
          {onRemove && (
            <button
              type="button"
              aria-label={`Unpin ${l.label}`}
              className="hidden px-1 text-muted group-hover:block hover:text-text"
              onClick={() => {
                onRemove(l.path);
              }}
            >
              ×
            </button>
          )}
        </div>
      ))}
    </div>
  );
}

function NavButton({
  label,
  symbol,
  disabled,
  onClick,
}: {
  label: string;
  symbol: string;
  disabled: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      disabled={disabled}
      onClick={onClick}
      className="h-7 w-7 shrink-0 rounded-md text-base text-muted hover:bg-border hover:text-text disabled:opacity-30"
    >
      {symbol}
    </button>
  );
}
