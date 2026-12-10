import { invoke } from "@tauri-apps/api/core";
import clawdJson from "./clawd.json";
import roboCubeJson from "./robo-cube.json";
import cyberOctopusJson from "./cyber-octopus.json";
import friendlyGhostJson from "./friendly-ghost.json";
import clippyJson from "./clippy.json";
import { validateSkinJson } from "../skinEngine";
import type { CustomSkinEntry, SkinJson, SkinRecord } from "../types";

export const BUILTIN_SKINS: SkinRecord[] = [
  {
    id: (clawdJson as unknown as SkinJson).id,
    name: (clawdJson as unknown as SkinJson).name,
    author: (clawdJson as unknown as SkinJson).author,
    builtin: true,
    skin: clawdJson as unknown as SkinJson,
  },
  {
    id: (roboCubeJson as unknown as SkinJson).id,
    name: (roboCubeJson as unknown as SkinJson).name,
    author: (roboCubeJson as unknown as SkinJson).author,
    builtin: true,
    skin: roboCubeJson as unknown as SkinJson,
  },
  {
    id: (cyberOctopusJson as unknown as SkinJson).id,
    name: (cyberOctopusJson as unknown as SkinJson).name,
    author: (cyberOctopusJson as unknown as SkinJson).author,
    builtin: true,
    skin: cyberOctopusJson as unknown as SkinJson,
  },
  {
    id: (friendlyGhostJson as unknown as SkinJson).id,
    name: (friendlyGhostJson as unknown as SkinJson).name,
    author: (friendlyGhostJson as unknown as SkinJson).author,
    builtin: true,
    skin: friendlyGhostJson as unknown as SkinJson,
  },
  {
    id: (clippyJson as unknown as SkinJson).id,
    name: (clippyJson as unknown as SkinJson).name,
    author: (clippyJson as unknown as SkinJson).author,
    builtin: true,
    skin: clippyJson as unknown as SkinJson,
  },
];

export async function loadAllSkins(): Promise<SkinRecord[]> {
  const customEntries = await invoke<CustomSkinEntry[]>("list_custom_skins").catch(() => []);
  const customSkins: SkinRecord[] = [];
  for (const entry of customEntries) {
    const res = validateSkinJson(entry.raw_json);
    if (res.valid && res.skin) {
      customSkins.push({
        id: entry.id,
        name: res.skin.name,
        author: res.skin.author ?? "Пользовательский",
        builtin: false,
        skin: res.skin,
      });
    }
  }
  return [...BUILTIN_SKINS, ...customSkins];
}
