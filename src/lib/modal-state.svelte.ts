/** How many Modal primitives and Menus are open. Each registers itself; nothing else asks the DOM. */
// The counters are plain so that registering from an effect never reads reactive state (no effect loop);
// only the derived "is any open" flags are reactive.
function openCounter() {
  let count = 0;
  let openCount = $state(0);
  let anyOpen = $state(false);
  return {
    get open() {
      return anyOpen;
    },
    get count() {
      return openCount;
    },
    /** Called when the thing opens; returns the matching release. */
    register(): () => void {
      count += 1;
      openCount = count;
      anyOpen = true;
      let released = false;
      return () => {
        if (released) return;
        released = true;
        count -= 1;
        openCount = count;
        anyOpen = count > 0;
      };
    },
  };
}

const dialogs = openCounter();
const menuCounter = openCounter();

export const modals = {
  get open() {
    return dialogs.open;
  },
  get count() {
    return dialogs.count;
  },
  register: dialogs.register,
  /** A Menu (action, context or submenu host) is open: plain keys then belong to it. */
  get menuOpen() {
    return menuCounter.open;
  },
  registerMenu: menuCounter.register,
};
