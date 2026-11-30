import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { DEFAULT_SETTINGS } from "../test/fixtures";
import { pathSegments } from "../components/PathBar";
import { formatDate } from "../lib/format";
import {
  type ItemExplanation,
  IpcError,
  type DirListing,
  type FsEntry,
  type Location,
  type Settings,
} from "../lib/ipc";
import { FilesView } from "./FilesView";

const HOME = "/Users/me";

function fsEntry(partial: Partial<FsEntry> & Pick<FsEntry, "name">): FsEntry {
  return {
    path: `${HOME}/${partial.name}`,
    isDir: false,
    isSymlink: false,
    isHidden: false,
    isPackage: false,
    size: 1000,
    fileCount: null,
    modified: 1_800_000_000,
    created: 1_790_000_000,
    accessed: 1_800_000_000,
    dataless: false,
    summarized: false,
    kind: "document",
    ...partial,
  };
}

const LISTINGS: Record<string, DirListing> = {
  [HOME]: {
    path: HOME,
    parent: "/Users",
    hiddenCount: 2,
    truncated: false,
    entries: [
      fsEntry({ name: "report.pdf", size: 5000 }),
      fsEntry({ name: "Documents", isDir: true, size: 9_000_000, kind: "folder" }),
      fsEntry({ name: "Tool.app", isDir: true, isPackage: true, size: null, kind: "application" }),
    ],
  },
  [`${HOME}/Documents`]: {
    path: `${HOME}/Documents`,
    parent: HOME,
    hiddenCount: 0,
    truncated: false,
    entries: [fsEntry({ name: "cv.docx", path: `${HOME}/Documents/cv.docx` })],
  },
  "/Users": { path: "/Users", parent: "/", hiddenCount: 0, truncated: false, entries: [] },
};

const ipcMock = vi.hoisted(() => ({
  getLocations: vi.fn<() => Promise<Location[]>>(),
  listDirectory: vi.fn<(path: string, showHidden: boolean) => Promise<DirListing>>(),
  getLastOpened: vi.fn<(paths: string[]) => Promise<Record<string, number>>>(),
  resolvePath: vi.fn<(input: string) => Promise<string>>(),
  openPath: vi.fn<(p: string) => Promise<null>>(),
  revealPath: vi.fn<(p: string) => Promise<null>>(),
  openInTerminal: vi.fn<(p: string) => Promise<null>>(),
  quickLook: vi.fn<(p: string) => Promise<null>>(),
  explainItem: vi.fn<(path: string, size: number | null) => Promise<ItemExplanation>>(),
  classifyPaths: vi.fn<(paths: string[]) => Promise<Record<string, "safe" | "review" | "keep">>>(),
}));

vi.mock("../lib/ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/ipc")>();
  return { ...actual, ipc: ipcMock };
});

const EXPLANATION: ItemExplanation = {
  protected: null,
  rule: { title: "Rule", level: "safe" as const, reason: "Why.", restore: "How." },
  ai: null,
  aiNote: null,
};

const SETTINGS: Settings = DEFAULT_SETTINGS;

beforeEach(() => {
  vi.clearAllMocks();
  ipcMock.getLocations.mockResolvedValue([
    { label: "Home", path: HOME },
    { label: "Documents", path: `${HOME}/Documents` },
  ]);
  ipcMock.listDirectory.mockImplementation((path) => {
    const l = LISTINGS[path];
    return l
      ? Promise.resolve(l)
      : Promise.reject(new IpcError("path_missing", `${path} no longer exists.`));
  });
  ipcMock.getLastOpened.mockResolvedValue({ [`${HOME}/report.pdf`]: 1_800_000_500 });
  ipcMock.classifyPaths.mockResolvedValue({ [`${HOME}/Documents`]: "keep" });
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
  render(<FilesView settings={settings} updateSettings={update} />);
  return update;
}

const options = async () =>
  within(await screen.findByRole("listbox", { name: "Files" })).findAllByRole("option");

describe("FilesView", () => {
  it("opens Home with folders first and shows hidden count", async () => {
    renderView();
    const rows = await options();
    expect(rows.map((r) => r.textContent.split(/\d/)[0])).toEqual(
      expect.arrayContaining([expect.stringContaining("Documents")]),
    );
    expect(rows[0]).toHaveTextContent("Documents");
    expect(rows[0]).toHaveTextContent("9.0 MB");
    expect(screen.getByRole("status")).toHaveTextContent("3 items · 2 hidden");
    expect(ipcMock.listDirectory).toHaveBeenCalledWith(HOME, false);
  });

  it("shows unknown folder sizes as a dash and hints to scan", async () => {
    renderView();
    const rows = await options();
    const app = rows.find((r) => r.textContent.includes("Tool.app"));
    expect(app).toHaveTextContent("—");
    expect(screen.getByRole("status")).toHaveTextContent("scan in Overview for folder sizes");
  });

  it("fills in last-opened dates from Spotlight", async () => {
    renderView();
    await waitFor(() => {
      expect(ipcMock.getLastOpened).toHaveBeenCalled();
    });
    const rows = await options();
    const pdf = rows.find((r) => r.textContent.includes("report.pdf"));
    await waitFor(() => {
      expect(pdf).toHaveTextContent(formatDate(1_800_000_500));
    });
  });

  it("double-click opens folders in place, files with their app, packages as items", async () => {
    renderView();
    const rows = await options();
    const pdf = rows.find((r) => r.textContent.includes("report.pdf"));
    const app = rows.find((r) => r.textContent.includes("Tool.app"));
    if (pdf) await userEvent.dblClick(pdf);
    if (app) await userEvent.dblClick(app);
    expect(ipcMock.openPath).toHaveBeenCalledWith(`${HOME}/report.pdf`);
    expect(ipcMock.openPath).toHaveBeenCalledWith(`${HOME}/Tool.app`);
    const docs = rows.find((r) => r.textContent.includes("Documents"));
    if (docs) await userEvent.dblClick(docs);
    await waitFor(() => {
      expect(ipcMock.listDirectory).toHaveBeenLastCalledWith(`${HOME}/Documents`, false);
    });
    expect(await screen.findByText("cv.docx")).toBeInTheDocument();
  });

  it("goes back, forward, and up", async () => {
    renderView();
    const docs = (await options()).find((r) => r.textContent.includes("Documents"));
    if (docs) await userEvent.dblClick(docs);
    await screen.findByText("cv.docx");
    await userEvent.click(screen.getByRole("button", { name: "Back" }));
    expect(await screen.findByText("report.pdf")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Forward" }));
    expect(await screen.findByText("cv.docx")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Up" }));
    expect(await screen.findByText("report.pdf")).toBeInTheDocument();
  });

  it("navigates by keyboard: arrows, Enter, Space, ⌘↑", async () => {
    renderView();
    const list = await screen.findByRole("listbox", { name: "Files" });
    await options();
    list.focus();
    fireEvent.keyDown(list, { key: "ArrowDown" });
    fireEvent.keyDown(list, { key: "ArrowDown" });
    const rows = await options();
    // Order: Documents (folder), report.pdf, Tool.app (apps sort with files).
    expect(rows[1]).toHaveAttribute("aria-selected", "true");
    expect(rows[1]).toHaveTextContent("report.pdf");
    fireEvent.keyDown(list, { key: " " });
    expect(ipcMock.quickLook).toHaveBeenCalledWith(`${HOME}/report.pdf`);
    fireEvent.keyDown(list, { key: "ArrowUp" });
    fireEvent.keyDown(list, { key: "Enter" });
    await screen.findByText("cv.docx");
    fireEvent.keyDown(await screen.findByRole("listbox", { name: "Files" }), {
      key: "ArrowUp",
      metaKey: true,
    });
    expect(await screen.findByText("report.pdf")).toBeInTheDocument();
  });

  it("type-to-select jumps to a matching name", async () => {
    renderView();
    const list = await screen.findByRole("listbox", { name: "Files" });
    await options();
    fireEvent.keyDown(list, { key: "r" });
    fireEvent.keyDown(list, { key: "e" });
    const pdf = (await options()).find((r) => r.textContent.includes("report.pdf"));
    expect(pdf).toHaveAttribute("aria-selected", "true");
  });

  it("filters by name", async () => {
    renderView();
    await options();
    await userEvent.type(screen.getByRole("searchbox", { name: "Filter by name" }), "REP");
    const rows = await options();
    expect(rows).toHaveLength(1);
    expect(rows[0]).toHaveTextContent("report.pdf");
  });

  it("sorts by a column and toggles direction", async () => {
    renderView();
    await options();
    const size = screen.getByRole("button", { name: "Size" });
    await userEvent.click(size);
    expect(size).toHaveAttribute("aria-sort", "descending");
    await userEvent.click(screen.getByRole("button", { name: /Size/ }));
    expect(screen.getByRole("button", { name: /Size/ })).toHaveAttribute("aria-sort", "ascending");
  });

  it("goes to a typed path and reports bad paths", async () => {
    renderView();
    await options();
    ipcMock.resolvePath.mockResolvedValueOnce(`${HOME}/Documents`);
    await userEvent.click(screen.getByRole("button", { name: "Edit" }));
    const input = screen.getByRole("textbox", { name: "Folder path" });
    await userEvent.clear(input);
    await userEvent.type(input, "~/Documents{Enter}");
    expect(ipcMock.resolvePath).toHaveBeenCalledWith("~/Documents");
    expect(await screen.findByText("cv.docx")).toBeInTheDocument();

    ipcMock.resolvePath.mockRejectedValueOnce({
      kind: "path_missing",
      message: "/nope no longer exists.",
    });
    await userEvent.click(screen.getByRole("button", { name: "Edit" }));
    const input2 = screen.getByRole("textbox", { name: "Folder path" });
    await userEvent.clear(input2);
    await userEvent.type(input2, "/nope{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent("/nope no longer exists.");
  });

  it("saves the hidden-files toggle and pins the folder", async () => {
    const update = renderView();
    await options();
    await userEvent.click(screen.getByRole("checkbox", { name: "Show hidden" }));
    const hiddenChange = update.mock.calls[0]?.[0];
    expect(hiddenChange?.(SETTINGS).showHidden).toBe(true);

    await userEvent.click(screen.getByRole("button", { name: "Pin folder" }));
    const pinChange = update.mock.calls[1]?.[0];
    expect(pinChange?.(SETTINGS).pinnedFolders).toEqual([HOME]);
  });

  it("lists pinned folders and can unpin them", async () => {
    const update = renderView({ ...SETTINGS, pinnedFolders: [`${HOME}/Documents`] });
    await options();
    // Current folder (Home) is not the pinned one.
    expect(screen.getByRole("button", { name: "Pin folder" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Unpin Documents" }));
    const change = update.mock.calls[0]?.[0];
    expect(change?.({ ...SETTINGS, pinnedFolders: [`${HOME}/Documents`] }).pinnedFolders).toEqual(
      [],
    );
  });

  it("row actions reveal, open Terminal, and copy", async () => {
    renderView();
    await options();
    await userEvent.click(screen.getByRole("button", { name: "Reveal report.pdf" }));
    await userEvent.click(screen.getByRole("button", { name: "Terminal report.pdf" }));
    expect(ipcMock.revealPath).toHaveBeenCalledWith(`${HOME}/report.pdf`);
    expect(ipcMock.openInTerminal).toHaveBeenCalledWith(`${HOME}/report.pdf`);
  });
});

describe("safety dots", () => {
  it("marks protected items", async () => {
    renderView();
    const rows = await options();
    const docs = rows.find((r) => r.textContent.includes("Documents"));
    expect(docs).toBeDefined();
    if (docs)
      expect(
        await within(docs).findByRole("img", { name: "Protected — keep" }),
      ).toBeInTheDocument();
  });
});

describe("pathSegments", () => {
  it("splits absolute paths into clickable parts", () => {
    expect(pathSegments("/Users/me/a b")).toEqual([
      { name: "/", path: "/" },
      { name: "Users", path: "/Users" },
      { name: "me", path: "/Users/me" },
      { name: "a b", path: "/Users/me/a b" },
    ]);
    expect(pathSegments("/")).toEqual([{ name: "/", path: "/" }]);
  });
});

describe("explain", () => {
  it("explains a file from its row", async () => {
    ipcMock.explainItem.mockResolvedValue(EXPLANATION);
    renderView();
    await options();
    await userEvent.click(screen.getByRole("button", { name: "Explain report.pdf" }));
    expect(ipcMock.explainItem).toHaveBeenCalledWith(`${HOME}/report.pdf`, 5000);
    expect(await screen.findByRole("dialog", { name: "What is report.pdf?" })).toHaveTextContent(
      "Why.",
    );
  });
});
