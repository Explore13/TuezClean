import { useState } from "react";

interface Props {
  label: string;
  value: number;
  min: number;
  max: number;
  suffix?: string;
  /** Called only with valid whole numbers in range. */
  onCommit: (value: number) => void;
}

/**
 * Whole-number input with its own draft: the user can clear and retype freely;
 * only valid values are committed. Invalid drafts are marked, never saved.
 */
export function NumberField({ label, value, min, max, suffix, onCommit }: Props) {
  const [draft, setDraft] = useState(String(value));
  const parsed = Number(draft);
  const valid = draft.trim() !== "" && Number.isInteger(parsed) && parsed >= min && parsed <= max;
  return (
    <label className="flex items-center gap-1.5">
      <input
        type="number"
        min={min}
        max={max}
        aria-label={label}
        aria-invalid={!valid}
        className={`h-7 w-16 rounded-md border bg-surface px-1.5 ${valid ? "border-border" : "border-keep"}`}
        value={draft}
        onChange={(e) => {
          setDraft(e.target.value);
          const next = Number(e.target.value);
          if (
            e.target.value.trim() !== "" &&
            Number.isInteger(next) &&
            next >= min &&
            next <= max
          ) {
            onCommit(next);
          }
        }}
      />
      {suffix !== undefined && <span>{suffix}</span>}
      {!valid && (
        <span className="text-[11px] text-keep">
          {min}–{max}
        </span>
      )}
    </label>
  );
}
