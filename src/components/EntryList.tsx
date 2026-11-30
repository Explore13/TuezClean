import { useVirtualizer } from "@tanstack/react-virtual";
import { useRef, useState } from "react";
import { copyText } from "../lib/clipboard";
import { formatBytes, formatPercent } from "../lib/format";
import type { EntryView } from "../lib/ipc";
import { FileIcon, FolderIcon } from "./Icons";

const ROW_HEIGHT = 46;

interface Props {
  entries: EntryView[];
  /** Size used for the share bar and percentage (e.g. the parent folder's size). */
  shareOf: number;
  onOpen?: (entry: EntryView) => void;
  onReveal: (entry: EntryView) => void;
  onTrash: (entry: EntryView) => void;
  /** Shown for folders when Ask AI is on. */
  onExplain?: (entry: EntryView) => void;
  emptyText: string;
  label: string;
}

/**
 * Virtualized list of files and folders: icon, name, full path, size, share, actions.
 * Only visible rows are rendered, so 100k entries stay smooth.
 */
export function EntryList({
  entries,
  shareOf,
  onOpen,
  onReveal,
  onTrash,
  onExplain,
  emptyText,
  label,
}: Props) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const [copiedId, setCopiedId] = useState<number | null>(null);
  // eslint-disable-next-line react-hooks/incompatible-library -- only affects React Compiler, which this project does not use.
  const virtualizer = useVirtualizer({
    count: entries.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 12,
    // Render a first screenful before the container is measured (first paint, tests).
    initialRect: { width: 800, height: 600 },
  });

  async function copyPath(entry: EntryView) {
    if (await copyText(entry.path)) {
      setCopiedId(entry.id);
      window.setTimeout(() => {
        setCopiedId((id) => (id === entry.id ? null : id));
      }, 1500);
    }
  }

  if (entries.length === 0) {
    return <p className="p-4 text-muted">{emptyText}</p>;
  }

  return (
    <div ref={scrollRef} className="h-full overflow-auto" role="list" aria-label={label}>
      <div className="relative w-full" style={{ height: virtualizer.getTotalSize() }}>
        {virtualizer.getVirtualItems().map((row) => {
          const entry = entries[row.index];
          if (entry === undefined) return null;
          const share = shareOf > 0 ? Math.min(100, (entry.size / shareOf) * 100) : 0;
          const openable =
            entry.isDir && onOpen !== undefined && !entry.otherVolume && !entry.summarized;
          return (
            <div
              key={entry.id}
              role="listitem"
              className="group absolute left-0 flex w-full items-center gap-3 border-b border-border px-3 hover:bg-bg"
              style={{ top: row.start, height: ROW_HEIGHT }}
              onDoubleClick={() => {
                if (openable) onOpen(entry);
              }}
            >
              {entry.isDir ? (
                <FolderIcon className="shrink-0 text-accent" />
              ) : (
                <FileIcon className="shrink-0 text-muted" />
              )}
              <div className="min-w-0 flex-1">
                {openable ? (
                  <button
                    type="button"
                    className="block max-w-full truncate text-left font-medium hover:underline"
                    onClick={() => {
                      onOpen(entry);
                    }}
                  >
                    {entry.name}
                  </button>
                ) : (
                  <span className="block truncate font-medium">{entry.name}</span>
                )}
                {/* RTL trick: when too long, the start of the path is cut, keeping the file name visible. */}
                <span
                  className="selectable block truncate text-[11px] text-muted"
                  style={{ direction: "rtl", textAlign: "left" }}
                  title={entry.path}
                >
                  <bdi>{entry.path}</bdi>
                </span>
              </div>
              <EntryBadges entry={entry} />
              <div className="flex w-28 shrink-0 flex-col items-end gap-1">
                <span className="tabular-nums">{formatBytes(entry.size)}</span>
                <span className="flex w-full items-center gap-1.5">
                  <span className="h-1 flex-1 overflow-hidden rounded-full bg-border">
                    <span
                      className="block h-full rounded-full bg-accent"
                      style={{ width: `${share}%` }}
                    />
                  </span>
                  <span className="w-8 text-right text-[11px] text-muted tabular-nums">
                    {formatPercent(entry.size, shareOf)}
                  </span>
                </span>
              </div>
              <div className="flex shrink-0 gap-1 opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100">
                <button
                  type="button"
                  className="rounded px-2 py-0.5 text-[12px] text-muted hover:bg-border hover:text-text"
                  onClick={() => {
                    onReveal(entry);
                  }}
                  aria-label={`Reveal ${entry.name} in Finder`}
                >
                  Reveal
                </button>
                <button
                  type="button"
                  className="w-16 rounded px-2 py-0.5 text-[12px] text-muted hover:bg-border hover:text-text"
                  onClick={() => void copyPath(entry)}
                  aria-label={`Copy path of ${entry.name}`}
                >
                  {copiedId === entry.id ? "Copied" : "Copy path"}
                </button>
                {onExplain && entry.isDir && (
                  <button
                    type="button"
                    className="rounded px-2 py-0.5 text-[12px] text-muted hover:bg-border hover:text-text"
                    onClick={() => {
                      onExplain(entry);
                    }}
                    aria-label={`Explain ${entry.name}`}
                  >
                    Explain
                  </button>
                )}
                <button
                  type="button"
                  className="rounded px-2 py-0.5 text-[12px] text-muted hover:bg-border hover:text-keep"
                  onClick={() => {
                    onTrash(entry);
                  }}
                  aria-label={`Move ${entry.name} to Trash`}
                >
                  Trash
                </button>
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}

function EntryBadges({ entry }: { entry: EntryView }) {
  const badges: { text: string; title: string }[] = [];
  if (entry.unreadable)
    badges.push({ text: "No access", title: "macOS did not allow reading this folder" });
  if (entry.dataless)
    badges.push({ text: "In cloud", title: "Online-only file; it uses no local space" });
  if (entry.summarized)
    badges.push({
      text: "Cache",
      title: "Rebuildable cache folder. Size is measured; its files are not listed.",
    });
  if (entry.otherVolume)
    badges.push({ text: "Other disk", title: "A different disk is mounted here; not scanned" });
  if (badges.length === 0) return null;
  return (
    <span className="flex shrink-0 gap-1">
      {badges.map((b) => (
        <span
          key={b.text}
          title={b.title}
          className="rounded border border-border px-1.5 text-[11px] text-muted"
        >
          {b.text}
        </span>
      ))}
    </span>
  );
}
