import { cn } from "@/lib/cn";

interface Props<T extends string> {
  label: string;
  value: T;
  options: { value: T; label: string }[];
  onChange: (v: T) => void;
  mono?: boolean;
}

export function Segmented<T extends string>({ label, value, options, onChange, mono }: Props<T>) {
  return (
    <div role="group" aria-label={label} className="flex gap-0.5 rounded-lg border border-line-strong p-0.5">
      {options.map((o) => (
        <button
          key={o.value}
          aria-pressed={o.value === value}
          onClick={() => onChange(o.value)}
          className={cn(
            "h-7 cursor-pointer rounded-md px-2.5 text-[13px] font-medium transition-colors",
            mono && "tabular h-6 px-2 text-[11px]",
            o.value === value ? "bg-segment text-fg" : "text-fg-muted hover:text-fg",
          )}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}
