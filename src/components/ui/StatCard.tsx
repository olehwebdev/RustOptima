import type { ReactNode } from "react";
import { Card } from "./Card";

export function StatCard({ label, value, unit, footer }: { label: string; value: ReactNode; unit?: string; footer?: ReactNode }) {
  return (
    <Card className="px-4 py-3.5">
      <div className="text-[13px] text-fg-muted">{label}</div>
      <div className="mt-2 flex items-baseline gap-1.5">
        <span className="tabular text-[28px] font-medium tracking-tight">{value}</span>
        {unit && <span className="text-[13px] text-fg-muted">{unit}</span>}
      </div>
      {footer && <div className="mt-2.5 flex items-center justify-between">{footer}</div>}
    </Card>
  );
}
