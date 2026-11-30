import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Location, RecentItem, RecentsResult, Settings } from "../lib/ipc";
import { RecentsView } from "./RecentsView";

const HOME = "/Users/me";
const NOW = Math.floor(Date.now() / 1000);

function item(partial: Partial<RecentItem> & Pick<RecentItem, "name">): RecentItem {
  return {
    path: `${HOME}/Documents/${partial.name}`,
    isDir: false,
    isPackage: false,
    size: 1000,
    lastOpened: null,
    modified: NOW - 3600,
    created: NOW - 86_400 * 3,
    added: null,
    kind: "document",
    ...partial,
  };
}

const ITEMS: RecentItem[] = [
  item({ name: "plan.pdf", lastOpened: NOW - 60, size: 2000 }),
  item({
    name: "photo.heic",
    kind: "image",
    size: 9_000_000,
    path: `${HOME}/Downloads/photo.heic`,
    added: NOW - 7200,
  }),
  item({
    name: "Setup.dmg",
    kind: "installer",
    size: 500_000_000,
    path: `${HOME}/Downloads/Setup.dmg`,
  }),
];

let changed: (() => void) | undefined;

const ipcMock = vi.hoisted(() => ({
  getRecents: vi.fn<(rangeDays: number, includeHidden: boolean) => Promise<RecentsResult>>(),
  getLocations: vi.fn<() => Promise<Location[]>>(),
  startRecentsWatch: vi.fn<() => Promise<null>>(),
  stopRecentsWatch: vi.fn<() => Promise<null>>(),
  onRecentsChanged: vi.fn<(h: () => void) => Promise<() => void>>(),
  openPath: vi.fn<(p: string) => Promise<null>>(),
  revealPath: vi.fn<(p: string) => Promise<null>>(),
  openInTerminal: vi.fn<(p: string) => Promise<null>>(),
  quickLook: vi.fn<(p: string) => Promise<null>>(),
  classifyPaths: vi.fn<(paths: string[]) => Promise<Record<string, "safe" | "review" | "keep">>>(),
}));

vi.mock("../lib/ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/ipc")>();
  return { ...actual, ipc: ipcMock };
});

const SETTINGS: Settings = {
  pinnedFolders: [],
  showHidden: false,
  protectedPaths: [],
  allowRealDeleteInDebug: false,
  recents: { sort: "last_opened", descending: true, rangeDays: 7, group: "none" },
};

beforeEach(() => {
  vi.clearAllMocks();
  changed = undefined;
  ipcMock.getRecents.mockResolvedValue({ items: ITEMS, total: 3, truncated: false });
  ipcMock.getLocations.mockResolvedValue([{ label: "Home", path: HOME }]);
  ipcMock.classifyPaths.mockResolvedValue({ [`${HOME}/Downloads/Setup.dmg`]: "review" });
  ipcMock.startRecentsWatch.mockResolvedValue(null);
  ipcMock.stopRecentsWatch.mockResolvedValue(null);
  ipcMock.onRecentsChanged.mockImplementation((h) => {
    changed = h;
    return Promise.resolve(() => undefined);
  });
  for (const fn of [
    ipcMock.openPath,
    ipcMock.revealPath,
    ipcMock.openInTerminal,
    ipcMock.quickLook,
  ]) {
    fn.mockResolvedValue(null);
  }
});

function renderView(settings: Settings = SETTINGS) {
  const update = vi.fn<(change: (s: Settings) => Settings) => Promise<void>>().mockResolvedValue();
  const view = render(<RecentsView settings={settings} updateSettings={update} />);
  return { update, view };
}

const rows = async () =>
  within(await screen.findByRole("listbox", { name: "Recent items" })).findAllByRole("option");

describe("RecentsView", () => {
  it("lists recent items with full paths, newest first by last opened", async () => {
    renderView();
    const list = await rows();
    expect(list[0]).toHaveTextContent("plan.pdf");
    expect(list[0]).toHaveTextContent(`${HOME}/Documents/plan.pdf`);
    expect(screen.getByRole("status")).toHaveTextContent("3 items");
    expect(ipcMock.getRecents).toHaveBeenCalledWith(7, false);
  });

  it("filters by type and location", async () => {
    renderView();
    await rows();
    await userEvent.selectOptions(screen.getByRole("combobox", { name: "Type" }), "image");
    expect((await rows()).map((r) => r.textContent)).toEqual([
      expect.stringContaining("photo.heic"),
    ]);
    await userEvent.selectOptions(screen.getByRole("combobox", { name: "Type" }), "all");
    await userEvent.selectOptions(screen.getByRole("combobox", { name: "Location" }), "Downloads");
    expect(await rows()).toHaveLength(2);
  });

  it("saves sort, direction, grouping and range choices", async () => {
    const { update } = renderView();
    await rows();
    await userEvent.selectOptions(screen.getByRole("combobox", { name: "Sort by" }), "size");
    await userEvent.click(screen.getByRole("button", { name: /Sorted newest/ }));
    await userEvent.selectOptions(screen.getByRole("combobox", { name: "Group" }), "day");
    await userEvent.selectOptions(screen.getByRole("combobox", { name: "Time range" }), "30");
    const results = update.mock.calls.map(([change]) => change(SETTINGS).recents);
    expect(results[0]?.sort).toBe("size");
    expect(results[1]?.descending).toBe(false);
    expect(results[2]?.group).toBe("day");
    expect(results[3]?.rangeDays).toBe(30);
  });

  it("sorts by size when settings say so", async () => {
    renderView({ ...SETTINGS, recents: { ...SETTINGS.recents, sort: "size" } });
    const list = await rows();
    expect(list[0]).toHaveTextContent("Setup.dmg");
    expect(list[2]).toHaveTextContent("plan.pdf");
  });

  it("shows group headers when grouping by type", async () => {
    renderView({ ...SETTINGS, recents: { ...SETTINGS.recents, group: "kind" } });
    await rows();
    const header = (label: string) =>
      screen.getByText(
        (_, el) => el?.getAttribute("role") === "presentation" && el.textContent === label,
      );
    expect(header("Document (1)")).toBeInTheDocument();
    expect(header("Installer (1)")).toBeInTheDocument();
    expect(header("Image (1)")).toBeInTheDocument();
  });

  it("supports a custom number of days", async () => {
    const { update } = renderView({ ...SETTINGS, recents: { ...SETTINGS.recents, rangeDays: 14 } });
    await rows();
    expect(screen.getByRole("combobox", { name: "Time range" })).toHaveValue("custom");
    const days = screen.getByRole("spinbutton", { name: "Custom days" });
    await userEvent.clear(days);
    expect(days).toHaveValue(null); // can be cleared while typing
    expect(days).toHaveAttribute("aria-invalid", "true");
    await userEvent.type(days, "45");
    expect(days).toHaveValue(45);
    const last = update.mock.calls.at(-1)?.[0];
    expect(last?.(SETTINGS).recents.rangeDays).toBe(45);
    await userEvent.clear(days);
    await userEvent.type(days, "999");
    expect(update.mock.calls.at(-1)?.[0](SETTINGS).recents.rangeDays).not.toBe(999);
  });

  it("refreshes live when files change and stops watching on close", async () => {
    const { view } = renderView();
    await rows();
    expect(ipcMock.startRecentsWatch).toHaveBeenCalled();
    await waitFor(() => {
      expect(changed).toBeDefined();
    });
    act(() => {
      changed?.();
    });
    await waitFor(() => {
      expect(ipcMock.getRecents).toHaveBeenCalledTimes(2);
    });
    view.unmount();
    expect(ipcMock.stopRecentsWatch).toHaveBeenCalled();
  });

  it("says when the list was capped", async () => {
    ipcMock.getRecents.mockResolvedValue({ items: ITEMS, total: 12_000, truncated: true });
    renderView();
    await rows();
    expect(screen.getByRole("status")).toHaveTextContent("Newest 3 of 12,000");
  });

  it("opens items and shows errors", async () => {
    renderView();
    const list = await rows();
    const first = list[0];
    if (first) await userEvent.dblClick(first);
    expect(ipcMock.openPath).toHaveBeenCalledWith(`${HOME}/Documents/plan.pdf`);
    ipcMock.revealPath.mockRejectedValueOnce({
      kind: "path_missing",
      message: "plan.pdf no longer exists.",
    });
    await userEvent.click(screen.getByRole("button", { name: "Reveal plan.pdf" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("plan.pdf no longer exists.");
  });
});
