import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { BuildInfo, Category, RecentsResult, Settings, VolumeStatus } from "../lib/ipc";
import { DEFAULT_SETTINGS } from "../test/fixtures";
import { App } from "./App";

const ipcMock = vi.hoisted(() => ({
  getFullDiskAccessStatus: vi.fn<() => Promise<"granted" | "denied" | "unknown">>(),
  getSettings: vi.fn<() => Promise<Settings>>(),
  saveSettings: vi.fn<(s: Settings) => Promise<Settings>>(),
  getBuildInfo: vi.fn<() => Promise<BuildInfo>>(),
  getVolumeStatus: vi.fn<() => Promise<VolumeStatus>>(),
  getRecents: vi.fn<() => Promise<RecentsResult>>(),
  getLocations: vi.fn<() => Promise<{ label: string; path: string }[]>>(),
  startRecentsWatch: vi.fn<() => Promise<null>>(),
  stopRecentsWatch: vi.fn<() => Promise<null>>(),
  onRecentsChanged: vi.fn<() => Promise<() => void>>(),
  classifyPaths: vi.fn<() => Promise<Record<string, never>>>(),
  getSuggestions: vi.fn<() => Promise<Category[] | null>>(),
}));

vi.mock("../lib/ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/ipc")>();
  return { ...actual, ipc: ipcMock };
});

function status(level: VolumeStatus["level"], freePercent: number): VolumeStatus {
  return {
    usage: { totalBytes: 1_000_000_000_000, availableBytes: freePercent * 10_000_000_000 },
    freePercent,
    level,
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  ipcMock.getFullDiskAccessStatus.mockResolvedValue("granted");
  ipcMock.getSettings.mockResolvedValue(DEFAULT_SETTINGS);
  ipcMock.getBuildInfo.mockResolvedValue({ debug: false, dryRun: false, version: "0.1.0" });
  ipcMock.getVolumeStatus.mockResolvedValue(status("ok", 40));
  ipcMock.getRecents.mockResolvedValue({ items: [], total: 0, truncated: false });
  ipcMock.getLocations.mockResolvedValue([{ label: "Home", path: "/Users/me" }]);
  ipcMock.startRecentsWatch.mockResolvedValue(null);
  ipcMock.stopRecentsWatch.mockResolvedValue(null);
  ipcMock.onRecentsChanged.mockResolvedValue(() => undefined);
  ipcMock.classifyPaths.mockResolvedValue({});
  ipcMock.getSuggestions.mockResolvedValue([]);
});

describe("App", () => {
  it("opens on Recents with all sections in the sidebar", async () => {
    render(<App />);
    expect(await screen.findByRole("heading", { name: "Recents" })).toBeInTheDocument();
    const nav = screen.getByRole("navigation", { name: "Sections" });
    for (const name of [
      "Recents",
      "Files",
      "Overview",
      "Clean up",
      "Duplicates",
      "Search",
      "Organize",
      "History",
      "Settings",
    ]) {
      expect(nav).toHaveTextContent(name);
    }
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("shows a low-space alert that leads to Clean up", async () => {
    ipcMock.getVolumeStatus.mockResolvedValue(status("low", 15));
    render(<App />);
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Disk space is low: 150 GB free (15%).");
    await userEvent.click(within(alert).getByRole("button", { name: "Free up space" }));
    expect(await screen.findByRole("heading", { name: "Clean up" })).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("uses stronger wording when the disk is almost full", async () => {
    ipcMock.getVolumeStatus.mockResolvedValue(status("critical", 5));
    render(<App />);
    expect(await screen.findByRole("alert")).toHaveTextContent("Your disk is almost full");
  });

  it("warns that deletes are simulated in test builds", async () => {
    ipcMock.getBuildInfo.mockResolvedValue({ debug: true, dryRun: true, version: "0.1.0" });
    render(<App />);
    expect(await screen.findByRole("note")).toHaveTextContent("deletes are simulated");
  });

  it("asks for Full Disk Access before anything else", async () => {
    ipcMock.getFullDiskAccessStatus.mockResolvedValue("denied");
    render(<App />);
    expect(
      await screen.findByRole("heading", { name: "Allow Full Disk Access" }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("navigation", { name: "Sections" })).not.toBeInTheDocument();
  });
});
