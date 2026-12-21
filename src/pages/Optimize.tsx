import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Crosshair, Loader2, Play, Power, RotateCcw, ShieldCheck, Square } from "lucide-react";

import { api, type Candidate, type OptimizeMode, type OptimizeSummary, type Outcome, type Prompt, type Sample, type Step, type Verdict } from "@/lib/api";
import { cn } from "@/lib/cn";
import { formatTime } from "@/lib/format";
import { useScan } from "@/lib/scan";
import { changeName, GRAPHICS_PREFIX } from "@/lib/values";
import { useApp } from "@/store/app";
import { Button } from "@/components/ui/Button";
import { Card, CardHeader } from "@/components/ui/Card";
import { Chip, ProBadge } from "@/components/ui/Chip";
import { PageTitle } from "@/components/ui/PageTitle";
import { Segmented } from "@/components/ui/Segmented";

/** Mirrors `READY_HOTKEY` in src-tauri/src/optimizer.rs. */
const HOTKEY = ["Ctrl", "Shift", "B"];

const VERDICT_TONE: Record<Verdict, "good" | "bad" | "outline" | "neutral" | "warn"> = {
  kept: "good",
  withinNoise: "outline",
  worse: "bad",
  alreadySet: "neutral",
  failed: "warn",
};

const OUTCOME_TONE: Record<Outcome, "good" | "bad" | "warn" | "neutral"> = {
  completed: "good",
  capReached: "good",
  timeUp: "good",
  stopped: "neutral",
  hardStop: "bad",
  notConfirmed: "neutral",
  failed: "warn",
};

const WAITS_FOR_PLAYER: Prompt[] = ["getInPosition", "backInPosition", "closeGame"];

function candidateName(c: Candidate, t: TFunction): string {
  if (c.kind.kind === "graphicsGroup") return t(`graphics.groups.${c.kind.id}`);
  return c.kind.kind === "graphics" ? changeName(GRAPHICS_PREFIX + c.kind.id, t) : changeName(c.kind.id, t);
}

function pct(after: number, before: number): number {
  return before > 0 ? ((after - before) / before) * 100 : 0;
}

function signed(n: number, digits = 1): string {
  const s = n.toFixed(digits);
  return n > 0 ? `+${s}` : n < 0 ? `−${s.slice(1)}` : s;
}

function clock(seconds: number): string {
  const s = Math.max(0, Math.round(seconds));
  return `${String(Math.floor(s / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;
}

export function Optimize() {
  const { t, i18n } = useTranslation();
  const qc = useQueryClient();
  const notify = useApp((s) => s.notify);
  const displayHz = useScan().data?.scan.display?.refreshHz;
  const [mode, setMode] = useState<OptimizeMode>("quick");

  const status = useQuery({
    queryKey: ["optimizeStatus"],
    queryFn: api.optimizeStatus,
    refetchInterval: (q) => (q.state.data?.running ? 1000 : false),
  });
  const reports = useQuery({ queryKey: ["optimizeReports"], queryFn: api.listOptimizeReports });

  const running = status.data?.running ?? false;
  // When a run ends, its report and the history it changed are new.
  useEffect(() => {
    if (!running && status.data?.summary) {
      void qc.invalidateQueries({ queryKey: ["optimizeReports"] });
      void qc.invalidateQueries({ queryKey: ["history"] });
      void qc.invalidateQueries({ queryKey: ["graphicsValues"] });
    }
  }, [running, status.data?.summary, qc]);

  const onError = (e: unknown) => notify(t("errors.generic", { message: String(e) }), "error");
  const start = useMutation({
    mutationFn: () => api.optimizeStart(mode, displayHz),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["optimizeStatus"] }),
    onError,
  });
  const stop = useMutation({ mutationFn: api.optimizeStop, onError });
  const ready = useMutation({
    mutationFn: api.optimizeReady,
    onSuccess: () => qc.invalidateQueries({ queryKey: ["optimizeStatus"] }),
    onError,
  });

  const st = status.data;
  const summary = st?.summary ?? null;

  return (
    <div className="flex flex-col gap-3.5">
      <PageTitle
        title={t("optimize.title")}
        badge={<ProBadge />}
        subtitle={running ? t("optimize.subtitleRunning") : t("optimize.subtitle")}
        actions={
          running ? (
            <Button variant="danger" onClick={() => stop.mutate()} disabled={stop.isPending}>
              <Square size={13} />
              {t("optimize.stop")}
            </Button>
          ) : (
            <>
              <Segmented
                label={t("optimize.mode")}
                value={mode}
                onChange={setMode}
                options={[
                  { value: "quick", label: t("optimize.quick") },
                  { value: "deep", label: t("optimize.deep") },
                ]}
              />
              <Button variant="primary" onClick={() => start.mutate()} disabled={start.isPending}>
                {summary ? <RotateCcw size={14} /> : <Play size={14} />}
                {summary ? t("optimize.runAgain") : t("optimize.start")}
              </Button>
            </>
          )
        }
      />

      {st?.error && !running && !summary && (
        <Card className="border-[#3a1e21] text-[13px] text-bad">{t("errors.generic", { message: st.error })}</Card>
      )}

      {running && st?.prompt && (
        <PromptBanner prompt={st.prompt} candidate={st.candidate} onReady={() => ready.mutate()} t={t} />
      )}

      {!running && summary && <ResultCard summary={summary} t={t} />}

      <div className="grid grid-cols-[minmax(0,1fr)_320px] gap-3">
        {summary || running ? <LogCard summary={summary} running={running} current={st?.candidate ?? null} t={t} /> : <HowItWorks t={t} />}

        <div className="flex flex-col gap-3">
          {running && st ? (
            <TimeBox startedAt={st.startedAt} deadline={st.deadline} tried={summary?.steps.length ?? 0} total={st.candidates} t={t} />
          ) : (
            <Card>
              <CardHeader title={t("optimize.modesTitle")} />
              <p className="m-0 text-[13px] text-fg-muted">{t("optimize.modeQuick")}</p>
              <p className="mb-0 mt-2 text-[13px] text-fg-muted">{t("optimize.modeDeep")}</p>
            </Card>
          )}
          {summary?.baseline && <SoFar summary={summary} running={running} t={t} />}
          <Card className="flex gap-3">
            <ShieldCheck size={18} className="mt-0.5 shrink-0 text-lime" />
            <div>
              <div className="text-sm font-semibold">{t("optimize.safetyNet")}</div>
              <p className="mb-0 mt-1 text-[13px] text-fg-muted">{t("optimize.safetyNetBody")}</p>
            </div>
          </Card>
        </div>
      </div>

      {!running && (reports.data?.length ?? 0) > 0 && <PastRuns reports={reports.data!} lang={i18n.language} t={t} />}
    </div>
  );
}

function Kbd({ children }: { children: string }) {
  return <kbd className="tabular rounded border border-line-strong bg-raised px-1.5 py-0.5 text-[11px] text-fg">{children}</kbd>;
}

function PromptBanner({ prompt, candidate, onReady, t }: { prompt: Prompt; candidate: Candidate | null; onReady: () => void; t: TFunction }) {
  const waits = WAITS_FOR_PLAYER.includes(prompt);
  const inPosition = prompt === "getInPosition" || prompt === "backInPosition";
  const Icon = inPosition ? Crosshair : prompt === "closeGame" || prompt === "closing" || prompt === "launching" ? Power : Loader2;
  return (
    <div
      role="status"
      className={cn(
        "flex items-center gap-4 rounded-xl border px-[18px] py-4",
        waits ? "border-[#3a4a1a] bg-lime-soft" : "border-line bg-card",
      )}
    >
      <Icon size={22} className={cn("shrink-0", waits ? "text-lime" : "text-fg-muted", !inPosition && prompt !== "closeGame" && prompt !== "closing" && prompt !== "launching" && "animate-spin")} />
      <div className="min-w-0 flex-1">
        <div className="text-[15px] font-semibold">{t(`optimize.prompts.${prompt}.title`)}</div>
        <div className="mt-0.5 text-[13px] text-fg-muted">
          {t(`optimize.prompts.${prompt}.body`)}
          {candidate && (
            <>
              {" "}
              · {t("optimize.testing", { name: candidateName(candidate, t) })}
            </>
          )}
        </div>
      </div>
      {inPosition && (
        <div className="flex shrink-0 items-center gap-3">
          <span className="flex items-center gap-1 text-xs text-fg-muted">
            {HOTKEY.map((k) => (
              <Kbd key={k}>{k}</Kbd>
            ))}
          </span>
          <Button variant="primary" onClick={onReady}>
            {t("optimize.imReady")}
          </Button>
        </div>
      )}
    </div>
  );
}

function HowItWorks({ t }: { t: TFunction }) {
  const steps = t("optimize.how", { returnObjects: true }) as string[];
  const before = t("optimize.beforeStart", { returnObjects: true }) as string[];
  return (
    <Card>
      <CardHeader title={t("optimize.howTitle")} />
      <ol className="m-0 flex list-none flex-col gap-3 p-0">
        {steps.map((s, i) => (
          <li key={i} className="flex gap-3 text-[13px]">
            <span className="tabular flex size-5 shrink-0 items-center justify-center rounded-full bg-segment text-[11px] text-fg-muted">{i + 1}</span>
            <span className="text-[#c9c9cf]">{s}</span>
          </li>
        ))}
      </ol>
      <div className="mt-4 border-t border-line pt-3">
        <div className="mb-2 text-xs font-medium text-fg-muted">{t("optimize.beforeStartTitle")}</div>
        <ul className="m-0 flex flex-col gap-1.5 pl-4 text-[13px] text-fg-muted">
          {before.map((s, i) => (
            <li key={i}>{s}</li>
          ))}
        </ul>
      </div>
    </Card>
  );
}

function Delta({ after, before }: { after: number; before: number }) {
  const d = pct(after, before);
  return <span className={cn("tabular", d > 0.05 ? "text-good" : d < -0.05 ? "text-bad" : "text-fg-muted")}>{signed(d)}%</span>;
}

/** How much a change has to gain to be kept. */
function noiseText(summary: OptimizeSummary, t: TFunction): string {
  const n = summary.noise!;
  const r = summary.restartNoise ?? n;
  return t("optimize.noiseBand", { avg: n.avgPct.toFixed(1), low: n.lowPct.toFixed(1), ravg: r.avgPct.toFixed(1), rlow: r.lowPct.toFixed(1) });
}

function LogCard({ summary, running, current, t }: { summary: OptimizeSummary | null; running: boolean; current: Candidate | null; t: TFunction }) {
  const steps = summary?.steps ?? [];
  const cols = "grid grid-cols-[minmax(0,1fr)_120px_90px_120px]";
  return (
    <Card className="p-0">
      <div className="flex items-center justify-between border-b border-line px-[18px] py-3">
        <h2 className="m-0 text-sm font-semibold">{t("optimize.logTitle")}</h2>
        {running && <Chip tone="good">● {t("optimize.live")}</Chip>}
      </div>
      <div className={cn(cols, "px-[18px] py-2 text-xs text-fg-muted")}>
        <span>{t("optimize.change")}</span>
        <span className="text-right">{t("optimize.avgFps")}</span>
        <span className="text-right">{t("optimize.low1")}</span>
        <span className="text-right">{t("optimize.result")}</span>
      </div>
      <div className={cn(cols, "items-center border-t border-line px-[18px] py-2.5 text-sm")}>
        <span className="min-w-0">
          {t("optimize.baseline")}
          {summary?.noise && <div className="text-xs text-fg-muted">{noiseText(summary, t)}</div>}
        </span>
        <span className="tabular text-right">{summary?.baseline ? summary.baseline.avgFps.toFixed(0) : "…"}</span>
        <span className="tabular text-right">{summary?.baseline ? summary.baseline.low1Fps.toFixed(0) : "…"}</span>
        <span className="text-right">
          <Chip tone={summary?.baseline ? "neutral" : "warn"}>{summary?.baseline ? t("optimize.measured") : t("optimize.measuring")}</Chip>
        </span>
      </div>
      {steps.map((s, i) => (
        <StepRow key={i} step={s} cols={cols} t={t} />
      ))}
      {running && current && (
        <div className={cn(cols, "items-center border-t border-line px-[18px] py-2.5 text-sm")}>
          <span className="truncate">{candidateName(current, t)}</span>
          <span className="tabular text-right text-fg-muted">…</span>
          <span className="tabular text-right text-fg-muted">…</span>
          <span className="text-right">
            <Chip tone="warn">{t("optimize.testingNow")}</Chip>
          </span>
        </div>
      )}
    </Card>
  );
}

function StepRow({ step, cols, t }: { step: Step; cols: string; t: TFunction }) {
  const { before, after } = step;
  return (
    <div className={cn(cols, "items-center border-t border-line px-[18px] py-2.5 text-sm")} title={step.error ?? undefined}>
      <span className="truncate">
        {candidateName(step.candidate, t)}
        {step.candidate.kind.kind === "graphics" && <span className="tabular ml-2 text-xs text-fg-muted">→ {step.candidate.kind.value}</span>}
        {step.candidate.kind.kind === "graphicsGroup" && (
          <span className="ml-2 text-xs text-fg-muted">
            {step.candidate.kind.items.map((i) => `${changeName(GRAPHICS_PREFIX + i.id, t)} → ${i.value}`).join(", ")}
          </span>
        )}
      </span>
      <span className="tabular text-right">
        {before && after ? (
          <>
            {after.avgFps.toFixed(0)} <Delta after={after.avgFps} before={before.avgFps} />
          </>
        ) : (
          <span className="text-fg-muted">–</span>
        )}
      </span>
      <span className="tabular text-right">{before && after ? <Delta after={after.low1Fps} before={before.low1Fps} /> : <span className="text-fg-muted">–</span>}</span>
      <span className="text-right">
        <Chip tone={VERDICT_TONE[step.verdict]}>{t(`optimize.verdicts.${step.verdict}`)}</Chip>
      </span>
    </div>
  );
}

function TimeBox({ startedAt, deadline, tried, total, t }: { startedAt: number; deadline: number; tried: number; total: number; t: TFunction }) {
  const [now, setNow] = useState(() => Date.now() / 1000);
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now() / 1000), 1000);
    return () => clearInterval(id);
  }, []);
  if (deadline === 0) {
    return (
      <Card>
        <p className="m-0 text-[13px] text-fg-muted">{t("optimize.clockWaits")}</p>
      </Card>
    );
  }
  const budget = deadline - startedAt;
  const elapsed = Math.min(budget, now - startedAt);
  return (
    <Card>
      <div className="tabular flex items-baseline gap-2">
        <span className="text-[28px] font-medium">{clock(elapsed)}</span>
        <span className="text-[13px] text-fg-muted">{t("optimize.ofTimeBox", { time: clock(budget) })}</span>
      </div>
      <div className="mt-2.5 h-1.5 overflow-hidden rounded-full bg-segment">
        <div className="h-full bg-lime transition-[width] duration-1000" style={{ width: `${(elapsed / budget) * 100}%` }} />
      </div>
      <div className="mt-2.5 text-xs text-fg-muted">{t("optimize.triedOf", { tried, total })}</div>
      <p className="mb-0 mt-1 text-xs text-fg-muted">{t("optimize.timeBoxNote")}</p>
    </Card>
  );
}

function current(summary: OptimizeSummary): Sample | null {
  return summary.result ?? summary.steps.filter((s) => s.verdict === "kept").at(-1)?.after ?? summary.baseline;
}

function counts(summary: OptimizeSummary) {
  const by = (v: Verdict) => summary.steps.filter((s) => s.verdict === v).length;
  const undoneAll = summary.outcome === "hardStop" || summary.outcome === "notConfirmed";
  const rejected = by("worse") + by("withinNoise") + by("failed");
  return { kept: undoneAll ? 0 : by("kept"), undone: rejected + (undoneAll ? by("kept") : 0), already: by("alreadySet") };
}

function SoFar({ summary, running, t }: { summary: OptimizeSummary; running: boolean; t: TFunction }) {
  const base = summary.baseline!;
  const now = current(summary) ?? base;
  const c = counts(summary);
  const row = (label: string, a: number, b: number) => (
    <div className="flex justify-between border-t border-line py-2 text-[13px]">
      <span className="text-fg-muted">{label}</span>
      <span className="tabular">
        {a.toFixed(0)} → <span className={b > a ? "text-good" : b < a ? "text-bad" : ""}>{b.toFixed(0)}</span>
      </span>
    </div>
  );
  return (
    <Card>
      <CardHeader title={running ? t("optimize.soFar") : t("optimize.beforeAfter")} />
      {row(t("optimize.avgFps"), base.avgFps, now.avgFps)}
      {row(t("optimize.low1"), base.low1Fps, now.low1Fps)}
      <div className="border-t border-line pt-2 text-xs text-fg-muted">{t("optimize.counts", c)}</div>
    </Card>
  );
}

function ResultCard({ summary, t }: { summary: OptimizeSummary; t: TFunction }) {
  const base = summary.baseline;
  const after = current(summary);
  const kept = summary.steps.filter((s) => s.verdict === "kept");
  const notUndone = summary.notUndone?.length ?? 0;
  const undoneAll = summary.outcome === "hardStop" || summary.outcome === "notConfirmed";
  return (
    <Card className="flex items-center gap-6">
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2">
          <Chip tone={OUTCOME_TONE[summary.outcome]}>{t(`optimize.outcomes.${summary.outcome}.label`)}</Chip>
          <span className="text-[15px] font-semibold">{t(`optimize.outcomes.${summary.outcome}.title`, { count: kept.length })}</span>
        </div>
        <p className="mb-0 mt-1.5 text-[13px] text-fg-muted">
          {summary.error
            ? t("errors.generic", { message: summary.error })
            : summary.outcome === "failed" && summary.fpsCap
              ? t("optimize.capFailed", { fps: Math.round(summary.fpsCap) })
              : t(`optimize.outcomes.${summary.outcome}.body`, { fps: Math.round(summary.fpsCap ?? 0) })}
        </p>
        {notUndone > 0 && <p className="mb-0 mt-1.5 text-[13px] text-warn">{t("optimize.notUndone", { count: notUndone })}</p>}
        {kept.length > 0 && !undoneAll && (
          <div className="mt-2 flex flex-wrap gap-1.5">
            {kept.map((s, i) => (
              <Chip key={i} tone="good">
                {candidateName(s.candidate, t)}
              </Chip>
            ))}
          </div>
        )}
      </div>
      {base && after && (
        <div className="tabular flex shrink-0 gap-6 text-right">
          <div>
            <div className="text-xs text-fg-muted">{t("optimize.avgFps")}</div>
            <div className="text-[22px] font-medium">
              {base.avgFps.toFixed(0)} → {after.avgFps.toFixed(0)}
            </div>
            <Delta after={after.avgFps} before={base.avgFps} />
          </div>
          <div>
            <div className="text-xs text-fg-muted">{t("optimize.low1")}</div>
            <div className="text-[22px] font-medium">
              {base.low1Fps.toFixed(0)} → {after.low1Fps.toFixed(0)}
            </div>
            <Delta after={after.low1Fps} before={base.low1Fps} />
          </div>
        </div>
      )}
    </Card>
  );
}

function PastRuns({ reports, lang, t }: { reports: OptimizeSummary[]; lang: string; t: TFunction }) {
  const cols = "grid grid-cols-[110px_90px_minmax(0,1fr)_140px_120px]";
  return (
    <Card className="p-0">
      <div className="border-b border-line px-[18px] py-3">
        <h2 className="m-0 text-sm font-semibold">{t("optimize.pastRuns")}</h2>
      </div>
      <div className={cn(cols, "px-[18px] py-2 text-xs text-fg-muted")}>
        <span>{t("optimize.when")}</span>
        <span>{t("optimize.mode")}</span>
        <span>{t("optimize.outcome")}</span>
        <span className="text-right">{t("optimize.avgFps")}</span>
        <span className="text-right">{t("optimize.low1")}</span>
      </div>
      {reports.slice(0, 10).map((r) => {
        const after = current(r);
        return (
          <div key={r.id} className={cn(cols, "items-center border-t border-line px-[18px] py-2.5 text-sm")}>
            <span className="tabular text-fg-muted">{formatTime(r.startedAt, lang)}</span>
            <span>{t(`optimize.${r.mode}`)}</span>
            <span>
              <Chip tone={OUTCOME_TONE[r.outcome]}>{t(`optimize.outcomes.${r.outcome}.label`)}</Chip>
              <span className="ml-2 text-xs text-fg-muted">{t("optimize.counts", counts(r))}</span>
            </span>
            <span className="tabular text-right">
              {r.baseline && after ? (
                <>
                  {r.baseline.avgFps.toFixed(0)} → {after.avgFps.toFixed(0)}
                </>
              ) : (
                "–"
              )}
            </span>
            <span className="tabular text-right">
              {r.baseline && after ? (
                <>
                  {r.baseline.low1Fps.toFixed(0)} → {after.low1Fps.toFixed(0)}
                </>
              ) : (
                "–"
              )}
            </span>
          </div>
        );
      })}
    </Card>
  );
}
