import { create } from "zustand";

export type Page =
  | "overview"
  | "benchmark"
  | "optimize"
  | "tweaks"
  | "graphics"
  | "system"
  | "launch"
  | "binds"
  | "server"
  | "labs"
  | "history";

interface AppStore {
  page: Page;
  upgradeOpen: boolean;
  toast: { text: string; tone: "ok" | "error" } | null;
  go: (page: Page) => void;
  setUpgradeOpen: (open: boolean) => void;
  notify: (text: string, tone?: "ok" | "error") => void;
}

export const useApp = create<AppStore>((set) => ({
  page: "overview",
  upgradeOpen: false,
  toast: null,
  go: (page) => set({ page }),
  setUpgradeOpen: (upgradeOpen) => set({ upgradeOpen }),
  notify: (text, tone = "ok") => {
    set({ toast: { text, tone } });
    window.setTimeout(() => set((s) => (s.toast?.text === text ? { toast: null } : s)), 4000);
  },
}));
