import { invoke } from "@tauri-apps/api/core";
import { validateSkinJson } from "../skinEngine";
import type { CustomSkinEntry, SkinJson, SkinRecord } from "../types";

const BUILTIN_LOADERS: Array<{ id: string; load: () => Promise<{ default: unknown }> }> = [
  { id: "clawd", load: () => import("./clawd.json") },
  { id: "robo-cube", load: () => import("./robo-cube.json") },
  { id: "cyber-octopus", load: () => import("./cyber-octopus.json") },
  { id: "friendly-ghost", load: () => import("./friendly-ghost.json") },
  { id: "clippy", load: () => import("./clippy.json") },
];

async function loadBuiltinById(id: string): Promise<SkinJson | null> {
  const entry = BUILTIN_LOADERS.find((b) => b.id === id);
  if (!entry) return null;
  const mod = await entry.load();
  return mod.default as SkinJson;
}

/** Loads only the single active skin (keeps companion renderer RAM tiny). */
export async function loadSkinById(id: string): Promise<SkinJson> {
  const builtin = await loadBuiltinById(id);
  if (builtin) return builtin;

  const customEntries = await invoke<CustomSkinEntry[]>("list_custom_skins").catch(() => []);
  const match = customEntries.find((e) => e.id === id);
  if (match) {
    const res = validateSkinJson(match.raw_json);
    if (res.valid && res.skin) return res.skin;
  }

  return (await loadBuiltinById("clawd"))!;
}

/** Loads all built-in and custom skins (used by Settings skin gallery). */
export async function loadAllSkins(): Promise<SkinRecord[]> {
  const builtins: SkinRecord[] = await Promise.all(
    BUILTIN_LOADERS.map(async (b) => {
      const mod = await b.load();
      const skin = mod.default as SkinJson;
      return {
        id: skin.id,
        name: skin.name,
        author: skin.author,
        builtin: true,
        skin,
      };
    })
  );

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
  return [...builtins, ...customSkins];
}
