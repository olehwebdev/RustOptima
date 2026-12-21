import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { RotateCcw } from "lucide-react";

import { api, type GraphicsGroup, type GraphicsSetting, type Preset } from "@/lib/api";
import { cn } from "@/lib/cn";
import { useApp } from "@/store/app";
import { Button } from "@/components/ui/Button";
import { Card } from "@/components/ui/Card";
import { Chip } from "@/components/ui/Chip";
import { PageTitle } from "@/components/ui/PageTitle";
import { Segmented } from "@/components/ui/Segmented";
import { Switch } from "@/components/ui/Switch";

const PRESETS: Preset[] = ["competitive", "balanced", "visual"];
const GROUPS: GraphicsGroup[] = ["distance", "shadows", "foliage", "water", "effects"];

/** Whether two client.cfg values mean the same thing ("1" and "1.0", "true" and "True"). */
function same(a: string | undefined, b: string | undefined): boolean {
  if (a === undefined || b === undefined) return a === b;
  const na = Number(a);
  const nb = Number(b);
  if (a.trim() !== "" && b.trim() !== "" && !Number.isNaN(na) && !Number.isNaN(nb)) return Math.abs(na - nb) < 1e-6;
  return a.trim().toLowerCase() === b.trim().toLowerCase();
}

function presetValue(s: GraphicsSetting, p: Preset): string {
  return s.presets[PRESETS.indexOf(p)];
}

export function Graphics() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const notify = useApp((s) => s.notify);
  const catalog = useQuery({ queryKey: ["graphicsCatalog"], queryFn: api.graphicsCatalog, staleTime: Infinity });
  const values = useQuery({ queryKey: ["graphicsValues"], queryFn: api.graphicsValues });
  const status = useQuery({ queryKey: ["gameStatus"], queryFn: api.gameStatus, refetchInterval: 5000 });
  const [draft, setDraft] = useState<Record<string, string>>({});

  const current = values.data ?? {};
  // Only settings present in the player's client.cfg are offered.
  const available = useMemo(() => (catalog.data ?? []).filter((s) => s.id in current), [catalog.data, current]);
  const hidden = (catalog.data?.length ?? 0) - available.length;

  // Start the draft from the file, and follow it after an apply or undo.
  useEffect(() => {
    if (values.data) setDraft(values.data);
  }, [values.data]);

  const changes = Object.fromEntries(available.filter((s) => !same(draft[s.id], current[s.id])).map((s) => [s.id, draft[s.id]]));
  const changeCount = Object.keys(changes).length;
  const activePreset = PRESETS.find((p) => available.length > 0 && available.every((s) => same(draft[s.id], presetValue(s, p))));
  const running = !!status.data?.running;

  const apply = useMutation({
    mutationFn: () => api.applyGraphics(changes),
    onSuccess: (done) => notify(t("graphics.applied", { count: done.length })),
    onError: (e) => notify(t("errors.generic", { message: String(e) }), "error"),
    onSettled: () => {
      void qc.invalidateQueries({ queryKey: ["graphicsValues"] });
      void qc.invalidateQueries({ queryKey: ["history"] });
    },
  });

  const choosePreset = (p: Preset) => setDraft((d) => ({ ...d, ...Object.fromEntries(available.map((s) => [s.id, presetValue(s, p)])) }));
  const set = (id: string, v: string) => setDraft((d) => ({ ...d, [id]: v }));

  if (values.isError) {
    return (
      <div className="flex flex-col gap-3.5">
        <PageTitle title={t("graphics.title")} subtitle={t("graphics.subtitle")} />
        <Card>
          <p className="m-0 text-[13px] text-fg-muted">{t("graphics.noConfig", { message: String(values.error) })}</p>
        </Card>
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-3.5 pb-16">
      <PageTitle title={t("graphics.title")} subtitle={t("graphics.subtitle")} />

      <div className="grid grid-cols-3 gap-3">
        {PRESETS.map((p) => (
          <button
            key={p}
            onClick={() => choosePreset(p)}
            aria-pressed={activePreset === p}
            className={cn(
              "cursor-pointer rounded-xl border bg-card p-4 text-left transition-colors",
              activePreset === p ? "border-lime" : "border-line hover:border-line-faint",
            )}
          >
            <div className="flex items-center justify-between">
              <span className="text-sm font-semibold">{t(`graphics.presets.${p}.name`)}</span>
              {activePreset === p && <Chip tone="outline">{t("graphics.selected")}</Chip>}
            </div>
            <p className="mb-0 mt-1.5 text-[13px] text-fg-muted">{t(`graphics.presets.${p}.desc`)}</p>
          </button>
        ))}
      </div>

      {running && <p className="m-0 rounded-lg bg-warn-soft px-3 py-2 text-[13px] text-warn">{t("graphics.closeGame")}</p>}

      {GROUPS.map((group) => {
        const rows = available.filter((s) => s.group === group);
        if (rows.length === 0) return null;
        return (
          <Card key={group} className="p-0">
            <div className="border-b border-line px-[18px] py-3">
              <h2 className="m-0 text-sm font-semibold">{t(`graphics.groups.${group}`)}</h2>
            </div>
            {rows.map((s) => (
              <SettingRow key={s.id} setting={s} value={draft[s.id] ?? current[s.id]} saved={current[s.id]} onChange={(v) => set(s.id, v)} />
            ))}
          </Card>
        );
      })}

      {hidden > 0 && <p className="m-0 text-xs text-fg-muted">{t("graphics.hidden", { count: hidden })}</p>}

      <div className="fixed bottom-4 right-6 z-10 flex items-center gap-3 rounded-xl border border-line-strong bg-raised px-4 py-2.5 shadow-lg">
        <span className="tabular text-[13px] text-fg-muted">
          {changeCount ? t("graphics.pending", { count: changeCount }) : t("graphics.noChanges")}
        </span>
        <Button variant="ghost" disabled={!changeCount || apply.isPending} onClick={() => setDraft(current)}>
          <RotateCcw size={14} />
          {t("graphics.reset")}
        </Button>
        <Button variant="primary" disabled={!changeCount || running || apply.isPending} title={running ? t("graphics.closeGame") : undefined} onClick={() => apply.mutate()}>
          {t("graphics.apply")}
        </Button>
      </div>
    </div>
  );
}

function SettingRow({ setting: s, value, saved, onChange }: { setting: GraphicsSetting; value: string; saved: string; onChange: (v: string) => void }) {
  const { t } = useTranslation();
  const name = t(`graphics.items.${s.id}.name`);
  const changed = !same(value, saved);
  const c = s.control;
  return (
    <div className="grid grid-cols-[minmax(0,1fr)_300px] items-center gap-6 border-b border-line px-[18px] py-3 last:border-b-0">
      <div className="min-w-0">
        <div className="flex flex-wrap items-center gap-2">
          <span className="text-sm">{name}</span>
          <Chip tone={s.cost === "high" ? "warn" : "outline"}>{t(`graphics.cost.${s.cost}`)}</Chip>
          {changed && <span className="tabular text-[11px] text-lime">{t("graphics.was", { value: displayGraphics(s, saved, t) })}</span>}
        </div>
        <p className="mb-0 mt-1 text-[13px] text-fg-muted">{t(`graphics.items.${s.id}.desc`)}</p>
        <div className="tabular mt-1 text-[11px] text-fg-faint">{s.key}</div>
      </div>
      <div className="flex items-center justify-end gap-3">
        {c.kind === "range" && (
          <>
            <input
              type="range"
              aria-label={name}
              min={c.min}
              max={c.max}
              step={c.step}
              value={Number(value)}
              onChange={(e) => onChange(e.target.value)}
              className="w-48 cursor-pointer accent-[#C8F25A]"
            />
            <span className="tabular w-12 text-right text-[13px]">{displayGraphics(s, value, t)}</span>
          </>
        )}
        {c.kind === "toggle" && <Switch label={name} checked={value.toLowerCase() === "true"} onChange={(v) => onChange(v ? "True" : "False")} />}
        {c.kind === "choice" && (
          <Segmented<string> label={name} mono value={c.options.find((o) => same(o, value)) ?? value} onChange={onChange} options={c.options.map((o) => ({ value: o, label: `${o}×` }))} />
        )}
      </div>
    </div>
  );
}

function displayGraphics(s: GraphicsSetting, value: string, t: (k: string) => string): string {
  if (s.control.kind === "toggle") return value.toLowerCase() === "true" ? t("tweaks.values.on") : t("tweaks.values.off");
  if (s.control.kind === "range" && s.control.max === 2 && s.control.step === 1) {
    return t(`graphics.levels.${Math.round(Number(value))}`);
  }
  return value;
}
