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

export function LineChart({ values, height, label, refLine }: { values: number[]; height: number; label: string; refLine?: number }) {
  const w = 720;
  const left = 32;
  const bottom = height - 8;
  const max = Math.max(...values, refLine ?? 0) * 1.05;
  const y = (v: number) => bottom - (v / max) * (bottom - 8);
  const x = (i: number) => left + (i / (values.length - 1)) * (w - left);
  const line = values.map((v, i) => `${i ? "L" : "M"}${x(i).toFixed(1)} ${y(v).toFixed(1)}`).join(" ");
  const ticks = [10, 25, 40].filter((v) => v < max);
  return (
    <svg width="100%" height={height} viewBox={`0 0 ${w} ${height}`} preserveAspectRatio="none" role="img" aria-label={label}>
      {ticks.map((v) => (
        <g key={v}>
          <line x1={left} x2={w} y1={y(v)} y2={y(v)} stroke="#222226" strokeDasharray="2 4" />
          <text x={0} y={y(v) + 4} fontSize={11} fill="#8B8B92" fontFamily="JetBrains Mono Variable, monospace">
            {v}
          </text>
        </g>
      ))}
      {refLine && <line x1={left} x2={w} y1={y(refLine)} y2={y(refLine)} stroke="#C8F25A" strokeOpacity={0.6} strokeDasharray="4 4" />}
      <path d={line} fill="none" stroke="#5B8CFF" strokeWidth={1.2} />
    </svg>
  );
}
