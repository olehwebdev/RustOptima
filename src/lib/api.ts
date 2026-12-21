// Typed wrappers around the Tauri commands in src-tauri/src/commands.rs.
// In a plain browser (`pnpm dev` without Tauri) they fall back to an
// in-memory mock, so the UI can be worked on anywhere.
import { invoke, isTauri } from "@tauri-apps/api/core";

export type Source = "gameConfig" | "launchOption" | "windows" | "inGame";

export type Action =
  | { kind: "configValue"; key: string; value: string }
  | { kind: "launchOption"; option: string }
  | { kind: "windows"; setting: string };

export interface Tweak {
  id: string;
  source: Source;
  action: Action;
  recommended: boolean;
  affectsFps: boolean;
}

export interface Change {
  id: number;
  tweakId: string;
  target: string;
  key: string;
  before: string | null;
  after: string;
  appliedAt: number;
  status: "active" | "undone";
}

export interface SystemInfo {
  os: string | null;
  cpu: string | null;
  cpuCores: number;
  memoryGb: number | null;
  gpu: string | null;
  gpuMemoryGb: number | null;
}

export interface GameStatus {
  running: boolean;
  installDir: string | null;
}

export interface Settings {
  language: "en" | "ru" | "uk";
  labs: { tattooPainter: boolean; streamDrops: boolean };
  steamRoot: string | null;
}

export const inDesktopApp = isTauri();

export const api = {
  systemInfo: () => call<SystemInfo>("system_info"),
  gameStatus: () => call<GameStatus>("game_status"),
  listTweaks: () => call<Tweak[]>("list_tweaks"),
  applyTweak: (id: string) => call<Change>("apply_tweak", { id }),
  undoChange: (id: number) => call<Change>("undo_change", { id }),
  undoAll: () => call<Change[]>("undo_all"),
  listHistory: () => call<Change[]>("list_history"),
  getSettings: () => call<Settings>("get_settings"),
  saveSettings: (settings: Settings) => call<Settings>("save_settings", { settings }),
};

function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (inDesktopApp) return invoke<T>(cmd, args);
  return mock(cmd, args) as Promise<T>;
}

// ---------------------------------------------------------------------------
// Browser preview mock. Mirrors crates/optima-core/src/tweaks.rs.

const cfg = (key: string, value: string): Action => ({ kind: "configValue", key, value });
const MOCK_TWEAKS: Tweak[] = [
  { id: "grass-distance", source: "gameConfig", action: cfg("grass.distance", "60"), recommended: true, affectsFps: true },
  { id: "gc-buffer", source: "launchOption", action: { kind: "launchOption", option: "-gc.buffer 4096" }, recommended: true, affectsFps: true },
  { id: "power-plan", source: "windows", action: { kind: "windows", setting: "highPerformancePowerPlan" }, recommended: true, affectsFps: true },
  { id: "cache-cores", source: "windows", action: { kind: "windows", setting: "pinToCacheCores" }, recommended: false, affectsFps: true },
  { id: "motion-blur", source: "gameConfig", action: cfg("effects.motionblur", "False"), recommended: false, affectsFps: true },
  { id: "server-hitmarker", source: "inGame", action: cfg("client.hitmarker_server", "True"), recommended: false, affectsFps: false },
  { id: "fullscreen-opt", source: "windows", action: { kind: "windows", setting: "disableFullscreenOptimizations" }, recommended: false, affectsFps: true },
  { id: "game-mode", source: "windows", action: { kind: "windows", setting: "gameMode" }, recommended: false, affectsFps: true },
];

const mockConfig: Record<string, string> = { "grass.distance": "100" };
const mockHistory: Change[] = [];
let mockSettings: Settings = { language: "en", labs: { tattooPainter: false, streamDrops: false }, steamRoot: null };

async function mock(cmd: string, args: Record<string, unknown> = {}): Promise<unknown> {
  await new Promise((r) => setTimeout(r, 120));
  switch (cmd) {
    case "system_info":
      return { os: "Browser preview", cpu: null, cpuCores: navigator.hardwareConcurrency ?? 0, memoryGb: null, gpu: null, gpuMemoryGb: null } satisfies SystemInfo;
    case "game_status":
      return { running: false, installDir: "C:\\Program Files (x86)\\Steam\\steamapps\\common\\Rust" } satisfies GameStatus;
    case "list_tweaks":
      return MOCK_TWEAKS;
    case "apply_tweak": {
      const tweak = MOCK_TWEAKS.find((t) => t.id === args.id);
      if (!tweak) throw `unknown tweak: ${String(args.id)}`;
      if (tweak.action.kind !== "configValue") throw "this kind of tweak is not supported yet: launch options and Windows settings need the helper";
      const { key, value } = tweak.action;
      const change: Change = {
        id: mockHistory.length + 1,
        tweakId: tweak.id,
        target: "client.cfg",
        key,
        before: mockConfig[key] ?? null,
        after: value,
        appliedAt: Math.floor(Date.now() / 1000),
        status: "active",
      };
      mockConfig[key] = value;
      mockHistory.push(change);
      return change;
    }
    case "undo_change": {
      const change = mockHistory.find((c) => c.id === args.id);
      if (!change) throw `unknown change: ${String(args.id)}`;
      if (change.before === null) delete mockConfig[change.key];
      else mockConfig[change.key] = change.before;
      change.status = "undone";
      return change;
    }
    case "undo_all": {
      const undone = [...mockHistory].reverse().filter((c) => c.status === "active");
      for (const c of undone) await mock("undo_change", { id: c.id });
      return undone;
    }
    case "list_history":
      return [...mockHistory].reverse();
    case "get_settings":
      return mockSettings;
    case "save_settings":
      mockSettings = args.settings as Settings;
      return mockSettings;
    default:
      throw `unknown command ${cmd}`;
  }
}
