import type { Level } from "../lib/ipc";

const LABELS: Record<Level, string> = {
  safe: "Safe to delete",
  review: "Review before deleting",
  keep: "Protected — keep",
};

const COLORS: Record<Level, string> = {
  safe: "bg-safe",
  review: "bg-review",
  keep: "bg-keep",
};

/** 🟢 safe · 🟡 review · 🔴 keep. Empty space when no rule applies. */
export function SafetyDot({ level }: { level: Level | undefined }) {
  if (level === undefined)
    return <span className="inline-block h-2 w-2 shrink-0" aria-hidden="true" />;
  return (
    <span
      role="img"
      aria-label={LABELS[level]}
      title={LABELS[level]}
      className={`inline-block h-2 w-2 shrink-0 rounded-full ${COLORS[level]}`}
    />
  );
}
