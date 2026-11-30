import { formatBytes, formatPercent } from "../lib/format";
import type { VolumeUsage } from "../lib/ipc";

/** Disk capacity summary: one bar and one sentence. */
export function UsageBar({ usage }: { usage: VolumeUsage }) {
  const used = Math.max(0, usage.totalBytes - usage.availableBytes);
  const usedPct = usage.totalBytes > 0 ? (used / usage.totalBytes) * 100 : 0;
  return (
    <div>
      <div className="flex items-baseline justify-between gap-4">
        <span className="font-medium">
          {formatBytes(usage.availableBytes)} free of {formatBytes(usage.totalBytes)}
        </span>
        <span className="text-muted">{formatPercent(used, usage.totalBytes)} used</span>
      </div>
      <div
        className="mt-2 h-2 overflow-hidden rounded-full bg-border"
        role="meter"
        aria-label="Disk used"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(usedPct)}
      >
        <div className="h-full rounded-full bg-accent" style={{ width: `${usedPct}%` }} />
      </div>
    </div>
  );
}
