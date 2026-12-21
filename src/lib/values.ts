import type { TFunction } from "i18next";

const POWER_SCHEMES: Record<string, string> = {
  "381b4222-f694-41f0-9685-ff5bb260df2e": "balanced",
  "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c": "highPerformance",
  "a1841308-3541-4fab-bc81-f71556f20b4a": "powerSaver",
  "e9a42b02-d5df-448d-aa00-03f14749eb61": "ultimate",
};

/** Turns a raw stored value (GUID, registry value, flag) into words. */
export function displayValue(key: string, value: string | null, t: TFunction): string {
  switch (key) {
    case "powerPlan":
      return value ? (POWER_SCHEMES[value] ? t(`tweaks.values.${POWER_SCHEMES[value]}`) : value) : t("tweaks.notSet");
    case "gameMode":
      return value === null ? t("tweaks.values.default") : value === "0" ? t("tweaks.values.off") : t("tweaks.values.on");
    case "fullscreenOptimizations":
      return value === null ? t("tweaks.values.default") : t("tweaks.values.disabled");
    default:
      if (value === null) return t("tweaks.notSet");
      // A launch option flag with no value is just "on".
      return value === "" && key.startsWith("-") ? t("tweaks.values.flagOn") : value;
  }
}

/** Display name of whatever made a change: a tweak or a graphics setting. */
export function changeName(sourceId: string, t: TFunction): string {
  return sourceId.startsWith(GRAPHICS_PREFIX) ? t(`graphics.items.${sourceId.slice(GRAPHICS_PREFIX.length)}.name`) : t(`tweaks.items.${sourceId}.name`);
}

/** Mirrors `graphics::HISTORY_PREFIX`. */
export const GRAPHICS_PREFIX = "graphics:";

export const SOURCE_BY_TARGET = {
  gameConfig: "gameConfig",
  launchOptions: "launchOption",
  windows: "windows",
} as const;
