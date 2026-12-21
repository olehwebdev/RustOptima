# RustOptima

> Working title.

A Windows desktop app that makes the game Rust run faster and smoother, and proves it with measured before-and-after FPS.

**Measured, reversible, transparent.** Every change shows what it touches, is snapshotted before it is written and can be undone in one click. Every "optimization" claim comes from a benchmark on the player's own PC. Nothing ever reads or writes the game's memory or injects into it.

## Status

Early scaffold. What works today:

- Desktop shell (Tauri 2) with the Overview, Tweaks, Benchmark, Auto-optimize, History and Labs screens, in English, Russian and Ukrainian.
- Rust core (`crates/optima-core`): tweak catalog, game config file reader and writer, snapshot history with undo and undo-all, Steam library and install detection, "is the game running" check, benchmark statistics (average, 1% and 0.1% lows, stutters), settings with Labs tools off by default.
- Applying and undoing tweaks writes for real, with a read-back check and automatic restore on failure:
  - **Game config:** `cfg/client.cfg`, keeping every other line as it was.
  - **Steam launch options:** `userdata/<account>/config/localconfig.vdf`, changing only our flag and refused while Steam runs, because Steam rewrites the file on exit.
  - **Windows (no admin needed):** active power plan via `powercfg`, Game Mode and per-exe fullscreen optimizations under `HKEY_CURRENT_USER`.

- **PC scan and health checks** (System screen): CPU, GPU, memory speed against its rating (XMP/EXPO), GPU driver age, display mode, the drive Rust is on and its free space, power plan, and running overlay or recording apps, rolled into a health score. Read-only.

- **Benchmark** (Benchmark screen): records 30, 60 or 120 seconds of real frame times from the running game with [PresentMon](https://github.com/GameTechDev/PresentMon) 2.6.1 (MIT, `third_party/PresentMon-LICENSE.txt`), then shows average FPS, 1% and 0.1% lows, stutters, a frame time chart, CPU-bound vs GPU-bound share, and the change from the previous run. Runs are saved locally and also feed the Overview cards. On Windows, `tauri dev` and `tauri build` fetch the pinned PresentMon build and check its SHA-256 (`scripts/fetch-presentmon.mjs`). Until the elevated helper exists, each run asks for admin rights through a UAC prompt.

- **Graphics** (Graphics screen): Rust's own graphics settings from `cfg/client.cfg`, with Competitive, Balanced and Visual presets and an explanation and FPS cost for each. Only settings present in the player's file are shown. Changes are applied together, refused while the game runs (Rust rewrites the file on exit), snapshotted, and undone from History; if one write fails, the rest of that batch is rolled back.

- **Auto-optimize** (Auto-optimize screen): an A/B loop that keeps a change only when it measurably helps on this PC. Two baseline recordings give the reference and the run-to-run noise band (at least 2% for average FPS, 3% for the 1% low). Then each candidate (power plan and Game Mode live; the costliest graphics settings and a few config tweaks with a restart) is applied, recorded and kept only if average FPS or the 1% low rises beyond the noise without the other falling beyond it; anything else is undone. Config changes need Rust closed, so the app closes Rust, writes the change, starts it again through Steam and waits for the player to rejoin and press Ctrl+Shift+B (or the button on screen). Runs are time-boxed (Quick: 30 s recordings in 15 min; Deep: 60 s in 45 min), stop on request, and end with a final check: if the result is worse than the baseline, every change of the run is undone. One PresentMon session covers the whole run, so there is one admin prompt. Reports are saved locally.

Not yet built: temperatures (sensor sidecar), the elevated helper for admin-only settings and CPU affinity, accounts and billing.

The starter tweak catalog's config keys must be verified against the current game build before release; the real catalog will ship remotely and be versioned per game update.

## Stack

| Layer | Choice |
| --- | --- |
| Desktop shell | [Tauri 2](https://v2.tauri.app/) |
| UI | React, TypeScript, Vite, Tailwind CSS 4 |
| UI state and data | TanStack Query, Zustand |
| Languages | i18next with one JSON catalog per language (`src/i18n/locales`) |
| Core | Rust (`crates/optima-core`), `sysinfo` |

## Layout

```
crates/optima-core   Core logic, no UI or Tauri dependency, unit-tested
src-tauri            Tauri app: commands the UI calls, app state
src                  React UI
  components         Layout, UI primitives, charts
  pages              One file per screen
  i18n/locales       en.json, ru.json, uk.json
  lib/api.ts         Typed command wrappers, with a browser mock
```

## Develop

Requirements: Node 22 with pnpm, stable Rust, and on Windows the WebView2 runtime (preinstalled on Windows 10 and 11). See the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
pnpm install
pnpm tauri dev        # desktop app with hot reload
pnpm dev              # UI only, in a browser, with mocked commands
cargo test -p optima-core
pnpm tauri build      # installer in target/release/bundle
```

## Design

Neutral near-black with hairline borders, Inter for interface text and JetBrains Mono for numbers. Lime is the only brand accent, blue is reserved for chart data, and primary actions are white buttons. Tokens live in `src/index.css`.

## Licence

[GPL-3.0](LICENSE). Copyright (C) 2026 Oleh.
