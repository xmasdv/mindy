// List view preferences: density and reading pane position. UI only, never mail data.
export type Density = "comfortable" | "compact";
export type PanePosition = "right" | "bottom" | "hidden";

const KEY = "mindy.ui.view";

export function parseDensity(value: unknown): Density {
  return value === "compact" ? "compact" : "comfortable";
}

export function parsePane(value: unknown): PanePosition {
  return value === "bottom" || value === "hidden" ? value : "right";
}

function load(): { density: Density; pane: PanePosition } {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? "null") as { density?: unknown; pane?: unknown } | null;
    return { density: parseDensity(saved?.density), pane: parsePane(saved?.pane) };
  } catch {
    return { density: "comfortable", pane: "right" };
  }
}

class ViewStore {
  density = $state<Density>("comfortable");
  pane = $state<PanePosition>("right");

  constructor() {
    const saved = load();
    this.density = saved.density;
    this.pane = saved.pane;
  }

  private save() {
    try {
      localStorage.setItem(KEY, JSON.stringify({ density: this.density, pane: this.pane }));
    } catch {
      /* storage unavailable */
    }
  }

  setDensity(value: Density) {
    this.density = value;
    this.save();
  }

  setPane(value: PanePosition) {
    this.pane = value;
    this.save();
  }
}

export const view = new ViewStore();
