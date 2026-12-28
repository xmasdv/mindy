// Pure fuzzy ranking and navigation helpers for the Command Palette (#291).
// Operates 100% locally in memory on already-loaded UI state.

export type PaletteCategory = "actions" | "navigation" | "move" | "appearance";

export interface PaletteCommand {
  id: string;
  title: string;
  subtitle?: string;
  category: PaletteCategory;
  icon?: string;
  shortcut?: string;
  /** Extra searchable terms (account email, folder path, aliases). */
  keywords?: string[];
  run: () => void | Promise<void>;
}

function normalize(value: string): string {
  return value
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase();
}

function isWordBoundary(text: string, index: number): boolean {
  if (index <= 0) return true;
  const prev = text[index - 1];
  return prev === " " || prev === "/" || prev === "-" || prev === "_" || prev === "." || prev === ":" || prev === "·";
}

/**
 * Scores how well a single normalized query token matches a normalized target string.
 * Higher is better; returns `null` when the token does not match as a subsequence.
 */
function scoreToken(token: string, target: string): number | null {
  if (!token) return 0;
  if (!target) return null;

  if (target === token) return 1000;
  if (target.startsWith(token)) return 700 + Math.max(0, 60 - (target.length - token.length));

  const subIndex = target.indexOf(token);
  if (subIndex !== -1) {
    const boundaryBonus = isWordBoundary(target, subIndex) ? 160 : 0;
    return 350 + boundaryBonus - Math.min(subIndex * 2, 120);
  }

  // Fuzzy subsequence match: reward consecutive runs and word-boundary hits, penalize gaps.
  let qi = 0;
  let score = 100;
  let prevMatch = -2;
  let firstMatch = -1;

  for (let ti = 0; ti < target.length && qi < token.length; ti++) {
    if (target[ti] === token[qi]) {
      if (firstMatch === -1) firstMatch = ti;
      if (ti === prevMatch + 1) {
        score += 35;
      } else if (prevMatch >= 0) {
        score -= Math.min((ti - prevMatch - 1) * 4, 24);
      }
      if (isWordBoundary(target, ti)) {
        score += 25;
      }
      prevMatch = ti;
      qi++;
    }
  }

  if (qi < token.length) return null;
  if (firstMatch > 0) score -= Math.min(firstMatch * 2, 30);
  return Math.max(1, score);
}

/**
 * Fuzzy scores a query against a command's title, subtitle, and keywords.
 * Multi-word queries require every token to match at least one field.
 * Returns `null` when the command does not match.
 */
export function scoreCommand(command: Pick<PaletteCommand, "title" | "subtitle" | "keywords">, query: string): number | null {
  const trimmed = normalize(query).trim();
  if (!trimmed) return 0;

  const tokens = trimmed.split(/\s+/).filter(Boolean);
  const title = normalize(command.title ?? "");
  const subtitle = command.subtitle ? normalize(command.subtitle) : "";
  const keywords = (command.keywords ?? []).filter((kw): kw is string => typeof kw === "string" && kw.length > 0).map(normalize);

  let total = 0;
  for (const token of tokens) {
    let best: number | null = null;

    const titleScore = scoreToken(token, title);
    if (titleScore !== null) best = titleScore;

    if (subtitle) {
      const subScore = scoreToken(token, subtitle);
      if (subScore !== null) {
        const weighted = Math.round(subScore * 0.65);
        if (best === null || weighted > best) best = weighted;
      }
    }

    for (const kw of keywords) {
      const kwScore = scoreToken(token, kw);
      if (kwScore !== null) {
        const weighted = Math.round(kwScore * 0.55);
        if (best === null || weighted > best) best = weighted;
      }
    }

    if (best === null) return null;
    total += best;
  }

  // Bonus when the full multi-token query appears directly in the title.
  if (tokens.length > 1) {
    const fullTitle = scoreToken(trimmed, title);
    if (fullTitle !== null) total += Math.round(fullTitle * 0.5);
  }

  return total;
}

/** Filters and ranks commands for the current query, preserving original order for ties or empty queries. */
export function filterCommands<T extends Pick<PaletteCommand, "title" | "subtitle" | "keywords">>(
  commands: readonly T[],
  query: string,
): T[] {
  const trimmed = query.trim();
  if (!trimmed) return [...commands];

  const ranked: { command: T; score: number; index: number }[] = [];
  for (let i = 0; i < commands.length; i++) {
    const command = commands[i];
    const score = scoreCommand(command, trimmed);
    if (score !== null) {
      ranked.push({ command, score, index: i });
    }
  }

  ranked.sort((a, b) => {
    if (b.score !== a.score) return b.score - a.score;
    if (a.command.title.length !== b.command.title.length) {
      return a.command.title.length - b.command.title.length;
    }
    return a.index - b.index;
  });

  return ranked.map((r) => r.command);
}

/** Wraps active option movement cleanly across `[0, count - 1]`, or `-1` when empty. */
export function movePaletteIndex(current: number, delta: number, count: number): number {
  if (count <= 0) return -1;
  if (current < 0 || current >= count) return delta >= 0 ? 0 : count - 1;
  return (current + delta + count) % count;
}
