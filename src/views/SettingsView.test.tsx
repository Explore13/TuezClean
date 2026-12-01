import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AiProvider, BuildInfo, Settings, VolumeStatus } from "../lib/ipc";
import { DEFAULT_SETTINGS } from "../test/fixtures";
import { SettingsView } from "./SettingsView";

const ipcMock = vi.hoisted(() => ({
  getVolumeStatus: vi.fn<() => Promise<VolumeStatus>>(),
  getBuildInfo: vi.fn<() => Promise<BuildInfo>>(),
  snoozeAlerts: vi.fn<(days: number) => Promise<Settings>>(),
  setOpenAtLogin: vi.fn<(enabled: boolean) => Promise<Settings>>(),
  sendTestAlert: vi.fn<() => Promise<null>>(),
  getAiKeys: vi.fn<() => Promise<AiProvider[]>>(),
  setAiKey: vi.fn<(provider: AiProvider, key: string) => Promise<null>>(),
  deleteAiKey: vi.fn<(provider: AiProvider) => Promise<null>>(),
  testAi: vi.fn<(provider: AiProvider, model: string) => Promise<string>>(),
  getOllamaModels: vi.fn<
    () => Promise<{
      available: boolean;
      unavailableReason: string | null;
      models: { name: string; sizeText: string; size: number | null; modified: string }[];
    }>
  >(),
}));

vi.mock("../lib/ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/ipc")>();
  return { ...actual, ipc: ipcMock };
});

beforeEach(() => {
  vi.clearAllMocks();
  ipcMock.getVolumeStatus.mockResolvedValue({
    usage: { totalBytes: 994_000_000_000, availableBytes: 180_000_000_000 },
    freePercent: 18.1,
    level: "low",
  });
  ipcMock.getBuildInfo.mockResolvedValue({ debug: false, dryRun: false, version: "0.1.0" });
  ipcMock.sendTestAlert.mockResolvedValue(null);
  ipcMock.getAiKeys.mockResolvedValue([]);
  ipcMock.setAiKey.mockResolvedValue(null);
  ipcMock.deleteAiKey.mockResolvedValue(null);
  ipcMock.testAi.mockResolvedValue("gpt-5-mini");
  ipcMock.getOllamaModels.mockResolvedValue({
    available: true,
    unavailableReason: null,
    models: [{ name: "qwen3.5:latest", sizeText: "6.6 GB", size: 6_600_000_000, modified: "" }],
  });
});

function renderView(settings: Settings = DEFAULT_SETTINGS) {
  const update = vi.fn<(change: (s: Settings) => Settings) => Promise<void>>().mockResolvedValue();
  const replace = vi.fn<(s: Settings) => void>();
  render(<SettingsView settings={settings} updateSettings={update} replaceSettings={replace} />);
  return { update, replace };
}

const lastChange = (update: ReturnType<typeof renderView>["update"]) =>
  update.mock.calls.at(-1)?.[0](DEFAULT_SETTINGS);

describe("SettingsView", () => {
  it("shows the current disk status", async () => {
    renderView();
    expect(await screen.findByLabelText("Current disk status")).toHaveTextContent(
      "Space is low · 180 GB free (18%)",
    );
  });

  it("changes the low-space threshold, allowing the field to be retyped", async () => {
    const { update } = renderView();
    const field = await screen.findByRole("spinbutton", { name: "Low space warning percent" });
    await userEvent.clear(field);
    expect(field).toHaveAttribute("aria-invalid", "true");
    expect(update).not.toHaveBeenCalled();
    await userEvent.type(field, "25");
    expect(lastChange(update)?.alerts.lowPercent).toBe(25);
  });

  it("rejects a critical level at or above the warning level", async () => {
    const { update } = renderView();
    const field = await screen.findByRole("spinbutton", { name: "Critical space percent" });
    await userEvent.clear(field);
    await userEvent.type(field, "20");
    expect(field).toHaveAttribute("aria-invalid", "true");
    expect(
      update.mock.calls.every(([c]) => c(DEFAULT_SETTINGS).alerts.criticalPercent !== 20),
    ).toBe(true);
  });

  it("toggles alert types", async () => {
    const { update } = renderView();
    await userEvent.click(
      await screen.findByRole("checkbox", { name: "Weekly reminder of what can be cleaned" }),
    );
    expect(lastChange(update)?.alerts.weeklyDigest).toBe(false);
    await userEvent.click(screen.getByRole("checkbox", { name: "Alert me when space runs low" }));
    expect(lastChange(update)?.alerts.enabled).toBe(false);
  });

  it("snoozes and resumes alerts through the core", async () => {
    const snoozedSettings = {
      ...DEFAULT_SETTINGS,
      alerts: { ...DEFAULT_SETTINGS.alerts, snoozedUntil: 4_000_000_000 },
    };
    ipcMock.snoozeAlerts.mockResolvedValue(snoozedSettings);
    const { replace } = renderView();
    await userEvent.click(await screen.findByRole("button", { name: "1 week" }));
    expect(ipcMock.snoozeAlerts).toHaveBeenCalledWith(7);
    await waitFor(() => {
      expect(replace).toHaveBeenCalledWith(snoozedSettings);
    });
    expect(await screen.findByText("Alerts paused for 7 days.")).toBeInTheDocument();
  });

  it("shows paused state with a resume button", async () => {
    ipcMock.snoozeAlerts.mockResolvedValue(DEFAULT_SETTINGS);
    renderView({
      ...DEFAULT_SETTINGS,
      alerts: { ...DEFAULT_SETTINGS.alerts, snoozedUntil: 4_000_000_000 },
    });
    await userEvent.click(await screen.findByRole("button", { name: "Resume alerts" }));
    expect(ipcMock.snoozeAlerts).toHaveBeenCalledWith(0);
  });

  it("turns open-at-login on via the core", async () => {
    ipcMock.setOpenAtLogin.mockResolvedValue({ ...DEFAULT_SETTINGS, openAtLogin: true });
    const { replace } = renderView();
    await userEvent.click(await screen.findByRole("checkbox", { name: /when I log in/ }));
    expect(ipcMock.setOpenAtLogin).toHaveBeenCalledWith(true);
    await waitFor(() => {
      expect(replace).toHaveBeenCalled();
    });
  });

  it("sends a test alert", async () => {
    renderView();
    await userEvent.click(await screen.findByRole("button", { name: "Send test alert" }));
    expect(ipcMock.sendTestAlert).toHaveBeenCalled();
  });

  it("lists ignored suggestions and can stop ignoring them", async () => {
    const settings = { ...DEFAULT_SETTINGS, ignoredPaths: ["/Users/me/keep.iso"] };
    const { update } = renderView(settings);
    const section = await screen.findByRole("region", { name: "Ignored suggestions" });
    await userEvent.click(
      within(section).getByRole("button", { name: "Stop ignoring /Users/me/keep.iso" }),
    );
    expect(update.mock.calls[0]?.[0](settings).ignoredPaths).toEqual([]);
  });

  it("shows the real-delete switch only in test builds", async () => {
    renderView();
    await screen.findByLabelText("Current disk status");
    expect(screen.queryByRole("region", { name: "Test build" })).not.toBeInTheDocument();
    ipcMock.getBuildInfo.mockResolvedValue({ debug: true, dryRun: true, version: "0.1.0" });
    renderView();
    expect(await screen.findByRole("region", { name: "Test build" })).toBeInTheDocument();
  });

  it("turns on Ask AI and picks a local model", async () => {
    const { update } = renderView();
    const section = await screen.findByRole("region", { name: "Ask AI" });
    expect(section).toHaveTextContent("never file contents");
    await userEvent.click(within(section).getByRole("checkbox", { name: /Explain/ }));
    expect(lastChange(update)?.aiEnabled).toBe(true);
    await within(section).findByRole("option", { name: "qwen3.5:latest" });
    await userEvent.selectOptions(
      within(section).getByRole("combobox", { name: "AI model" }),
      "qwen3.5:latest",
    );
    expect(lastChange(update)?.aiModel).toBe("qwen3.5:latest");
  });

  it("switches to a cloud provider", async () => {
    const { update } = renderView({ ...DEFAULT_SETTINGS, aiEnabled: true });
    const section = await screen.findByRole("region", { name: "Ask AI" });
    await userEvent.selectOptions(
      within(section).getByRole("combobox", { name: "AI provider" }),
      "openai",
    );
    expect(lastChange(update)?.aiProvider).toBe("openai");
  });

  it("saves a cloud API key, tests it, and keeps the key out of settings", async () => {
    const { update } = renderView({ ...DEFAULT_SETTINGS, aiEnabled: true, aiProvider: "openai" });
    const section = await screen.findByRole("region", { name: "Ask AI" });
    expect(section).toHaveTextContent("Keychain");
    const status = within(section).getByRole("status", { name: "OpenAI status" });
    await waitFor(() => {
      expect(status).toHaveTextContent("No API key saved yet.");
    });
    expect(within(section).getByRole("button", { name: "Test" })).toBeDisabled();

    await userEvent.type(within(section).getByLabelText("OpenAI API key"), "sk-test-123");
    await userEvent.click(within(section).getByRole("button", { name: "Save key" }));
    expect(ipcMock.setAiKey).toHaveBeenCalledWith("openai", "sk-test-123");
    await waitFor(() => {
      expect(status).toHaveTextContent("API key saved in Keychain.");
    });
    expect(within(section).getByLabelText("OpenAI API key")).toHaveValue("");
    expect(JSON.stringify(update.mock.calls.map((c) => c[0](DEFAULT_SETTINGS)))).not.toContain(
      "sk-test-123",
    );

    await userEvent.click(within(section).getByRole("button", { name: "Test" }));
    expect(ipcMock.testAi).toHaveBeenCalledWith("openai", "");
    await waitFor(() => {
      expect(status).toHaveTextContent("Works · gpt-5-mini answered.");
    });
  });

  it("stores a custom cloud model per provider", async () => {
    ipcMock.getAiKeys.mockResolvedValue(["anthropic"]);
    const { update } = renderView({
      ...DEFAULT_SETTINGS,
      aiEnabled: true,
      aiProvider: "anthropic",
    });
    const section = await screen.findByRole("region", { name: "Ask AI" });
    const input = within(section).getByLabelText("Anthropic Claude model");
    expect(input).toHaveAttribute("placeholder", "claude-haiku-5-5");
    await userEvent.type(input, "claude-sonnet-5-5{Enter}");
    expect(lastChange(update)?.aiModels).toEqual({ anthropic: "claude-sonnet-5-5" });
    await userEvent.click(within(section).getByRole("button", { name: "Remove key" }));
    expect(ipcMock.deleteAiKey).toHaveBeenCalledWith("anthropic");
  });

  it("shows an error when the provider rejects the test", async () => {
    ipcMock.getAiKeys.mockResolvedValue(["gemini"]);
    ipcMock.testAi.mockRejectedValue({
      kind: "explainer",
      message: "Ask AI: Google Gemini did not accept the API key. Check it in Settings.",
    });
    renderView({ ...DEFAULT_SETTINGS, aiEnabled: true, aiProvider: "gemini" });
    const section = await screen.findByRole("region", { name: "Ask AI" });
    const test = within(section).getByRole("button", { name: "Test" });
    await waitFor(() => {
      expect(test).toBeEnabled();
    });
    await userEvent.click(test);
    await waitFor(() => {
      expect(
        within(section).getByRole("status", { name: "Google Gemini status" }),
      ).toHaveTextContent("did not accept the API key");
    });
  });

  it("checks whether Ollama is running", async () => {
    renderView();
    const status = await screen.findByRole("status", { name: "Ollama status" });
    await waitFor(() => {
      expect(status).toHaveTextContent("Ollama is running · 1 model installed");
    });
    ipcMock.getOllamaModels.mockResolvedValue({
      available: false,
      unavailableReason: "Ollama is not running. Start it and try again.",
      models: [],
    });
    await userEvent.click(screen.getByRole("button", { name: "Check Ollama" }));
    await waitFor(() => {
      expect(status).toHaveTextContent("Ollama is not running");
    });
  });

  it("explains what green, yellow and red mean", async () => {
    renderView();
    const guide = await screen.findByRole("list", { name: "What the colours mean" });
    expect(guide).toHaveTextContent("Green — safe to delete");
    expect(guide).toHaveTextContent("Yellow — review first");
    expect(guide).toHaveTextContent("Red — protected, keep");
    expect(within(guide).getAllByRole("img")).toHaveLength(3);
  });
});
