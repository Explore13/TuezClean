import type { Settings } from "../lib/ipc";

/** Default settings for tests; mirrors the Rust defaults. Spread and override per test. */
export const DEFAULT_SETTINGS: Settings = {
  pinnedFolders: [],
  showHidden: false,
  protectedPaths: [],
  allowRealDeleteInDebug: false,
  alerts: {
    enabled: true,
    lowPercent: 20,
    criticalPercent: 10,
    weeklyDigest: true,
    bigFileAlert: true,
    bigFileGb: 5,
    snoozedUntil: 0,
  },
  openAtLogin: false,
  ignoredPaths: [],
  aiEnabled: false,
  aiModel: "",
  aiProvider: "ollama",
  aiModels: {},
  recents: { sort: "last_opened", descending: true, rangeDays: 7, group: "none" },
};
