import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  Crumb,
  ItemExplanation,
  EntryView,
  ScanFinished,
  ScanProgress,
  ScanState,
  ScanSummary,
  VolumeUsage,
} from "../lib/ipc";
import { DEFAULT_SETTINGS } from "../test/fixtures";
import { OverviewView } from "./OverviewView";

function entry(partial: Partial<EntryView> & Pick<EntryView, "id" | "name">): EntryView {
  return {
    parentId: 1,
    path: `/Users/me/${partial.name}`,
    isDir: false,
    size: 1000,
    logicalSize: 1000,
    fileCount: 1,
    modified: 1_800_000_000,
    created: 1_800_000_000,
    accessed: 1_800_000_000,
    dataless: false,
    unreadable: false,
    otherVolume: false,
    summarized: false,
    ...partial,
  };
}

const ROOT = entry({
  id: 1,
  name: "This Mac",
  parentId: null,
  path: "/",
  isDir: true,
  size: 10_000_000,
  fileCount: 3,
});
const USERS = entry({
  id: 2,
  name: "Users",
  path: "/Users",
  isDir: true,
  size: 7_000_000,
  fileCount: 2,
});
const APPS = entry({
  id: 3,
  name: "Applications",
  path: "/Applications",
  isDir: true,
  size: 2_500_000,
});
const BIG = entry({
  id: 4,
  parentId: 2,
  name: "movie.mov",
  path: "/Users/me/movie.mov",
  size: 6_000_000,
});

const SUMMARY: ScanSummary = {
  rootId: 1,
  rootDisplay: "This Mac",
  startedAt: 1_800_000_000,
  finishedAt: 1_800_000_060,
  errorCount: 0,
  totalSize: 10_000_000,
  fileCount: 3,
};

const handlers: {
  progress?: (p: ScanProgress) => void;
  finished?: (f: ScanFinished) => void;
} = {};

const ipcMock = vi.hoisted(() => ({
  getVolumeUsage: vi.fn<() => Promise<VolumeUsage>>(),
  getScanSummary: vi.fn<() => Promise<ScanSummary | null>>(),
  getScanState: vi.fn<() => Promise<ScanState>>(),
  getEntry: vi.fn<(id: number) => Promise<EntryView>>(),
  getAncestors: vi.fn<(id: number) => Promise<Crumb[]>>(),
  getChildren: vi.fn<(id: number, limit: number) => Promise<EntryView[]>>(),
  getLargestFiles: vi.fn<(limit: number) => Promise<EntryView[]>>(),
  revealInFinder: vi.fn<(id: number) => Promise<null>>(),
  startScan: vi.fn<() => Promise<null>>(),
  cancelScan: vi.fn<() => Promise<null>>(),
  onScanProgress: vi.fn<(h: (p: ScanProgress) => void) => Promise<() => void>>(),
  onScanFinished: vi.fn<(h: (f: ScanFinished) => void) => Promise<() => void>>(),
  getUnreadableFolders: vi.fn<() => Promise<string[] | null>>(),
  getTrend: vi.fn<() => Promise<{ time: number; totalBytes: number; availableBytes: number }[]>>(),
  explainItem: vi.fn<(p: string, s: number | null) => Promise<ItemExplanation>>(),
}));

vi.mock("../lib/ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/ipc")>();
  return { ...actual, ipc: ipcMock };
});

function setupIndex() {
  const entries = new Map([ROOT, USERS, APPS, BIG].map((e) => [e.id, e]));
  ipcMock.getScanSummary.mockResolvedValue(SUMMARY);
  ipcMock.getEntry.mockImplementation((id) => {
    const e = entries.get(id);
    return e ? Promise.resolve(e) : Promise.reject(new Error("missing"));
  });
  ipcMock.getAncestors.mockImplementation((id) =>
    Promise.resolve(
      id === 1
        ? [{ id: 1, name: "This Mac" }]
        : [
            { id: 1, name: "This Mac" },
            { id, name: entries.get(id)?.name ?? "?" },
          ],
    ),
  );
  ipcMock.getChildren.mockImplementation((id) =>
    Promise.resolve(id === 1 ? [USERS, APPS] : id === 2 ? [BIG] : []),
  );
  ipcMock.getLargestFiles.mockResolvedValue([BIG]);
}

beforeEach(() => {
  vi.clearAllMocks();
  ipcMock.getTrend.mockResolvedValue([]);
  delete handlers.progress;
  delete handlers.finished;
  ipcMock.getVolumeUsage.mockResolvedValue({
    totalBytes: 994_000_000_000,
    availableBytes: 286_000_000_000,
  });
  ipcMock.getScanState.mockResolvedValue({ running: false, progress: null });
  ipcMock.startScan.mockResolvedValue(null);
  ipcMock.cancelScan.mockResolvedValue(null);
  ipcMock.revealInFinder.mockResolvedValue(null);
  ipcMock.onScanProgress.mockImplementation((h) => {
    handlers.progress = h;
    return Promise.resolve(() => undefined);
  });
  ipcMock.onScanFinished.mockImplementation((h) => {
    handlers.finished = h;
    return Promise.resolve(() => undefined);
  });
});

describe("OverviewView", () => {
  it("shows disk usage", async () => {
    ipcMock.getScanSummary.mockResolvedValue(null);
    render(<OverviewView />);
    expect(await screen.findByText("286 GB free of 994 GB")).toBeInTheDocument();
  });

  it("offers a first scan when no index exists", async () => {
    ipcMock.getScanSummary.mockResolvedValue(null);
    render(<OverviewView />);
    await userEvent.click(await screen.findByRole("button", { name: "Scan this Mac" }));
    expect(ipcMock.startScan).toHaveBeenCalledOnce();
  });

  it("shows live progress and can cancel", async () => {
    ipcMock.getScanSummary.mockResolvedValue(null);
    render(<OverviewView />);
    await waitFor(() => {
      expect(handlers.progress).toBeDefined();
    });
    act(() => {
      handlers.progress?.({
        files: 12_345,
        dirs: 10,
        bytes: 5_000_000_000,
        errors: 0,
        currentPath: "/Users/me/Library",
      });
    });
    expect(screen.getByText("12,345 files · 5.0 GB")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(ipcMock.cancelScan).toHaveBeenCalledOnce();
  });

  it("lists the root folder largest first with sizes and paths", async () => {
    setupIndex();
    render(<OverviewView />);
    const list = await screen.findByRole("list", { name: "Folder contents" });
    const rows = await within(list).findAllByRole("listitem");
    expect(rows[0]).toHaveTextContent("Users");
    expect(rows[0]).toHaveTextContent("7.0 MB");
    expect(rows[0]).toHaveTextContent("70%");
    expect(rows[1]).toHaveTextContent("/Applications");
  });

  it("opens a folder from the list and updates the breadcrumbs", async () => {
    setupIndex();
    render(<OverviewView />);
    const list = await screen.findByRole("list", { name: "Folder contents" });
    await userEvent.click(await within(list).findByRole("button", { name: "Users" }));
    await waitFor(() => {
      expect(ipcMock.getChildren).toHaveBeenCalledWith(2, 2000);
    });
    const crumbs = await screen.findByRole("navigation", { name: "Folder path" });
    await waitFor(() => {
      expect(within(crumbs).getByText("Users")).toHaveAttribute("aria-current", "page");
    });
    await userEvent.click(within(crumbs).getByRole("button", { name: "This Mac" }));
    await waitFor(() => {
      expect(ipcMock.getChildren).toHaveBeenLastCalledWith(1, 2000);
    });
  });

  it("opens a folder from the disk map", async () => {
    setupIndex();
    render(<OverviewView />);
    const map = await screen.findByRole("group", { name: "Disk map" });
    await userEvent.click(await within(map).findByRole("button", { name: /Open Users/ }));
    await waitFor(() => {
      expect(ipcMock.getChildren).toHaveBeenCalledWith(2, 2000);
    });
  });

  it("shows the largest files across the Mac", async () => {
    setupIndex();
    render(<OverviewView />);
    await userEvent.click(await screen.findByRole("tab", { name: "Largest files" }));
    const list = await screen.findByRole("list", { name: "Largest files" });
    expect(await within(list).findByText("movie.mov")).toBeInTheDocument();
    expect(ipcMock.getLargestFiles).toHaveBeenCalledWith(200);
  });

  it("reveals an item in Finder by id", async () => {
    setupIndex();
    render(<OverviewView />);
    await userEvent.click(await screen.findByRole("button", { name: "Reveal Users in Finder" }));
    expect(ipcMock.revealInFinder).toHaveBeenCalledWith(2);
  });

  it("shows errors in plain language", async () => {
    setupIndex();
    ipcMock.getChildren.mockRejectedValue({
      kind: "no_index",
      message: "No scan yet. Run a scan first.",
    });
    render(<OverviewView />);
    expect(await screen.findByRole("alert")).toHaveTextContent("No scan yet. Run a scan first.");
  });

  it("reloads results when a scan completes", async () => {
    ipcMock.getScanSummary.mockResolvedValue(null);
    render(<OverviewView />);
    await screen.findByRole("button", { name: "Scan this Mac" });
    setupIndex();
    await waitFor(() => {
      expect(handlers.finished).toBeDefined();
    });
    act(() => {
      handlers.finished?.({ status: "completed" });
    });
    expect(await screen.findByRole("list", { name: "Folder contents" })).toBeInTheDocument();
  });

  it("keeps previous results when a scan is cancelled", async () => {
    setupIndex();
    render(<OverviewView />);
    await screen.findByRole("list", { name: "Folder contents" });
    await waitFor(() => {
      expect(handlers.finished).toBeDefined();
    });
    act(() => {
      handlers.finished?.({ status: "cancelled" });
    });
    expect(screen.getByText("Scan cancelled. Previous results are kept.")).toBeInTheDocument();
    expect(screen.getByRole("list", { name: "Folder contents" })).toBeInTheDocument();
  });
});

describe("cache folders", () => {
  it("are shown with a Cache badge and cannot be opened", async () => {
    setupIndex();
    const cache = entry({
      id: 9,
      name: "node_modules",
      isDir: true,
      summarized: true,
      size: 400_000,
      fileCount: 5000,
    });
    ipcMock.getChildren.mockResolvedValue([USERS, cache]);
    render(<OverviewView />);
    const list = await screen.findByRole("list", { name: "Folder contents" });
    const rows = await within(list).findAllByRole("listitem");
    const row = rows.find((r) => r.textContent.includes("node_modules"));
    expect(row).toBeDefined();
    if (!row) return;
    expect(within(row).getByText("Cache")).toBeInTheDocument();
    expect(within(row).queryByRole("button", { name: "node_modules" })).not.toBeInTheDocument();
  });
});

describe("smart extras", () => {
  it("shows free-space history with a table view", async () => {
    setupIndex();
    ipcMock.getTrend.mockResolvedValue([
      { time: 1_800_000_000, totalBytes: 1_000_000_000_000, availableBytes: 300_000_000_000 },
      { time: 1_800_086_400, totalBytes: 1_000_000_000_000, availableBytes: 280_000_000_000 },
    ]);
    render(<OverviewView />);
    const chart = await screen.findByRole("figure", { name: "Free space over time" });
    expect(chart).toHaveTextContent("now 280 GB");
    await userEvent.click(within(chart).getByRole("button", { name: "Show as table" }));
    expect(within(chart).getByRole("table")).toHaveTextContent("300 GB");
  });

  it("explains a folder only when Ask AI is on", async () => {
    setupIndex();
    ipcMock.explainItem.mockResolvedValue({
      protected: null,
      rule: null,
      ai: {
        level: "safe",
        what: "Build cache.",
        risk: "Next build is slower.",
        breaks: "Nothing.",
        unaffected: "Your code.",
        restore: "Build again.",
        model: "qwen3.5:latest",
      },
      aiNote: null,
    });
    const { unmount } = render(<OverviewView />);
    await screen.findByRole("list", { name: "Folder contents" });
    expect(screen.queryByRole("button", { name: "Explain Users" })).not.toBeInTheDocument();
    unmount();
    render(
      <OverviewView
        settings={{ ...DEFAULT_SETTINGS, aiEnabled: true, aiModel: "qwen3.5:latest" }}
      />,
    );
    await userEvent.click(await screen.findByRole("button", { name: "Explain Users" }));
    expect(ipcMock.explainItem).toHaveBeenCalledWith("/Users", 7_000_000);
    const dialog = await screen.findByRole("dialog", { name: "What is Users?" });
    expect(await within(dialog).findByText("Build cache.")).toBeInTheDocument();
    expect(dialog).toHaveTextContent("only names and sizes were shared");
    expect(dialog).toHaveTextContent("Could stop working");
  });
});

describe("unreadable folders", () => {
  it("lists them with an explanation", async () => {
    setupIndex();
    ipcMock.getScanSummary.mockResolvedValue({ ...SUMMARY, errorCount: 2 });
    ipcMock.getUnreadableFolders.mockResolvedValue(["/private/var/db/x", "/Users/other"]);
    render(<OverviewView />);
    await userEvent.click(await screen.findByRole("button", { name: "2 folders not readable" }));
    const dialog = await screen.findByRole("dialog", { name: "Folders DiskPilot could not read" });
    expect(dialog).toHaveTextContent("This is normal");
    expect(
      await within(dialog).findByRole("list", { name: "Unreadable folders" }),
    ).toHaveTextContent("/Users/other");
  });
});
