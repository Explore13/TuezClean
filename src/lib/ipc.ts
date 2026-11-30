/**
 * Typed IPC client. The ONLY module that talks to Tauri.
 * Views and components import from here, never from @tauri-apps/api directly.
 */
import { invoke } from "@tauri-apps/api/core";

export type AccessStatus = "granted" | "denied" | "unknown";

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
};

export type Ipc = typeof ipc;
