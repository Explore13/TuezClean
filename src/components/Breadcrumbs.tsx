import type { Crumb } from "../lib/ipc";
import { ChevronIcon } from "./Icons";

interface Props {
  crumbs: Crumb[];
  onSelect: (id: number) => void;
}

/** Clickable path from the scan root to the current folder. The last crumb is the current folder. */
export function Breadcrumbs({ crumbs, onSelect }: Props) {
  return (
    <nav aria-label="Folder path" className="flex min-w-0 flex-wrap items-center gap-0.5">
      {crumbs.map((crumb, i) => {
        const last = i === crumbs.length - 1;
        return (
          <span key={crumb.id} className="flex min-w-0 items-center gap-0.5">
            {i > 0 && <ChevronIcon className="shrink-0 text-muted" />}
            {last ? (
              <span aria-current="page" className="truncate font-medium">
                {crumb.name}
              </span>
            ) : (
              <button
                type="button"
                onClick={() => {
                  onSelect(crumb.id);
                }}
                className="truncate rounded px-1 text-muted hover:bg-border hover:text-text"
              >
                {crumb.name}
              </button>
            )}
          </span>
        );
      })}
    </nav>
  );
}
