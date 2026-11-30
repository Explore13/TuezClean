import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AccessStatus } from "../lib/ipc";
import { FullDiskAccessView } from "./FullDiskAccessView";

const ipcMock = vi.hoisted(() => ({
  getFullDiskAccessStatus: vi.fn<() => Promise<AccessStatus>>(),
  openFullDiskAccessSettings: vi.fn<() => Promise<null>>(),
  relaunchApp: vi.fn<() => Promise<null>>(),
}));

vi.mock("../lib/ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/ipc")>();
  return { ...actual, ipc: ipcMock };
});

describe("FullDiskAccessView", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("explains why access is needed and that nothing is deleted without confirmation", () => {
    render(<FullDiskAccessView status="denied" onRecheck={vi.fn()} />);
    expect(screen.getByRole("heading", { name: "Allow Full Disk Access" })).toBeInTheDocument();
    expect(
      screen.getByText(/Nothing is deleted or changed without your click/),
    ).toBeInTheDocument();
  });

  it("opens System Settings", async () => {
    ipcMock.openFullDiskAccessSettings.mockResolvedValue(null);
    render(<FullDiskAccessView status="denied" onRecheck={vi.fn()} />);
    await userEvent.click(screen.getByRole("button", { name: "Open System Settings" }));
    expect(ipcMock.openFullDiskAccessSettings).toHaveBeenCalledOnce();
  });

  it("shows the error message when System Settings cannot be opened", async () => {
    ipcMock.openFullDiskAccessSettings.mockRejectedValue({
      kind: "system_settings",
      message: "Could not open System Settings: exit status 1",
    });
    render(<FullDiskAccessView status="denied" onRecheck={vi.fn()} />);
    await userEvent.click(screen.getByRole("button", { name: "Open System Settings" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not open System Settings: exit status 1",
    );
  });

  it("offers Quit & Reopen after a recheck that is still denied", async () => {
    const onRecheck = vi.fn<() => Promise<AccessStatus>>().mockResolvedValue("denied");
    render(<FullDiskAccessView status="denied" onRecheck={onRecheck} />);
    expect(screen.queryByRole("button", { name: "Quit & Reopen" })).not.toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "Check again" }));

    expect(onRecheck).toHaveBeenCalledOnce();
    expect(await screen.findByRole("button", { name: "Quit & Reopen" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Quit & Reopen" }));
    expect(ipcMock.relaunchApp).toHaveBeenCalledOnce();
  });

  it("warns when access could not be confirmed", () => {
    render(<FullDiskAccessView status="unknown" onRecheck={vi.fn()} />);
    expect(screen.getByRole("status")).toHaveTextContent("could not confirm access");
  });
});
