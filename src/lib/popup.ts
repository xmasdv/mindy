// Shared behaviour of every floating popup (action menus, context menus, select listboxes):
// viewport placement, dismissal and typeahead live here once instead of per component.

/** Clamp a popup of the given size so it stays inside the window. */
export function placeInViewport(x: number, y: number, width: number, height: number, view: { width: number; height: number }, margin = 8): { left: number; top: number } {
  return {
    left: Math.max(4, Math.min(x, view.width - width - margin)),
    top: Math.max(4, Math.min(y, view.height - height - margin)),
  };
}

/**
 * Dismiss on pointer-down outside, window blur/resize, and wheel outside the popup.
 * `ignore` (e.g. the trigger that toggles the popup) is not "outside". Returns the cleanup function.
 */
export function dismissOnOutside(el: HTMLElement, onclose: () => void, ignore?: HTMLElement | null): () => void {
  const away = (event: Event) => {
    const target = event.target as Node;
    if (!el.contains(target) && !ignore?.contains(target)) onclose();
  };
  const dismiss = () => onclose();
  document.addEventListener("pointerdown", away, true);
  window.addEventListener("blur", dismiss);
  window.addEventListener("resize", dismiss);
  window.addEventListener("wheel", away, { capture: true, passive: true });
  return () => {
    document.removeEventListener("pointerdown", away, true);
    window.removeEventListener("blur", dismiss);
    window.removeEventListener("resize", dismiss);
    window.removeEventListener("wheel", away, { capture: true } as EventListenerOptions);
  };
}

/** True for a key press that types one visible character (no Ctrl/Meta/Alt). */
export function isTypeaheadKey(press: { key: string; ctrlKey: boolean; metaKey: boolean; altKey: boolean }): boolean {
  return press.key.length === 1 && press.key !== " " && !press.ctrlKey && !press.metaKey && !press.altKey;
}

/**
 * Typeahead: feed it typed characters; it returns the index of the next label that starts with the
 * typed prefix (searching after `from`, wrapping), or -1. The prefix resets after a short pause.
 */
export function createTypeahead(resetMs = 700): (char: string, labels: string[], from: number) => number {
  let prefix = "";
  let timer: ReturnType<typeof setTimeout> | undefined;
  return (char, labels, from) => {
    clearTimeout(timer);
    timer = setTimeout(() => (prefix = ""), resetMs);
    const lower = char.toLowerCase();
    // Repeating one letter cycles through the entries that start with it.
    const repeated = prefix.length > 0 && [...prefix].every((c) => c === lower);
    prefix += lower;
    const needle = repeated ? lower : prefix;
    for (let step = 1; step <= labels.length; step++) {
      const index = (from + step + labels.length) % labels.length;
      if (labels[index].toLowerCase().startsWith(needle)) return index;
    }
    return -1;
  };
}
