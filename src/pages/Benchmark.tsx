import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Play, Zap } from "lucide-react";

import { api, inDesktopApp, type Report } from "@/lib/api";
import { mostlyUnfocused, useBenchmarks } from "@/lib/benchmarks";
import { cn } from "@/lib/cn";
import { formatTime } from "@/lib/format";
import { useScan } from "@/lib/scan";
import { useApp } from "@/store/app";
import { Button } from "@/components/ui/Button";
import { Card, CardHeader } from "@/components/ui/Card";
import { Chip } from "@/components/ui/Chip";
import { PageTitle } from "@/components/ui/PageTitle";
import { Segmented } from "@/components/ui/Segmented";
import { StatCard } from "@/components/ui/StatCard";
import { LineChart } from "@/components/charts/AreaChart";

type Length = "30" | "60" | "120";

export function Benchmark() {
  const { t, i18n } = useTranslation();
  const qc = useQueryClient();
  const notify = useApp((s) => s.notify);
  const reports = useBenchmarks();
  const status = useQuery({ queryKey: ["gameStatus"], queryFn: api.gameStatus, refetchInterval: 5000 });
  const [length, setLength] = useState<Length>("60");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [startedAt, setStartedAt] = useState<number | null>(null);
  const displayHz = useScan().data?.scan.display?.refreshHz;

  const run = useMutation({
    mutationFn: (seconds: number) => api.runBenchmark(seconds, displayHz),
    onMutate: () => setStartedAt(Date.now()),
    onSuccess: (r) => {
      setSelectedId(r.id);
      void qc.invalidateQueries({ queryKey: ["benchmarks"] });
    },
    onError: (e) => notify(t("errors.generic", { message: String(e) }), "error"),
    onSettled: () => setStartedAt(null),
  });

  const list = reports.data ?? [];
  const selected = list.find((r) => r.id === selectedId) ?? list[0];
  // Compare only runs taken with the game in focus.
  const previous =
    selected && !mostlyUnfocused(selected) ? list.slice(list.indexOf(selected) + 1).find((r) => !mostlyUnfocused(r)) : undefined;
  // The browser preview has no game, so let it fake a run.
  const canRun = !inDesktopApp || !!status.data?.running;

  const controls = (
    <>
      <Segmented<Length>
        label={t("benchmark.length")}
        value={length}
        onChange={setLength}
        options={(["30", "60", "120"] as const).map((v) => ({ value: v, label: t("benchmark.seconds", { n: v }) }))}
      />
      <Button variant="primary" disabled={!canRun || run.isPending} title={canRun ? undefined : t("benchmark.needGame")} onClick={() => run.mutate(Number(length))}>
        <Play size={14} />
        {list.length ? t("benchmark.runAgain") : t("benchmark.start")}
      </Button>
    </>
  );

  return (
    <div className="flex flex-col gap-3.5">
      <PageTitle title={t("benchmark.title")} subtitle={selected ? `${t("benchmark.latest")} · ${formatTime(selected.startedAt, i18n.language)}` : undefined} actions={controls} />
      {run.isPending && startedAt && <Progress startedAt={startedAt} seconds={Number(length)} />}
      {!canRun && !run.isPending && <p className="m-0 text-[13px] text-warn">{t("benchmark.needGame")}</p>}
      {reports.isSuccess && list.length === 0 && !run.isPending && <EmptyState />}
      {selected && <ReportView report={selected} previous={previous} />}
      {list.length > 0 && <Runs reports={list} selectedId={selected?.id} onSelect={setSelectedId} />}
      <p className="m-0 text-xs text-fg-muted">{t("benchmark.credit")}</p>
    </div>
  );
}

function Progress({ startedAt, seconds }: { startedAt: number; seconds: number }) {
  const { t } = useTranslation();
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now()), 250);
    return () => window.clearInterval(id);
  }, []);
  const elapsed = (now - startedAt) / 1000;
  const left = Math.max(0, Math.ceil(seconds - elapsed));
  return (
    <Card>
      <div className="text-sm">{left > 0 ? t("benchmark.recording", { left }) : t("benchmark.finishing")}</div>
      <div className="mt-2.5 h-1.5 overflow-hidden rounded-full bg-segment">
        <div className="h-full bg-lime transition-[width]" style={{ width: `${Math.min(100, (elapsed / seconds) * 100)}%` }} />
      </div>
    </Card>
  );
}

function EmptyState() {
  const { t } = useTranslation();
  return (
    <Card className="py-8 text-center">
      <div className="text-base font-semibold">{t("benchmark.emptyTitle")}</div>
      <p className="mx-auto mb-0 mt-2 max-w-lg text-[13px] text-fg-soft">{t("benchmark.emptyBody")}</p>
      <p className="mx-auto mb-0 mt-2 max-w-lg text-xs text-fg-muted">{t("benchmark.adminNote")}</p>
    </Card>
  );
}

function Delta({ now, before, higherIsBetter = true }: { now: number; before?: number; higherIsBetter?: boolean }) {
  const { t } = useTranslation();
  if (before === undefined) return <Chip>{t("benchmark.first")}</Chip>;
  const d = Math.round((now - before) * 10) / 10;
  if (d === 0) return <Chip>±0</Chip>;
  const good = higherIsBetter ? d > 0 : d < 0;
  return <Chip tone={good ? "good" : "bad"}>{t("benchmark.vsPrev", { arrow: d > 0 ? "▲" : "▼", n: Math.abs(d) })}</Chip>;
}

function ReportView({ report, previous }: { report: Report; previous?: Report }) {
  const { t } = useTranslation();
  const go = useApp((s) => s.go);
  const hz = useScan().data?.scan.display?.refreshHz;
  const cpu = report.cpuBoundPercent;
  const waiting = report.waitingPercent ?? 0;
  const gpu = report.gpuBoundPercent ?? (cpu === null ? 0 : 100 - cpu - waiting);
  const unfocused = report.unfocusedS ?? 0;
  const background = mostlyUnfocused(report);
  const excluded = report.excludedFrames ?? 0;
  return (
    <>
      {unfocused >= 2 && (
        <p className="m-0 rounded-lg bg-warn-soft px-3 py-2 text-[13px] text-warn">
          {excluded > 0 ? t("benchmark.unfocusedExcluded", { n: unfocused, frames: excluded.toLocaleString() }) : t("benchmark.unfocused", { n: unfocused })}
        </p>
      )}
      <div className="grid grid-cols-4 gap-3">
        <StatCard label={t("overview.avgFps")} value={Math.round(report.avgFps)} unit={t("common.fps")} footer={background ? undefined : <Delta now={report.avgFps} before={previous?.avgFps} />} />
        <StatCard label={t("overview.low1")} value={Math.round(report.low1Fps)} unit={t("common.fps")} footer={background ? undefined : <Delta now={report.low1Fps} before={previous?.low1Fps} />} />
        <StatCard label={t("benchmark.low01")} value={Math.round(report.low01Fps)} unit={t("common.fps")} footer={background ? undefined : <Delta now={report.low01Fps} before={previous?.low01Fps} />} />
        <StatCard
          label={t("benchmark.stutters")}
          value={report.stutters}
          footer={background ? undefined : <Delta now={report.stutters} before={previous?.stutters} higherIsBetter={false} />}
        />
      </div>
      <Card>
        <CardHeader
          title={t("benchmark.frameTime")}
          note={hz ? t("benchmark.frameTimeNoteReal", { hz }) : t("benchmark.frameTimeNoteNoHz")}
          aside={<span className="tabular text-xs text-fg-muted">{t("benchmark.frames", { n: report.frames.toLocaleString() })}</span>}
        />
        <LineChart values={report.frameTimesMs} height={180} label={t("benchmark.frameTime")} refLine={hz ? 1000 / hz : undefined} />
      </Card>
      <Card>
        {background ? (
          <>
            <CardHeader title={t("benchmark.noVerdictTitle")} />
            <p className="mb-0 mt-1 text-[13px] text-fg-soft">{t("benchmark.noVerdictBody")}</p>
          </>
        ) : report.fpsCap ? (
          <>
            <CardHeader title={t("benchmark.capTitle", { fps: Math.round(report.fpsCap) })} />
            <p className="mb-0 mt-1 text-[13px] text-fg-soft">{t("benchmark.capBody")}</p>
          </>
        ) : cpu === null ? (
          <p className="m-0 text-[13px] text-fg-muted">{t("benchmark.noGpu")}</p>
        ) : (
          <>
            <div className="flex items-start justify-between gap-4">
              <CardHeader title={t("benchmark.cpuLimits", { n: Math.round(cpu) })} />
              <Button variant="ghost" onClick={() => go("tweaks")}>
                <Zap size={14} />
                {t("nav.tweaks")}
              </Button>
            </div>
            <div className="mt-1 flex h-2.5 overflow-hidden rounded-full bg-segment">
              <div className="bg-data" style={{ width: `${cpu}%` }} />
              <div className="bg-[#2f3a55]" style={{ width: `${gpu}%` }} />
              <div className="bg-fg-muted/30" style={{ width: `${waiting}%` }} />
            </div>
            <div className="tabular mt-2 flex justify-between gap-3 text-xs text-fg-muted">
              <span>{t("benchmark.cpuBound", { n: Math.round(cpu) })}</span>
              {waiting >= 1 && <span>{t("benchmark.waiting", { n: Math.round(waiting) })}</span>}
              <span>{t("benchmark.gpuBound", { n: Math.round(gpu) })}</span>
            </div>
            <p className="mb-0 mt-3 text-[13px] text-fg-soft">{cpu >= gpu ? t("benchmark.tipCpu") : t("benchmark.tipGpu")}</p>
          </>
        )}
      </Card>
    </>
  );
}

function Runs({ reports, selectedId, onSelect }: { reports: Report[]; selectedId?: string; onSelect: (id: string) => void }) {
  const { t, i18n } = useTranslation();
  return (
    <Card className="p-0">
      <div className="border-b border-line px-[18px] py-3">
        <h2 className="m-0 text-sm font-semibold">{t("benchmark.runs")}</h2>
      </div>
      <table className="w-full border-collapse text-[13px]">
        <thead>
          <tr className="text-left text-xs text-fg-muted">
            <th className="px-[18px] py-2 font-normal">{t("benchmark.when")}</th>
            <th className="py-2 text-right font-normal">{t("benchmark.lengthCol")}</th>
            <th className="py-2 text-right font-normal">{t("benchmark.avg")}</th>
            <th className="py-2 text-right font-normal">1%</th>
            <th className="py-2 text-right font-normal">0.1%</th>
            <th className="px-[18px] py-2 text-right font-normal">{t("benchmark.stut")}</th>
          </tr>
        </thead>
        <tbody>
          {reports.map((r) => (
            <tr
              key={r.id}
              onClick={() => onSelect(r.id)}
              className={cn("cursor-pointer border-t border-line hover:bg-raised", r.id === selectedId && "bg-raised")}
            >
              <td className="tabular px-[18px] py-2">
                {formatTime(r.startedAt, i18n.language)}
                {mostlyUnfocused(r) && (
                  <Chip tone="outline" className="ml-2">
                    {t("benchmark.backgroundRun")}
                  </Chip>
                )}
              </td>
              <td className="tabular py-2 text-right text-fg-muted">{t("benchmark.seconds", { n: r.durationS })}</td>
              <td className="tabular py-2 text-right">{Math.round(r.avgFps)}</td>
              <td className="tabular py-2 text-right">{Math.round(r.low1Fps)}</td>
              <td className="tabular py-2 text-right">{Math.round(r.low01Fps)}</td>
              <td className={cn("tabular px-[18px] py-2 text-right", r.stutters > 5 && "text-warn")}>{r.stutters}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </Card>
  );
}
