import { useState } from "react";
import { copyText } from "../lib/clipboard";
import { ChevronIcon } from "./Icons";

interface Props {
  path: string;
  /** Navigate to a typed/pasted path. Resolves to an error message, or null on success. */
  onSubmit: (input: string) => Promise<string | null>;
  onNavigate: (path: string) => void;
}

/** Split "/Users/me/x" into clickable segments: "/", "Users", "me", "x". */
export function pathSegments(path: string): { name: string; path: string }[] {
  const parts = path.split("/").filter((p) => p !== "");
  const segments = [{ name: "/", path: "/" }];
  let acc = "";
  for (const part of parts) {
    acc += `/${part}`;
    segments.push({ name: part, path: acc });
  }
  return segments;
}

/**
 * Always-visible path: clickable breadcrumbs. Click the empty area (or "Edit") to type or paste a path.
 */
export function PathBar({ path, onSubmit, onNavigate }: Props) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(path);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  async function submit() {
    const message = await onSubmit(draft);
    if (message === null) {
      setEditing(false);
      setError(null);
    } else {
      setError(message);
    }
  }

  if (editing) {
    return (
      <div className="flex min-w-0 flex-1 flex-col">
        <input
          autoFocus
          aria-label="Folder path"
          className="selectable h-7 w-full rounded-md border border-border bg-surface px-2 font-mono text-[12px]"
          value={draft}
          spellCheck={false}
          onChange={(e) => {
            setDraft(e.target.value);
            setError(null);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") void submit();
            if (e.key === "Escape") {
              setEditing(false);
              setError(null);
            }
          }}
          onBlur={() => {
            if (error === null) setEditing(false);
          }}
        />
        {error !== null && (
          <span role="alert" className="mt-0.5 text-[11px] text-keep">
            {error}
          </span>
        )}
      </div>
    );
  }

  const segments = pathSegments(path);
  return (
    <div className="flex min-w-0 flex-1 items-center gap-1">
      <nav
        aria-label="Current path"
        className="flex h-7 min-w-0 flex-1 cursor-text items-center gap-0.5 overflow-hidden rounded-md border border-border bg-surface px-1"
        onClick={(e) => {
          if (e.target === e.currentTarget) {
            setDraft(path);
            setEditing(true);
          }
        }}
      >
        {segments.map((s, i) => (
          <span key={s.path} className="flex shrink-0 items-center gap-0.5 last:shrink">
            {i > 1 && <ChevronIcon className="text-muted" />}
            <button
              type="button"
              className={`truncate rounded px-1 text-[12px] hover:bg-border ${i === segments.length - 1 ? "font-medium" : "text-muted"}`}
              onClick={() => {
                onNavigate(s.path);
              }}
            >
              {s.name}
            </button>
          </span>
        ))}
      </nav>
      <button
        type="button"
        className="h-7 rounded-md px-2 text-[12px] text-muted hover:bg-border hover:text-text"
        onClick={() => {
          setDraft(path);
          setEditing(true);
        }}
      >
        Edit
      </button>
      <button
        type="button"
        className="h-7 w-20 rounded-md px-2 text-[12px] text-muted hover:bg-border hover:text-text"
        onClick={() => {
          void copyText(path).then((ok) => {
            if (!ok) return;
            setCopied(true);
            window.setTimeout(() => {
              setCopied(false);
            }, 1500);
          });
        }}
      >
        {copied ? "Copied" : "Copy path"}
      </button>
    </div>
  );
}
