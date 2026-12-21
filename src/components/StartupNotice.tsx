import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { X } from "lucide-react";

import { api } from "@/lib/api";

/** Tells the player what the app repaired, or couldn't, when it started. */
export function StartupNotice() {
  const { t } = useTranslation();
  const [open, setOpen] = useState(true);
  const { data } = useQuery({ queryKey: ["startupNotice"], queryFn: api.startupNotice, staleTime: Infinity });
  if (!open || !data) return null;
  const { undone, failed } = data.interrupted;
  const lines = [
    data.damagedHistory && t("startup.damaged", { path: data.damagedHistory }),
    failed.length > 0 ? t("startup.failed") : undone.length > 0 && t("startup.undone"),
  ].filter(Boolean);
  if (lines.length === 0) return null;
  return (
    <div role="status" className="flex items-start gap-3 border-b border-line bg-warn-soft px-6 py-2 text-[13px] text-warn">
      <div className="grow">
        {lines.map((l, i) => (
          <div key={i}>{l}</div>
        ))}
      </div>
      <button aria-label={t("startup.dismiss")} onClick={() => setOpen(false)} className="cursor-pointer">
        <X size={15} />
      </button>
    </div>
  );
}
