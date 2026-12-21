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

export type TargetKind = "gameConfig" | "launchOptions" | "windows";

export interface Change {
  id: number;
  tweakId: string;
  targetKind: TargetKind;
  target: string;
  key: string;
  before: string | null;
  after: string;
  appliedAt: number;
  status: "active" | "undone";
  /** Being tested by auto-optimize. */
  trial: boolean;
}

/** Result of undoing several changes: one failure doesn't stop the rest. */
export interface UndoReport {
  undone: Change[];
  failed: { change: Change; error: string }[];
}

export interface StartupNotice {
  interrupted: UndoReport;
  damagedHistory: string | null;
}

export interface SystemInfo {
  os: string | null;
  cpu: string | null;
  cpuCores: number;
  memoryGb: number | null;
  gpu: string | null;
  gpuMemoryGb: number | null;
}

export type CheckStatus = "pass" | "info" | "warn" | "unknown";

export interface Check {
  id: string;
  status: CheckStatus;
  params: Record<string, string>;
}

export interface PcScan {
  system: SystemInfo;
  memory: { modules: number; kind: "ddr3" | "ddr4" | "ddr5" | "other" | null; configuredMts: number | null; ratedMts: number | null };
  gpuDriver: { name: string; version: string | null; date: string | null } | null;
  display: { width: number; height: number; refreshHz: number } | null;
  gameDrive: { mount: string; kind: "ssd" | "hdd" | "unknown"; totalGb: number; freeGb: number } | null;
  powerPlan: string | null;
  backgroundApps: string[];
}

export interface ScanReport {
  scan: PcScan;
  checks: Check[];
  score: number;
}

export interface Report {
  id: string;
  startedAt: number;
  durationS: number;
  frames: number;
  avgFps: number;
  low1Fps: number;
  low01Fps: number;
  stutters: number;
  cpuBoundPercent: number | null;
  /** Missing in reports saved before these fields existed. */
  gpuBoundPercent?: number | null;
  /** Frames where neither CPU nor GPU was busy: a cap, V-Sync or throttling. */
  waitingPercent?: number | null;
  /** Set when the run was held at a fixed FPS. */
  fpsCap?: number | null;
  /** Seconds the game was not in the foreground while recording. */
  unfocusedS?: number | null;
  /** Frames left out because the game was in the background then. */
  excludedFrames?: number;
  frameTimesMs: number[];
}

export type GraphicsControl =
  | { kind: "range"; min: number; max: number; step: number }
  | { kind: "toggle" }
  | { kind: "choice"; options: string[] };
export type GraphicsGroup = "distance" | "shadows" | "foliage" | "water" | "effects";
export type Cost = "low" | "medium" | "high";
export type Preset = "competitive" | "balanced" | "visual";

export interface GraphicsSetting {
  id: string;
  key: string;
  group: GraphicsGroup;
  control: GraphicsControl;
  cost: Cost;
  /** Competitive, Balanced, Visual. */
  presets: [string, string, string];
}

export interface GameStatus {
  running: boolean;
  steamRunning: boolean;
  installDir: string | null;
}

export interface Settings {
  language: "en" | "ru" | "uk";
  labs: { tattooPainter: boolean; streamDrops: boolean };
  steamRoot: string | null;
}

// Auto-optimize. Mirrors crates/optima-core/src/optimize.rs.
export type OptimizeMode = "quick" | "deep";
export type CandidateKind = { kind: "tweak"; id: string } | { kind: "graphics"; id: string; value: string } | { kind: "graphicsGroup"; id: GraphicsGroup; items: { id: string; value: string }[] };
export interface Candidate {
  kind: CandidateKind;
  live: boolean;
}
export interface Sample {
  avgFps: number;
  low1Fps: number;
}
export interface Noise {
  avgPct: number;
  lowPct: number;
}
export type Verdict = "kept" | "withinNoise" | "worse" | "alreadySet" | "failed";
export interface Step {
  candidate: Candidate;
  verdict: Verdict;
  before: Sample | null;
  after: Sample | null;
  changeIds: number[];
  error: string | null;
}
export type Outcome = "completed" | "capReached" | "timeUp" | "stopped" | "hardStop" | "notConfirmed" | "failed";
export type Prompt = "getInPosition" | "backInPosition" | "recording" | "closing" | "closeGame" | "launching" | "working";
export interface OptimizeSummary {
  id: string;
  mode: OptimizeMode;
  startedAt: number;
  endedAt: number;
  outcome: Outcome;
  baseline: Sample | null;
  noise: Noise | null;
  /** The fields below are missing in reports from older versions. */
  restartNoise?: Noise | null;
  fpsCap?: number | null;
  /** Rejected changes that are still applied, by history id. */
  notUndone?: number[];
  result: Sample | null;
  steps: Step[];
  error: string | null;
}
export interface OptimizeStatus {
  running: boolean;
  mode: OptimizeMode | null;
  prompt: Prompt | null;
  candidate: Candidate | null;
  candidates: number;
  /** Both 0 until the player is in position. */
  startedAt: number;
  deadline: number;
  summary: OptimizeSummary | null;
  error: string | null;
}

export const inDesktopApp = isTauri();

export const api = {
  systemInfo: () => call<SystemInfo>("system_info"),
  gameStatus: () => call<GameStatus>("game_status"),
  scanPc: () => call<ScanReport>("scan_pc"),
  runBenchmark: (seconds: number, displayHz?: number) => call<Report>("run_benchmark", { seconds, displayHz: displayHz ?? null }),
  listBenchmarks: () => call<Report[]>("list_benchmarks"),
  listTweaks: () => call<Tweak[]>("list_tweaks"),
  tweakCurrentValue: (id: string) => call<string | null>("tweak_current_value", { id }),
  applyTweak: (id: string) => call<Change | null>("apply_tweak", { id }),
  undoChange: (id: number) => call<Change>("undo_change", { id }),
  undoAll: () => call<UndoReport>("undo_all"),
  startupNotice: () => call<StartupNotice>("startup_notice"),
  listHistory: () => call<Change[]>("list_history"),
  graphicsCatalog: () => call<GraphicsSetting[]>("graphics_catalog"),
  /** Current client.cfg values by setting id; settings missing from the file are left out. */
  graphicsValues: () => call<Record<string, string>>("graphics_values"),
  applyGraphics: (values: Record<string, string>) => call<Change[]>("apply_graphics", { values }),
  getSettings: () => call<Settings>("get_settings"),
  saveSettings: (settings: Settings) => call<Settings>("save_settings", { settings }),
  optimizeStart: (mode: OptimizeMode, displayHz?: number) => call<void>("optimize_start", { mode, displayHz: displayHz ?? null }),
  optimizeStatus: () => call<OptimizeStatus>("optimize_status"),
  optimizeStop: () => call<void>("optimize_stop"),
  optimizeReady: () => call<void>("optimize_ready"),
  listOptimizeReports: () => call<OptimizeSummary[]>("list_optimize_reports"),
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

const BALANCED = "381b4222-f694-41f0-9685-ff5bb260df2e";
const HIGH_PERFORMANCE = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";

/** Mirrors `resolve` in crates/optima-core/src/history.rs. Throws for unsupported tweaks. */
export function resolve(action: Action): [TargetKind, string, string] {
  switch (action.kind) {
    case "configValue":
      return ["gameConfig", action.key, action.value];
    case "launchOption": {
      const [flag, ...rest] = action.option.split(" ");
      return ["launchOptions", flag, rest.join(" ")];
    }
    case "windows": {
      const map: Record<string, [string, string]> = {
        highPerformancePowerPlan: ["powerPlan", HIGH_PERFORMANCE],
        gameMode: ["gameMode", "1"],
        disableFullscreenOptimizations: ["fullscreenOptimizations", "~ DISABLEDXMAXIMIZEDWINDOWEDMODE"],
      };
      const kv = map[action.setting];
      if (!kv) throw "this kind of tweak is not supported yet: CPU affinity is set while the game runs; coming with the helper";
      return ["windows", ...kv];
    }
  }
}

// Mirrors crates/optima-core/src/graphics.rs.
const rng = (min: number, max: number, step: number): GraphicsControl => ({ kind: "range", min, max, step });
const TOG: GraphicsControl = { kind: "toggle" };
const g = (id: string, key: string, group: GraphicsGroup, control: GraphicsControl, cost: Cost, presets: [string, string, string]): GraphicsSetting => ({
  id,
  key,
  group,
  control,
  cost,
  presets,
});
const MOCK_GRAPHICS: GraphicsSetting[] = [
  g("draw-distance", "graphics.drawdistance", "distance", rng(500, 2500, 50), "high", ["1500", "2000", "2500"]),
  g("lod-bias", "graphics.lodbias", "distance", rng(0.25, 5, 0.25), "high", ["0.5", "1", "2"]),
  g("mesh-quality", "mesh.quality", "distance", rng(0, 100, 10), "medium", ["0", "50", "100"]),
  g("terrain-quality", "terrain.quality", "distance", rng(0, 100, 10), "medium", ["0", "50", "100"]),
  g("decor-quality", "decor.quality", "distance", rng(0, 100, 10), "low", ["0", "50", "100"]),
  g("anisotropic", "graphics.af", "distance", { kind: "choice", options: ["1", "2", "4", "8", "16"] }, "low", ["1", "4", "16"]),
  g("parallax", "graphics.parallax", "distance", rng(0, 2, 1), "medium", ["0", "1", "2"]),
  g("shadow-quality", "graphics.shadowmode", "shadows", rng(0, 2, 1), "high", ["1", "1", "2"]),
  g("shadow-lights", "graphics.shadowlights", "shadows", rng(0, 2, 1), "medium", ["0", "1", "2"]),
  g("contact-shadows", "graphics.contactshadows", "shadows", TOG, "medium", ["False", "False", "True"]),
  g("aggressive-shadow-lod", "graphics.aggressiveshadowlod", "shadows", TOG, "medium", ["True", "True", "False"]),
  g("ambient-occlusion", "effects.ao", "shadows", TOG, "medium", ["False", "False", "True"]),
  g("tree-quality", "tree.quality", "foliage", rng(0, 600, 10), "high", ["50", "200", "400"]),
  g("tree-meshes", "tree.meshes", "foliage", rng(10, 300, 10), "medium", ["50", "100", "200"]),
  g("grass-quality", "grass.quality", "foliage", rng(0, 100, 10), "medium", ["0", "50", "100"]),
  g("grass-displacement", "grass.displacement", "foliage", TOG, "low", ["False", "True", "True"]),
  g("water-quality", "water.quality", "water", rng(0, 2, 1), "medium", ["0", "1", "2"]),
  g("water-reflections", "water.reflections", "water", rng(0, 2, 1), "medium", ["0", "1", "2"]),
  g("particle-quality", "particle.quality", "effects", rng(0, 100, 10), "low", ["0", "50", "100"]),
  g("advanced-weather", "graphics.advancedweather", "effects", TOG, "low", ["False", "True", "True"]),
  g("bloom", "effects.bloom", "effects", TOG, "low", ["False", "True", "True"]),
  g("sun-shafts", "effects.shafts", "effects", TOG, "low", ["False", "False", "True"]),
  g("lens-dirt", "effects.lensdirt", "effects", TOG, "low", ["False", "False", "True"]),
  g("vignette", "effects.vignet", "effects", TOG, "low", ["False", "False", "True"]),
  g("sharpen", "effects.sharpen", "effects", TOG, "low", ["True", "True", "True"]),
];
// A real player's client.cfg, minus one key to show how missing settings are hidden.
const mockGraphics: Record<string, string> = {
  "graphics.drawdistance": "1506",
  "graphics.lodbias": "0.5",
  "mesh.quality": "0",
  "terrain.quality": "0",
  "decor.quality": "0",
  "graphics.af": "1",
  "graphics.parallax": "0",
  "graphics.shadowmode": "2",
  "graphics.shadowlights": "1",
  "graphics.contactshadows": "False",
  "graphics.aggressiveshadowlod": "True",
  "effects.ao": "False",
  "tree.quality": "10",
  "tree.meshes": "10",
  "grass.quality": "0",
  "grass.displacement": "False",
  "water.quality": "0",
  "water.reflections": "0",
  "particle.quality": "0",
  "graphics.advancedweather": "True",
  "effects.bloom": "False",
  "effects.shafts": "False",
  "effects.lensdirt": "False",
  "effects.sharpen": "True",
};

const mockConfig: Record<string, string> = { "gameConfig:grass.distance": "100", "windows:powerPlan": BALANCED };
const mockHistory: Change[] = [];
const mockReports: Report[] = [];
let mockSettings: Settings = { language: "en", labs: { tattooPainter: false, streamDrops: false }, steamRoot: null };

async function mock(cmd: string, args: Record<string, unknown> = {}): Promise<unknown> {
  await new Promise((r) => setTimeout(r, 120));
  switch (cmd) {
    case "system_info":
      return { os: "Browser preview", cpu: null, cpuCores: navigator.hardwareConcurrency ?? 0, memoryGb: null, gpu: null, gpuMemoryGb: null } satisfies SystemInfo;
    case "scan_pc":
      // Sample machine for the browser preview.
      return {
        scan: {
          system: { os: "Windows 11 Pro 24H2", cpu: "AMD Ryzen 7 5800X3D", cpuCores: 16, memoryGb: 32, gpu: "NVIDIA GeForce RTX 3070", gpuMemoryGb: 8 },
          memory: { modules: 2, kind: "ddr4", configuredMts: 2133, ratedMts: 3600 },
          gpuDriver: { name: "NVIDIA GeForce RTX 3070", version: "32.0.15.6094", date: "2025-03-18" },
          display: { width: 2560, height: 1440, refreshHz: 165 },
          gameDrive: { mount: "D:\\", kind: "ssd", totalGb: 931.5, freeGb: 214.2 },
          powerPlan: BALANCED,
          backgroundApps: ["Overwolf"],
        },
        checks: [
          { id: "memorySpeed", status: "warn", params: { now: "2133", rated: "3600" } },
          { id: "memorySize", status: "pass", params: { gb: "32" } },
          { id: "driveKind", status: "pass", params: { mount: "D:\\" } },
          { id: "driveSpace", status: "pass", params: { mount: "D:\\", free: "214", min: "20" } },
          { id: "powerPlan", status: "info", params: { scheme: BALANCED } },
          { id: "gpuDriver", status: "info", params: { date: "2025-03-18", days: "643" } },
          { id: "backgroundApps", status: "info", params: { apps: "Overwolf", count: "1" } },
        ],
        score: 70,
      } satisfies ScanReport;
    case "run_benchmark": {
      // The preview fakes a short run from deterministic sample frames.
      await new Promise((r) => setTimeout(r, 1500));
      const n = mockReports.length;
      const all = Array.from({ length: 6000 }, (_, i) => 8.4 - n * 0.3 + Math.sin(i / 40) * 0.8 + ((i * 7919) % 997 === 0 ? 48 : 0));
      // Keep the slowest frame per point, like the real report.
      const frames = Array.from({ length: 600 }, (_, i) => Math.max(...all.slice(i * 10, i * 10 + 10)));
      const sorted = [...all].sort((a, b) => b - a);
      const mean = (xs: number[]) => xs.reduce((a, b) => a + b, 0) / xs.length;
      const r1 = (v: number) => Math.round(v * 10) / 10;
      const report: Report = {
        id: String(Date.now()),
        startedAt: Math.floor(Date.now() / 1000),
        durationS: Number(args.seconds),
        frames: all.length,
        avgFps: r1(1000 / mean(all)),
        low1Fps: r1(1000 / mean(sorted.slice(0, 60))),
        low01Fps: r1(1000 / mean(sorted.slice(0, 6))),
        stutters: all.filter((f) => f > 50).length,
        cpuBoundPercent: 68,
        gpuBoundPercent: 30,
        waitingPercent: 2,
        fpsCap: null,
        unfocusedS: 0,
        frameTimesMs: frames,
      };
      mockReports.unshift(report);
      return report;
    }
    case "list_benchmarks":
      return mockReports;
    case "game_status":
      return { running: false, steamRunning: false, installDir: "C:\\Program Files (x86)\\Steam\\steamapps\\common\\Rust" } satisfies GameStatus;
    case "list_tweaks":
      return MOCK_TWEAKS;
    case "tweak_current_value": {
      const tweak = MOCK_TWEAKS.find((t) => t.id === args.id);
      if (!tweak) throw `unknown tweak: ${String(args.id)}`;
      const [kind, key] = resolve(tweak.action);
      return mockConfig[`${kind}:${key}`] ?? null;
    }
    case "apply_tweak": {
      const tweak = MOCK_TWEAKS.find((t) => t.id === args.id);
      if (!tweak) throw `unknown tweak: ${String(args.id)}`;
      const [kind, key, value] = resolve(tweak.action);
      const slot = `${kind}:${key}`;
      if (mockConfig[slot]?.toLowerCase() === value.toLowerCase()) return null;
      const change: Change = {
        id: mockHistory.length + 1,
        tweakId: tweak.id,
        targetKind: kind,
        target: kind,
        key,
        before: mockConfig[slot] ?? null,
        after: value,
        appliedAt: Math.floor(Date.now() / 1000),
        status: "active",
        trial: false,
      };
      mockConfig[slot] = value;
      mockHistory.push(change);
      return change;
    }
    case "undo_change": {
      const change = mockHistory.find((c) => c.id === args.id);
      if (!change) throw `unknown change: ${String(args.id)}`;
      // Graphics settings keep their own mock file.
      const store = change.tweakId.startsWith("graphics:") ? mockGraphics : mockConfig;
      const slot = store === mockGraphics ? change.key : `${change.targetKind}:${change.key}`;
      if (change.before === null) delete store[slot];
      else store[slot] = change.before;
      change.status = "undone";
      return change;
    }
    case "undo_all": {
      const undone = [...mockHistory].reverse().filter((c) => c.status === "active");
      for (const c of undone) await mock("undo_change", { id: c.id });
      return { undone, failed: [] } satisfies UndoReport;
    }
    case "startup_notice":
      return { interrupted: { undone: [], failed: [] }, damagedHistory: null } satisfies StartupNotice;
    case "graphics_catalog":
      return MOCK_GRAPHICS;
    case "graphics_values":
      return Object.fromEntries(MOCK_GRAPHICS.filter((s) => s.key in mockGraphics).map((s) => [s.id, mockGraphics[s.key]]));
    case "apply_graphics": {
      const values = args.values as Record<string, string>;
      const out: Change[] = [];
      for (const s of MOCK_GRAPHICS) {
        const v = values[s.id];
        if (v === undefined || mockGraphics[s.key]?.toLowerCase() === v.toLowerCase()) continue;
        const change: Change = {
          id: mockHistory.length + 1,
          tweakId: `graphics:${s.id}`,
          targetKind: "gameConfig",
          target: "client.cfg",
          key: s.key,
          before: mockGraphics[s.key] ?? null,
          after: v,
          appliedAt: Math.floor(Date.now() / 1000),
          status: "active",
          trial: false,
        };
        mockGraphics[s.key] = v;
        mockHistory.push(change);
        out.push(change);
      }
      return out;
    }
    case "list_history":
      return [...mockHistory].reverse();
    case "optimize_start":
      return mockOptimizer.start(args.mode as OptimizeMode);
    case "optimize_status":
      return mockOptimizer.status();
    case "optimize_stop":
      mockOptimizer.stopRequested = true;
      return null;
    case "optimize_ready":
      mockOptimizer.ready = true;
      return null;
    case "list_optimize_reports":
      return mockOptimizer.reports;
    case "get_settings":
      return mockSettings;
    case "save_settings":
      mockSettings = args.settings as Settings;
      return mockSettings;
    default:
      throw `unknown command ${cmd}`;
  }
}

// A scripted auto-optimize run for the browser preview: each phase lasts
// about a second and a half, and the "in position" prompts wait for Ready.
const MOCK_CANDIDATES: [Candidate, Sample | null][] = [
  [{ kind: { kind: "tweak", id: "power-plan" }, live: true }, { avgFps: 120.1, low1Fps: 72.4 }],
  [{ kind: { kind: "tweak", id: "game-mode" }, live: true }, null],
  [
    {
      kind: {
        kind: "graphicsGroup",
        id: "shadows",
        items: [
          { id: "shadow-quality", value: "1" },
          { id: "shadow-lights", value: "0" },
        ],
      },
      live: false,
    },
    { avgFps: 129.6, low1Fps: 80.9 },
  ],
  [{ kind: { kind: "graphics", id: "tree-quality", value: "50" }, live: false }, { avgFps: 137.2, low1Fps: 86.3 }],
  [{ kind: { kind: "graphics", id: "lod-bias", value: "1" }, live: false }, { avgFps: 135.8, low1Fps: 79.1 }],
  [{ kind: { kind: "graphics", id: "grass-quality", value: "0" }, live: false }, { avgFps: 141.0, low1Fps: 88.0 }],
  [{ kind: { kind: "tweak", id: "motion-blur" }, live: false }, { avgFps: 141.5, low1Fps: 88.4 }],
];

const mockOptimizer = {
  ready: false,
  stopRequested: false,
  reports: [] as OptimizeSummary[],
  current: null as OptimizeStatus | null,
  queue: [] as (() => boolean)[],
  lastTick: 0,

  start(mode: OptimizeMode) {
    if (this.current?.running) throw "an auto-optimize run is already going";
    const now = Math.floor(Date.now() / 1000);
    const budget = mode === "quick" ? 900 : 2700;
    const summary: OptimizeSummary = { id: String(now), mode, startedAt: now, endedAt: now, outcome: "completed", baseline: null, noise: null, result: null, steps: [], error: null };
    const st: OptimizeStatus = { running: true, mode, prompt: "getInPosition", candidate: null, candidates: MOCK_CANDIDATES.length, startedAt: 0, deadline: 0, summary, error: null };
    this.current = st;
    this.ready = false;
    this.stopRequested = false;
    this.lastTick = Date.now();
    const waitReady = () => this.ready;
    const set = (prompt: Prompt, candidate: Candidate | null = null) => () => ((st.prompt = prompt), (st.candidate = candidate), true);
    const q: (() => boolean)[] = [
      waitReady,
      () => {
        st.startedAt = Math.floor(Date.now() / 1000);
        st.deadline = st.startedAt + budget;
        return true;
      },
      set("recording"),
      () => {
        summary.baseline = { avgFps: 118.4, low1Fps: 71.2 };
        summary.noise = { avgPct: 3.0, lowPct: 5.4 };
        summary.restartNoise = { avgPct: 5.0, lowPct: 8.0 };
        return true;
      },
    ];
    let reference = { avgFps: 118.4, low1Fps: 71.2 };
    for (const [c, after] of MOCK_CANDIDATES) {
      if (!after) {
        q.push(() => (summary.steps.push({ candidate: c, verdict: "alreadySet", before: null, after: null, changeIds: [], error: null }), true));
        continue;
      }
      if (!c.live) q.push(set("closing", c), set("working", c), set("launching", c), () => ((this.ready = false), (st.prompt = "backInPosition"), true), waitReady);
      else q.push(set("working", c));
      q.push(set("recording", c), () => {
        const avg = (after.avgFps - reference.avgFps) / reference.avgFps;
        const low = (after.low1Fps - reference.low1Fps) / reference.low1Fps;
        const [a, b] = c.live ? [0.03, 0.054] : [0.05, 0.08];
        const verdict: Verdict = avg < -a || low < -b ? "worse" : avg > a || low > b ? "kept" : "withinNoise";
        summary.steps.push({ candidate: c, verdict, before: reference, after, changeIds: [], error: null });
        if (verdict === "kept") reference = after;
        return true;
      });
    }
    q.push(set("recording"), () => {
      summary.result = { avgFps: 136.6, low1Fps: 85.9 };
      return this.finish("completed");
    });
    this.queue = q;
    return null;
  },

  finish(outcome: Outcome) {
    const st = this.current!;
    st.running = false;
    st.prompt = null;
    st.candidate = null;
    st.summary!.outcome = outcome;
    st.summary!.endedAt = Math.floor(Date.now() / 1000);
    if (!st.summary!.result) st.summary!.result = st.summary!.steps.filter((s) => s.verdict === "kept").at(-1)?.after ?? st.summary!.baseline;
    this.reports.unshift(structuredClone(st.summary!));
    this.queue = [];
    return true;
  },

  status(): OptimizeStatus {
    const st = this.current;
    if (!st) return { running: false, mode: null, prompt: null, candidate: null, candidates: 0, startedAt: 0, deadline: 0, summary: null, error: null };
    if (st.running && this.stopRequested) this.finish("stopped");
    while (st.running && this.queue.length && Date.now() - this.lastTick > 1500) {
      if (!this.queue[0]()) break;
      this.queue.shift();
      this.lastTick = Date.now();
    }
    return structuredClone(st);
  },
};
