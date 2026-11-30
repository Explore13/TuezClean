/** Display formatting. Sizes use decimal units (1 GB = 1,000,000,000 bytes), matching Finder. */

const UNITS = ["bytes", "KB", "MB", "GB", "TB", "PB"] as const;

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "—";
  if (bytes < 1000) return bytes === 1 ? "1 byte" : `${bytes} bytes`;
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit < UNITS.length - 1) {
    value /= 1000;
    unit += 1;
  }
  const digits = value >= 100 ? 0 : 1;
  return `${value.toFixed(digits)} ${UNITS[unit] ?? "PB"}`;
}

const countFormatter = new Intl.NumberFormat("en-US");

export function formatCount(n: number): string {
  return countFormatter.format(n);
}

/** Share of `part` in `whole` as "42%", "<1%", or "0%". */
export function formatPercent(part: number, whole: number): string {
  if (whole <= 0 || part <= 0) return "0%";
  const pct = (part / whole) * 100;
  if (pct < 1) return "<1%";
  return `${Math.round(pct)}%`;
}

const dateFormatter = new Intl.DateTimeFormat("en-GB", {
  day: "numeric",
  month: "short",
  year: "numeric",
  hour: "2-digit",
  minute: "2-digit",
});

/** Unix seconds → "30 Nov 2026, 19:42". */
export function formatDate(unixSeconds: number | null | undefined): string {
  if (unixSeconds === null || unixSeconds === undefined || unixSeconds <= 0) return "—";
  return dateFormatter.format(new Date(unixSeconds * 1000));
}

/** Unix seconds → "just now", "5 min ago", "3 h ago", "2 days ago". */
export function formatRelative(unixSeconds: number, nowMs: number = Date.now()): string {
  const diff = Math.max(0, Math.round(nowMs / 1000 - unixSeconds));
  if (diff < 60) return "just now";
  if (diff < 3600) return `${Math.floor(diff / 60)} min ago`;
  if (diff < 86_400) return `${Math.floor(diff / 3600)} h ago`;
  const days = Math.floor(diff / 86_400);
  return days === 1 ? "1 day ago" : `${days} days ago`;
}
