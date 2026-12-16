// Keyboard use of the segmented radio controls (role="radio" inside a radiogroup): one tab stop, the arrows
// move and select, Home and End jump to the ends. Shared by every radiogroup in the contacts UI.

/** The index the key moves to, wrapping at both ends, or null for a key that is not a radio key. */
export function radioTarget(key: string, index: number, count: number): number | null {
  if (count <= 0) return null;
  switch (key) {
    case "ArrowRight":
    case "ArrowDown":
      return (index + 1) % count;
    case "ArrowLeft":
    case "ArrowUp":
      return (index - 1 + count) % count;
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return null;
  }
}

/** Handles a key on one radio: selects the target value and moves focus to its radio. Other keys pass through. */
export function onRadioKey<T>(event: KeyboardEvent, values: readonly T[], current: T, select: (value: T) => void): void {
  const target = radioTarget(event.key, values.indexOf(current), values.length);
  if (target === null) return;
  event.preventDefault();
  select(values[target]);
  const group = (event.currentTarget as HTMLElement | null)?.closest('[role="radiogroup"]');
  group?.querySelectorAll<HTMLElement>('[role="radio"]')[target]?.focus();
}

/** The tab stop of a radiogroup: the checked radio, or the first one when none is checked. */
export function isTabStop<T>(value: T, current: T, values: readonly T[], index: number): boolean {
  return value === current || (!values.includes(current) && index === 0);
}
