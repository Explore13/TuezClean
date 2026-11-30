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
  revealInFinder: (id: number) => call<null>("reveal_in_finder", { id }),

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
