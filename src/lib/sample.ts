// Sample numbers shown until real benchmarks exist. Every screen that uses
// them says "sample data", as in the mockup.

export const fpsHistory = [
  97, 101, 99, 102, 103, 103, 108, 109, 110, 112, 115, 116, 118, 117, 117, 117, 114, 112, 109, 109, 110, 119, 120, 118, 118, 120,
  122, 121, 121, 118,
];
export const sparkAvg = [95, 98, 99, 98, 97, 98, 97, 96, 97, 98, 100, 99, 100, 101, 99, 101, 102, 107, 108, 109];
export const sparkLow = [64, 63, 65, 66, 69, 66, 66, 64, 62, 61, 60, 60, 59, 61, 60, 52, 56, 56, 55, 57];
export const sparkHealth = [70, 73, 71, 73, 72, 72, 76, 77, 77, 78, 81, 81, 82, 80, 79, 78, 75, 72, 68, 67];
export const sparkChanges = [0, 1, 1, 1, 2, 2, 3, 3, 3, 3, 2, 2, 3, 3, 3, 4, 4, 4, 4, 4];

export const scenes = [
  { id: "compound", avg: 112, low: 66, stutters: 3 },
  { id: "monument", avg: 94, low: 48, stutters: 9 },
  { id: "field", avg: 138, low: 92, stutters: 1 },
  { id: "coast", avg: 128, low: 81, stutters: 1 },
] as const;

/** Deterministic pseudo-random frame times for the frame-time chart. */
export function frameTimes(n = 240): number[] {
  let seed = 7;
  const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
  return Array.from({ length: n }, (_, i) => {
    const sceneBase = [8.9, 10.6, 7.2, 7.8][Math.floor((i / n) * 4)];
    const spike = rnd() > 0.975 ? 18 + rnd() * 30 : 0;
    return sceneBase + (rnd() - 0.5) * 2.4 + spike;
  });
}

export const optimizeLog = [
  { key: "baseline", delta: "71", status: "measured" },
  { key: "presetCompetitive", delta: "+7", status: "kept" },
  { key: "gc-buffer", delta: "+4", status: "kept" },
  { key: "hags", delta: "−3", status: "undone" },
  { key: "power-plan", delta: "+1", status: "noise" },
  { key: "cache-cores", delta: "+3", status: "kept" },
  { key: "grass-distance", delta: "…", status: "running" },
] as const;
