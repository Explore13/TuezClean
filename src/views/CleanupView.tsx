import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Button } from "../components/Button";
import { ConfirmDeleteFlow } from "../components/ConfirmDeleteFlow";
import { ExplainButton, useExplain } from "../components/ExplainDialog";
import { DevToolsPanel } from "./DevToolsPanel";
import { SafetyDot } from "../components/SafetyDot";
import { VirtualRows } from "../components/VirtualRows";
import { formatBytes, formatCount, formatDate, formatRelative } from "../lib/format";
import {
  ipc,
  toIpcError,
  type Category,
  type Level,
  type Settings,
  type Suggestion,
} from "../lib/ipc";

interface Props {
  settings: Settings;
  updateSettings: (change: (s: Settings) => Settings) => Promise<void>;
}

type Tab = Level | "dev";

const TABS: { key: Tab; label: string }[] = [
  { key: "safe", label: "Safe to clean" },
  { key: "review", label: "Review" },
  { key: "dev", label: "Developer tools" },
  { key: "keep", label: "Keep" },
];

const ITEM_HEIGHT = 44;

/** Suggestions from the last scan, grouped by rule: 🟢 safe, 🟡 review, 🔴 keep (explanations only). */
export function CleanupView({ settings, updateSettings }: Props) {
  /** undefined = loading, null = no scan yet. */
  const [categories, setCategories] = useState<Category[] | null | undefined>(undefined);
  const [tab, setTab] = useState<Tab>("safe");
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [deleting, setDeleting] = useState<string[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(
    () =>
      ipc
        .getSuggestions()
        .then((c) => {
          setCategories(c);
          setError(null);
        })
        .catch((err: unknown) => {
          setError(toIpcError(err).message);
        }),
    [],
  );

  useEffect(() => {
    void load();
  }, [load]);

  const visible = useMemo(
    () => (categories ?? []).filter((c) => c.level === tab),
    [categories, tab],
  );
  const sizeOf = useMemo(() => {
    const map = new Map<string, number>();
    for (const c of categories ?? []) for (const i of c.items) map.set(i.path, i.size);
    return map;
  }, [categories]);
  const selectedSize = [...selected].reduce((sum, p) => sum + (sizeOf.get(p) ?? 0), 0);

  const explainer = useExplain();
  const explainSuggestion = (item: Suggestion) => {
    explainer.open({ path: item.path, name: item.name, size: item.size });
  };

  const ignore = (path: string) => {
    toggle([path], false);
    void updateSettings((s) => ({ ...s, ignoredPaths: [...s.ignoredPaths, path] })).then(load);
  };

  const toggle = (paths: string[], on: boolean) => {
    setSelected((s) => {
      const next = new Set(s);
      for (const p of paths) {
        if (on) next.add(p);
        else next.delete(p);
      }
      return next;
    });
  };

  return (
    <main className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-3 p-3 pb-2">
        <h1 className="text-lg font-semibold">Clean up</h1>
        <div role="tablist" className="flex gap-1">
          {TABS.map((t) => (
            <button
              key={t.key}
              type="button"
              role="tab"
              aria-selected={tab === t.key}
              className={`flex items-center gap-1.5 rounded-md px-2.5 py-1 ${tab === t.key ? "bg-border font-medium" : "text-muted hover:text-text"}`}
              onClick={() => {
                setTab(t.key);
                setSelected(new Set());
              }}
            >
              {t.key !== "dev" && <SafetyDot level={t.key} />}
              {t.label}
              {(t.key === "safe" || t.key === "review") && categories && (
                <span className="text-[11px] text-muted">
                  {formatBytes(
                    categories.filter((c) => c.level === t.key).reduce((s, c) => s + c.total, 0),
                  )}
                </span>
              )}
            </button>
          ))}
        </div>
      </div>

      {error !== null && (
        <p
          role="alert"
          className="mx-3 mb-2 rounded-md border border-keep/40 px-3 py-1.5 text-keep"
        >
          {error}
        </p>
      )}

      <div className="min-h-0 flex-1 overflow-auto px-3 pb-3">
        {tab === "keep" ? (
          <KeepPanel settings={settings} updateSettings={updateSettings} />
        ) : tab === "dev" ? (
          <DevToolsPanel />
        ) : categories === undefined ? (
          <p className="p-4 text-muted" role="status">
            Finding things to clean…
          </p>
        ) : categories === null ? (
          <p className="p-4 text-muted">
            Run a scan in Overview first. DiskPilot suggests cleanups from the scan.
          </p>
        ) : visible.length === 0 ? (
          <p className="p-4 text-muted">Nothing here right now.</p>
        ) : (
          <div className="space-y-3">
            {visible.map((c) => (
              <CategoryCard
                key={c.ruleId}
                category={c}
                selected={selected}
                expanded={expanded.has(c.ruleId)}
                onExpand={() => {
                  setExpanded((e) => {
                    const next = new Set(e);
                    if (next.has(c.ruleId)) next.delete(c.ruleId);
                    else next.add(c.ruleId);
                    return next;
                  });
                }}
                onToggle={toggle}
                onIgnore={ignore}
                onExplain={explainSuggestion}
              />
            ))}
          </div>
        )}
      </div>

      {(tab === "safe" || tab === "review") && selected.size > 0 && (
        <div
          className="flex items-center gap-3 border-t border-border bg-surface px-4 py-2"
          role="region"
          aria-label="Selection"
        >
          <span className="font-medium">
            Selected {formatCount(selected.size)} · {formatBytes(selectedSize)}
          </span>
          <Button
            className="ml-auto"
            onClick={() => {
              setSelected(new Set());
            }}
          >
            Clear
          </Button>
          <Button
            variant="destructive"
            onClick={() => {
              setDeleting([...selected]);
            }}
          >
            Remove selected…
          </Button>
        </div>
      )}

      {explainer.dialog}
      {deleting && (
        <ConfirmDeleteFlow
          paths={deleting}
          onClose={(result) => {
            setDeleting(null);
            if (result) {
              setSelected(new Set());
              void load();
            }
          }}
        />
      )}
    </main>
  );
}

function CategoryCard({
  category,
  selected,
  expanded,
  onExpand,
  onToggle,
  onIgnore,
  onExplain,
}: {
  category: Category;
  selected: Set<string>;
  expanded: boolean;
  onExpand: () => void;
  onToggle: (paths: string[], on: boolean) => void;
  onIgnore: (path: string) => void;
  onExplain: (item: Suggestion) => void;
}) {
  const paths = useMemo(() => category.items.map((i) => i.path), [category.items]);
  const count = paths.filter((p) => selected.has(p)).length;
  const all = count === paths.length;
  const box = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (box.current) box.current.indeterminate = count > 0 && !all;
  }, [count, all]);

  return (
    <section className="rounded-lg border border-border bg-surface" aria-label={category.title}>
      <div className="flex items-start gap-3 p-3">
        <input
          ref={box}
          type="checkbox"
          className="mt-1"
          aria-label={`Select all ${category.title}`}
          checked={all}
          onChange={(e) => {
            onToggle(paths, e.target.checked);
          }}
        />
        <div className="min-w-0 flex-1">
          <div className="flex items-baseline gap-2">
            <SafetyDot level={category.level} />
            <h2 className="font-semibold">{category.title}</h2>
            <span className="text-muted">
              {formatCount(category.items.length)} · {formatBytes(category.total)}
            </span>
          </div>
          <p className="mt-0.5 text-muted">{category.reason}</p>
          <p className="text-[12px] text-muted">To get it back: {category.restore}</p>
        </div>
        <button
          type="button"
          className="shrink-0 rounded px-2 py-0.5 text-[12px] text-muted hover:bg-border hover:text-text"
          aria-expanded={expanded}
          onClick={onExpand}
        >
          {expanded ? "Hide items" : "Show items"}
        </button>
      </div>
      {expanded && (
        <div className="border-t border-border">
          <VirtualRows
            label={`${category.title} items`}
            items={category.items}
            rowHeight={ITEM_HEIGHT}
            height={320}
            getKey={(i) => i.path}
            renderRow={(item) => (
              <SuggestionRow
                item={item}
                checked={selected.has(item.path)}
                onToggle={onToggle}
                onIgnore={onIgnore}
                onExplain={onExplain}
              />
            )}
          />
        </div>
      )}
    </section>
  );
}

function SuggestionRow({
  item,
  checked,
  onToggle,
  onIgnore,
  onExplain,
}: {
  item: Suggestion;
  checked: boolean;
  onToggle: (paths: string[], on: boolean) => void;
  onIgnore: (path: string) => void;
  onExplain: (item: Suggestion) => void;
}) {
  return (
    <label className="flex h-full items-center gap-3 border-b border-border px-3 hover:bg-bg">
      <input
        type="checkbox"
        aria-label={`Select ${item.path}`}
        checked={checked}
        onChange={(e) => {
          onToggle([item.path], e.target.checked);
        }}
      />
      <span className="min-w-0 flex-1">
        <span className="block truncate font-medium">{item.name}</span>
        <span className="selectable block truncate text-[11px] text-muted" title={item.path}>
          {item.path}
        </span>
      </span>
      <span className="shrink-0 text-[12px] text-muted">
        {item.lastActivity !== null
          ? `Project changed ${formatRelative(item.lastActivity)}`
          : `Modified ${formatDate(item.modified)}`}
      </span>
      <span className="w-20 shrink-0 text-right tabular-nums">{formatBytes(item.size)}</span>
      <ExplainButton
        name={item.name}
        onClick={() => {
          onExplain(item);
        }}
      />
      <button
        type="button"
        className="shrink-0 rounded px-2 py-0.5 text-[12px] text-muted hover:bg-border hover:text-text"
        aria-label={`Ignore ${item.path}`}
        title="Never suggest this again"
        onClick={() => {
          onIgnore(item.path);
        }}
      >
        Ignore
      </button>
    </label>
  );
}

const PROTECTED_EXPLAINED: { title: string; detail: string }[] = [
  { title: "macOS system", detail: "/System, /usr, /Library, /private and other system folders." },
  {
    title: "Main folders",
    detail:
      "Your home folder, Desktop, Documents, Downloads, Library and similar — their contents can be reviewed, the folders stay.",
  },
  {
    title: "Keys and secrets",
    detail: "~/.ssh, ~/.aws, ~/.oci, Keychains, .env files, and folders that contain them.",
  },
  {
    title: "Code projects",
    detail:
      "Anything in a git project except cache and build folders (node_modules, .next, target…).",
  },
  {
    title: "Personal libraries",
    detail: "Photos, Mail, Messages, Notes, Contacts, Calendar, Music.",
  },
  {
    title: "Cloud folders",
    detail:
      "Google Drive, iCloud Drive and other cloud folders — deleting there deletes in the cloud.",
  },
  { title: "In use", detail: "Files open in an app, and apps that are running." },
];

function KeepPanel({ settings, updateSettings }: Props) {
  const [draft, setDraft] = useState("");
  const [error, setError] = useState<string | null>(null);

  async function add() {
    setError(null);
    try {
      const path = await ipc.resolvePath(draft);
      if (!settings.protectedPaths.includes(path)) {
        await updateSettings((s) => ({ ...s, protectedPaths: [...s.protectedPaths, path] }));
      }
      setDraft("");
    } catch (err) {
      setError(toIpcError(err).message);
    }
  }

  return (
    <div className="max-w-2xl space-y-4">
      <p className="text-muted">
        DiskPilot never removes these. Trying to shows an alert explaining why. This is enforced in
        the app’s core, not just hidden in the interface.
      </p>
      <ul className="space-y-2">
        {PROTECTED_EXPLAINED.map((p) => (
          <li key={p.title} className="flex gap-2">
            <SafetyDot level="keep" />
            <span>
              <span className="font-medium">{p.title}.</span>{" "}
              <span className="text-muted">{p.detail}</span>
            </span>
          </li>
        ))}
      </ul>
      <section
        aria-label="Your protected folders"
        className="rounded-lg border border-border bg-surface p-3"
      >
        <h2 className="mb-2 font-semibold">Your protected folders</h2>
        {settings.protectedPaths.length === 0 ? (
          <p className="mb-2 text-muted">
            None yet. Add folders you never want DiskPilot to touch.
          </p>
        ) : (
          <ul className="mb-2 space-y-1">
            {settings.protectedPaths.map((p) => (
              <li key={p} className="flex items-center gap-2">
                <span className="selectable min-w-0 flex-1 truncate" title={p}>
                  {p}
                </span>
                <button
                  type="button"
                  className="rounded px-2 text-[12px] text-muted hover:bg-border hover:text-text"
                  aria-label={`Stop protecting ${p}`}
                  onClick={() => {
                    void updateSettings((s) => ({
                      ...s,
                      protectedPaths: s.protectedPaths.filter((x) => x !== p),
                    }));
                  }}
                >
                  Remove
                </button>
              </li>
            ))}
          </ul>
        )}
        <div className="flex gap-2">
          <input
            aria-label="Folder to protect"
            placeholder="~/Workspace/Office"
            className="selectable h-7 flex-1 rounded-md border border-border bg-surface px-2"
            value={draft}
            onChange={(e) => {
              setDraft(e.target.value);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter") void add();
            }}
          />
          <Button onClick={() => void add()} disabled={draft.trim() === ""}>
            Protect
          </Button>
        </div>
        {error !== null && (
          <p role="alert" className="mt-1 text-[12px] text-keep">
            {error}
          </p>
        )}
      </section>
    </div>
  );
}
