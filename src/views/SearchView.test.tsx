import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { SearchHit, SearchRequest } from "../lib/ipc";
import { SearchView } from "./SearchView";

function hit(name: string, partial: Partial<SearchHit> = {}): SearchHit {
  return {
    id: 1,
    parentId: 2,
    name,
    path: `/Users/me/Design/${name}`,
    isDir: false,
    size: 50_000_000,
    logicalSize: 50_000_000,
    fileCount: 1,
    modified: 1_800_000_000,
    created: 1_790_000_000,
    accessed: null,
    dataless: false,
    unreadable: false,
    otherVolume: false,
    summarized: false,
    kind: "image",
    ...partial,
  };
}

const ipcMock = vi.hoisted(() => ({
  searchFiles: vi.fn<(r: SearchRequest) => Promise<SearchHit[] | null>>(),
  classifyPaths: vi.fn<() => Promise<Record<string, "keep">>>(),
  openPath: vi.fn<(p: string) => Promise<null>>(),
  revealPath: vi.fn<(p: string) => Promise<null>>(),
}));

vi.mock("../lib/ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/ipc")>();
  return { ...actual, ipc: ipcMock };
});

beforeEach(() => {
  vi.clearAllMocks();
  ipcMock.searchFiles.mockResolvedValue([hit("poster.psd"), hit("logo.psd", { size: 2_000_000 })]);
  ipcMock.classifyPaths.mockResolvedValue({});
  ipcMock.revealPath.mockResolvedValue(null);
});

describe("SearchView", () => {
  it("explains how to search before typing", () => {
    render(<SearchView />);
    expect(screen.getByText(/including hidden folders/)).toBeInTheDocument();
    expect(ipcMock.searchFiles).not.toHaveBeenCalled();
  });

  it("searches after typing and lists results with full paths, largest first", async () => {
    render(<SearchView />);
    await userEvent.type(screen.getByRole("searchbox", { name: "Search names" }), "*.psd");
    const list = await screen.findByRole("listbox", { name: "Search results" });
    const rows = await within(list).findAllByRole("option");
    expect(rows[0]).toHaveTextContent("poster.psd");
    expect(rows[0]).toHaveTextContent("/Users/me/Design/poster.psd");
    expect(screen.getByRole("status")).toHaveTextContent("2 results");
    // Debounced: one search for the whole word, not one per key.
    expect(ipcMock.searchFiles).toHaveBeenCalledTimes(1);
    expect(ipcMock.searchFiles.mock.calls[0]?.[0].text).toBe("*.psd");
  });

  it("passes filters to the core", async () => {
    render(<SearchView />);
    await userEvent.selectOptions(screen.getByRole("combobox", { name: "Type" }), "image");
    await userEvent.selectOptions(screen.getByRole("combobox", { name: "Size" }), "1000000000");
    await userEvent.selectOptions(screen.getByRole("combobox", { name: "Date" }), "old365");
    await userEvent.click(screen.getByRole("checkbox", { name: "Include folders" }));
    await userEvent.type(screen.getByRole("searchbox", { name: "Search names" }), "poster");
    await waitFor(() => {
      expect(ipcMock.searchFiles).toHaveBeenCalled();
    });
    const request = ipcMock.searchFiles.mock.calls.at(-1)?.[0];
    expect(request?.kind).toBe("image");
    expect(request?.minSize).toBe(1_000_000_000);
    expect(request?.includeFolders).toBe(true);
    expect(request?.modifiedBefore).toBeLessThan(Date.now() / 1000 - 364 * 86_400);
  });

  it("reveals results and asks for a scan when there is none", async () => {
    render(<SearchView />);
    await userEvent.type(screen.getByRole("searchbox", { name: "Search names" }), "poster");
    await userEvent.click(await screen.findByRole("button", { name: "Reveal poster.psd" }));
    expect(ipcMock.revealPath).toHaveBeenCalledWith("/Users/me/Design/poster.psd");
    ipcMock.searchFiles.mockResolvedValue(null);
    await userEvent.type(screen.getByRole("searchbox", { name: "Search names" }), "x");
    expect(await screen.findByText("Run a scan in Overview first.")).toBeInTheDocument();
  });
});
