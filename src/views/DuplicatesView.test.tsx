import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { DeletePlan, DriveReport, DuplicatesReport } from "../lib/ipc";
import { DuplicatesView } from "./DuplicatesView";

const DRIVE: DriveReport = {
  accounts: ["/Users/me/Library/CloudStorage/GoogleDrive-me"],
  driveFiles: 99,
  matches: [
    {
      localPath: "/Users/me/Documents/report.pdf",
      localName: "report.pdf",
      size: 2_000_000,
      drivePath: "/Users/me/Library/CloudStorage/GoogleDrive-me/My Drive/report.pdf",
      confidence: "exact",
      modified: 1_800_000_000,
    },
    {
      localPath: "/Users/me/Downloads/scan.pdf",
      localName: "scan.pdf",
      size: 200_000,
      drivePath: "/Users/me/Library/CloudStorage/GoogleDrive-me/My Drive/Scan.PDF",
      confidence: "likely",
      modified: null,
    },
  ],
  downloaded: [
    { path: "/Users/me/Library/CloudStorage/GoogleDrive-me/My Drive/big.zip", size: 60_000_000 },
  ],
};

const DUPES: DuplicatesReport = {
  partial: true,
  bytesRead: 10,
  groups: [
    {
      size: 5_000_000,
      reclaimable: 5_000_000,
      files: [
        {
          path: "/Users/me/Downloads/movie.mp4",
          name: "movie.mp4",
          modified: 300,
          protected: false,
          location: "local",
        },
        {
          path: "/Users/me/Movies/movie.mp4",
          name: "movie.mp4",
          modified: 100,
          protected: false,
          location: "local",
        },
      ],
    },
  ],
};

const ipcMock = vi.hoisted(() => ({
  findDriveMatches: vi.fn<() => Promise<DriveReport | null>>(),
  findDuplicates: vi.fn<() => Promise<DuplicatesReport | null>>(),
  prepareDelete: vi.fn<(paths: string[], permanent: boolean) => Promise<DeletePlan>>(),
  revealPath: vi.fn<(p: string) => Promise<null>>(),
}));

vi.mock("../lib/ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/ipc")>();
  return { ...actual, ipc: ipcMock };
});

beforeEach(() => {
  vi.clearAllMocks();
  ipcMock.findDriveMatches.mockResolvedValue(DRIVE);
  ipcMock.findDuplicates.mockResolvedValue(DUPES);
  ipcMock.prepareDelete.mockReturnValue(new Promise(() => undefined));
  ipcMock.revealPath.mockResolvedValue(null);
});

describe("DuplicatesView — Google Drive", () => {
  it("lists local copies with confidence and the Drive path", async () => {
    render(<DuplicatesView />);
    const section = await screen.findByRole("region", { name: "Already in Google Drive" });
    expect(section).toHaveTextContent("report.pdf");
    expect(section).toHaveTextContent("Identical");
    expect(section).toHaveTextContent("Likely");
    expect(section).toHaveTextContent(
      "In Drive: /Users/me/Library/CloudStorage/GoogleDrive-me/My Drive/report.pdf",
    );
  });

  it("removes selected local copies through the delete review", async () => {
    render(<DuplicatesView />);
    await userEvent.click(
      await screen.findByRole("checkbox", { name: "Select /Users/me/Documents/report.pdf" }),
    );
    await userEvent.click(screen.getByRole("button", { name: "Remove selected…" }));
    await waitFor(() => {
      expect(ipcMock.prepareDelete).toHaveBeenCalledWith(["/Users/me/Documents/report.pdf"], false);
    });
  });

  it("explains downloaded Drive files and reveals them", async () => {
    render(<DuplicatesView />);
    const section = await screen.findByRole("region", { name: "Downloaded Drive files" });
    expect(section).toHaveTextContent("Remove Download");
    await userEvent.click(within(section).getByRole("button", { name: /Reveal/ }));
    expect(ipcMock.revealPath).toHaveBeenCalledWith(DRIVE.downloaded[0]?.path);
  });

  it("says when Drive for desktop is not set up", async () => {
    ipcMock.findDriveMatches.mockResolvedValue({
      accounts: [],
      driveFiles: 0,
      matches: [],
      downloaded: [],
    });
    render(<DuplicatesView />);
    expect(await screen.findByText(/Google Drive for desktop is not set up/)).toBeInTheDocument();
  });

  it("asks for a scan first", async () => {
    ipcMock.findDriveMatches.mockResolvedValue(null);
    render(<DuplicatesView />);
    expect(await screen.findByText("Run a scan in Overview first.")).toBeInTheDocument();
  });
});

describe("DuplicatesView — duplicate files", () => {
  async function openTab() {
    render(<DuplicatesView />);
    await userEvent.click(await screen.findByRole("tab", { name: "Duplicate files" }));
    return screen.findByRole("region", { name: "movie.mp4 copies" });
  }

  it("shows groups and says when the check stopped early", async () => {
    const group = await openTab();
    expect(group).toHaveTextContent("2 copies · 5.0 MB each");
    expect(screen.getByText(/Stopped early/)).toBeInTheDocument();
  });

  it("never lets every copy be selected", async () => {
    const group = await openTab();
    const first = within(group).getByRole("checkbox", {
      name: "Select /Users/me/Downloads/movie.mp4",
    });
    const second = within(group).getByRole("checkbox", {
      name: "Select /Users/me/Movies/movie.mp4",
    });
    await userEvent.click(first);
    expect(first).toBeChecked();
    expect(second).toBeDisabled();
  });

  it("keep oldest selects the newer copies", async () => {
    const group = await openTab();
    await userEvent.click(
      within(group).getByRole("button", { name: "Keep oldest, select others" }),
    );
    expect(
      within(group).getByRole("checkbox", { name: "Select /Users/me/Downloads/movie.mp4" }),
    ).toBeChecked();
    expect(
      within(group).getByRole("checkbox", { name: "Select /Users/me/Movies/movie.mp4" }),
    ).not.toBeChecked();
  });

  it("labels where each copy lives", async () => {
    ipcMock.findDuplicates.mockResolvedValue({
      ...DUPES,
      groups: [
        {
          size: 5_000_000,
          reclaimable: 5_000_000,
          files: [
            {
              path: "/Users/me/Downloads/movie.mp4",
              name: "movie.mp4",
              modified: 300,
              protected: false,
              location: "local",
            },
            {
              path: "/Users/me/Library/CloudStorage/GoogleDrive-me/My Drive/movie.mp4",
              name: "movie.mp4",
              modified: 100,
              protected: true,
              location: "google_drive",
            },
          ],
        },
      ],
    });
    const group = await openTab();
    expect(within(group).getByText("This Mac")).toBeInTheDocument();
    expect(within(group).getByText("Google Drive")).toBeInTheDocument();
    expect(within(group).getByRole("checkbox", { name: /GoogleDrive-me/ })).toBeDisabled();
  });

  it("uses the cached result and re-checks on request", async () => {
    const group = await openTab();
    expect(group).toBeInTheDocument();
    expect(ipcMock.findDuplicates).toHaveBeenLastCalledWith(false);
    await userEvent.click(screen.getByRole("button", { name: "Check again" }));
    await waitFor(() => {
      expect(ipcMock.findDuplicates).toHaveBeenLastCalledWith(true);
    });
  });
});
