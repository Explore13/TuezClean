import { useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { copyText } from "../lib/clipboard";
import {
  KIND_LABELS,
  isBrowsable,
  type FileRow,
  type RowGroup,
  type SortKey,
} from "../lib/fileRows";
import { formatBytes, formatDate } from "../lib/format";
import type { Level } from "../lib/ipc";
import { FileIcon, FolderIcon } from "./Icons";
import { SafetyDot } from "./SafetyDot";

export type ColumnKey = Exclude<SortKey, "name">;

const COLUMN_LABELS: Record<ColumnKey, string> = {
  size: "Size",
  lastOpened: "Last opened",
  modified: "Modified",
  created: "Created",
  added: "Added",
  kind: "Kind",
};

const COLUMN_WIDTH: Record<ColumnKey, string> = {
  size: "w-20",
  lastOpened: "w-28",
  modified: "w-28",
  created: "w-28",
  added: "w-28",
  kind: "w-20",
};

const HEADER_HEIGHT = 28;
/** How long typed characters accumulate for type-to-select. */
const TYPE_SELECT_RESET_MS = 800;

export interface FileTableActions {
  onOpen: (row: FileRow) => void;
  onReveal: (row: FileRow) => void;
  onTerminal: (row: FileRow) => void;
  onQuickLook: (row: FileRow) => void;
  /** Starts the review → confirm delete flow. */
  onTrash: (row: FileRow) => void;
  /** What is this, and what happens if it is deleted. */
  onExplain: (row: FileRow) => void;
}

interface Props extends FileTableActions {
  /** Safety level per path (🟢🟡🔴 dot). */
  levels: Record<string, Level>;
  label: string;
  groups: RowGroup[];
  columns: readonly ColumnKey[];
  sortKey: SortKey;
  descending: boolean;
  onSort: (key: SortKey) => void;
  /** Show the full path under each name (Recents). */
  showPath: boolean;
  emptyText: string;
  /** Extra keys handled by the parent (e.g. ⌘↑ to go up). Return true if handled. */
  onExtraKey?: (event: KeyboardEvent<HTMLDivElement>) => boolean;
}

type Item = { type: "header"; label: string; count: number } | { type: "row"; row: FileRow };

export function FileTable({
  label,
  groups,
  columns,
  sortKey,
  descending,
  onSort,
  showPath,
  emptyText,
  onExtraKey,
  onOpen,
  onReveal,
  onTerminal,
  onQuickLook,
  onTrash,
  onExplain,
  levels,
}: Props) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const [selectedKey, setSelectedKey] = useState<string | null>(null);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const typed = useRef({ text: "", at: 0 });
  const rowHeight = showPath ? 46 : 32;

  const items = useMemo<Item[]>(() => {
    const out: Item[] = [];
    for (const g of groups) {
      if (g.label !== "") out.push({ type: "header", label: g.label, count: g.rows.length });
      for (const row of g.rows) out.push({ type: "row", row });
    }
    return out;
  }, [groups]);

  const rowIndexes = useMemo(
    () => items.flatMap((item, i) => (item.type === "row" ? [i] : [])),
    [items],
  );

  // eslint-disable-next-line react-hooks/incompatible-library -- only affects React Compiler, which this project does not use.
  const virtualizer = useVirtualizer({
    count: items.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: (i) => (items[i]?.type === "header" ? HEADER_HEIGHT : rowHeight),
    overscan: 12,
    initialRect: { width: 800, height: 600 },
  });

  // Drop the selection when its row disappears (navigation, refresh).
  useEffect(() => {
    if (selectedKey !== null && !items.some((i) => i.type === "row" && i.row.key === selectedKey)) {
      setSelectedKey(null);
    }
  }, [items, selectedKey]);

  const selectedIndex = items.findIndex((i) => i.type === "row" && i.row.key === selectedKey);
  const selectedRow = selectedIndex >= 0 ? items[selectedIndex] : undefined;

  function select(index: number) {
    const item = items[index];
    if (item?.type !== "row") return;
    setSelectedKey(item.row.key);
    virtualizer.scrollToIndex(index, { align: "auto" });
  }

  async function copyPath(row: FileRow) {
    if (await copyText(row.path)) {
      setCopiedKey(row.key);
      window.setTimeout(() => {
        setCopiedKey((k) => (k === row.key ? null : k));
      }, 1500);
    }
  }

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (onExtraKey?.(event)) {
      event.preventDefault();
      return;
    }
    const row = selectedRow?.type === "row" ? selectedRow.row : undefined;
    const pos = rowIndexes.indexOf(selectedIndex);
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (rowIndexes.length === 0) return;
      const next =
        pos < 0
          ? 0
          : Math.min(
              rowIndexes.length - 1,
              Math.max(0, pos + (event.key === "ArrowDown" ? 1 : -1)),
            );
      const index = rowIndexes[next];
      if (index !== undefined) select(index);
      return;
    }
    if (event.key === "Enter" && row) {
      event.preventDefault();
      onOpen(row);
      return;
    }
    if (event.key === " " && row) {
      event.preventDefault();
      onQuickLook(row);
      return;
    }
    // ⌘⌫ — Move to Trash, as in Finder (still goes through review and confirm).
    if (event.metaKey && event.key === "Backspace" && row) {
      event.preventDefault();
      onTrash(row);
      return;
    }
    if (event.metaKey && event.shiftKey && event.key.toLowerCase() === "c" && row) {
      event.preventDefault();
      void copyPath(row);
      return;
    }
    // Type-to-select: letters jump to the first matching name.
    if (event.key.length === 1 && !event.metaKey && !event.ctrlKey && !event.altKey) {
      const now = Date.now();
      typed.current = {
        text:
          (now - typed.current.at > TYPE_SELECT_RESET_MS ? "" : typed.current.text) +
          event.key.toLowerCase(),
        at: now,
      };
      const prefix = typed.current.text;
      const match = rowIndexes.find((i) => {
        const item = items[i];
        return item?.type === "row" && item.row.name.toLowerCase().startsWith(prefix);
      });
      if (match !== undefined) select(match);
    }
  }

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex shrink-0 items-center gap-3 border-b border-border px-3 py-1.5 text-[12px] text-muted">
        <span className="w-4 shrink-0" />
        <SortHeader
          className="min-w-0 flex-1"
          label="Name"
          sortKey="name"
          current={sortKey}
          descending={descending}
          onSort={onSort}
        />
        {columns.map((c) => (
          <SortHeader
            key={c}
            className={`${COLUMN_WIDTH[c]} shrink-0`}
            label={COLUMN_LABELS[c]}
            sortKey={c}
            current={sortKey}
            descending={descending}
            onSort={onSort}
            alignEnd={c === "size"}
          />
        ))}
      </div>
      {items.length === 0 ? (
        <p className="p-4 text-muted">{emptyText}</p>
      ) : (
        <div
          ref={scrollRef}
          className="min-h-0 flex-1 overflow-auto outline-none"
          role="listbox"
          aria-label={label}
          tabIndex={0}
          onKeyDown={onKeyDown}
        >
          <div className="relative w-full" style={{ height: virtualizer.getTotalSize() }}>
            {virtualizer.getVirtualItems().map((v) => {
              const item = items[v.index];
              if (item === undefined) return null;
              if (item.type === "header") {
                return (
                  <div
                    key={`h-${item.label}`}
                    role="presentation"
                    className="absolute left-0 flex w-full items-end bg-bg px-3 pb-1 text-[12px] font-semibold text-muted"
                    style={{ top: v.start, height: HEADER_HEIGHT }}
                  >
                    {item.label} <span className="ml-1.5 font-normal">({item.count})</span>
                  </div>
                );
              }
              const row = item.row;
              const selected = row.key === selectedKey;
              return (
                <div
                  key={row.key}
                  role="option"
                  aria-selected={selected}
                  className={`group absolute left-0 flex w-full items-center gap-3 border-b border-border px-3 ${
                    selected ? "bg-accent/15" : "hover:bg-bg"
                  }`}
                  style={{ top: v.start, height: rowHeight }}
                  onClick={() => {
                    setSelectedKey(row.key);
                  }}
                  onDoubleClick={() => {
                    onOpen(row);
                  }}
                >
                  <SafetyDot level={levels[row.path]} />
                  {isBrowsable(row) ? (
                    <FolderIcon className="shrink-0 text-accent" />
                  ) : (
                    <FileIcon className="shrink-0 text-muted" />
                  )}
                  <div className="min-w-0 flex-1">
                    <span className="flex min-w-0 items-center gap-1.5">
                      <span className="truncate font-medium" title={row.name}>
                        {row.name}
                      </span>
                      {row.badges.map((b) => (
                        <span
                          key={b}
                          className="shrink-0 rounded border border-border px-1 text-[10px] text-muted"
                        >
                          {b}
                        </span>
                      ))}
                    </span>
                    {showPath && (
                      <span
                        className="selectable block truncate text-[11px] text-muted"
                        style={{ direction: "rtl", textAlign: "left" }}
                        title={row.path}
                      >
                        <bdi>{row.path}</bdi>
                      </span>
                    )}
                  </div>
                  {columns.map((c) => (
                    <span
                      key={c}
                      className={`${COLUMN_WIDTH[c]} shrink-0 truncate text-[12px] tabular-nums ${
                        c === "size" ? "text-right" : "text-muted"
                      }`}
                    >
                      {cellText(row, c)}
                    </span>
                  ))}
                  <span className="absolute right-2 hidden gap-1 rounded-md border border-border bg-surface p-0.5 shadow-sm group-hover:flex group-focus-within:flex">
                    <RowAction
                      label="Explain"
                      name={row.name}
                      onClick={() => {
                        onExplain(row);
                      }}
                    />
                    <RowAction
                      label="Reveal"
                      name={row.name}
                      onClick={() => {
                        onReveal(row);
                      }}
                    />
                    <RowAction
                      label={copiedKey === row.key ? "Copied" : "Copy path"}
                      name={row.name}
                      onClick={() => void copyPath(row)}
                    />
                    <RowAction
                      label="Terminal"
                      name={row.name}
                      onClick={() => {
                        onTerminal(row);
                      }}
                    />
                    <RowAction
                      label="Quick Look"
                      name={row.name}
                      onClick={() => {
                        onQuickLook(row);
                      }}
                    />
                    <RowAction
                      label="Move to Trash"
                      name={row.name}
                      onClick={() => {
                        onTrash(row);
                      }}
                    />
                  </span>
                </div>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}

function cellText(row: FileRow, column: ColumnKey): string {
  switch (column) {
    case "size":
      return row.size === null ? "—" : formatBytes(row.size);
    case "kind":
      return KIND_LABELS[row.kind];
    default:
      return formatDate(row[column]);
  }
}

function SortHeader({
  label,
  sortKey,
  current,
  descending,
  onSort,
  className,
  alignEnd = false,
}: {
  label: string;
  sortKey: SortKey;
  current: SortKey;
  descending: boolean;
  onSort: (key: SortKey) => void;
  className: string;
  alignEnd?: boolean;
}) {
  const active = sortKey === current;
  return (
    <button
      type="button"
      className={`${className} truncate hover:text-text ${alignEnd ? "text-right" : "text-left"} ${active ? "font-semibold text-text" : ""}`}
      aria-sort={active ? (descending ? "descending" : "ascending") : "none"}
      onClick={() => {
        onSort(sortKey);
      }}
    >
      {label}
      {active && (descending ? " ↓" : " ↑")}
    </button>
  );
}

function RowAction({ label, name, onClick }: { label: string; name: string; onClick: () => void }) {
  return (
    <button
      type="button"
      className="rounded px-1.5 py-0.5 text-[11px] text-muted hover:bg-border hover:text-text"
      aria-label={`${label} ${name}`}
      onClick={(e) => {
        e.stopPropagation();
        onClick();
      }}
      onDoubleClick={(e) => {
        e.stopPropagation();
      }}
    >
      {label}
    </button>
  );
}
