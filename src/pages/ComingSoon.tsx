import { useTranslation } from "react-i18next";
import { Card } from "@/components/ui/Card";
import { PageTitle } from "@/components/ui/PageTitle";

export function ComingSoon({ title, phase }: { title: string; phase: string }) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col gap-3.5">
      <PageTitle title={title} />
      <Card className="py-10 text-center">
        <div className="text-sm font-semibold">{t("common.comingSoon")}</div>
        <p className="mx-auto mb-0 mt-1 max-w-md text-[13px] text-fg-muted">{t("common.comingSoonBody", { phase })}</p>
      </Card>
    </div>
  );
}
