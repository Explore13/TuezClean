import type { DuplicateGroup } from "./ipc";

/**
 * Can this copy be selected for removal? Protected copies never; and when no copy is
 * protected, the last unselected copy must stay so one always remains.
 */
export function canSelect(
  group: DuplicateGroup,
  path: string,
  selected: ReadonlySet<string>,
): boolean {
  const file = group.files.find((f) => f.path === path);
  if (!file || file.protected) return false;
  if (selected.has(path)) return true;
  if (group.files.some((f) => f.protected)) return true;
  const unselected = group.files.filter((f) => !selected.has(f.path));
  return unselected.length > 1;
}

/** Select every copy except the one to keep (oldest modified; protected copies are kept anyway). */
export function selectAllButOldest(group: DuplicateGroup): string[] {
  const removable = group.files.filter((f) => !f.protected);
  if (group.files.some((f) => f.protected)) return removable.map((f) => f.path);
  const oldest = [...removable].sort(
    (a, b) => (a.modified ?? Infinity) - (b.modified ?? Infinity),
  )[0];
  return removable.filter((f) => f !== oldest).map((f) => f.path);
}
