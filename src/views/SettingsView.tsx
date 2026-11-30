import { useCallback, useEffect, useState, type ReactNode } from "react";
import { Button } from "../components/Button";
import { NumberField } from "../components/NumberField";
import { SafetyDot } from "../components/SafetyDot";
import { formatBytes, formatDate } from "../lib/format";
import {
  ipc,
  toIpcError,
  type BuildInfo,
  type Level,
  type Settings,
  type VolumeStatus,
} from "../lib/ipc";

interface Props {
  settings: Settings;
  updateSettings: (change: (s: Settings) => Settings) => Promise<void>;
  /** Replace settings with a version saved by the core (snooze, login item). */
  replaceSettings: (s: Settings) => void;
}

const COLOUR_GUIDE: { level: Level; title: string; detail: string }[] = [
  {
    level: "safe",
    title: "Green — safe to delete",
    detail:
      "Caches and build output that apps or tools recreate automatically. Removing them loses nothing.",
  },
  {
    level: "review",
    title: "Yellow — review first",
    detail:
      "Probably not needed (old downloads, installers, caches of inactive projects, big old files), but check before removing.",
  },
  {
    level: "keep",
    title: "Red — protected, keep",
    detail:
      "System files, secrets, code projects, personal libraries and cloud folders. DiskPilot never deletes these.",
  },
];

const LEVEL_TEXT = { ok: "Enough space", low: "Space is low", critical: "Almost full" } as const;

export function SettingsView({ settings, updateSettings, replaceSettings }: Props) {
  const [status, setStatus] = useState<VolumeStatus | null>(null);
  const [build, setBuild] = useState<BuildInfo | null>(null);
  const [message, setMessage] = useState<{ text: string; error: boolean } | null>(null);
  const alerts = settings.alerts;
  // Read the clock once when the screen opens (render must stay pure).
  const [now] = useState(() => Math.floor(Date.now() / 1000));
  const snoozed = alerts.snoozedUntil > now;

  const report = useCallback((err: unknown) => {
    setMessage({ text: toIpcError(err).message, error: true });
  }, []);

  useEffect(() => {
    ipc.getVolumeStatus().then(setStatus).catch(report);
    ipc.getBuildInfo().then(setBuild).catch(report);
  }, [report, alerts.lowPercent, alerts.criticalPercent]);

  const setAlerts = (change: Partial<Settings["alerts"]>) => {
    void updateSettings((s) => ({ ...s, alerts: { ...s.alerts, ...change } }));
  };

  const snooze = (days: number) => {
    ipc
      .snoozeAlerts(days)
      .then((s) => {
        replaceSettings(s);
        setMessage({
          text:
            days === 0
              ? "Alerts resumed."
              : `Alerts paused for ${days === 1 ? "1 day" : `${days} days`}.`,
          error: false,
        });
      })
      .catch(report);
  };

  return (
    <main className="h-full overflow-auto p-4">
      <div className="mx-auto max-w-2xl">
        <h1 className="mb-3 text-lg font-semibold">Settings</h1>
        {message && (
          <p
            role={message.error ? "alert" : "status"}
            className={`mb-3 ${message.error ? "text-keep" : "text-safe"}`}
          >
            {message.text}
          </p>
        )}

        <div className="space-y-4">
          <Section title="Storage alerts">
            {status && (
              <p className="mb-3" aria-label="Current disk status">
                <span className="font-medium">{LEVEL_TEXT[status.level]}</span>
                <span className="text-muted">
                  {" "}
                  · {formatBytes(status.usage.availableBytes)} free (
                  {Math.round(status.freePercent)}
                  %)
                </span>
              </p>
            )}
            <Check
              label="Alert me when space runs low"
              checked={alerts.enabled}
              onChange={(v) => {
                setAlerts({ enabled: v });
              }}
            />
            <div
              className={`ml-6 space-y-2 ${alerts.enabled ? "" : "pointer-events-none opacity-50"}`}
            >
              <Row label="Warn when free space is below">
                <NumberField
                  label="Low space warning percent"
                  value={alerts.lowPercent}
                  min={Math.max(5, alerts.criticalPercent + 1)}
                  max={60}
                  suffix="%"
                  onCommit={(v) => {
                    setAlerts({ lowPercent: v });
                  }}
                />
              </Row>
              <Row label="Critical alert below">
                <NumberField
                  label="Critical space percent"
                  value={alerts.criticalPercent}
                  min={1}
                  max={alerts.lowPercent - 1}
                  suffix="%"
                  onCommit={(v) => {
                    setAlerts({ criticalPercent: v });
                  }}
                />
              </Row>
              <Check
                label="Weekly reminder of what can be cleaned"
                checked={alerts.weeklyDigest}
                onChange={(v) => {
                  setAlerts({ weeklyDigest: v });
                }}
              />
              <div className="flex flex-wrap items-center gap-2">
                <Check
                  label="Tell me when a new file is at least"
                  checked={alerts.bigFileAlert}
                  onChange={(v) => {
                    setAlerts({ bigFileAlert: v });
                  }}
                />
                <NumberField
                  label="Big file size in GB"
                  value={alerts.bigFileGb}
                  min={1}
                  max={1000}
                  suffix="GB"
                  onCommit={(v) => {
                    setAlerts({ bigFileGb: v });
                  }}
                />
              </div>
            </div>
            <div className="mt-3 flex flex-wrap items-center gap-2">
              {snoozed ? (
                <>
                  <span className="text-muted">Paused until {formatDate(alerts.snoozedUntil)}</span>
                  <Button
                    onClick={() => {
                      snooze(0);
                    }}
                  >
                    Resume alerts
                  </Button>
                </>
              ) : (
                <>
                  <span className="text-muted">Pause alerts:</span>
                  <Button
                    onClick={() => {
                      snooze(1);
                    }}
                  >
                    1 day
                  </Button>
                  <Button
                    onClick={() => {
                      snooze(7);
                    }}
                  >
                    1 week
                  </Button>
                </>
              )}
              <Button
                className="ml-auto"
                onClick={() => {
                  ipc
                    .sendTestAlert()
                    .then(() => {
                      setMessage({
                        text: "Test alert sent. If nothing appeared, allow DiskPilot in System Settings → Notifications.",
                        error: false,
                      });
                    })
                    .catch(report);
                }}
              >
                Send test alert
              </Button>
            </div>
          </Section>

          <Section title="Colour guide">
            <ul className="space-y-2" aria-label="What the colours mean">
              {COLOUR_GUIDE.map((c) => (
                <li key={c.level} className="flex items-start gap-2">
                  <span className="mt-1">
                    <SafetyDot level={c.level} />
                  </span>
                  <span>
                    <span className="font-medium">{c.title}.</span>{" "}
                    <span className="text-muted">{c.detail}</span>
                  </span>
                </li>
              ))}
            </ul>
          </Section>

          <Section title="Startup">
            <Check
              label="Open DiskPilot in the menu bar when I log in"
              checked={settings.openAtLogin}
              onChange={(v) => {
                ipc.setOpenAtLogin(v).then(replaceSettings).catch(report);
              }}
            />
          </Section>

          <Section title="Ask AI (on this Mac)">
            <AiSettings settings={settings} updateSettings={updateSettings} />
          </Section>

          <Section title="Google Drive">
            <p className="text-muted">
              DiskPilot uses your local Google Drive folder (Drive for desktop) — no sign-in,
              nothing uploaded.
            </p>
            <label className="mt-2 flex items-center gap-2 text-muted">
              <input type="checkbox" disabled checked={false} readOnly />
              Connect Google account for exact matching (coming later)
            </label>
          </Section>

          <Section title="Ignored suggestions">
            {settings.ignoredPaths.length === 0 ? (
              <p className="text-muted">
                None. Use “Ignore” in Clean up to hide an item from suggestions.
              </p>
            ) : (
              <ul className="space-y-1">
                {settings.ignoredPaths.map((p) => (
                  <li key={p} className="flex items-center gap-2">
                    <span className="selectable min-w-0 flex-1 truncate" title={p}>
                      {p}
                    </span>
                    <button
                      type="button"
                      className="rounded px-2 text-[12px] text-muted hover:bg-border hover:text-text"
                      aria-label={`Stop ignoring ${p}`}
                      onClick={() => {
                        void updateSettings((s) => ({
                          ...s,
                          ignoredPaths: s.ignoredPaths.filter((x) => x !== p),
                        }));
                      }}
                    >
                      Stop ignoring
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </Section>

          {build?.debug && (
            <Section title="Test build">
              <Check
                label="Really delete (instead of simulating) in this test build"
                checked={settings.allowRealDeleteInDebug}
                onChange={(v) => {
                  void updateSettings((s) => ({ ...s, allowRealDeleteInDebug: v }));
                }}
              />
            </Section>
          )}

          {build && <p className="text-[12px] text-muted">DiskPilot {build.version}</p>}
        </div>
      </div>
    </main>
  );
}

function AiSettings({ settings, updateSettings }: Pick<Props, "settings" | "updateSettings">) {
  const [models, setModels] = useState<string[] | null>(null);
  const [reason, setReason] = useState<string | null>(null);
  const [checking, setChecking] = useState(false);
  const check = useCallback(
    () =>
      ipc
        .getOllamaModels()
        .then((s) => {
          setModels(s.models.map((m) => m.name));
          setReason(s.available ? null : s.unavailableReason);
        })
        .catch((err: unknown) => {
          setModels([]);
          setReason(toIpcError(err).message);
        }),
    [],
  );
  useEffect(() => {
    void check();
  }, [check]);
  return (
    <>
      <p className="mb-2 text-muted">
        Explains unknown folders using Ollama on this Mac. Only folder paths and the names and sizes
        of items inside are shared with it — never file contents, and nothing leaves your Mac.
      </p>
      <Check
        label="Show “Explain” on folders"
        checked={settings.aiEnabled}
        onChange={(v) => {
          void updateSettings((s) => ({ ...s, aiEnabled: v }));
        }}
      />
      <div
        className={`ml-6 mt-1 flex items-center gap-2 ${settings.aiEnabled ? "" : "pointer-events-none opacity-50"}`}
      >
        <span>Model</span>
        <select
          aria-label="AI model"
          className="h-7 rounded-md border border-border bg-surface px-1.5"
          value={settings.aiModel}
          onChange={(e) => {
            const model = e.target.value;
            void updateSettings((s) => ({ ...s, aiModel: model }));
          }}
        >
          <option value="">Choose a model</option>
          {(models ?? []).map((m) => (
            <option key={m} value={m}>
              {m}
            </option>
          ))}
        </select>
      </div>
      <div className="mt-3 flex items-center gap-2" role="status" aria-label="Ollama status">
        <span className={`text-[12px] ${reason !== null ? "text-review" : "text-muted"}`}>
          {models === null || checking
            ? "Checking Ollama…"
            : reason !== null
              ? reason
              : `Ollama is running · ${String(models.length)} ${models.length === 1 ? "model" : "models"} installed`}
        </span>
        <Button
          className="ml-auto"
          disabled={checking}
          onClick={() => {
            setChecking(true);
            void check().finally(() => {
              setChecking(false);
            });
          }}
        >
          Check Ollama
        </Button>
      </div>
    </>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section aria-label={title} className="rounded-lg border border-border bg-surface p-4">
      <h2 className="mb-2 font-semibold">{title}</h2>
      {children}
    </section>
  );
}

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-center gap-2">
      <span>{label}</span>
      {children}
    </div>
  );
}

function Check({
  label,
  checked,
  onChange,
}: {
  label: string;
  checked: boolean;
  onChange: (v: boolean) => void;
}) {
  return (
    <label className="flex items-center gap-2 py-0.5">
      <input
        type="checkbox"
        checked={checked}
        onChange={(e) => {
          onChange(e.target.checked);
        }}
      />
      {label}
    </label>
  );
}
