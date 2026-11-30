import { useCallback, useEffect, useMemo, useState } from "react";
import { useScan, type ScanController } from "../app/useScan";
import { Breadcrumbs } from "../components/Breadcrumbs";
import { Button } from "../components/Button";
import { ConfirmDeleteFlow } from "../components/ConfirmDeleteFlow";
import { Modal } from "../components/Modal";
import { SafetyDot } from "../components/SafetyDot";
import { TrendChart } from "../components/TrendChart";
import { EntryList } from "../components/EntryList";
import { Treemap, type TreemapNode } from "../components/Treemap";
import { UsageBar } from "../components/UsageBar";
import { formatBytes, formatCount, formatRelative } from "../lib/format";
import {
  ipc,
  toIpcError,
  type Crumb,
  type EntryView,
  type Explanation,
  type Settings,
  type TrendPoint,
  type ScanSummary,
  type VolumeUsage,
} from "../lib/ipc";

/** Children fetched per folder; the list is virtualized. */
const CHILD_LIMIT = 2000;
/** Largest items drawn individually in the map; the rest are grouped as "Other". */
const MAP_ITEMS = 40;
const LARGEST_FILES = 200;
const OTHER_KEY = "other";

interface FolderData {
  entry: EntryView;
  crumbs: Crumb[];
  children: EntryView[];
}

type Tab = "contents" | "largest";

export function OverviewView({ settings }: { settings?: Settings }) {
  const [usage, setUsage] = useState<VolumeUsage | null>(null);
  /** undefined = still loading; null = no scan yet. */
  const [summary, setSummary] = useState<ScanSummary | null | undefined>(undefined);
  const [folderId, setFolderId] = useState<number | null>(null);
  const [folder, setFolder] = useState<FolderData | null>(null);
  const [largest, setLargest] = useState<EntryView[] | null>(null);
  const [tab, setTab] = useState<Tab>("contents");
  const [error, setError] = useState<string | null>(null);
  const [deleting, setDeleting] = useState<string[] | null>(null);
  const [trend, setTrend] = useState<TrendPoint[]>([]);
  /** null = closed, undefined = loading. */
  const [unreadable, setUnreadable] = useState<string[] | null | undefined>(null);
  const [explaining, setExplaining] = useState<{
    entry: EntryView;
    result: Explanation | null;
    error: string | null;
  } | null>(null);
  /** Paths removed since the last scan; hidden locally until the next scan. */
  const [removed, setRemoved] = useState<Set<string>>(new Set());

  const reportError = useCallback((err: unknown) => {
    setError(toIpcError(err).message);
  }, []);

  const loadSummary = useCallback(() => {
    ipc
      .getScanSummary()
      .then((s) => {
        setSummary(s);
        setFolderId(s?.rootId ?? null);
        setFolder(null);
        setLargest(null);
        setRemoved(new Set());
      })
      .catch(reportError);
    ipc.getVolumeUsage().then(setUsage).catch(reportError);
    ipc
      .getTrend()
      .then(setTrend)
      .catch(() => undefined);
  }, [reportError]);

  const scan = useScan(loadSummary);

  useEffect(() => {
    loadSummary();
  }, [loadSummary]);

  useEffect(() => {
    if (folderId === null) return;
    let stale = false;
    Promise.all([
      ipc.getEntry(folderId),
      ipc.getAncestors(folderId),
      ipc.getChildren(folderId, CHILD_LIMIT),
    ])
      .then(([entry, crumbs, children]) => {
        if (!stale) setFolder({ entry, crumbs, children });
      })
      .catch((err: unknown) => {
        if (!stale) reportError(err);
      });
    return () => {
      stale = true;
    };
  }, [folderId, reportError]);

  useEffect(() => {
    if (tab !== "largest" || largest !== null || !summary) return;
    let stale = false;
    ipc
      .getLargestFiles(LARGEST_FILES)
      .then((files) => {
        if (!stale) setLargest(files);
      })
      .catch((err: unknown) => {
        if (!stale) reportError(err);
      });
    return () => {
      stale = true;
    };
  }, [tab, largest, summary, reportError]);

  const openFolder = useCallback((id: number) => {
    setError(null);
    setFolderId(id);
    setTab("contents");
  }, []);

  const reveal = useCallback(
    (entry: EntryView) => {
      ipc.revealInFinder(entry.id).catch(reportError);
    },
    [reportError],
  );

  const visibleFolder = useMemo(
    () =>
      folder ? { ...folder, children: folder.children.filter((c) => !removed.has(c.path)) } : null,
    [folder, removed],
  );
  const visibleLargest = useMemo(
    () => largest?.filter((f) => !removed.has(f.path)) ?? null,
    [largest, removed],
  );
  const mapNodes = useMemo(
    () => (visibleFolder ? buildMapNodes(visibleFolder) : []),
    [visibleFolder],
  );
  const trash = useCallback((entry: EntryView) => {
    setDeleting([entry.path]);
  }, []);
  const explain = useCallback((entry: EntryView) => {
    setExplaining({ entry, result: null, error: null });
    ipc
      .explainFolder(entry.path, entry.size)
      .then((result) => {
        setExplaining((cur) => (cur?.entry.id === entry.id ? { ...cur, result } : cur));
      })
      .catch((err: unknown) => {
        setExplaining((cur) =>
          cur?.entry.id === entry.id ? { ...cur, error: toIpcError(err).message } : cur,
        );
      });
  }, []);
  const aiOn = settings?.aiEnabled ?? false;

  return (
    <main className="flex h-full min-h-0 flex-col gap-4 overflow-hidden p-6 pt-2">
      <header className="flex flex-wrap items-start justify-between gap-4">
        <div className="min-w-64 flex-1">
          <h1 className="mb-3 text-lg font-semibold">Overview</h1>
          {usage ? <UsageBar usage={usage} /> : <p className="text-muted">Reading disk…</p>}
          <div className="mt-3">
            <TrendChart points={trend} />
          </div>
        </div>
        <ScanPanel
          scan={scan}
          summary={summary ?? null}
          onShowUnreadable={() => {
            setUnreadable(undefined);
            ipc
              .getUnreadableFolders()
              .then((list) => {
                setUnreadable(list ?? []);
              })
              .catch(reportError);
          }}
        />
      </header>

      {(error ?? scan.error) !== null && (
        <p role="alert" className="rounded-md border border-keep/40 px-3 py-2 text-keep">
          {error ?? scan.error}
        </p>
      )}
      {scan.lastResult?.status === "cancelled" && (
        <p role="status" className="text-muted">
          Scan cancelled. Previous results are kept.
        </p>
      )}
      {scan.lastResult?.status === "failed" && (
        <p role="alert" className="text-keep">
          {scan.lastResult.message}
        </p>
      )}

      {summary === null && !scan.running && (
        <section className="flex flex-1 flex-col items-center justify-center text-center">
          <h2 className="text-base font-semibold">See what uses your space</h2>
          <p className="mt-1 max-w-sm text-muted">
            DiskPilot reads only sizes and dates. Nothing is changed. The first scan of a full disk
            can take a minute.
          </p>
          <Button variant="primary" className="mt-4" onClick={() => void scan.start()}>
            Scan this Mac
          </Button>
        </section>
      )}

      {removed.size > 0 && (
        <p role="status" className="text-muted">
          Removed items are hidden. Rescan to update folder totals.
        </p>
      )}

      {summary && folder && visibleFolder && (
        <>
          <Breadcrumbs crumbs={folder.crumbs} onSelect={openFolder} />
          <Treemap
            nodes={mapNodes}
            onOpen={(key) => {
              openFolder(Number(key));
            }}
          />
          <section className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-lg border border-border bg-surface">
            <div className="flex items-center gap-1 border-b border-border p-1.5" role="tablist">
              <TabButton
                active={tab === "contents"}
                onClick={() => {
                  setTab("contents");
                }}
              >
                This folder ({formatCount(folder.children.length)})
              </TabButton>
              <TabButton
                active={tab === "largest"}
                onClick={() => {
                  setTab("largest");
                }}
              >
                Largest files
              </TabButton>
              <span className="ml-auto pr-2 text-muted">
                {tab === "contents"
                  ? `${formatBytes(folder.entry.size)} · ${formatCount(folder.entry.fileCount)} files`
                  : `Top ${formatCount(LARGEST_FILES)} on this Mac`}
              </span>
            </div>
            <div className="min-h-0 flex-1">
              {tab === "contents" ? (
                <EntryList
                  label="Folder contents"
                  entries={visibleFolder.children}
                  shareOf={folder.entry.size}
                  onOpen={(e) => {
                    openFolder(e.id);
                  }}
                  onReveal={reveal}
                  onTrash={trash}
                  {...(aiOn ? { onExplain: explain } : {})}
                  emptyText="This folder is empty."
                />
              ) : visibleLargest === null ? (
                <p className="p-4 text-muted">Loading…</p>
              ) : (
                <EntryList
                  label="Largest files"
                  entries={visibleLargest}
                  shareOf={summary.totalSize}
                  onReveal={reveal}
                  onTrash={trash}
                  emptyText="No files found."
                />
              )}
            </div>
          </section>
        </>
      )}
      {unreadable !== null && (
        <Modal
          key="unreadable"
          title="Folders DiskPilot could not read"
          onClose={() => {
            setUnreadable(null);
          }}
          footer={
            <Button
              data-autofocus
              onClick={() => {
                setUnreadable(null);
              }}
            >
              Close
            </Button>
          }
        >
          <p className="mb-3 text-muted">
            This is normal. macOS protects these folders even with Full Disk Access (system data,
            other users, some app containers). Nothing is wrong; their sizes are just not counted.
            DiskPilot never removes anything there.
          </p>
          {unreadable === undefined ? (
            <p role="status" className="text-muted">
              Loading…
            </p>
          ) : (
            <ul
              aria-label="Unreadable folders"
              className="max-h-72 space-y-0.5 overflow-auto text-[12px]"
            >
              {unreadable.map((p) => (
                <li key={p} className="selectable truncate" title={p}>
                  {p}
                </li>
              ))}
            </ul>
          )}
        </Modal>
      )}
      {explaining && (
        <Modal
          key="explain"
          title={`What is ${explaining.entry.name}?`}
          onClose={() => {
            setExplaining(null);
          }}
          footer={
            <Button
              data-autofocus
              onClick={() => {
                setExplaining(null);
              }}
            >
              Close
            </Button>
          }
        >
          <p
            className="selectable mb-2 truncate text-[12px] text-muted"
            title={explaining.entry.path}
          >
            {explaining.entry.path}
          </p>
          {explaining.error !== null ? (
            <p role="alert" className="text-keep">
              {explaining.error}
            </p>
          ) : explaining.result === null ? (
            <p role="status" className="text-muted">
              Asking your local AI model…
            </p>
          ) : (
            <>
              <p className="flex items-start gap-2">
                {explaining.result.level !== null && <SafetyDot level={explaining.result.level} />}
                <span>{explaining.result.text}</span>
              </p>
              <p className="mt-3 text-[11px] text-muted">
                Suggestion from {explaining.result.model} on this Mac (only names and sizes were
                shared). DiskPilot’s safety rules still decide what can be removed.
              </p>
            </>
          )}
        </Modal>
      )}
      {deleting && (
        <ConfirmDeleteFlow
          paths={deleting}
          onClose={(result) => {
            setDeleting(null);
            if (!result) return;
            const gone = result.results
              .filter((r) => r.outcome === "trashed" || r.outcome === "deleted")
              .map((r) => r.path);
            if (gone.length > 0) {
              setRemoved((s) => new Set([...s, ...gone]));
            }
          }}
        />
      )}
    </main>
  );
}

function buildMapNodes(folder: FolderData): TreemapNode[] {
  const shown = folder.children.slice(0, MAP_ITEMS).filter((c) => c.size > 0);
  const nodes: TreemapNode[] = shown.map((c) => ({
    key: String(c.id),
    label: c.name,
    size: c.size,
    openable: c.isDir && !c.otherVolume && !c.summarized,
    kind: c.isDir ? "folder" : "file",
    title: `${c.path}\n${formatBytes(c.size)}`,
  }));
  const shownTotal = shown.reduce((s, c) => s + c.size, 0);
  const rest = folder.entry.size - shownTotal;
  const restCount = folder.children.length - shown.length;
  if (rest > 0 && restCount > 0) {
    nodes.push({
      key: OTHER_KEY,
      label: `${formatCount(restCount)} more`,
      size: rest,
      openable: false,
      kind: "other",
      title: `${formatCount(restCount)} smaller items\n${formatBytes(rest)}`,
    });
  }
  return nodes;
}

function TabButton({
  active,
  onClick,
  children,
}: {
  active: boolean;
  onClick: () => void;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      role="tab"
      aria-selected={active}
      onClick={onClick}
      className={`rounded-md px-2.5 py-1 ${active ? "bg-bg font-medium" : "text-muted hover:text-text"}`}
    >
      {children}
    </button>
  );
}

function ScanPanel({
  scan,
  summary,
  onShowUnreadable,
}: {
  scan: ScanController;
  summary: ScanSummary | null;
  onShowUnreadable: () => void;
}) {
  if (scan.running) {
    const p = scan.progress;
    return (
      <div className="w-80 rounded-lg border border-border bg-surface p-3" role="status">
        <div className="flex items-center justify-between">
          <span className="font-medium">Scanning…</span>
          <Button onClick={() => void scan.cancel()}>Cancel</Button>
        </div>
        <p className="mt-1 text-muted tabular-nums">
          {p ? `${formatCount(p.files)} files · ${formatBytes(p.bytes)}` : "Starting…"}
        </p>
        {p && p.currentPath !== "" && (
          <p
            className="truncate text-[11px] text-muted"
            style={{ direction: "rtl", textAlign: "left" }}
            title={p.currentPath}
          >
            <bdi>{p.currentPath}</bdi>
          </p>
        )}
      </div>
    );
  }
  if (summary === null) return null;
  return (
    <div className="flex w-80 items-center justify-between gap-3 rounded-lg border border-border bg-surface p-3">
      <div className="min-w-0">
        <p className="font-medium">Last scan {formatRelative(summary.finishedAt)}</p>
        <p className="text-muted">
          {formatCount(summary.fileCount)} files
          {summary.errorCount > 0 && (
            <>
              {" · "}
              <button
                type="button"
                className="underline decoration-dotted hover:text-text"
                onClick={onShowUnreadable}
              >
                {formatCount(summary.errorCount)} folders not readable
              </button>
            </>
          )}
        </p>
      </div>
      <Button onClick={() => void scan.start()}>Rescan</Button>
    </div>
  );
}
