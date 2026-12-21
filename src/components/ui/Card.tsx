import type { HTMLAttributes, ReactNode } from "react";
import { cn } from "@/lib/cn";

export function Card({ className, ...props }: HTMLAttributes<HTMLDivElement>) {
  return <div className={cn("rounded-xl border border-line bg-card px-[18px] py-4", className)} {...props} />;
}

export function CardHeader({ title, note, aside }: { title: ReactNode; note?: ReactNode; aside?: ReactNode }) {
  return (
    <div className="mb-2 flex items-start justify-between gap-4">
      <div>
        <h2 className="m-0 text-sm font-semibold">{title}</h2>
        {note && <div className="text-xs text-fg-muted">{note}</div>}
      </div>
      {aside}
    </div>
  );
}
