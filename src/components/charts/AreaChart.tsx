// Lightweight SVG charts for the first screens. The plan is to move the
// long frame-time graphs to uPlot once real captures exist.

export function AreaChart({ values, height, label }: { values: number[]; height: number; label: string }) {
  const w = 560;
  const left = 36;
  const bottom = height - 24;
  const min = Math.floor(Math.min(...values) / 15) * 15;
  const max = Math.ceil(Math.max(...values) / 15) * 15;
  const y = (v: number) => bottom - ((v - min) / (max - min || 1)) * (bottom - 8);
  const x = (i: number) => left + (i / (values.length - 1)) * (w - left - 8);
  const line = values.map((v, i) => `${i ? "L" : "M"}${x(i).toFixed(1)} ${y(v).toFixed(1)}`).join(" ");
  const ticks = [min, (min + max) / 2, max].map(Math.round);
  return (
    <svg width="100%" height={height} viewBox={`0 0 ${w} ${height}`} preserveAspectRatio="none" role="img" aria-label={label}>
      <defs>
        <linearGradient id="area-fill" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#5B8CFF" stopOpacity=".28" />
          <stop offset="1" stopColor="#5B8CFF" stopOpacity="0" />
        </linearGradient>
      </defs>
      {ticks.map((v) => (
        <g key={v}>
          <line x1={left} x2={w - 8} y1={y(v)} y2={y(v)} stroke="#222226" strokeDasharray="2 4" />
          <text x={0} y={y(v) + 4} fontSize={11} fill="#8B8B92" fontFamily="JetBrains Mono Variable, monospace">
            {v}
          </text>
        </g>
      ))}
      <path d={`${line} L${x(values.length - 1)} ${bottom} L${left} ${bottom} Z`} fill="url(#area-fill)" />
      <path d={line} fill="none" stroke="#5B8CFF" strokeWidth={1.8} />
    </svg>
  );
}

/** Evenly spaced round tick values from 0 up to `max`, at most five. */
export function niceTicks(max: number): number[] {
  const step = [1, 2, 5, 10, 20, 25, 50, 100, 200, 250, 500, 1000].find((st) => max / st <= 5) ?? Math.ceil(max / 5);
  const out: number[] = [];
  for (let v = step; v <= max; v += step) out.push(v);
  return out;
}

export function LineChart({ values, height, label, refLine, unit = "ms" }: { values: number[]; height: number; label: string; refLine?: number; unit?: string }) {
  const w = 720;
  const top = 8;
  const bottom = height - 8;
  const max = Math.max(...values, refLine ?? 0) * 1.05;
  const y = (v: number) => bottom - (v / max) * (bottom - top);
  const x = (i: number) => (i / Math.max(values.length - 1, 1)) * w;
  const line = values.map((v, i) => `${i ? "L" : "M"}${x(i).toFixed(1)} ${y(v).toFixed(1)}`).join(" ");
  const ticks = niceTicks(max);
  // The SVG stretches to the card's width, so the labels live outside it as
  // HTML: they keep their shape and sit exactly on their grid lines, since
  // the SVG is drawn at its real height.
  return (
    <div className="flex gap-2" style={{ height }}>
      <div className="relative w-12 shrink-0" aria-hidden>
        {ticks.map((v, i) => (
          <span
            key={v}
            className="tabular absolute right-0 -translate-y-1/2 text-[11px] leading-none text-fg-muted"
            style={{ top: y(v) }}
          >
            {i === ticks.length - 1 ? `${v} ${unit}` : v}
          </span>
        ))}
      </div>
      <svg className="min-w-0 grow" height={height} viewBox={`0 0 ${w} ${height}`} preserveAspectRatio="none" role="img" aria-label={label}>
        {ticks.map((v) => (
          <line key={v} x1={0} x2={w} y1={y(v)} y2={y(v)} stroke="#222226" strokeDasharray="2 4" vectorEffect="non-scaling-stroke" />
        ))}
        {refLine && <line x1={0} x2={w} y1={y(refLine)} y2={y(refLine)} stroke="#C8F25A" strokeOpacity={0.6} strokeDasharray="4 4" vectorEffect="non-scaling-stroke" />}
        <path d={line} fill="none" stroke="#5B8CFF" strokeWidth={1.2} vectorEffect="non-scaling-stroke" />
      </svg>
    </div>
  );
}
