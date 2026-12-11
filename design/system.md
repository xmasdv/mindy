# Mindy design system

Synced from `src/app.css` (read-only; plus `DESIGN.md` for naming). Only values found in sources are recorded. Light theme is the default; dark overrides live under `:root[data-theme="dark"]` in the same file.

## Colors: primitives
Source: `src/app.css` `:root`

| Token | Value | Usage |
| --- | --- | --- |
| `--brand-navy-950` | `#051b40` | Ink/inverse canvas, shadows |
| `--brand-navy-900` | `#061830` | Deep shell |
| `--brand-teal-600` | `#0a7f7d` | Primary action, unread, selection edge |
| `--brand-teal-500` | `#0ea5a4` | Dark-theme primary |
| `--energy-blue-600` | `#2563eb` | Focus ring only |
| `--warm-canvas` | `#ffffff` | Base content surface |
| `--warm-surface` | `#f7f8fa` | App canvas, sidebar |
| `--warm-line` | `#dfe3e8` | Default border |
| `--ink-900` | `#172033` | Primary text |
| `--ink-600` | `#526071` | Secondary text |

## Colors: semantic (light)
Source: `src/app.css` `:root`

| Token | Value | Usage |
| --- | --- | --- |
| `--canvas-app` | `#f7f8fa` | Window background |
| `--surface-base` | `#ffffff` | Message list, fields |
| `--surface-subtle` | `#f7f8fa` | Quiet blocks |
| `--surface-raised` | `#ffffff` | Reader, white surface |
| `--surface-sunken` | `#f1f3f6` | Rail, wells |
| `--text-primary` | `#172033` | Body text |
| `--text-secondary` | `#526071` | Metadata |
| `--text-disabled` | `#5b6678` | Hints/placeholders (AA) |
| `--text-link` | `#086b69` | Links |
| `--border-subtle` | `#eceff3` | Hairlines |
| `--border-default` | `#dfe3e8` | Controls |
| `--border-strong` | `#a3aab5` | Hover borders |
| `--border-focus` | `#2563eb` | Focus ring |
| `--action-primary` | `#0a7f7d` | Primary button |
| `--action-primary-hover` | `#086b69` | Primary hover |
| `--action-primary-text` | `#ffffff` | Text on primary |
| `--action-quiet-hover` | `rgba(23, 32, 51, 0.06)` | Quiet/icon hover |
| `--selection-rest` | `rgba(10, 127, 125, 0.1)` | Selected row |
| `--selection-edge` | `#0a7f7d` | Selected row edge |
| `--status-danger` | `#b42318` | Discard/destructive |
| `--status-danger-bg` | `#fef3f2` | Danger tint |
| `--status-success` | `#067647` | Saved state |
| `--data-unread` | `#0a7f7d` | Unread dot |
| `--data-flagged` | `#b54708` | Flag |
| `--nav-bg` | `#f7f8fa` | Sidebar |
| `--nav-selected` | `rgba(10, 127, 125, 0.12)` | Sidebar selected |
| `--nav-chip` | `rgba(23, 32, 51, 0.06)` | Chips |
| `--nav-border` | `#dfe3e8` | Sidebar edge |

## Typography
Source: `src/app.css` `:root`

| Token | Value | Usage |
| --- | --- | --- |
| `--font-ui` | `"Segoe UI Variable Text", "Segoe UI Variable", "Segoe UI", system-ui, -apple-system, BlinkMacSystemFont, "Helvetica Neue", Arial, sans-serif` | UI |
| `--font-display` | `"Segoe UI Variable Display", "Segoe UI Variable", "Segoe UI", system-ui, -apple-system, BlinkMacSystemFont, "Helvetica Neue", Arial, sans-serif` | Headings |
| `--font-mono` | `"Cascadia Mono", "Cascadia Code", Consolas, ui-monospace, "SF Mono", Menlo, monospace` | Code |
| `--text-xs` | `11px` | Kbd, captions |
| `--text-sm` | `12px` | Meta |
| `--text-md` | `13px` | Body UI (default) |
| `--text-lg` | `15px` | Reading text |
| `--text-xl` | `18px` | Titles |
| `--text-2xl` | `24px` | Large titles |

## Spacing (4px scale)
Source: `src/app.css` `:root`

| Token | Value | Usage |
| --- | --- | --- |
| `--space-1` | `4px` | |
| `--space-2` | `8px` | |
| `--space-3` | `12px` | |
| `--space-4` | `16px` | |
| `--space-5` | `20px` | |
| `--space-6` | `24px` | |
| `--space-8` | `32px` | |

## Radius
Source: `src/app.css` `:root`

| Token | Value | Usage |
| --- | --- | --- |
| `--radius-sm` | `4px` | Fields |
| `--radius-md` | `6px` | Buttons |
| `--radius-lg` | `10px` | Overlays |
| `--radius-pill` | `999px` | Chips, pills |

## Shadows
Source: `src/app.css` `:root`

| Token | Value | Usage |
| --- | --- | --- |
| `--overlay-shadow` | `0 1px 2px rgba(5, 27, 64, 0.06), 0 8px 24px rgba(5, 27, 64, 0.12)` | Menus, popovers only |
| `--overlay-shadow-modal` | `0 2px 6px rgba(5, 27, 64, 0.08), 0 24px 64px rgba(5, 27, 64, 0.22)` | Modals |

In-flow surfaces carry no shadow.

## Motion
Source: `src/app.css` `:root`

| Token | Value | Usage |
| --- | --- | --- |
| `--ease` | `cubic-bezier(0.2, 0, 0, 1)` | All transitions |
| `--dur-fast` | `120ms` | Hover/color |
| `--dur-med` | `180ms` | Dialogs |

Under `prefers-reduced-motion: reduce` durations become `0ms` and animations run once at 0.01ms.

## Component rules
Source: `src/app.css`, `DESIGN.md`

- `.btn`: min-height 32px, padding 6px 14px, radius-md, 1px border-default, weight 500. `.primary` = teal fill + canvas text; `.quiet` = transparent; `.danger` = status-danger fill.
- `.icon-btn`: 30×30, radius-md, transparent, text-secondary; hover = action-quiet-hover.
- `.input`: min-height 32px, padding 6px 10px, radius-sm, border-default; focus = border-focus + 1px ring.
- Focus: `:focus-visible` 2px solid border-focus, offset 1px.
- `kbd`: text-xs, 1px border (2px bottom), radius-sm.
- Selected list/nav row: selection-rest background with 3px selection-edge on the leading side.
- Scrollbars thin (`scrollbar-width: thin`, border-strong thumb).
- Overlays (menus, popovers) use radius-lg + overlay-shadow; nothing else floats.
