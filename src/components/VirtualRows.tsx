import { useVirtualizer } from "@tanstack/react-virtual";
import { useRef, type ReactNode } from "react";

interface Props<T> {
  items: readonly T[];
  rowHeight: number;
  /** Fixed height of the scroll area, or "fill" to fill the parent. */
  height: number | "fill";
  label: string;
  getKey: (item: T) => string;
  renderRow: (item: T) => ReactNode;
}

/** Minimal virtualized list: only visible rows are rendered. */
export function VirtualRows<T>({ items, rowHeight, height, label, getKey, renderRow }: Props<T>) {
  const ref = useRef<HTMLDivElement>(null);
  // eslint-disable-next-line react-hooks/incompatible-library -- only affects React Compiler, which this project does not use.
  const virtualizer = useVirtualizer({
    count: items.length,
    getScrollElement: () => ref.current,
    estimateSize: () => rowHeight,
    overscan: 10,
    initialRect: { width: 600, height: typeof height === "number" ? height : 600 },
  });
  return (
    <div
      ref={ref}
      role="list"
      aria-label={label}
      className={`overflow-auto ${height === "fill" ? "h-full" : ""}`}
      style={
        typeof height === "number"
          ? { height: Math.min(height, items.length * rowHeight) }
          : undefined
      }
    >
      <div className="relative w-full" style={{ height: virtualizer.getTotalSize() }}>
        {virtualizer.getVirtualItems().map((v) => {
          const item = items[v.index];
          if (item === undefined) return null;
          return (
            <div
              key={getKey(item)}
              role="listitem"
              className="absolute left-0 w-full"
              style={{ top: v.start, height: rowHeight }}
            >
              {renderRow(item)}
            </div>
          );
        })}
      </div>
    </div>
  );
}
