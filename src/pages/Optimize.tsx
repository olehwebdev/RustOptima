import { useTranslation } from "react-i18next";
import { Pause, ShieldCheck } from "lucide-react";

import { optimizeLog } from "@/lib/sample";
import { useApp } from "@/store/app";
import { Button } from "@/components/ui/Button";
import { Card, CardHeader } from "@/components/ui/Card";
import { Chip, ProBadge } from "@/components/ui/Chip";
import { PageTitle } from "@/components/ui/PageTitle";

const STATUS_TONE = { measured: "neutral", kept: "good", undone: "bad", noise: "outline", running: "warn" } as const;

export function Optimize() {
  const { t } = useTranslation();
  const setUpgradeOpen = useApp((s) => s.setUpgradeOpen);
  const name = (key: string) =>
    key === "baseline"
      ? t("optimize.baseline")
      : key === "presetCompetitive"
        ? t("optimize.presetCompetitive")
        : key === "hags"
          ? t("optimize.hags")
          : t(`tweaks.items.${key}.name`);
  const status = (s: (typeof optimizeLog)[number]["status"]) =>
    s === "measured" ? t("optimize.measuredStatus") : s === "running" ? t("optimize.running") : t(`optimize.${s}`);

  return (
    <div className="flex flex-col gap-3.5">
      <div className="flex items-center justify-between rounded-lg border border-[#2a3316] bg-lime-soft px-3.5 py-2 text-[13px] text-lime">
        <span>{t("optimize.proOnly")}</span>
        <button className="cursor-pointer font-semibold underline-offset-2 hover:underline" onClick={() => setUpgradeOpen(true)}>
          {t("nav.upgrade")}
        </button>
      </div>
      <PageTitle
        title={t("optimize.title")}
        badge={<ProBadge />}
        subtitle={`${t("optimize.subtitle")} · ${t("common.sampleData")}`}
        actions={
          <>
            <Button>
              <Pause size={14} />
              {t("optimize.pause")}
            </Button>
            <Button variant="danger">{t("optimize.stopUndo")}</Button>
          </>
        }
      />

      <div className="grid grid-cols-[minmax(0,1fr)_320px] gap-3">
        <Card className="p-0">
          <div className="flex items-center justify-between border-b border-line px-[18px] py-3">
            <h2 className="m-0 text-sm font-semibold">{t("optimize.logTitle")}</h2>
            <Chip tone="good">● {t("optimize.live")}</Chip>
          </div>
          <div className="grid grid-cols-[minmax(0,1fr)_80px_130px] px-[18px] py-2 text-xs text-fg-muted">
            <span>{t("optimize.change")}</span>
            <span className="text-right">1% low</span>
            <span className="text-right">{t("optimize.result")}</span>
          </div>
          {optimizeLog.map((row) => (
            <div key={row.key} className="grid grid-cols-[minmax(0,1fr)_80px_130px] items-center border-t border-line px-[18px] py-2.5 text-sm">
              <span className="truncate">{name(row.key)}</span>
              <span className={`tabular text-right ${row.delta.startsWith("+") ? "text-good" : row.delta.startsWith("−") ? "text-bad" : ""}`}>{row.delta}</span>
              <span className="text-right">
                <Chip tone={STATUS_TONE[row.status]}>{status(row.status)}</Chip>
              </span>
            </div>
          ))}
        </Card>

        <div className="flex flex-col gap-3">
          <Card>
            <div className="tabular flex items-baseline gap-2">
              <span className="text-[28px] font-medium">09:40</span>
              <span className="text-[13px] text-fg-muted">
                {t("optimize.of")} 15:00 {t("optimize.timeBox")}
              </span>
            </div>
            <div className="mt-2.5 h-1.5 overflow-hidden rounded-full bg-segment">
              <div className="h-full bg-lime" style={{ width: `${(580 / 900) * 100}%` }} />
            </div>
            <p className="mb-0 mt-2.5 text-xs text-fg-muted">{t("optimize.timeBoxNote")}</p>
          </Card>
          <Card>
            <CardHeader title={t("optimize.soFar")} />
            <div className="flex justify-between border-t border-line py-2 text-[13px]">
              <span className="text-fg-muted">{t("overview.avgFps")}</span>
              <span className="tabular">118 → <span className="text-good">131</span></span>
            </div>
            <div className="flex justify-between border-t border-line py-2 text-[13px]">
              <span className="text-fg-muted">{t("overview.low1")}</span>
              <span className="tabular">71 → <span className="text-good">85</span></span>
            </div>
            <div className="border-t border-line pt-2 text-xs text-fg-muted">{t("optimize.summary")}</div>
          </Card>
          <Card className="flex gap-3">
            <ShieldCheck size={18} className="mt-0.5 shrink-0 text-lime" />
            <div>
              <div className="text-sm font-semibold">{t("optimize.safetyNet")}</div>
              <p className="mb-0 mt-1 text-[13px] text-fg-muted">{t("optimize.safetyNetBody")}</p>
            </div>
          </Card>
        </div>
      </div>
    </div>
  );
}
