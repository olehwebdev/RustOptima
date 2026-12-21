import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { Check, X } from "lucide-react";

import { useApp } from "@/store/app";
import { Button } from "@/components/ui/Button";

export function UpgradeDialog() {
  const { t } = useTranslation();
  const { upgradeOpen, setUpgradeOpen } = useApp();
  const ref = useRef<HTMLDialogElement>(null);

  useEffect(() => {
    const d = ref.current;
    if (!d) return;
    if (upgradeOpen && !d.open) d.showModal();
    if (!upgradeOpen && d.open) d.close();
  }, [upgradeOpen]);

  const free = t("upgrade.freeFeatures", { returnObjects: true }) as string[];
  const pro = t("upgrade.proFeatures", { returnObjects: true }) as string[];

  return (
    <dialog
      ref={ref}
      onClose={() => setUpgradeOpen(false)}
      className="m-auto w-[640px] max-w-[calc(100vw-48px)] rounded-2xl border border-line-strong bg-sidebar p-0 text-fg backdrop:bg-black/70"
    >
      <div className="flex items-start justify-between border-b border-line px-6 py-5">
        <div>
          <h2 className="m-0 text-lg font-semibold">{t("upgrade.title")}</h2>
          <p className="mb-0 mt-1 text-[13px] text-fg-muted">{t("upgrade.subtitle")}</p>
        </div>
        <button aria-label={t("upgrade.close")} onClick={() => setUpgradeOpen(false)} className="cursor-pointer text-fg-muted hover:text-fg">
          <X size={18} />
        </button>
      </div>
      <div className="grid grid-cols-2 gap-3 p-6">
        <Plan name={t("upgrade.free")} price="$0" features={free} />
        <Plan name={t("upgrade.pro")} price={t("upgrade.price")} per={t("upgrade.perMonth")} features={pro} highlight />
      </div>
      <div className="flex items-center justify-between border-t border-line px-6 py-4">
        <span className="text-xs text-fg-muted">{t("upgrade.terms")}</span>
        <div className="flex gap-2">
          <Button variant="ghost" onClick={() => setUpgradeOpen(false)}>
            {t("upgrade.notNow")}
          </Button>
          {/* Checkout is not wired yet: billing provider is still to be chosen. */}
          <Button variant="primary" disabled>
            {t("upgrade.getPro")}
          </Button>
        </div>
      </div>
    </dialog>
  );
}

function Plan({ name, price, per, features, highlight }: { name: string; price: string; per?: string; features: string[]; highlight?: boolean }) {
  return (
    <div className={`rounded-xl border p-4 ${highlight ? "border-lime/40 bg-lime-soft/40" : "border-line bg-card"}`}>
      <div className={`text-sm font-semibold ${highlight ? "text-lime" : ""}`}>{name}</div>
      <div className="mt-2 flex items-baseline gap-1.5">
        <span className="tabular text-2xl font-medium">{price}</span>
        {per && <span className="text-xs text-fg-muted">{per}</span>}
      </div>
      <ul className="m-0 mt-3 flex list-none flex-col gap-2 p-0">
        {features.map((f) => (
          <li key={f} className="flex items-start gap-2 text-[13px]">
            <Check size={14} className={`mt-0.5 shrink-0 ${highlight ? "text-lime" : "text-fg-muted"}`} />
            {f}
          </li>
        ))}
      </ul>
    </div>
  );
}
