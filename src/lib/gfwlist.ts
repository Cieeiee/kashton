export interface GfwSettings {
  enabled: boolean;
  url: string;
  group: string;
  intervalHours: number;
}

export interface GfwStatus {
  settings: GfwSettings;
  updatedAt: number;
  effectiveGroup: string;
  count: number;
  exceptions: number;
  skipped: number;
  legacy: boolean;
  error: string | null;
  updating: boolean;
}

export function initialGfwList(): GfwStatus {
  return {
    settings: {
      enabled: false,
      url: "https://raw.githubusercontent.com/gfwlist/gfwlist/master/gfwlist.txt",
      group: "",
      intervalHours: 6,
    },
    updatedAt: 0, effectiveGroup: "", count: 0, exceptions: 0, skipped: 0,
    legacy: false, error: null, updating: false,
  };
}

export function policyNames(groups: { name: string }[], automatic: boolean) {
  const names = groups.length ? groups.map(group => group.name) : ["PROXY"];
  if (automatic && !names.includes("AUTO")) names.push("AUTO");
  return names;
}
