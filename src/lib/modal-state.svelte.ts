/** How many Modal primitives are open. The Modal registers itself; nothing else asks the DOM. */
// The counter is plain so that registering from an effect never reads reactive state (no effect loop);
// only the derived "is any open" flag is reactive.
let count = 0;
let anyOpen = $state(false);

export const modals = {
  get open() {
    return anyOpen;
  },
  /** Called by Modal when it opens; returns the matching release. */
  register(): () => void {
    count += 1;
    anyOpen = true;
    let released = false;
    return () => {
      if (released) return;
      released = true;
      count -= 1;
      anyOpen = count > 0;
    };
  },
};
