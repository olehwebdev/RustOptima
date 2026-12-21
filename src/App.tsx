import { useTranslation } from "react-i18next";

import { inDesktopApp } from "@/lib/api";
import { useApp, type Page } from "@/store/app";
import { Header } from "@/components/layout/Header";
import { Sidebar } from "@/components/layout/Sidebar";
import { StartupNotice } from "@/components/StartupNotice";
import { Toast } from "@/components/Toast";
import { UpgradeDialog } from "@/components/UpgradeDialog";
import { Benchmark } from "@/pages/Benchmark";
import { ComingSoon } from "@/pages/ComingSoon";
import { Graphics } from "@/pages/Graphics";
import { History } from "@/pages/History";
import { Labs } from "@/pages/Labs";
import { Optimize } from "@/pages/Optimize";
import { System } from "@/pages/System";
import { Overview } from "@/pages/Overview";
import { Tweaks } from "@/pages/Tweaks";

// Which sidebar group each page sits under, for the breadcrumbs.
const GROUP: Partial<Record<Page, "tune" | "tools">> = {
  tweaks: "tune",
  graphics: "tune",
  system: "tune",
  launch: "tune",
  binds: "tools",
  server: "tools",
  labs: "tools",
  history: "tools",
};

function PageView({ page }: { page: Page }) {
  const { t } = useTranslation();
  switch (page) {
    case "overview":
      return <Overview />;
    case "benchmark":
      return <Benchmark />;
    case "optimize":
      return <Optimize />;
    case "tweaks":
      return <Tweaks />;
    case "history":
      return <History />;
    case "labs":
      return <Labs />;
    case "system":
      return <System />;
    case "graphics":
      return <Graphics />;
    case "launch":
      return <ComingSoon title={t(`nav.${page}`)} phase="MVP" />;
    case "binds":
      return <ComingSoon title={t("nav.binds")} phase="v1" />;
    case "server":
      return <ComingSoon title={t("nav.server")} phase="v2" />;
  }
}

export function App() {
  const { t } = useTranslation();
  const page = useApp((s) => s.page);
  const group = GROUP[page];
  const crumbs = group ? [t(`nav.${group}`), t(`nav.${page}`)] : [t(`nav.${page}`)];

  return (
    <div className="flex h-full overflow-hidden bg-app text-fg">
      <Sidebar />
      <main className="flex min-w-0 grow flex-col bg-canvas">
        <Header crumbs={crumbs} />
        {!inDesktopApp && (
          <div className="border-b border-line bg-input px-6 py-1.5 text-xs text-fg-muted">{t("errors.browserPreview")}</div>
        )}
        <StartupNotice />
        <div className="min-h-0 grow overflow-y-auto px-6 py-[22px]">
          <PageView page={page} />
        </div>
      </main>
      <UpgradeDialog />
      <Toast />
    </div>
  );
}
