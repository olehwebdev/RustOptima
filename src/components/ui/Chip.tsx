import type { HTMLAttributes } from "react";
import { cn } from "@/lib/cn";

type Tone = "neutral" | "outline" | "good" | "bad" | "warn" | "lime";

const tones: Record<Tone, string> = {
  neutral: "bg-[#1c1c20] text-fg-muted",
  outline: "border border-line-strong text-[#b5b5bc]",
  good: "bg-good-soft text-good",
  bad: "bg-bad-soft text-bad",
  warn: "bg-warn-soft text-warn",
  lime: "bg-lime-soft text-lime font-bold text-[10px]",
};

/** Small mono label used for sources, deltas and plan badges. */
export function Chip({ tone = "neutral", className, ...props }: HTMLAttributes<HTMLSpanElement> & { tone?: Tone }) {
  return (
    <span
      className={cn("tabular inline-flex items-center whitespace-nowrap rounded-[5px] px-1.5 py-0.5 text-[11px] leading-4", tones[tone], className)}
      {...props}
    />
  );
}

export function ProBadge() {
  return <Chip tone="lime">PRO</Chip>;
}
