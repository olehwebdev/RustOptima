import { useApp } from "@/store/app";
import { cn } from "@/lib/cn";

export function Toast() {
  const toast = useApp((s) => s.toast);
  if (!toast) return null;
  return (
    <div
      role="status"
      className={cn(
        "fixed bottom-5 right-5 z-50 max-w-sm rounded-lg border px-4 py-3 text-[13px] shadow-2xl",
        toast.tone === "ok" ? "border-line-strong bg-raised text-fg" : "border-[#3a1e21] bg-bad-soft text-bad",
      )}
    >
      {toast.text}
    </div>
  );
}
