import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { GitCompare, Zap } from "lucide-react";

import { frameTimes, scenes } from "@/lib/sample";
import { useApp } from "@/store/app";
import { Button } from "@/components/ui/Button";
import { Card, CardHeader } from "@/components/ui/Card";
import { Chip } from "@/components/ui/Chip";
import { PageTitle } from "@/components/ui/PageTitle";
import { Segmented } from "@/components/ui/Segmented";
import { StatCard } from "@/components/ui/StatCard";
import { LineChart } from "@/components/charts/AreaChart";

type Scene = "all" | (typeof scenes)[number]["id"];

export function Benchmark() {
  const { t } = useTranslation();
  const go = useApp((s) => s.go);
  const [scene, setScene] = useState<Scene>("all");
  const frames = useMemo(() => frameTimes(), []);
  const shown = useMemo(() => {
    if (scene === "all") return frames;
    const i = scenes.findIndex((s) => s.id === scene);
    const q = frames.length / 4;
    return frames.slice(i * q, (i + 1) * q);
  }, [frames, scene]);
  const cpu = 68;

  return (
    <div className="flex flex-col gap-3.5">
      <PageTitle
        title={t("benchmark.title")}
        subtitle={`${t("benchmark.subtitle")} · ${t("common.sampleData")}`}
        actions={
          <>
            <Chip tone="outline" className="h-[34px] px-3">
              CODE RO-7KQ2-91
            </Chip>
            <Button>
              <GitCompare size={14} />
              {t("benchmark.compare")}
            </Button>
            <Button variant="primary" onClick={() => go("optimize")}>
              <Zap size={14} />
              {t("benchmark.optimizeFrom")}
            </Button>
          </>
        }
      />

      <div className="grid grid-cols-4 gap-3">
        <StatCard label={t("overview.avgFps")} value={118} unit={t("common.fps")} footer={<Chip tone="good">{t("benchmark.vsLast", { arrow: "▲", n: 6 })}</Chip>} />
        <StatCard label={t("overview.low1")} value={71} unit={t("common.fps")} footer={<Chip tone="good">{t("benchmark.vsLast", { arrow: "▲", n: 4 })}</Chip>} />
        <StatCard label={t("benchmark.low01")} value={38} unit={t("common.fps")} footer={<Chip tone="bad">{t("benchmark.vsLast", { arrow: "▼", n: 2 })}</Chip>} />
        <StatCard label={t("benchmark.stutters")} value={14} footer={<Chip tone="warn">{t("benchmark.inScene", { n: 9 })}</Chip>} />
      </div>

      <Card>
        <CardHeader
          title={t("benchmark.frameTime")}
          note={t("benchmark.frameTimeNote")}
          aside={
            <Segmented<Scene>
              label={t("benchmark.scene")}
              value={scene}
              onChange={setScene}
              options={[{ value: "all", label: t("benchmark.allScenes") }, ...scenes.map((s) => ({ value: s.id, label: t(`benchmark.scenes.${s.id}`) }))]}
            />
          }
        />
        <LineChart values={shown} height={180} label={t("benchmark.frameTime")} refLine={1000 / 165} />
      </Card>

      <div className="grid grid-cols-[minmax(0,1fr)_minmax(0,1fr)] gap-3">
        <Card>
          <CardHeader title={t("benchmark.cpuLimits", { n: cpu })} />
          <div className="mt-3 flex h-2.5 overflow-hidden rounded-full bg-segment">
            <div className="bg-data" style={{ width: `${cpu}%` }} />
            <div className="bg-[#2f3a55]" style={{ width: `${100 - cpu}%` }} />
          </div>
          <div className="tabular mt-2 flex justify-between text-xs text-fg-muted">
            <span>{t("benchmark.cpuBound", { n: cpu })}</span>
            <span>{t("benchmark.gpuBound", { n: 100 - cpu })}</span>
          </div>
          <p className="mb-0 mt-3 text-[13px] text-fg-soft">{t("benchmark.boundTip")}</p>
        </Card>
        <Card>
          <CardHeader title={t("benchmark.byScene")} />
          <table className="w-full border-collapse text-[13px]">
            <thead>
              <tr className="text-left text-xs text-fg-muted">
                <th className="py-1.5 font-normal">{t("benchmark.scene")}</th>
                <th className="py-1.5 text-right font-normal">{t("benchmark.avg")}</th>
                <th className="py-1.5 text-right font-normal">1%</th>
                <th className="py-1.5 text-right font-normal">{t("benchmark.stut")}</th>
              </tr>
            </thead>
            <tbody>
              {scenes.map((s) => (
                <tr key={s.id} className="border-t border-line">
                  <td className="py-1.5">{t(`benchmark.scenes.${s.id}`)}</td>
                  <td className="tabular py-1.5 text-right">{s.avg}</td>
                  <td className="tabular py-1.5 text-right">{s.low}</td>
                  <td className={`tabular py-1.5 text-right ${s.stutters > 5 ? "text-warn" : ""}`}>{s.stutters}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </Card>
      </div>
    </div>
  );
}
