import type { ReactNode } from "react";

export function PageTitle({ title, subtitle, badge, actions }: { title: string; subtitle?: ReactNode; badge?: ReactNode; actions?: ReactNode }) {
  return (
    <div className="flex items-end justify-between gap-6">
      <div>
        <h1 className="m-0 flex items-center gap-2.5 text-[22px] font-semibold tracking-tight">
          {title}
          {badge}
        </h1>
        {subtitle && <div className="mt-1 text-sm text-fg-muted">{subtitle}</div>}
      </div>
      {actions && <div className="flex shrink-0 items-center gap-2">{actions}</div>}
    </div>
  );
}
