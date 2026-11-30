import { useEffect, useMemo, useRef, useState } from "react";
import { formatBytes } from "../lib/format";
import type { TrendPoint } from "../lib/ipc";

const HEIGHT = 120;
const PAD = { top: 8, right: 8, bottom: 18, left: 8 };

const dayFormat = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short" });

/**
 * Free space over time (one series): 2px line, recessive grid, crosshair tooltip on hover,
 * and a table view for screen readers and exact values.
 */
export function TrendChart({ points }: { points: TrendPoint[] }) {
  const ref = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  const [hover, setHover] = useState<number | null>(null);
  const [table, setTable] = useState(false);

  useEffect(() => {
    const el = ref.current;
    if (el === null) return;
    const ro = new ResizeObserver((entries) => {
      setWidth(Math.floor(entries[0]?.contentRect.width ?? 0));
    });
    ro.observe(el);
    return () => {
      ro.disconnect();
    };
  }, []);

  const geometry = useMemo(() => {
    if (points.length < 2 || width === 0) return null;
    const first = points[0];
    const last = points[points.length - 1];
    if (!first || !last) return null;
    const t0 = first.time;
    const t1 = Math.max(last.time, t0 + 1);
    const maxTotal = Math.max(...points.map((p) => p.totalBytes), 1);
    const plotW = width - PAD.left - PAD.right;
    const plotH = HEIGHT - PAD.top - PAD.bottom;
    const x = (t: number) => PAD.left + ((t - t0) / (t1 - t0)) * plotW;
    const y = (v: number) => PAD.top + plotH - (v / maxTotal) * plotH;
    const coords = points.map((p) => ({ x: x(p.time), y: y(p.availableBytes), p }));
    const d = coords
      .map((c, i) => `${i === 0 ? "M" : "L"}${c.x.toFixed(1)},${c.y.toFixed(1)}`)
      .join(" ");
    return { coords, d, plotH, baseline: PAD.top + plotH };
  }, [points, width]);

  if (points.length < 2) {
    return (
      <p className="text-[12px] text-muted">
        Free-space history appears here after DiskPilot has run for a couple of days.
      </p>
    );
  }

  const active = hover !== null ? geometry?.coords[hover] : undefined;
  const latest = points[points.length - 1];

  return (
    <figure aria-label="Free space over time" className="m-0">
      <figcaption className="mb-1 flex items-baseline gap-2 text-[12px]">
        <span className="font-medium">Free space, last {points.length} days</span>
        {latest && <span className="text-muted">now {formatBytes(latest.availableBytes)}</span>}
        <button
          type="button"
          className="ml-auto rounded px-1.5 text-muted hover:bg-border hover:text-text"
          aria-pressed={table}
          onClick={() => {
            setTable((t) => !t);
          }}
        >
          {table ? "Show chart" : "Show as table"}
        </button>
      </figcaption>
      {table ? (
        <div className="max-h-40 overflow-auto">
          <table className="w-full text-[12px]">
            <thead>
              <tr className="text-left text-muted">
                <th className="font-normal">Day</th>
                <th className="text-right font-normal">Free</th>
              </tr>
            </thead>
            <tbody>
              {[...points].reverse().map((p) => (
                <tr key={p.time}>
                  <td>{dayFormat.format(new Date(p.time * 1000))}</td>
                  <td className="text-right tabular-nums">{formatBytes(p.availableBytes)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : (
        <div
          ref={ref}
          className="relative"
          style={{ height: HEIGHT }}
          onMouseLeave={() => {
            setHover(null);
          }}
          onMouseMove={(e) => {
            if (!geometry) return;
            const rect = e.currentTarget.getBoundingClientRect();
            const mx = e.clientX - rect.left;
            let best = 0;
            geometry.coords.forEach((c, i) => {
              const b = geometry.coords[best];
              if (b && Math.abs(c.x - mx) < Math.abs(b.x - mx)) best = i;
            });
            setHover(best);
          }}
        >
          {geometry && (
            <svg
              width={width}
              height={HEIGHT}
              role="img"
              aria-label="Line chart of free space per day"
            >
              <line
                x1={PAD.left}
                x2={width - PAD.right}
                y1={geometry.baseline}
                y2={geometry.baseline}
                className="stroke-border"
                strokeWidth={1}
              />
              <path
                d={geometry.d}
                fill="none"
                className="stroke-chart"
                strokeWidth={2}
                strokeLinejoin="round"
                strokeLinecap="round"
              />
              {active && (
                <>
                  <line
                    x1={active.x}
                    x2={active.x}
                    y1={PAD.top}
                    y2={geometry.baseline}
                    className="stroke-muted"
                    strokeWidth={1}
                    strokeDasharray="3 3"
                  />
                  <circle
                    cx={active.x}
                    cy={active.y}
                    r={4}
                    className="fill-chart stroke-surface"
                    strokeWidth={2}
                  />
                </>
              )}
              <text x={PAD.left} y={HEIGHT - 4} className="fill-muted text-[10px]">
                {points[0] && dayFormat.format(new Date(points[0].time * 1000))}
              </text>
              <text
                x={width - PAD.right}
                y={HEIGHT - 4}
                textAnchor="end"
                className="fill-muted text-[10px]"
              >
                {latest && dayFormat.format(new Date(latest.time * 1000))}
              </text>
            </svg>
          )}
          {active && (
            <div
              role="tooltip"
              className="pointer-events-none absolute top-0 rounded-md border border-border bg-surface px-2 py-1 text-[11px] shadow-sm"
              style={{ left: Math.min(Math.max(active.x - 50, 0), Math.max(width - 110, 0)) }}
            >
              <span className="block text-muted">
                {dayFormat.format(new Date(active.p.time * 1000))}
              </span>
              <span className="font-medium tabular-nums">
                {formatBytes(active.p.availableBytes)} free
              </span>
            </div>
          )}
        </div>
      )}
    </figure>
  );
}
