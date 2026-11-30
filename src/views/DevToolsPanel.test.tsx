import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { DeletePlan, DevCleanup, ToolRun } from "../lib/ipc";
import { DevToolsPanel } from "./DevToolsPanel";

const DATA: DevCleanup = {
  tools: [
    {
      id: "npm-cache",
      title: "npm cache",
      description: "Downloaded package archives.",
      command: "/Users/me/.nvm/versions/node/v24.16.0/bin/npm cache clean --force",
      available: true,
      unavailableReason: null,
      size: 17_000_000_000,
    },
    {
      id: "docker-prune",
      title: "Docker unused data",
      description: "Removes stopped containers.",
      command: "/usr/local/bin/docker system prune --force",
      available: false,
      unavailableReason: "Docker is not running. Start it and try again.",
      size: null,
    },
  ],
  paths: [
    {
      path: "/Users/me/.android/avd/Pixel_7a.avd",
      title: "Android emulator Pixel_7a",
      note: "Its apps and data are lost.",
      size: 30_000_000_000,
    },
  ],
  ollama: {
    available: true,
    unavailableReason: null,
    models: [
      { name: "gemma4:latest", sizeText: "9.6 GB", size: 9_600_000_000, modified: "4 months ago" },
    ],
  },
};

const OK_RUN: ToolRun = {
  id: "npm-cache",
  command: DATA.tools[0]?.command ?? "",
  success: true,
  freed: 16_900_000_000,
  output: "npm WARN using --force",
  simulated: false,
};

const ipcMock = vi.hoisted(() => ({
  getDevCleanup: vi.fn<() => Promise<DevCleanup>>(),
  runToolCleaner: vi.fn<(id: string) => Promise<ToolRun>>(),
  removeOllamaModel: vi.fn<(name: string) => Promise<ToolRun>>(),
  prepareDelete: vi.fn<(paths: string[], permanent: boolean) => Promise<DeletePlan>>(),
}));

vi.mock("../lib/ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/ipc")>();
  return { ...actual, ipc: ipcMock };
});

beforeEach(() => {
  vi.clearAllMocks();
  ipcMock.getDevCleanup.mockResolvedValue(DATA);
  ipcMock.runToolCleaner.mockResolvedValue(OK_RUN);
  ipcMock.prepareDelete.mockReturnValue(new Promise(() => undefined));
});

describe("DevToolsPanel", () => {
  it("lists tools with sizes and explains unavailable ones", async () => {
    render(<DevToolsPanel />);
    const tools = await screen.findByRole("region", { name: "Tool caches" });
    expect(tools).toHaveTextContent("npm cache");
    expect(tools).toHaveTextContent("17.0 GB");
    expect(tools).toHaveTextContent("Docker is not running");
    const buttons = within(tools).getAllByRole("button", { name: "Clean…" });
    expect(buttons[1]).toBeDisabled();
  });

  it("shows the exact command, keeps Cancel focused, and runs only on Run", async () => {
    render(<DevToolsPanel />);
    const tools = await screen.findByRole("region", { name: "Tool caches" });
    await userEvent.click(
      within(tools).getAllByRole("button", { name: "Clean…" })[0] as HTMLElement,
    );
    const dialog = await screen.findByRole("dialog", { name: "Clean npm cache?" });
    expect(within(dialog).getByLabelText("Command")).toHaveTextContent(
      "/Users/me/.nvm/versions/node/v24.16.0/bin/npm cache clean --force",
    );
    expect(within(dialog).getByRole("button", { name: "Cancel" })).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    expect(ipcMock.runToolCleaner).not.toHaveBeenCalled();
  });

  it("runs the cleaner and shows freed space and output", async () => {
    render(<DevToolsPanel />);
    const tools = await screen.findByRole("region", { name: "Tool caches" });
    await userEvent.click(
      within(tools).getAllByRole("button", { name: "Clean…" })[0] as HTMLElement,
    );
    const dialog = await screen.findByRole("dialog", { name: "Clean npm cache?" });
    await userEvent.click(within(dialog).getByRole("button", { name: "Run" }));
    expect(ipcMock.runToolCleaner).toHaveBeenCalledWith("npm-cache");
    const done = await screen.findByRole("dialog", { name: "Done" });
    expect(done).toHaveTextContent("Freed 16.9 GB.");
    expect(within(done).getByLabelText("Command output")).toHaveTextContent("npm WARN");
    await userEvent.click(within(done).getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(ipcMock.getDevCleanup).toHaveBeenCalledTimes(2);
    });
  });

  it("reports a failing command with its output", async () => {
    ipcMock.runToolCleaner.mockResolvedValue({
      ...OK_RUN,
      success: false,
      freed: 0,
      output: "EACCES",
    });
    render(<DevToolsPanel />);
    const tools = await screen.findByRole("region", { name: "Tool caches" });
    await userEvent.click(
      within(tools).getAllByRole("button", { name: "Clean…" })[0] as HTMLElement,
    );
    await userEvent.click(
      within(await screen.findByRole("dialog")).getByRole("button", { name: "Run" }),
    );
    const dialog = await screen.findByRole("dialog", {
      name: "The command did not finish cleanly",
    });
    expect(dialog).toHaveTextContent("EACCES");
  });

  it("sends developer folders through the normal delete review", async () => {
    render(<DevToolsPanel />);
    const folders = await screen.findByRole("region", { name: "Developer folders" });
    expect(folders).toHaveTextContent("30.0 GB");
    await userEvent.click(within(folders).getByRole("button", { name: "Move to Trash…" }));
    await waitFor(() => {
      expect(ipcMock.prepareDelete).toHaveBeenCalledWith(
        ["/Users/me/.android/avd/Pixel_7a.avd"],
        false,
      );
    });
  });

  it("removes an Ollama model through its own command", async () => {
    ipcMock.removeOllamaModel.mockResolvedValue({
      ...OK_RUN,
      id: "ollama:gemma4:latest",
      freed: 9_600_000_000,
    });
    render(<DevToolsPanel />);
    const models = await screen.findByRole("region", { name: "Ollama models" });
    await userEvent.click(within(models).getByRole("button", { name: "Remove…" }));
    const dialog = await screen.findByRole("dialog", { name: "Remove model gemma4:latest?" });
    expect(within(dialog).getByLabelText("Command")).toHaveTextContent("ollama rm gemma4:latest");
    await userEvent.click(within(dialog).getByRole("button", { name: "Run" }));
    expect(ipcMock.removeOllamaModel).toHaveBeenCalledWith("gemma4:latest");
  });

  it("explains when Ollama is not running", async () => {
    ipcMock.getDevCleanup.mockResolvedValue({
      ...DATA,
      ollama: {
        available: false,
        unavailableReason: "Ollama is not running. Start it and try again.",
        models: [],
      },
    });
    render(<DevToolsPanel />);
    expect(
      await screen.findByText("Ollama is not running. Start it and try again."),
    ).toBeInTheDocument();
  });
});
