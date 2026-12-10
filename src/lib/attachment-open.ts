/** Routing for attachment chips: which gestures open the file with the default app. */
export interface ChipKeyEvent {
  key: string;
  target: unknown;
  currentTarget: unknown;
}

/** Enter opens only when the chip itself is focused, not its Save button. */
export function chipKeyOpens(e: ChipKeyEvent): boolean {
  return e.key === "Enter" && e.target === e.currentTarget;
}

/** Large files get a progress toast while they download. */
export const OPEN_PROGRESS_BYTES = 512 * 1024;
