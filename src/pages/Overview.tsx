import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { api } from "@/lib/api";
import { formatTime } from "@/lib/format";
import { changeName, SOURCE_BY_TARGET } from "@/lib/values";
import { useScan } from "@/lib/scan";
import { mostlyUnfocused, useBenchmarks } from "@/lib/benchmarks";
import { healthSummary } from "@/pages/System";
import { useApp, type Page } from "@/store/app";
import { Card, CardHeader } from "@/components/ui/Card";
import { Chip, ProBadge } from "@/components/ui/Chip";
import { PageTitle } from "@/components/ui/PageTitle";
import { Segmented } from "@/components/ui/Segmented";
import { Sparkline } from "@/components/ui/Sparkline";
import { StatCard } from "@/components/ui/StatCard";
import { AreaChart } from "@/components/charts/AreaChart";

type Range = "last" | "30d" | "all";

export function Overview() {
  const { t, i18n } = useTranslation();
  const [range, setRange] = useState<Range>("30d");
  const history = useQuery({ queryKey: ["history"], queryFn: api.listHistory });
  const active = history.data?.filter((c) => c.status === "active").length ?? 0;
  const scan = useScan();
  // Runs taken mostly in the background don't describe the PC.
  const runs = (useBenchmarks().data ?? []).filter((r) => !mostlyUnfocused(r));
  const [latest, prev] = runs;
  // Oldest to newest, for charts. "Last run" is the latest against the one before.
  const since = Date.now() / 1000 - 30 * 86_400;
  const inRange = range === "last" ? runs.slice(0, 2) : range === "30d" ? runs.filter((r) => r.startedAt >= since) : runs;
  const series = inRange.length >= 2 ? [...inRange].reverse() : null;
  const delta = (now?: number, before?: number) => {
    if (now === undefined) return <Chip>{t("overview.noRuns")}</Chip>;
    if (before === undefined) return <Chip>{t("benchmark.first")}</Chip>;
    const d = Math.round(now - before);
    return <Chip tone={d >= 0 ? "good" : "bad"}>{t("benchmark.vsPrev", { arrow: d >= 0 ? "▲" : "▼", n: Math.abs(d) })}</Chip>;
  };
  const health = scan.data ? healthSummary(scan.data, t) : null;

  return (
    <div className="flex flex-col gap-3.5">
      <PageTitle
        title={t("overview.greeting")}
        subtitle={latest ? t("overview.subtitleLast", { time: formatTime(latest.startedAt, i18n.language) }) : t("overview.subtitleNone")}
        actions={
          <Segmented<Range>
            label={t("overview.range")}
            value={range}
            onChange={setRange}
            options={[
              { value: "last", label: t("overview.lastRun") },
              { value: "30d", label: t("overview.days30") },
              { value: "all", label: t("overview.sinceInstall") },
            ]}
          />
        }
      />

      <div className="grid grid-cols-4 gap-3">
        <StatCard
          label={t("overview.avgFps")}
          value={latest ? Math.round(latest.avgFps) : "—"}
          unit={t("common.fps")}
          footer={
            <>
              {delta(latest?.avgFps, prev?.avgFps)}
              {series && <Sparkline values={series.map((r) => r.avgFps)} />}
            </>
          }
        />
        <StatCard
          label={t("overview.low1")}
          value={latest ? Math.round(latest.low1Fps) : "—"}
          unit={t("common.fps")}
          footer={
            <>
              {delta(latest?.low1Fps, prev?.low1Fps)}
              {series && <Sparkline values={series.map((r) => r.low1Fps)} />}
            </>
          }
        />
        <StatCard
          label={t("overview.health")}
          value={scan.data?.score ?? "—"}
          unit="/100"
          footer={
            <>
              {health ? <Chip tone={health.tone}>{health.text}</Chip> : <Chip>{t("system.scanning")}</Chip>}
            </>
          }
        />
        <StatCard
          label={t("overview.activeChanges")}
          value={active}
          unit={t("overview.undoable")}
          footer={
            <>
              <Chip>{t("overview.allSnapshotted")}</Chip>
            </>
          }
        />
      </div>

      <div className="grid grid-cols-[minmax(0,1.45fr)_minmax(0,1fr)] gap-3">
        <Card>
          <CardHeader
            title={t("overview.fpsOverTime")}
            note={t("overview.fpsOverTimeNote")}
          />
          {series ? (
            <AreaChart values={series.map((r) => r.avgFps)} height={196} label={t("overview.fpsOverTime")} />
          ) : (
            <div className="flex h-[196px] items-center justify-center text-[13px] text-fg-muted">{t("overview.needTwo")}</div>
          )}
        </Card>
        <DoNext />
      </div>

      <div className="grid grid-cols-[minmax(0,1.45fr)_minmax(0,1fr)] gap-3">
        <RecentChanges />
        <YourPc />
      </div>
    </div>
  );
}

function DoNext() {
  const { t } = useTranslation();
  const go = useApp((s) => s.go);
  const scan = useScan();
  const tweaks = useQuery({ queryKey: ["tweaks"], queryFn: api.listTweaks });
  const history = useQuery({ queryKey: ["history"], queryFn: api.listHistory });
  const benchmarks = useBenchmarks();
  const optimized = useQuery({ queryKey: ["optimizeReports"], queryFn: api.listOptimizeReports });

  const checks = scan.data?.checks.filter((c) => c.id !== "backgroundApps") ?? [];
  const top = checks.find((c) => c.status === "warn") ?? checks.find((c) => c.status === "info");
  const apps = scan.data?.scan.backgroundApps ?? [];
  const active = new Set(history.data?.filter((c) => c.status === "active").map((c) => c.tweakId));
  const recommended = tweaks.data?.filter((tw) => tw.recommended && !active.has(tw.id)).length ?? 0;

  const items: { key: string; page: Page; text: string; chip: React.ReactNode }[] = [];
  if (benchmarks.data?.length === 0) items.push({ key: "benchmark", page: "benchmark", text: t("overview.todoBenchmark"), chip: null });
  if (top) {
    items.push({
      key: "check",
      page: "system",
      text: t(`system.checks.${top.id}.title`),
      chip: <Chip tone={top.status === "warn" ? "bad" : "warn"}>{t(`system.status.${top.status}`).toUpperCase()}</Chip>,
    });
  }
  if (apps.length > 0) items.push({ key: "apps", page: "system", text: t("overview.todoApps", { apps: apps.join(", ") }), chip: null });
  if (recommended > 0) items.push({ key: "tweaks", page: "tweaks", text: t("overview.todoTweaks", { count: recommended }), chip: null });
  if (optimized.data?.length === 0) items.push({ key: "optimize", page: "optimize", text: t("overview.todoOptimize"), chip: <ProBadge /> });

  return (
    <Card>
      <CardHeader title={t("overview.doNext")} note={t("overview.doNextNote")} aside={<span className="tabular text-xs text-fg-muted">{t("overview.items", { count: items.length })}</span>} />
      <div className="flex flex-col">
        {items.length === 0 && <div className="border-t border-line py-2.5 text-[13px] text-fg-muted">{t("overview.allDone")}</div>}
        {items.map((i) => (
          <div key={i.key} className="flex items-center gap-2.5 border-t border-line py-2.5">
            <button className="min-w-0 grow cursor-pointer truncate text-left text-sm hover:text-white" title={i.text} onClick={() => go(i.page)}>
              {i.text}
            </button>
            {i.chip}
            <Chip tone="outline">{t(`nav.${i.page}`).toUpperCase()}</Chip>
          </div>
        ))}
      </div>
    </Card>
  );
}

function RecentChanges() {
  const { t, i18n } = useTranslation();
  const go = useApp((s) => s.go);
  const qc = useQueryClient();
  const notify = useApp((s) => s.notify);
  const history = useQuery({ queryKey: ["history"], queryFn: api.listHistory });
  const undo = useMutation({
    mutationFn: api.undoChange,
    onSuccess: () => qc.invalidateQueries({ queryKey: ["history"] }),
    onError: (e) => notify(t("errors.generic", { message: String(e) }), "error"),
  });
  const rows = history.data?.slice(0, 3) ?? [];
  return (
    <Card className="py-3.5">
      <div className="mb-1.5 flex items-baseline justify-between">
        <h2 className="m-0 text-sm font-semibold">{t("overview.recentChanges")}</h2>
        <button className="cursor-pointer text-[13px] text-fg-muted hover:text-fg" onClick={() => go("history")}>
          {t("overview.viewHistory")}
        </button>
      </div>
      {rows.length === 0 && <div className="border-t border-line py-3 text-[13px] text-fg-muted">{t("overview.noChanges")}</div>}
      {rows.map((c) => (
        <div key={c.id} className="grid grid-cols-[minmax(0,1fr)_130px_70px_64px] items-center border-t border-line py-2 text-sm">
          <span className="flex items-center gap-2 truncate">
            <span className={`size-[7px] shrink-0 rounded-full ${c.status === "active" ? "bg-good" : "bg-fg-muted"}`} />
            {changeName(c.tweakId, t)}
          </span>
          <span className="text-xs text-fg-muted">{t(`tweaks.filter.${SOURCE_BY_TARGET[c.targetKind]}`)}</span>
          <span className="tabular text-xs text-fg-muted">{formatTime(c.appliedAt, i18n.language)}</span>
          {c.status === "active" ? (
            <button className="cursor-pointer text-right text-[13px] text-lime hover:underline" onClick={() => undo.mutate(c.id)}>
              {t("common.undo")}
            </button>
          ) : (
            <span className="text-right text-[13px] text-fg-muted">{t("common.undone")}</span>
          )}
        </div>
      ))}
    </Card>
  );
}

function YourPc() {
  const { t } = useTranslation();
  const go = useApp((s) => s.go);
  const { data } = useScan();
  const unknown = <span className="text-fg-muted">{t("overview.unknown")}</span>;
  const s = data?.scan.system;
  const m = data?.scan.memory;
  const memWarn = data?.checks.some((c) => c.id === "memorySpeed" && c.status === "warn");
  const drive = data?.scan.gameDrive;
  const rows: [string, React.ReactNode][] = [
    [t("overview.cpu"), s?.cpu ?? unknown],
    [t("overview.gpu"), s?.gpu ? `${s.gpu}${s.gpuMemoryGb ? ` · ${s.gpuMemoryGb} GB` : ""}` : unknown],
    [
      t("overview.memory"),
      m?.configuredMts ? (
        <span className={memWarn ? "text-warn" : undefined}>
          {m.ratedMts && memWarn ? `${m.configuredMts} / ${m.ratedMts} MT/s` : `${s?.memoryGb ?? "?"} GB · ${m.configuredMts} MT/s`}
        </span>
      ) : s?.memoryGb ? (
        `${s.memoryGb} GB`
      ) : (
        unknown
      ),
    ],
    [t("system.labels.gameDrive"), drive ? `${drive.mount} · ${drive.kind === "unknown" ? "?" : drive.kind.toUpperCase()} · ${Math.round(drive.freeGb)} GB` : unknown],
  ];
  return (
    <Card className="py-3.5">
      <div className="mb-1.5 flex items-baseline justify-between">
        <h2 className="m-0 text-sm font-semibold">{t("overview.yourPc")}</h2>
        <button className="cursor-pointer text-[13px] text-fg-muted hover:text-fg" onClick={() => go("system")}>
          {t("nav.system")} →
        </button>
      </div>
      {rows.map(([k, v]) => (
        <div key={k} className="flex justify-between gap-4 border-t border-line py-[7px] text-[13px]">
          <span className="shrink-0 text-fg-muted">{k}</span>
          <span className="tabular truncate text-right">{v}</span>
        </div>
      ))}
    </Card>
  );
}
