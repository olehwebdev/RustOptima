import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Undo2 } from "lucide-react";

import { api } from "@/lib/api";
import { formatTime } from "@/lib/format";
import { changeName, displayValue, SOURCE_BY_TARGET } from "@/lib/values";
import { useApp } from "@/store/app";
import { Button } from "@/components/ui/Button";
import { Card } from "@/components/ui/Card";
import { PageTitle } from "@/components/ui/PageTitle";

export function History() {
  const { t, i18n } = useTranslation();
  const qc = useQueryClient();
  const notify = useApp((s) => s.notify);
  const history = useQuery({ queryKey: ["history"], queryFn: api.listHistory });
  const onError = (e: unknown) => notify(t("errors.generic", { message: String(e) }), "error");
  const onSettled = () => {
    void qc.invalidateQueries({ queryKey: ["history"] });
    void qc.invalidateQueries({ queryKey: ["graphicsValues"] });
  };
  const undo = useMutation({ mutationFn: api.undoChange, onError, onSettled });
  const undoAll = useMutation({
    mutationFn: api.undoAll,
    onSuccess: ({ undone, failed }) =>
      failed.length === 0
        ? notify(t("history.allUndone"))
        : notify(t("history.someFailed", { undone: undone.length, failed: failed.length, message: failed[0].error }), "error"),
    onError,
    onSettled,
  });
  const rows = history.data ?? [];
  const anyActive = rows.some((c) => c.status === "active");

  return (
    <div className="flex flex-col gap-3.5">
      <PageTitle
        title={t("history.title")}
        subtitle={t("history.subtitle")}
        actions={
          <Button variant="danger" disabled={!anyActive || undoAll.isPending} onClick={() => undoAll.mutate()}>
            <Undo2 size={14} />
            {t("history.undoAll")}
          </Button>
        }
      />
      <Card className="p-0">
        <div className="grid grid-cols-[minmax(0,1fr)_minmax(0,1fr)_120px_120px_80px_90px] gap-3 border-b border-line px-[18px] py-2.5 text-xs text-fg-muted">
          <span>{t("tweaks.tweak")}</span>
          <span>{t("history.target")}</span>
          <span>{t("history.before")}</span>
          <span>{t("history.after")}</span>
          <span>{t("history.when")}</span>
          <span />
        </div>
        {rows.length === 0 && <div className="px-[18px] py-6 text-center text-[13px] text-fg-muted">{t("history.empty")}</div>}
        {rows.map((c) => (
          <div key={c.id} className="grid grid-cols-[minmax(0,1fr)_minmax(0,1fr)_120px_120px_80px_90px] items-center gap-3 border-b border-line px-[18px] py-2.5 text-sm last:border-b-0">
            <span className="truncate">{changeName(c.tweakId, t)}</span>
            <span className="truncate text-xs text-fg-muted" title={c.target}>
              {t(`tweaks.filter.${SOURCE_BY_TARGET[c.targetKind]}`)} · <span className="tabular">{c.key}</span>
            </span>
            <span className="tabular truncate text-xs text-fg-muted">{displayValue(c.key, c.before, t)}</span>
            <span className="tabular truncate text-xs">{displayValue(c.key, c.after, t)}</span>
            <span className="tabular text-xs text-fg-muted">{formatTime(c.appliedAt, i18n.language)}</span>
            {c.status === "active" ? (
              <button className="cursor-pointer text-right text-[13px] text-lime hover:underline" onClick={() => undo.mutate(c.id)}>
                {t("common.undo")}
              </button>
            ) : (
              <span className="text-right text-[13px] text-fg-muted">{t("common.undone")}</span>
            )}
          </div>
        ))}
      </Card>
    </div>
  );
}
