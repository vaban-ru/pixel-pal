import type { AppLanguage, SysMetricsPayload, SysMonitorMetrics } from "./types";

export const DEFAULT_SYS_MONITOR_METRICS: SysMonitorMetrics = {
  cpu: true,
  ram: true,
  gpu: true,
  vram: false,
  diskIo: false,
  diskSpace: false,
  net: true,
  battery: false,
  uptime: false,
};

export function normalizeSysMonitorMetrics(
  metrics?: Partial<SysMonitorMetrics> | null
): SysMonitorMetrics {
  return {
    cpu: metrics?.cpu ?? DEFAULT_SYS_MONITOR_METRICS.cpu,
    ram: metrics?.ram ?? DEFAULT_SYS_MONITOR_METRICS.ram,
    gpu: metrics?.gpu ?? DEFAULT_SYS_MONITOR_METRICS.gpu,
    vram: metrics?.vram ?? DEFAULT_SYS_MONITOR_METRICS.vram,
    diskIo: metrics?.diskIo ?? DEFAULT_SYS_MONITOR_METRICS.diskIo,
    diskSpace: metrics?.diskSpace ?? DEFAULT_SYS_MONITOR_METRICS.diskSpace,
    net: metrics?.net ?? DEFAULT_SYS_MONITOR_METRICS.net,
    battery: metrics?.battery ?? DEFAULT_SYS_MONITOR_METRICS.battery,
    uptime: metrics?.uptime ?? DEFAULT_SYS_MONITOR_METRICS.uptime,
  };
}

export function hasAnyEnabledMetric(metrics: SysMonitorMetrics): boolean {
  return (
    metrics.cpu ||
    metrics.ram ||
    metrics.gpu ||
    metrics.vram ||
    metrics.diskIo ||
    metrics.diskSpace ||
    metrics.net ||
    metrics.battery ||
    metrics.uptime
  );
}

type LevelClass = "ok" | "warn" | "crit" | "good";

function loadLevel(pct: number): LevelClass {
  if (pct >= 90) return "crit";
  if (pct >= 70) return "warn";
  return "ok";
}

function batteryLevel(pct: number): LevelClass {
  if (pct <= 15) return "crit";
  if (pct <= 30) return "warn";
  return "good";
}

function formatGb(gb: number): string {
  if (gb >= 1000) return `${(gb / 1024).toFixed(1)}T`;
  if (gb >= 100) return `${Math.round(gb)}G`;
  return `${gb.toFixed(1)}G`;
}

function formatGbCompact(gb: number): string {
  if (gb >= 100) return `${Math.round(gb)}`;
  if (gb >= 10) return `${gb.toFixed(1)}`;
  return `${gb.toFixed(1)}`;
}

function formatNetSpeed(kbs: number): string {
  if (kbs >= 1024 * 100) return `${Math.round(kbs / 1024)}M`;
  if (kbs >= 1024) return `${(kbs / 1024).toFixed(1)}M`;
  if (kbs >= 10) return `${Math.round(kbs)}K`;
  if (kbs >= 0.5) return `${kbs.toFixed(0)}K`;
  return "0K";
}

function formatDiskRate(mbs: number): string {
  if (mbs >= 100) return `${Math.round(mbs)}M`;
  if (mbs >= 1) return `${mbs.toFixed(1)}M`;
  if (mbs >= 0.05) return `${Math.round(mbs * 1024)}K`;
  return "0M";
}

function formatUptime(sec: number, lang: AppLanguage): string {
  const totalMin = Math.floor(sec / 60);
  const days = Math.floor(totalMin / (60 * 24));
  const hours = Math.floor((totalMin % (60 * 24)) / 60);
  const mins = totalMin % 60;
  if (lang === "en") {
    if (days > 0) return `${days}d ${hours}h`;
    if (hours > 0) return `${hours}h ${mins}m`;
    return `${mins}m`;
  }
  if (days > 0) return `${days}д ${hours}ч`;
  if (hours > 0) return `${hours}ч ${mins}м`;
  return `${mins}м`;
}

const SEGMENTS = 8;

function makeBarRow(label: string, pct: number | null, valueText: string, level: LevelClass): HTMLDivElement {
  const row = document.createElement("div");
  row.className = `sm-row sm-row--${level}`;

  const lbl = document.createElement("span");
  lbl.className = "sm-label";
  lbl.textContent = label;

  const bar = document.createElement("div");
  bar.className = "sm-bar";
  const filled = pct === null ? 0 : Math.round((Math.max(0, Math.min(100, pct)) / 100) * SEGMENTS);
  for (let i = 0; i < SEGMENTS; i++) {
    const seg = document.createElement("span");
    seg.className = i < filled ? "sm-seg sm-seg--on" : "sm-seg";
    bar.appendChild(seg);
  }

  const val = document.createElement("span");
  val.className = "sm-val";
  val.textContent = valueText;

  row.append(lbl, bar, val);
  return row;
}

function makeTextRow(label: string, valueText: string, level: LevelClass = "ok"): HTMLDivElement {
  const row = document.createElement("div");
  row.className = `sm-row sm-row--text sm-row--${level}`;

  const lbl = document.createElement("span");
  lbl.className = "sm-label";
  lbl.textContent = label;

  const val = document.createElement("span");
  val.className = "sm-val sm-val--wide";
  val.textContent = valueText;

  row.append(lbl, val);
  return row;
}

/**
 * Renders the pixel-art system monitor HUD rows into `container`.
 * Returns the number of rendered rows.
 */
export function renderSysMonitorRows(
  container: HTMLElement,
  data: SysMetricsPayload | null,
  rawMetrics: SysMonitorMetrics,
  lang: AppLanguage,
  opts?: { showBatteryHintWhenAbsent?: boolean; noBatteryLabel?: string }
): number {
  const m = normalizeSysMonitorMetrics(rawMetrics);
  container.innerHTML = "";
  let count = 0;

  if (!data) {
    const loading = document.createElement("div");
    loading.className = "sm-empty";
    loading.textContent = lang === "en" ? "Reading sensors..." : "Сбор данных...";
    container.appendChild(loading);
    return 1;
  }

  if (m.cpu) {
    const pct = Math.round(data.cpuPct);
    container.appendChild(makeBarRow("CPU", data.cpuPct, `${pct}%`, loadLevel(data.cpuPct)));
    count++;
  }

  if (m.ram) {
    const valText =
      data.ramTotalGb > 0
        ? `${formatGbCompact(data.ramUsedGb)}/${Math.round(data.ramTotalGb)}G`
        : `${Math.round(data.ramPct)}%`;
    container.appendChild(makeBarRow("RAM", data.ramPct, valText, loadLevel(data.ramPct)));
    count++;
  }

  if (m.gpu) {
    if (data.gpuPct !== null) {
      container.appendChild(
        makeBarRow("GPU", data.gpuPct, `${Math.round(data.gpuPct)}%`, loadLevel(data.gpuPct))
      );
    } else {
      container.appendChild(makeBarRow("GPU", null, "—", "ok"));
    }
    count++;
  }

  if (m.vram) {
    if (data.vramUsedGb !== null && data.vramTotalGb !== null && data.vramTotalGb > 0) {
      const pct = data.vramPct ?? (data.vramUsedGb / data.vramTotalGb) * 100;
      const valText = `${formatGbCompact(data.vramUsedGb)}/${Math.round(data.vramTotalGb)}G`;
      container.appendChild(makeBarRow("VRM", pct, valText, loadLevel(pct)));
    } else if (data.vramUsedGb !== null) {
      container.appendChild(makeTextRow("VRM", formatGb(data.vramUsedGb)));
    } else {
      container.appendChild(makeBarRow("VRM", null, "—", "ok"));
    }
    count++;
  }

  if (m.diskSpace) {
    const label = data.diskLetter || "C:";
    if (data.diskUsedPct !== null && data.diskFreeGb !== null) {
      const valText = `${Math.round(data.diskUsedPct)}% · ${formatGb(data.diskFreeGb)}`;
      container.appendChild(
        makeBarRow(label, data.diskUsedPct, valText, loadLevel(data.diskUsedPct))
      );
    } else {
      container.appendChild(makeBarRow(label, null, "—", "ok"));
    }
    count++;
  }

  if (m.diskIo) {
    const text = `R ${formatDiskRate(data.diskReadMbs)} · W ${formatDiskRate(data.diskWriteMbs)}`;
    container.appendChild(makeTextRow("IO", text));
    count++;
  }

  if (m.net) {
    const text = `↓${formatNetSpeed(data.netDownKbs)} ↑${formatNetSpeed(data.netUpKbs)}`;
    container.appendChild(makeTextRow("NET", text));
    count++;
  }

  if (m.battery) {
    if (data.batteryPct !== null) {
      const text = `${data.batteryPct}%${data.batteryCharging ? "⚡" : ""}`;
      container.appendChild(
        makeBarRow("BAT", data.batteryPct, text, batteryLevel(data.batteryPct))
      );
      count++;
    } else if (opts?.showBatteryHintWhenAbsent) {
      container.appendChild(makeTextRow("BAT", opts.noBatteryLabel ?? "—"));
      count++;
    }
  }

  if (m.uptime) {
    container.appendChild(makeTextRow("UP", formatUptime(data.uptimeSec, lang)));
    count++;
  }

  return count;
}
