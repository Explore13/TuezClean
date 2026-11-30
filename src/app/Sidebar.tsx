export interface NavItem<K extends string> {
  key: K;
  label: string;
}

interface Props<K extends string> {
  items: readonly NavItem<K>[];
  active: K;
  onSelect: (key: K) => void;
}

/** Left navigation. Lists only screens that exist. */
export function Sidebar<K extends string>({ items, active, onSelect }: Props<K>) {
  return (
    <nav aria-label="Sections" className="flex w-48 shrink-0 flex-col gap-0.5 bg-sidebar p-2 pt-0">
      <p className="px-2 pb-2 text-[11px] font-semibold tracking-wide text-muted uppercase">
        DiskPilot
      </p>
      {items.map((item) => (
        <button
          key={item.key}
          type="button"
          aria-current={item.key === active ? "page" : undefined}
          onClick={() => {
            onSelect(item.key);
          }}
          className={`rounded-md px-2 py-1 text-left ${
            item.key === active ? "bg-accent text-on-accent" : "hover:bg-border"
          }`}
        >
          {item.label}
        </button>
      ))}
    </nav>
  );
}
