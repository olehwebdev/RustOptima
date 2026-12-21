import type { ButtonHTMLAttributes } from "react";
import { cn } from "@/lib/cn";

type Variant = "primary" | "secondary" | "ghost" | "danger";

const variants: Record<Variant, string> = {
  primary: "bg-white text-app font-semibold hover:bg-[#e6e6e8]",
  secondary: "border border-line-strong bg-transparent text-fg hover:bg-raised",
  ghost: "bg-transparent text-fg-muted hover:bg-raised hover:text-fg",
  danger: "border border-[#3a1e21] bg-bad-soft text-bad hover:bg-[#341a1d]",
};

export function Button({ variant = "secondary", className, ...props }: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant }) {
  return (
    <button
      className={cn(
        "inline-flex h-[34px] cursor-pointer items-center justify-center gap-2 rounded-lg px-3.5 text-[13px] font-medium transition-colors disabled:cursor-not-allowed disabled:opacity-50",
        variants[variant],
        className,
      )}
      {...props}
    />
  );
}
