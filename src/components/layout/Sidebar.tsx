import type { ComponentType, ReactNode } from "react";
import { useTranslation } from "react-i18next";
import {
  ChartColumn,
  ChevronsUpDown,
  Cpu,
  FlaskConical,
  History,
  House,
  Image,
  Keyboard,
  Rocket,
  Search,
  Server,
  SlidersHorizontal,
  Zap,
} from "lucide-react";

import { useQuery } from "@tanstack/react-query";
import { api } from "@/lib/api";
import { useBenchmarks } from "@/lib/benchmarks";
import { cn } from "@/lib/cn";
import { useScan } from "@/lib/scan";
import { useApp, type Page } from "@/store/app";
import { Chip, ProBadge } from "@/components/ui/Chip";
import { Logo } from "./Logo";

type Icon = ComponentType<{ size?: number; strokeWidth?: number; className?: string }>;

function NavItem({ page, icon: Icon, label, aside }: { page: Page; icon: Icon; label: string; aside?: ReactNode }) {
  const { page: current, go } = useApp();
  const active = current === page;
  return (
    <button
      onClick={() => go(page)}
      aria-current={active ? "page" : undefined}
      className={cn(
        "flex h-[34px] w-full cursor-pointer items-center gap-2.5 rounded-lg border px-2.5 text-left text-sm transition-colors",
        active ? "border-line-strong bg-raised text-fg" : "border-transparent text-[#a1a1a8] hover:bg-card hover:text-fg",
      )}
    >
      <Icon size={16} strokeWidth={1.8} className={active ? "text-lime" : undefined} />
      <span className="grow">{label}</span>
      {aside}
    </button>
  );
}

function Section({ children }: { children: ReactNode }) {
  return <div className="px-2.5 pb-1.5 pt-3.5 text-xs text-fg-muted">{children}</div>;
}

export function Sidebar() {
  const { t } = useTranslation();
  const setUpgradeOpen = useApp((s) => s.setUpgradeOpen);
  const tweaks = useQuery({ queryKey: ["tweaks"], queryFn: api.listTweaks });
  const settings = useQuery({ queryKey: ["settings"], queryFn: api.getSettings });
  const labsOn = !!settings.data && (settings.data.labs.tattooPainter || settings.data.labs.streamDrops);

  const scan = useScan();
  const benchmarks = useBenchmarks();
  const history = useQuery({ queryKey: ["history"], queryFn: api.listHistory });
  const optimized = useQuery({ queryKey: ["optimizeReports"], queryFn: api.listOptimizeReports });
  // Getting started: scan the PC, benchmark it, make a change, auto-optimize.
  const steps = [!!scan.data, !!benchmarks.data?.length, !!history.data?.length, !!optimized.data?.length];
  const stepsDone = steps.filter(Boolean).length;
  const stepsTotal = steps.length;
  const ring = 2 * Math.PI * 8;

  return (
    <nav aria-label={t("nav.main")} className="flex w-[248px] shrink-0 flex-col gap-0.5 border-r border-line bg-sidebar px-3 py-3.5">
      <button className="mb-2.5 flex cursor-pointer items-center gap-2.5 rounded-[10px] border border-line-strong px-2.5 py-2 text-left">
        <Logo size={28} />
        <span className="flex min-w-0 grow flex-col leading-tight">
          <span className="text-sm font-semibold">{t("app.name")}</span>
          <span className="truncate text-xs text-fg-muted">{t("app.plan")}</span>
        </span>
        <ChevronsUpDown size={14} className="text-fg-muted" />
      </button>

      <button className="mb-3 flex h-9 cursor-pointer items-center gap-2.5 rounded-lg border border-line bg-input px-2.5 text-[13px] text-fg-muted hover:text-fg">
        <Search size={15} strokeWidth={1.8} />
        <span className="grow text-left">{t("nav.quickActions")}</span>
        <span className="tabular rounded border border-line-strong px-1.5 text-[11px]">Ctrl K</span>
      </button>

      <NavItem page="overview" icon={House} label={t("nav.overview")} />
      <NavItem page="benchmark" icon={ChartColumn} label={t("nav.benchmark")} />
      <NavItem page="optimize" icon={Zap} label={t("nav.optimize")} aside={<ProBadge />} />

      <Section>{t("nav.tune")}</Section>
      <NavItem
        page="tweaks"
        icon={SlidersHorizontal}
        label={t("nav.tweaks")}
        aside={<span className="tabular text-[11px] text-fg-muted">{tweaks.data?.length ?? ""}</span>}
      />
      <NavItem page="graphics" icon={Image} label={t("nav.graphics")} />
      <NavItem page="system" icon={Cpu} label={t("nav.system")} />
      <NavItem page="launch" icon={Rocket} label={t("nav.launch")} />

      <Section>{t("nav.tools")}</Section>
      <NavItem page="binds" icon={Keyboard} label={t("nav.binds")} />
      <NavItem page="server" icon={Server} label={t("nav.server")} />
      <NavItem
        page="labs"
        icon={FlaskConical}
        label={t("nav.labs")}
        aside={labsOn ? <Chip tone="warn">ON</Chip> : <Chip tone="outline" className="text-[10px] text-fg-muted">{t("common.off")}</Chip>}
      />
      <NavItem page="history" icon={History} label={t("nav.history")} />

      <div className="grow" />

      <div className="mb-2 flex items-center gap-2.5 rounded-[10px] border border-line bg-input p-3">
        <svg width="20" height="20" viewBox="0 0 20 20" aria-hidden="true">
          <circle cx="10" cy="10" r="8" fill="none" stroke="#2A2A2F" strokeWidth="2.4" />
          <circle
            cx="10"
            cy="10"
            r="8"
            fill="none"
            stroke="#5B8CFF"
            strokeWidth="2.4"
            strokeDasharray={`${(ring * stepsDone) / stepsTotal} ${ring}`}
            transform="rotate(-90 10 10)"
          />
        </svg>
        <span className="grow text-[13px] font-medium">{t("nav.gettingStarted")}</span>
        <span className="tabular text-xs text-fg-muted">{t("nav.stepsDone", { done: stepsDone, total: stepsTotal })}</span>
      </div>

      <div className="flex items-center gap-2.5 border-t border-line px-1.5 pb-0.5 pt-2.5">
        <span className="flex grow flex-col leading-snug">
          <span className="text-[13px] font-medium">{t("nav.freePlan")}</span>
          <span className="text-xs text-fg-muted">{t("nav.freePlanNote")}</span>
        </span>
        <button
          onClick={() => setUpgradeOpen(true)}
          className="flex h-[30px] cursor-pointer items-center rounded-[7px] bg-white px-3 text-[13px] font-semibold text-app hover:bg-[#e6e6e8]"
        >
          {t("nav.upgrade")}
        </button>
      </div>
    </nav>
  );
}
