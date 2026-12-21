import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Check } from "lucide-react";

import { api } from "@/lib/api";
import { formatTime } from "@/lib/format";
import { changeName, SOURCE_BY_TARGET } from "@/lib/values";
import { useScan } from "@/lib/scan";
import { mostlyUnfocused, useBenchmarks } from "@/lib/benchmarks";
import { healthSummary } from "@/pages/System";
import { fpsHistory, sparkAvg, sparkChanges, sparkHealth, sparkLow } from "@/lib/sample";
import { useApp } from "@/store/app";
import { Card, CardHeader } from "@/components/ui/Card";
import { Chip, ProBadge } from "@/components/ui/Chip";
import { PageTitle } from "@/components/ui/PageTitle";
import { Segmented } from "@/components/ui/Segmented";
import { Sparkline } from "@/components/ui/Sparkline";
import { StatCard } from "@/components/ui/StatCard";
import { AreaChart } from "@/components/charts/AreaChart";

type Range = "last" | "30d" | "all";

export function Overview() {
  const { t } = useTranslation();
  const [range, setRange] = useState<Range>("30d");
  const history = useQuery({ queryKey: ["history"], queryFn: api.listHistory });
  const active = history.data?.filter((c) => c.status === "active").length ?? 0;
  const scan = useScan();
  // Runs taken mostly in the background don't describe the PC.
  const runs = (useBenchmarks().data ?? []).filter((r) => !mostlyUnfocused(r));
  const [latest, prev] = runs;
  // Oldest to newest, for charts; sample data until there are two real runs.
  const real = runs.length >= 2 ? [...runs].reverse() : null;
  const delta = (now?: number, before?: number) =>
    now === undefined ? null : before === undefined ? <Chip>{t("benchmark.first")}</Chip> : (() => {
      const d = Math.round(now - before);
      return <Chip tone={d >= 0 ? "good" : "bad"}>{t("benchmark.vsPrev", { arrow: d >= 0 ? "▲" : "▼", n: Math.abs(d) })}</Chip>;
    })();
  const health = scan.data ? healthSummary(scan.data, t) : null;

  return (
    <div className="flex flex-col gap-3.5">
      <PageTitle
        title={t("overview.greeting")}
        subtitle={t("overview.subtitle")}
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
          value={latest ? Math.round(latest.avgFps) : 118}
          unit={t("common.fps")}
          footer={
            <>
              {delta(latest?.avgFps, prev?.avgFps) ?? <Chip>{t("common.sampleData")}</Chip>}
              <Sparkline values={real ? real.map((r) => r.avgFps) : sparkAvg} />
            </>
          }
        />
        <StatCard
          label={t("overview.low1")}
          value={latest ? Math.round(latest.low1Fps) : 71}
          unit={t("common.fps")}
          footer={
            <>
              {delta(latest?.low1Fps, prev?.low1Fps) ?? <Chip>{t("common.sampleData")}</Chip>}
              <Sparkline values={real ? real.map((r) => r.low1Fps) : sparkLow} />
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
              <Sparkline values={sparkHealth} color="#55555C" />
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
              <Sparkline values={sparkChanges} color="#55555C" />
            </>
          }
        />
      </div>

      <div className="grid grid-cols-[minmax(0,1.45fr)_minmax(0,1fr)] gap-3">
        <Card>
          <CardHeader
            title={t("overview.fpsOverTime")}
            note={real ? t("overview.fpsOverTimeNote") : `${t("overview.fpsOverTimeNote")} · ${t("common.sampleData")}`}
            aside={
              <div className="flex gap-4 text-[13px]">
                <span className="border-b-[1.5px] border-fg pb-1">{t("overview.average")}</span>
                <span className="text-fg-muted">{t("overview.low1")}</span>
                <span className="text-fg-muted">{t("overview.stutters")}</span>
              </div>
            }
          />
          <AreaChart values={real ? real.map((r) => r.avgFps) : fpsHistory} height={196} label={t("overview.fpsOverTime")} />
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
  const top = scan.data?.checks.find((c) => c.status === "warn") ?? scan.data?.checks.find((c) => c.status === "info");
  const row = "flex items-center gap-2.5 border-t border-line py-2.5";
  const box = <span className="size-4 shrink-0 rounded border-[1.5px] border-[#3a3a40]" />;
  return (
    <Card>
      <CardHeader title={t("overview.doNext")} note={t("overview.doNextNote")} aside={<span className="tabular text-xs text-fg-muted">{t("overview.items", { count: top ? 3 : 2 })}</span>} />
      <div className="flex flex-col">
        {top && (
          <div className={row}>
            {box}
            <button className="grow cursor-pointer text-left text-sm hover:text-white" onClick={() => go("system")}>
              {t(`system.checks.${top.id}.title`)}
            </button>
            <Chip tone="outline">{t("nav.system").toUpperCase()}</Chip>
            <Chip tone={top.status === "warn" ? "bad" : "warn"}>{t(`system.status.${top.status}`).toUpperCase()}</Chip>
          </div>
        )}
        <div className={row}>
          {box}
          <button className="grow cursor-pointer text-left text-sm hover:text-white" onClick={() => go("tweaks")}>
            {t("overview.todoTweaks")}
          </button>
          <Chip tone="outline">{t("nav.tweaks").toUpperCase()}</Chip>
          <Chip tone="good">+9 FPS</Chip>
        </div>
        <div className={row}>
          {box}
          <button className="grow cursor-pointer text-left text-sm hover:text-white" onClick={() => go("optimize")}>
            {t("overview.todoOptimize")}
          </button>
          <ProBadge />
        </div>
        <div className={`${row} text-fg-muted`}>
          <span className="flex size-4 shrink-0 items-center justify-center rounded bg-[#2c2c31]">
            <Check size={10} strokeWidth={3} className="text-fg" />
          </span>
          <span className="grow text-sm line-through">{t("overview.todoOverlays")}</span>
          <Chip tone="outline">{t("overview.done")}</Chip>
        </div>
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
