import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { useQueryClient } from "@tanstack/react-query";
import { CircleAlert, CircleCheck, CircleHelp, Info, RefreshCw } from "lucide-react";

import type { Check, CheckStatus, ScanReport } from "@/lib/api";
import { cn } from "@/lib/cn";
import { useScan } from "@/lib/scan";
import { Button } from "@/components/ui/Button";
import { Card, CardHeader } from "@/components/ui/Card";
import { Chip } from "@/components/ui/Chip";
import { PageTitle } from "@/components/ui/PageTitle";

const ORDER: Record<CheckStatus, number> = { warn: 0, info: 1, unknown: 2, pass: 3 };

export function System() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const scan = useScan();

  return (
    <div className="flex flex-col gap-3.5">
      <PageTitle
        title={t("system.title")}
        subtitle={t("system.subtitle")}
        actions={
          <Button disabled={scan.isFetching} onClick={() => qc.invalidateQueries({ queryKey: ["scan"] })}>
            <RefreshCw size={14} className={cn(scan.isFetching && "animate-spin")} />
            {scan.isFetching ? t("system.scanning") : t("system.rescan")}
          </Button>
        }
      />
      {scan.isError && <Card className="text-[13px] text-bad">{t("errors.generic", { message: String(scan.error) })}</Card>}
      {scan.data && (
        <div className="grid grid-cols-[minmax(0,1fr)_minmax(0,1.2fr)] gap-3">
          <div className="flex flex-col gap-3">
            <ScoreCard report={scan.data} />
            <Hardware report={scan.data} />
          </div>
          <Card className="p-0">
            <div className="border-b border-line px-[18px] py-3">
              <h2 className="m-0 text-sm font-semibold">{t("system.checksTitle")}</h2>
            </div>
            {[...scan.data.checks]
              .sort((a, b) => ORDER[a.status] - ORDER[b.status])
              .map((c) => (
                <CheckRow key={c.id} check={c} />
              ))}
          </Card>
        </div>
      )}
    </div>
  );
}

export function healthSummary(report: ScanReport, t: TFunction) {
  const warns = report.checks.filter((c) => c.status === "warn").length;
  const infos = report.checks.filter((c) => c.status === "info").length;
  if (warns) return { tone: "bad" as const, text: t("system.toFix", { count: warns }) };
  if (infos) return { tone: "warn" as const, text: t("system.tips", { count: infos }) };
  return { tone: "good" as const, text: t("system.allGood") };
}

function ScoreCard({ report }: { report: ScanReport }) {
  const { t } = useTranslation();
  const summary = healthSummary(report, t);
  return (
    <Card>
      <div className="text-[13px] text-fg-muted">{t("system.score")}</div>
      <div className="mt-2 flex items-baseline gap-1.5">
        <span className="tabular text-[28px] font-medium">{report.score}</span>
        <span className="text-[13px] text-fg-muted">/100</span>
        <span className="grow" />
        <Chip tone={summary.tone}>{summary.text}</Chip>
      </div>
      <div className="mt-3 h-1.5 overflow-hidden rounded-full bg-segment">
        <div className="h-full bg-lime" style={{ width: `${report.score}%` }} />
      </div>
    </Card>
  );
}

function Hardware({ report }: { report: ScanReport }) {
  const { t } = useTranslation();
  const { scan } = report;
  const unknown = <span className="text-fg-muted">—</span>;
  const s = scan.system;
  const m = scan.memory;
  const d = scan.gameDrive;
  const rows: [string, ReactNode][] = [
    [t("system.labels.cpu"), s.cpu ? `${s.cpu} · ${t("overview.cores", { n: s.cpuCores })}` : unknown],
    [t("system.labels.gpu"), s.gpu ? `${s.gpu}${s.gpuMemoryGb ? ` · ${s.gpuMemoryGb} GB` : ""}` : unknown],
    [
      t("system.labels.memory"),
      s.memoryGb
        ? m.configuredMts
          ? t("system.values.memory", { gb: Math.round(s.memoryGb), kind: (m.kind ?? "").toUpperCase(), mts: m.configuredMts })
          : t("system.values.memoryNoSpeed", { gb: Math.round(s.memoryGb) })
        : unknown,
    ],
    [t("system.labels.display"), scan.display ? t("system.values.display", { w: scan.display.width, h: scan.display.height, hz: scan.display.refreshHz }) : unknown],
    [
      t("system.labels.driver"),
      scan.gpuDriver?.version ? t("system.values.driver", { version: scan.gpuDriver.version, date: scan.gpuDriver.date ?? "?" }) : unknown,
    ],
    [
      t("system.labels.gameDrive"),
      d
        ? t("system.values.drive", {
            mount: d.mount,
            kind: d.kind === "unknown" ? t("system.values.unknownKind") : t(`system.values.${d.kind}`),
            free: Math.round(d.freeGb),
            total: Math.round(d.totalGb),
          })
        : <span className="text-fg-muted">{t("system.values.notFound")}</span>,
    ],
    [t("system.labels.os"), s.os ?? unknown],
  ];
  return (
    <Card className="py-3.5">
      <CardHeader title={t("system.hardware")} />
      {rows.map(([k, v]) => (
        <div key={k} className="flex justify-between gap-4 border-t border-line py-[7px] text-[13px]">
          <span className="shrink-0 text-fg-muted">{k}</span>
          <span className="tabular truncate text-right">{v}</span>
        </div>
      ))}
      <p className="mb-0 mt-2 text-xs text-fg-muted">{t("system.tempsLater")}</p>
    </Card>
  );
}

const ICONS: Record<CheckStatus, ReactNode> = {
  pass: <CircleCheck size={16} className="text-good" />,
  info: <Info size={16} className="text-warn" />,
  warn: <CircleAlert size={16} className="text-bad" />,
  unknown: <CircleHelp size={16} className="text-fg-muted" />,
};

const TONES = { pass: "good", info: "warn", warn: "bad", unknown: "outline" } as const;

function CheckRow({ check }: { check: Check }) {
  const { t } = useTranslation();
  return (
    <div className="flex gap-3 border-b border-line px-[18px] py-3 last:border-b-0">
      <span className="mt-0.5 shrink-0">{ICONS[check.status]}</span>
      <div className="min-w-0 grow">
        <div className="flex items-center justify-between gap-3">
          <span className="text-sm font-medium">{t(`system.checks.${check.id}.title`)}</span>
          <Chip tone={TONES[check.status]}>{t(`system.status.${check.status}`)}</Chip>
        </div>
        <p className="mb-0 mt-1 text-[13px] text-fg-muted">{t(`system.checks.${check.id}.${check.status}`, check.params)}</p>
      </div>
    </div>
  );
}
