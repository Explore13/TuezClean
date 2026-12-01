/**
 * Typed IPC client. The ONLY module that talks to Tauri.
 * Views and components import from here, never from @tauri-apps/api directly.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type AccessStatus = "granted" | "denied" | "unknown";

export interface VolumeUsage {
  totalBytes: number;
  availableBytes: number;
}

export interface ScanSummary {
  rootId: number;
  rootDisplay: string;
  startedAt: number;
  finishedAt: number;
  errorCount: number;
  totalSize: number;
  fileCount: number;
}

export interface EntryView {
  id: number;
  parentId: number | null;
  name: string;
  path: string;
  isDir: boolean;
  size: number;
  logicalSize: number;
  fileCount: number;
  modified: number | null;
  created: number | null;
  accessed: number | null;
  dataless: boolean;
  unreadable: boolean;
  otherVolume: boolean;
  /** Cache folder: total size known, contents not stored in the index. */
  summarized: boolean;
}

export interface Crumb {
  id: number;
  name: string;
}

export interface ScanProgress {
  files: number;
  dirs: number;
  bytes: number;
  errors: number;
  currentPath: string;
}

export interface ScanState {
  running: boolean;
  progress: ScanProgress | null;
}

export type FileKind =
  | "folder"
  | "application"
  | "document"
  | "image"
  | "video"
  | "audio"
  | "code"
  | "archive"
  | "installer"
  | "other";

export interface FsEntry {
  name: string;
  path: string;
  isDir: boolean;
  isSymlink: boolean;
  isHidden: boolean;
  isPackage: boolean;
  size: number | null;
  fileCount: number | null;
  modified: number | null;
  created: number | null;
  accessed: number | null;
  dataless: boolean;
  summarized: boolean;
  kind: FileKind;
}

export interface DirListing {
  path: string;
  parent: string | null;
  entries: FsEntry[];
  hiddenCount: number;
  truncated: boolean;
}

export interface Location {
  label: string;
  path: string;
}

export interface RecentItem {
  name: string;
  path: string;
  isDir: boolean;
  isPackage: boolean;
  size: number | null;
  lastOpened: number | null;
  modified: number | null;
  created: number | null;
  added: number | null;
  kind: FileKind;
}

export interface RecentsResult {
  items: RecentItem[];
  total: number;
  truncated: boolean;
}

export type RecentsSort =
  "last_opened" | "modified" | "created" | "added" | "name" | "size" | "kind";
export type RecentsGroup = "none" | "day" | "kind" | "folder";

export type AiProvider = "ollama" | "gemini" | "openai" | "anthropic" | "grok";

/** Cloud providers: label shown in Settings and the small, fast default model. */
export const CLOUD_AI: {
  id: Exclude<AiProvider, "ollama">;
  label: string;
  defaultModel: string;
}[] = [
  { id: "gemini", label: "Google Gemini", defaultModel: "gemini-flash-lite-latest" },
  { id: "openai", label: "OpenAI", defaultModel: "gpt-5-mini" },
  { id: "anthropic", label: "Anthropic Claude", defaultModel: "claude-haiku-5-5" },
  { id: "grok", label: "xAI Grok", defaultModel: "grok-4-fast-non-reasoning" },
];

export interface Settings {
  pinnedFolders: string[];
  showHidden: boolean;
  protectedPaths: string[];
  allowRealDeleteInDebug: boolean;
  alerts: AlertPrefs;
  openAtLogin: boolean;
  ignoredPaths: string[];
  aiEnabled: boolean;
  aiModel: string;
  aiProvider: AiProvider;
  aiModels: Partial<Record<AiProvider, string>>;
  recents: {
    sort: RecentsSort;
    descending: boolean;
    rangeDays: number;
    group: RecentsGroup;
  };
}

export type Level = "safe" | "review" | "keep";

export interface AlertPrefs {
  enabled: boolean;
  lowPercent: number;
  criticalPercent: number;
  weeklyDigest: boolean;
  bigFileAlert: boolean;
  bigFileGb: number;
  /** Unix seconds; 0 when not snoozed. */
  snoozedUntil: number;
}

export type SpaceLevel = "ok" | "low" | "critical";

export interface VolumeStatus {
  usage: VolumeUsage;
  freePercent: number;
  level: SpaceLevel;
}

export interface Suggestion {
  path: string;
  name: string;
  isDir: boolean;
  size: number;
  modified: number | null;
  lastActivity: number | null;
}

export interface Category {
  ruleId: string;
  level: Level;
  title: string;
  reason: string;
  restore: string;
  items: Suggestion[];
  total: number;
}

export interface Blocked {
  protection: string;
  path: string;
  reason: string;
}

export interface PlanItem {
  path: string;
  name: string;
  isDir: boolean;
  size: number;
  blocked: Blocked | null;
}

export interface DeletePlan {
  id: number;
  items: PlanItem[];
  permanent: boolean;
  totalSize: number;
  allowedCount: number;
  requiresTypedConfirmation: boolean;
  dryRun: boolean;
}

export type Outcome = "trashed" | "deleted" | "simulated" | "skipped" | "failed";

export interface ItemResult {
  path: string;
  outcome: Outcome;
  size: number;
  message: string | null;
  actionId: number | null;
}

export interface DeleteResult {
  results: ItemResult[];
  freed: number;
  dryRun: boolean;
}

export interface HistoryEntry {
  id: number;
  time: number;
  method: "trash" | "permanent" | "command" | "move";
  originalPath: string;
  trashPath: string | null;
  size: number;
  undone: boolean;
  detail: string | null;
  canUndo: boolean;
}

export interface BuildInfo {
  debug: boolean;
  dryRun: boolean;
  version: string;
}

export interface ToolStatus {
  id: string;
  title: string;
  description: string;
  command: string;
  available: boolean;
  unavailableReason: string | null;
  size: number | null;
}

export interface DevPath {
  path: string;
  title: string;
  note: string;
  size: number;
}

export interface OllamaModel {
  name: string;
  sizeText: string;
  size: number | null;
  modified: string;
}

export interface DevCleanup {
  tools: ToolStatus[];
  paths: DevPath[];
  ollama: { available: boolean; unavailableReason: string | null; models: OllamaModel[] };
}

export interface ToolRun {
  id: string;
  command: string;
  success: boolean;
  freed: number | null;
  output: string;
  simulated: boolean;
}

export interface DuplicateFile {
  path: string;
  name: string;
  modified: number | null;
  protected: boolean;
  location: "local" | "google_drive" | "icloud" | "other_cloud";
}

export interface DuplicateGroup {
  size: number;
  files: DuplicateFile[];
  reclaimable: number;
}

export interface DuplicatesReport {
  groups: DuplicateGroup[];
  partial: boolean;
  bytesRead: number;
}

export type Confidence = "exact" | "likely" | "possible";

export interface DriveMatch {
  localPath: string;
  localName: string;
  size: number;
  drivePath: string;
  confidence: Confidence;
  modified: number | null;
}

export interface DriveReport {
  accounts: string[];
  driveFiles: number;
  matches: DriveMatch[];
  downloaded: { path: string; size: number }[];
}

export interface SearchRequest {
  text: string;
  includeFolders: boolean;
  minSize: number | null;
  modifiedBefore: number | null;
  modifiedAfter: number | null;
  kind: FileKind | null;
}

export interface SearchHit extends EntryView {
  kind: FileKind;
}

export interface ProposedMove {
  from: string;
  to: string;
  name: string;
  folder: string;
  size: number;
}

export interface OrganizePlan {
  tidy: { root: string; label: string; moves: ProposedMove[] }[];
  emptyFolders: string[];
  outsideProjects: string[];
  nested: { path: string; depth: number }[];
}

export interface MoveResult {
  from: string;
  to: string;
  outcome: "moved" | "simulated" | "skipped" | "failed";
  message: string | null;
}

export interface TrendPoint {
  time: number;
  totalBytes: number;
  availableBytes: number;
}

export interface Explanation {
  level: Level | null;
  what: string;
  risk: string;
  breaks: string;
  unaffected: string;
  restore: string;
  model: string;
  provider: AiProvider;
}

export interface ItemExplanation {
  protected: string | null;
  rule: { title: string; level: Level; reason: string; restore: string } | null;
  ai: Explanation | null;
  aiNote: string | null;
}

export type ScanFinished =
  { status: "completed" } | { status: "cancelled" } | { status: "failed"; message: string };

/** Shape produced by the Rust `AppError` serializer. */
interface IpcErrorPayload {
  kind: string;
  message: string;
}

/** Error thrown by every IPC call. `kind` is stable for branching; `message` is user-facing. */
export class IpcError extends Error {
  readonly kind: string;

  constructor(kind: string, message: string) {
    super(message);
    this.name = "IpcError";
    this.kind = kind;
  }
}

function isPayload(value: unknown): value is IpcErrorPayload {
  return (
    typeof value === "object" &&
    value !== null &&
    "kind" in value &&
    "message" in value &&
    typeof value.kind === "string" &&
    typeof value.message === "string"
  );
}

/** Normalise anything thrown by `invoke` into an `IpcError`. */
export function toIpcError(value: unknown): IpcError {
  if (value instanceof IpcError) return value;
  if (isPayload(value)) return new IpcError(value.kind, value.message);
  if (value instanceof Error) return new IpcError("unknown", value.message);
  if (typeof value === "string") return new IpcError("unknown", value);
  return new IpcError("unknown", "Something went wrong.");
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw toIpcError(error);
  }
}

export const ipc = {
  getFullDiskAccessStatus: () => call<AccessStatus>("get_full_disk_access_status"),
  openFullDiskAccessSettings: () => call<null>("open_full_disk_access_settings"),
  relaunchApp: () => call<null>("relaunch_app"),

  getVolumeUsage: () => call<VolumeUsage>("get_volume_usage"),
  startScan: () => call<null>("start_scan"),
  cancelScan: () => call<null>("cancel_scan"),
  getScanState: () => call<ScanState>("get_scan_state"),
  getScanSummary: () => call<ScanSummary | null>("get_scan_summary"),
  getEntry: (id: number) => call<EntryView>("get_entry", { id }),
  getChildren: (id: number, limit: number) => call<EntryView[]>("get_children", { id, limit }),
  getAncestors: (id: number) => call<Crumb[]>("get_ancestors", { id }),
  getLargestFiles: (limit: number) => call<EntryView[]>("get_largest_files", { limit }),
  getUnreadableFolders: () => call<string[] | null>("get_unreadable_folders"),
  revealInFinder: (id: number) => call<null>("reveal_in_finder", { id }),

  getLocations: () => call<Location[]>("get_locations"),
  resolvePath: (input: string) => call<string>("resolve_path", { input }),
  listDirectory: (path: string, showHidden: boolean) =>
    call<DirListing>("list_directory", { path, showHidden }),
  getLastOpened: (paths: string[]) => call<Record<string, number>>("get_last_opened", { paths }),
  openPath: (path: string) => call<null>("open_path", { path }),
  revealPath: (path: string) => call<null>("reveal_path", { path }),
  openInTerminal: (path: string) => call<null>("open_in_terminal", { path }),
  quickLook: (path: string) => call<null>("quick_look", { path }),
  getRecents: (rangeDays: number, includeHidden: boolean) =>
    call<RecentsResult>("get_recents", { rangeDays, includeHidden }),
  startRecentsWatch: () => call<null>("start_recents_watch"),
  stopRecentsWatch: () => call<null>("stop_recents_watch"),
  getSettings: () => call<Settings>("get_settings"),
  saveSettings: (settings: Settings) => call<Settings>("save_settings", { settings }),
  getBuildInfo: () => call<BuildInfo>("get_build_info"),
  getVolumeStatus: () => call<VolumeStatus>("get_volume_status"),
  snoozeAlerts: (days: number) => call<Settings>("snooze_alerts", { days }),
  setOpenAtLogin: (enabled: boolean) => call<Settings>("set_open_at_login", { enabled }),
  sendTestAlert: () => call<null>("send_test_alert"),
  getDevCleanup: () => call<DevCleanup>("get_dev_cleanup"),
  findDuplicates: (refresh = false) =>
    call<DuplicatesReport | null>("find_duplicates", { refresh }),
  searchFiles: (request: SearchRequest) =>
    call<SearchHit[] | null>("search_files", { request: { ...request, limit: 0 } }),
  getOrganizePlan: () => call<OrganizePlan>("get_organize_plan"),
  getTrend: () => call<TrendPoint[]>("get_trend"),
  explainItem: (path: string, size: number | null) =>
    call<ItemExplanation>("explain_item", { path, size }),
  getOllamaModels: () => call<DevCleanup["ollama"]>("get_ollama_models"),
  getAiKeys: () => call<AiProvider[]>("get_ai_keys"),
  setAiKey: (provider: AiProvider, key: string) => call<null>("set_ai_key", { provider, key }),
  deleteAiKey: (provider: AiProvider) => call<null>("delete_ai_key", { provider }),
  testAi: (provider: AiProvider, model: string) => call<string>("test_ai", { provider, model }),
  applyMoves: (moves: { from: string; to: string }[]) =>
    call<MoveResult[]>("apply_moves", { moves }),
  findDriveMatches: (refresh = false) =>
    call<DriveReport | null>("find_drive_matches", { refresh }),
  runToolCleaner: (id: string) => call<ToolRun>("run_tool_cleaner", { id }),
  removeOllamaModel: (name: string) => call<ToolRun>("remove_ollama_model", { name }),
  getSuggestions: () => call<Category[] | null>("get_suggestions"),
  classifyPaths: (paths: string[]) => call<Record<string, Level>>("classify_paths", { paths }),
  prepareDelete: (paths: string[], permanent: boolean) =>
    call<DeletePlan>("prepare_delete", { paths, permanent }),
  executeDelete: (planId: number, confirmation: string | null) =>
    call<DeleteResult>("execute_delete", { planId, confirmation }),
  getHistory: () => call<HistoryEntry[]>("get_history"),
  undoAction: (id: number) => call<HistoryEntry>("undo_action", { id }),

  onRecentsChanged: (handler: () => void): Promise<UnlistenFn> =>
    listen("recents://changed", () => {
      handler();
    }),

  onScanProgress: (handler: (progress: ScanProgress) => void): Promise<UnlistenFn> =>
    listen<ScanProgress>("scan://progress", (event) => {
      handler(event.payload);
    }),
  onScanFinished: (handler: (finished: ScanFinished) => void): Promise<UnlistenFn> =>
    listen<ScanFinished>("scan://finished", (event) => {
      handler(event.payload);
    }),
};

export type Ipc = typeof ipc;
