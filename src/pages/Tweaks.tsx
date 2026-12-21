import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowRight } from "lucide-react";

import { api, resolve, type Source, type Tweak } from "@/lib/api";
import { formatTime } from "@/lib/format";
import { displayValue } from "@/lib/values";
import { cn } from "@/lib/cn";
import { useApp } from "@/store/app";
import { Button } from "@/components/ui/Button";
import { Card } from "@/components/ui/Card";
import { Chip } from "@/components/ui/Chip";
import { PageTitle } from "@/components/ui/PageTitle";

type Filter = "all" | "recommended" | Source | "active";

interface Measured {
  avg: number;
  low: number;
  at: number;
}

/** What auto-optimize last measured for each tweak on this PC, in percent. */
function useMeasured(): Record<string, Measured> {
  const { data } = useQuery({ queryKey: ["optimizeReports"], queryFn: api.listOptimizeReports });
  return useMemo(() => {
    const out: Record<string, Measured> = {};
    // Reports are newest first, so the first result for a tweak wins.
    for (const r of data ?? []) {
      for (const { candidate, before, after } of r.steps) {
        if (candidate.kind.kind !== "tweak" || !before || !after || out[candidate.kind.id]) continue;
        const pct = (a: number, b: number) => (b > 0 ? ((a - b) / b) * 100 : 0);
        out[candidate.kind.id] = { avg: pct(after.avgFps, before.avgFps), low: pct(after.low1Fps, before.low1Fps), at: r.startedAt };
      }
    }
    return out;
  }, [data]);
}

function signed(n: number): string {
  const s = Math.abs(n).toFixed(1);
  return s === "0.0" ? s : n > 0 ? `+${s}` : `−${s}`;
}

export function Tweaks() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const notify = useApp((s) => s.notify);
  const tweaks = useQuery({ queryKey: ["tweaks"], queryFn: api.listTweaks });
  const history = useQuery({ queryKey: ["history"], queryFn: api.listHistory });
  const measured = useMeasured();
  const [filter, setFilter] = useState<Filter>("all");
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const [selectedId, setSelectedId] = useState<string | null>(null);

  const activeIds = useMemo(
    () => new Set(history.data?.filter((c) => c.status === "active").map((c) => c.tweakId)),
    [history.data],
  );
  const all = tweaks.data ?? [];
  const visible = all.filter((tw) =>
    filter === "all" ? true : filter === "recommended" ? tw.recommended : filter === "active" ? activeIds.has(tw.id) : tw.source === filter,
  );
  const selected = all.find((tw) => tw.id === (selectedId ?? all[0]?.id));

  const apply = useMutation({
    mutationFn: async (ids: string[]) => {
      let changed = 0;
      for (const id of ids) if (await api.applyTweak(id)) changed++;
      return changed;
    },
    onSuccess: (changed) => {
      setChecked(new Set());
      notify(changed > 0 ? t("tweaks.applied") : t("tweaks.alreadySet"));
    },
    onError: (e) => notify(t("errors.generic", { message: String(e) }), "error"),
    onSettled: () => qc.invalidateQueries({ queryKey: ["history"] }),
  });

  const filters: { value: Filter; label: string; count?: number }[] = [
    { value: "all", label: t("tweaks.all"), count: all.length },
    { value: "recommended", label: t("tweaks.recommended"), count: all.filter((x) => x.recommended).length },
    { value: "gameConfig", label: t("tweaks.filter.gameConfig") },
    { value: "launchOption", label: t("tweaks.filter.launchOption") },
    { value: "windows", label: t("tweaks.filter.windows") },
    { value: "active", label: t("tweaks.active"), count: activeIds.size },
  ];

  const toggle = (id: string) =>
    setChecked((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });

  return (
    <div className="flex min-h-0 flex-col gap-3.5">
      <PageTitle title={t("tweaks.title")} subtitle={t("tweaks.subtitle")} />
      <div className="flex flex-wrap gap-1.5">
        {filters.map((f) => (
          <button
            key={f.value}
            onClick={() => setFilter(f.value)}
            aria-pressed={filter === f.value}
            className={cn(
              "flex h-[30px] cursor-pointer items-center gap-2 rounded-lg border px-3 text-[13px] transition-colors",
              filter === f.value ? "border-line-strong bg-segment text-fg" : "border-line text-fg-muted hover:text-fg",
            )}
          >
            {f.label}
            {f.count !== undefined && <span className="tabular text-[11px] text-fg-muted">{f.count}</span>}
          </button>
        ))}
      </div>

      <div className="grid min-h-0 grid-cols-[minmax(0,1fr)_340px] gap-3">
        <Card className="p-0">
          <div className="grid grid-cols-[44px_minmax(0,1fr)_130px_120px] border-b border-line px-2 py-2.5 text-xs text-fg-muted">
            <span className="pl-2">{t("tweaks.on")}</span>
            <span>{t("tweaks.tweak")}</span>
            <span>{t("tweaks.edits")}</span>
            <span className="pr-3 text-right">{t("tweaks.helped")}</span>
          </div>
          {visible.map((tw) => (
            <TweakRow
              key={tw.id}
              tweak={tw}
              measured={measured[tw.id]}
              active={activeIds.has(tw.id)}
              checked={checked.has(tw.id)}
              selected={selected?.id === tw.id}
              onToggle={() => toggle(tw.id)}
              onSelect={() => setSelectedId(tw.id)}
            />
          ))}
        </Card>

        {selected && (
          <SidePanel
            tweak={selected}
            measured={measured[selected.id]}
            pending={checked.size || (activeIds.has(selected.id) ? 0 : 1)}
            busy={apply.isPending}
            onApply={() => apply.mutate(checked.size ? [...checked] : [selected.id])}
          />
        )}
      </div>
    </div>
  );
}

function TweakRow(props: { tweak: Tweak; measured?: Measured; active: boolean; checked: boolean; selected: boolean; onToggle: () => void; onSelect: () => void }) {
  const { t } = useTranslation();
  const { tweak, measured, active, checked, selected } = props;
  const helped = !tweak.affectsFps ? t("tweaks.noFpsEffect") : measured ? `${signed(measured.avg)}%` : t("tweaks.notTested");
  return (
    <div
      className={cn(
        "grid grid-cols-[44px_minmax(0,1fr)_130px_120px] items-center border-b border-line px-2 py-2.5 last:border-b-0",
        selected && "bg-raised",
      )}
    >
      <span className="flex justify-center">
        <input
          type="checkbox"
          aria-label={t(`tweaks.items.${tweak.id}.name`)}
          checked={checked || active}
          disabled={active}
          onChange={props.onToggle}
          className="size-4 cursor-pointer accent-[#C8F25A]"
        />
      </span>
      <button onClick={props.onSelect} className="cursor-pointer text-left">
        <div className="text-sm">{t(`tweaks.items.${tweak.id}.name`)}</div>
        <div className="truncate text-xs text-fg-muted">{t(`tweaks.items.${tweak.id}.desc`)}</div>
      </button>
      <span>
        <Chip tone="outline">{t(`tweaks.source.${tweak.source}`)}</Chip>
      </span>
      <span className={cn("tabular pr-3 text-right text-xs", measured && measured.avg > 0.05 ? "text-good" : "text-fg-muted")}>{helped}</span>
    </div>
  );
}

function SidePanel(props: { tweak: Tweak; measured?: Measured; pending: number; busy: boolean; onApply: () => void }) {
  const { t, i18n } = useTranslation();
  const { tweak, measured } = props;
  const a = tweak.action;
  const targetLabel =
    a.kind === "configValue" ? t("tweaks.target.configValue") : a.kind === "launchOption" ? t("tweaks.target.launchOption") : t("tweaks.target.windows");
  let resolved: [string, string] | null = null;
  try {
    const [, key, value] = resolve(a);
    resolved = [key, value];
  } catch {
    resolved = null;
  }
  const history = useQuery({ queryKey: ["history"], queryFn: api.listHistory });
  const current = useQuery({
    queryKey: ["tweakValue", tweak.id, history.dataUpdatedAt],
    queryFn: () => api.tweakCurrentValue(tweak.id),
    enabled: resolved !== null,
  });
  const status = useQuery({ queryKey: ["gameStatus"], queryFn: api.gameStatus });
  const steamWarning = a.kind === "launchOption" && status.data?.steamRunning;
  const before = current.isError ? "—" : current.isPending ? "…" : resolved ? displayValue(resolved[0], current.data ?? null, t) : "—";
  const after = resolved ? displayValue(resolved[0], resolved[1], t) : "—";
  const key = resolved?.[0] ?? (a.kind === "windows" ? a.setting : "");
  return (
    <Card className="flex flex-col gap-3.5">
      <div className="text-xs text-fg-muted">{t("tweaks.selected")}</div>
      <div>
        <Chip tone="outline">{t(`tweaks.source.${tweak.source}`)}</Chip>
        <h2 className="mb-0 mt-2 text-base font-semibold">{t(`tweaks.items.${tweak.id}.name`)}</h2>
        <p className="mt-1 text-[13px] text-fg-muted">{t(`tweaks.items.${tweak.id}.desc`)}</p>
      </div>
      <div className="rounded-lg border border-line bg-input p-3">
        <div className="mb-2 flex justify-between text-xs text-fg-muted">
          <span>{t("tweaks.change")}</span>
          <span>{targetLabel}</span>
        </div>
        <div className="tabular text-xs text-fg-muted">{key}</div>
        <div className="tabular mt-1 flex flex-wrap items-center gap-2 text-sm">
          <span className="text-fg-muted">{before}</span>
          <ArrowRight size={14} className="text-fg-muted" />
          <span className="text-lime">{after}</span>
        </div>
      </div>
      <div className="rounded-lg border border-line p-3">
        <div className="text-xs text-fg-muted">
          {t("tweaks.measured")}
        </div>
        <p className="mb-0 mt-1 text-[13px]">
          {measured
            ? t("tweaks.measuredBody", { avg: signed(measured.avg), low: signed(measured.low), time: formatTime(measured.at, i18n.language) })
            : tweak.affectsFps
              ? t("tweaks.notMeasured")
              : t("tweaks.noFpsEffect")}
        </p>
      </div>
      {current.isError && <p className="m-0 text-xs text-bad">{String(current.error)}</p>}
      {steamWarning && <p className="m-0 rounded-lg bg-warn-soft px-3 py-2 text-xs text-warn">{t("tweaks.closeSteam")}</p>}
      <div className="grow" />
      <div className="text-xs text-fg-muted">
        {props.pending > 0 ? t("tweaks.pending", { count: props.pending }) : t("tweaks.nothingPending")}
      </div>
      <div className="flex gap-2">
        <Button variant="primary" className="grow" disabled={props.busy || props.pending === 0} onClick={props.onApply}>
          {t("tweaks.apply")}
        </Button>
        <Button className="grow" disabled title={t("common.comingSoon")}>
          {t("tweaks.applyTest")}
        </Button>
      </div>
    </Card>
  );
}
