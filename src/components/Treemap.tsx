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

interface Props {
  nodes: TreemapNode[];
  onOpen: (key: string) => void;
  height?: number;
}

const KIND_CLASSES: Record<TreemapNode["kind"], string> = {
  folder: "bg-accent/80 text-on-accent hover:bg-accent",
  file: "bg-muted/40 text-text hover:bg-muted/55",
  other: "bg-border text-muted",
};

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
        const showLabel = cell.width > 60 && cell.height > 30;
        const style = {
          left: cell.x,
          top: cell.y,
          width: Math.max(0, cell.width - 1),
          height: Math.max(0, cell.height - 1),
        };
        const content = showLabel && (
          <span className="block p-1.5 text-left text-[11px] leading-tight">
            <span className="block truncate font-medium">{n.label}</span>
            <span className="block truncate opacity-80">{formatBytes(n.size)}</span>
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
            className={`absolute overflow-hidden rounded-sm transition-colors ${KIND_CLASSES[n.kind]}`}
            style={style}
          >
            {content}
          </button>
        ) : (
          <div
            key={n.key}
            title={n.title}
            className={`absolute overflow-hidden rounded-sm ${KIND_CLASSES[n.kind]}`}
            style={style}
          >
            {content}
          </div>
        );
      })}
    </div>
  );
}
