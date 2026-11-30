import { useEffect, useMemo, useRef, useState } from "react";
import { formatBytes } from "../lib/format";
import { squarify } from "../lib/treemap";

export interface TreemapNode {
  key: string;
  label: string;
  size: number;
  /** Folders can be opened; files and the "Other" group cannot. */
  openable: boolean;
  kind: "folder" | "file" | "other";
  title: string;
}

/** Fixed category order (never cycled): the 8 largest items get slots 1–8, the rest are gray. */
const SERIES = [
  "bg-series-1",
  "bg-series-2",
  "bg-series-3",
  "bg-series-4",
  "bg-series-5",
  "bg-series-6",
  "bg-series-7",
  "bg-series-8",
] as const;

function fillFor(node: TreemapNode, rank: number): string {
  if (node.kind === "other") return "bg-border";
  return SERIES[rank] ?? "bg-muted/35";
}

interface Props {
  nodes: TreemapNode[];
  onOpen: (key: string) => void;
  height?: number;
}

/** Disk map of one folder. Area = size. Click a folder to open it. */
export function Treemap({ nodes, onOpen, height = 240 }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);

  useEffect(() => {
    const el = ref.current;
    if (el === null) return;
    const observer = new ResizeObserver((entries) => {
      const w = entries[0]?.contentRect.width ?? 0;
      setWidth(Math.floor(w));
    });
    observer.observe(el);
    return () => {
      observer.disconnect();
    };
  }, []);

  const cells = useMemo(
    () =>
      squarify(
        nodes.map((n) => ({ value: n.size, data: n })),
        { x: 0, y: 0, width, height },
      ),
    [nodes, width, height],
  );

  return (
    <div
      ref={ref}
      className="relative w-full overflow-hidden rounded-lg border border-border bg-surface"
      style={{ height }}
      role="group"
      aria-label="Disk map"
    >
      {cells.map((cell) => {
        const n = cell.data;
        const rank = nodes.indexOf(n);
        const fill = fillFor(n, rank);
        const showLabel = cell.width > 60 && cell.height > 30;
        const style = {
          left: cell.x,
          top: cell.y,
          // 2px surface gap between cells.
          width: Math.max(0, cell.width - 2),
          height: Math.max(0, cell.height - 2),
        };
        const content = showLabel && (
          // Labels use text colours on a surface chip, never the cell colour (contrast relief).
          <span className="m-1 block max-w-[calc(100%-8px)] rounded bg-surface/85 px-1 py-0.5 text-left text-[11px] leading-tight text-text">
            <span className="block truncate font-medium">{n.label}</span>
            <span className="block truncate text-muted">{formatBytes(n.size)}</span>
          </span>
        );
        return n.openable ? (
          <button
            key={n.key}
            type="button"
            title={n.title}
            aria-label={`Open ${n.label}, ${formatBytes(n.size)}`}
            onClick={() => {
              onOpen(n.key);
            }}
            className={`absolute overflow-hidden rounded-sm transition-opacity hover:opacity-85 ${fill}`}
            style={style}
          >
            {content}
          </button>
        ) : (
          <div
            key={n.key}
            title={n.title}
            className={`absolute overflow-hidden rounded-sm ${fill}`}
            style={style}
          >
            {content}
          </div>
        );
      })}
    </div>
  );
}
