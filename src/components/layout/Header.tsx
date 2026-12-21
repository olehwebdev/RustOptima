import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { Bell } from "lucide-react";

import { api } from "@/lib/api";
import { LANGUAGES, type Language } from "@/i18n";
import { Segmented } from "@/components/ui/Segmented";

function GameStatusPill() {
  const { t } = useTranslation();
  const { data } = useQuery({ queryKey: ["gameStatus"], queryFn: api.gameStatus, refetchInterval: 5000 });
  const [color, label] = !data
    ? ["#8B8B92", t("header.checking")]
    : data.running
      ? ["#F5B54A", t("header.gameRunning")]
      : data.installDir
        ? ["#3DD68C", t("header.gameClosed")]
        : ["#FF6B6B", t("header.gameNotFound")];
  return (
    <span className="flex h-[30px] items-center gap-2 rounded-lg border border-line-strong px-3 text-[13px] text-fg-soft" title={data?.installDir ?? undefined}>
      <span className="size-[7px] rounded-full" style={{ background: color }} />
      {label}
    </span>
  );
}

export function Header({ crumbs }: { crumbs: string[] }) {
  const { t, i18n } = useTranslation();
  return (
    <header className="flex h-[52px] shrink-0 items-center justify-between border-b border-line px-6">
      <div className="flex items-center gap-2 text-sm">
        <span className="text-fg-muted">{t("app.name")}</span>
        {crumbs.map((c, i) => (
          <span key={i} className="flex items-center gap-2">
            <span className="text-fg-faint">/</span>
            <span className={i === crumbs.length - 1 ? "font-medium" : "text-fg-muted"}>{c}</span>
          </span>
        ))}
      </div>
      <div className="flex items-center gap-2">
        <GameStatusPill />
        <Segmented<Language>
          mono
          label={t("header.language")}
          value={(LANGUAGES as readonly string[]).includes(i18n.language) ? (i18n.language as Language) : "en"}
          options={LANGUAGES.map((l) => ({ value: l, label: l.toUpperCase() }))}
          onChange={(l) => void i18n.changeLanguage(l)}
        />
        <button
          aria-label={t("header.notifications")}
          className="flex size-[30px] cursor-pointer items-center justify-center rounded-lg border border-line-strong text-fg-muted hover:text-fg"
        >
          <Bell size={15} strokeWidth={1.8} />
        </button>
      </div>
    </header>
  );
}
