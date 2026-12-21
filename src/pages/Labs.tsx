import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { TriangleAlert } from "lucide-react";

import { api, type Settings } from "@/lib/api";
import { Button } from "@/components/ui/Button";
import { Card } from "@/components/ui/Card";
import { ProBadge } from "@/components/ui/Chip";
import { PageTitle } from "@/components/ui/PageTitle";
import { Switch } from "@/components/ui/Switch";

type LabKey = keyof Settings["labs"];

export function Labs() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const settings = useQuery({ queryKey: ["settings"], queryFn: api.getSettings });
  const save = useMutation({
    mutationFn: api.saveSettings,
    onSuccess: (s) => qc.setQueryData(["settings"], s),
  });
  // A tool only turns on after the ban-risk warning is confirmed.
  const [confirming, setConfirming] = useState<LabKey | null>(null);

  const set = (key: LabKey, on: boolean) => {
    if (!settings.data) return;
    save.mutate({ ...settings.data, labs: { ...settings.data.labs, [key]: on } });
  };
  const onToggle = (key: LabKey, on: boolean) => (on ? setConfirming(key) : set(key, false));

  const tools: { key: LabKey; name: string; body: string }[] = [
    { key: "tattooPainter", name: t("labs.tattoo"), body: t("labs.tattooBody") },
    { key: "streamDrops", name: t("labs.drops"), body: t("labs.dropsBody") },
  ];

  return (
    <div className="flex max-w-3xl flex-col gap-3.5">
      <PageTitle title={t("labs.title")} badge={<ProBadge />} subtitle={t("labs.subtitle")} />
      <div className="flex gap-3 rounded-xl border border-[#3a2e14] bg-warn-soft p-4">
        <TriangleAlert size={18} className="mt-0.5 shrink-0 text-warn" />
        <div>
          <div className="text-sm font-semibold text-warn">{t("labs.warningTitle")}</div>
          <p className="mb-0 mt-1 text-[13px] text-fg-soft">{t("labs.warningBody")}</p>
        </div>
      </div>
      {tools.map((tool) => (
        <Card key={tool.key} className="flex flex-col gap-3">
          <div className="flex items-center gap-4">
            <div className="grow">
              <div className="text-sm font-semibold">{tool.name}</div>
              <div className="text-[13px] text-fg-muted">{tool.body}</div>
            </div>
            <Switch
              label={tool.name}
              checked={!!settings.data?.labs[tool.key]}
              onChange={(on) => onToggle(tool.key, on)}
            />
          </div>
          {confirming === tool.key && (
            <div className="flex items-center gap-2 border-t border-line pt-3">
              <TriangleAlert size={15} className="shrink-0 text-warn" />
              <span className="grow text-[13px] text-fg-soft">{t("labs.warningBody")}</span>
              <Button variant="ghost" onClick={() => setConfirming(null)}>
                {t("labs.cancel")}
              </Button>
              <Button
                variant="danger"
                onClick={() => {
                  set(tool.key, true);
                  setConfirming(null);
                }}
              >
                {t("labs.confirm")}
              </Button>
            </div>
          )}
        </Card>
      ))}
    </div>
  );
}
