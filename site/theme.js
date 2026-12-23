/* Apply saved dark theme before first paint; light mode is always the default. */
(function () {
  'use strict';
  try {
    if (localStorage.getItem('mindy-theme') === 'dark') {
      document.documentElement.setAttribute('data-theme', 'dark');
    }
  } catch { /* private mode: stay light */ }
})();
