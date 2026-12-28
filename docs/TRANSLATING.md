# Translating Mindy

Mindy ships in **English (`en`)** and **Spanish, Latin America (`es-419`)**. The default is `es-419`. Translation fixes are among the easiest and most welcome contributions: you do not need to know Rust, and a pull request for wording fixes needs no prior issue.

## How translation works

Every user-visible string in the Svelte UI is stored in typed message catalogs under [`src/lib/i18n/`](../src/lib/i18n/):

- [`src/lib/i18n/en.ts`](../src/lib/i18n/en.ts) — canonical English (`en`) catalog, which defines the `Catalogue`, `MessageKey`, `PluralKey`, and `PluralMessage` types.
- [`src/lib/i18n/es.ts`](../src/lib/i18n/es.ts) — Spanish (`es-419`) catalog, type-checked with `satisfies Catalogue` so missing keys, extra keys, or mismatched plain/plural shapes fail `npm run check`.
- [`src/lib/i18n/index.ts`](../src/lib/i18n/index.ts) — `LOCALES` registry and lookup helpers (`t`, `tp`, `tFor`, `tpFor`) using `Intl.PluralRules` and `{name}` placeholder interpolation.
- [`src/lib/locale.svelte.ts`](../src/lib/locale.svelte.ts) — reactive Svelte 5 rune holding the active locale (`currentLocale()`, `setLocale()`). Changing the language re-renders the interface immediately without a reload.

```ts
import { t, tp } from "#lib/i18n";

t("reader.replyAll");
t("updates.toastAvailable", { version });
tp("list.newMessages", count);
```

- `t(key, params?)` translates a plain string key for the active locale and replaces `{name}` placeholders from `params`.
- `tp(key, count, params?)` translates a pluralized key using `Intl.PluralRules` for the active locale's BCP 47 tag (automatically passing `{ count, ...params }`).
- `tFor(locale, key, params?)` and `tpFor(locale, key, count, params?)` do the same for an explicit `LocaleCode` (useful in tests and non-reactive helpers).

[`src/lib/i18n/i18n.test.ts`](../src/lib/i18n/i18n.test.ts) enforces 100% key parity, placeholder parity (`{name}` sets must match across every locale), and plural rule resolution.

Where the preference is stored:

| Runtime | Storage |
|---|---|
| Desktop app | `language.json` in the app config directory, written by the `set_language` command (validated: only `en` or `es-419`) and read at startup by `read_language` |
| Browser preview (`npm run dev`) | `localStorage` key `mindy.ui.locale` |

Native-side text is translated in Rust from the same preference: desktop notification text in `src-tauri/src/notifications.rs` and the file dialog filter in `src-tauri/src/language.rs` match on the `Locale` enum.

## Fixing or improving an existing string

1. Find the key in `src/lib/i18n/en.ts` or `src/lib/i18n/es.ts` (for example search for `"Reply all"`).
2. Edit the wording in `src/lib/i18n/es.ts` (or `en.ts`). Keep `{placeholder}` names and punctuation consistent across catalogs.
3. Preview it: run `npm run dev` (UI only, mock backend) and switch language in **Settings → General**.
4. Run `npm test` and `npm run check`.
5. Open a pull request with a Conventional Commit subject such as `fix(locale): correct Spanish wording for reply all`.

## Adding a new string

When you add UI text, add the key to both `src/lib/i18n/en.ts` and `src/lib/i18n/es.ts` in the same change, then reference it with `t(...)` or `tp(...)`:

```ts
// src/lib/i18n/en.ts
"compose.sendAgain": "Send again",

// src/lib/i18n/es.ts
"compose.sendAgain": "Enviar de nuevo",
```

```svelte
<button>{t("compose.sendAgain")}</button>
```

Rules:

- **Both catalogs are required.** TypeScript (`Catalogue`) and `i18n.test.ts` enforce exact key and placeholder parity. Never commit an untranslated placeholder copy of the English text in `es.ts`; if you cannot write Spanish, mention it in the pull request so a maintainer or contributor can supply it before merge.
- **Interpolation:** use named `{placeholders}` so word order can differ naturally per language:
  ```ts
  // en.ts
  "updates.confirmInstall": "Install Mindy {version}?",
  // es.ts
  "updates.confirmInstall": "¿Instalar Mindy {version}?",
  ```
- **Plurals:** define a `PluralMessage` object (at least `one` and `other`, or any CLDR categories needed by the language) and call `tp(key, count, params?)`:
  ```ts
  // en.ts
  "search.results": { one: "{count} result", other: "{count} results" },
  // es.ts
  "search.results": { one: "{count} resultado", other: "{count} resultados" },
  ```
- **Attributes count too:** translate `aria-label`, `title`, `placeholder`, and alt text, not only visible text. Screen-reader users rely on them.
- **Backend errors** arrive as typed `{ kind, detail?, retryAfter? }` objects and are mapped to localized strings in [`src/lib/errors.ts`](../src/lib/errors.ts) via `t(...)` / `tp(...)` — never parse English backend error text in the UI.
- Keep the same keyboard hints (`Ctrl+R`) in both languages.

## Style guide for `es-419`

- Use neutral Latin American Spanish, not Spain-specific vocabulary (for example *correo*, *mensaje*, *carpeta*, *archivo adjunto*, *contraseña*).
- Address the user informally with **tú** forms (*Selecciona*, *Intenta de nuevo*), consistent with existing strings. Avoid voseo and regional slang.
- Prefer verbs on buttons (*Enviar*, *Guardar*, *Cancelar*) and sentence case. No trailing period on labels; use a period in full sentences.
- Established terms in the UI: *Bandeja de entrada*, *Responder*, *Responder a todos*, *Reenviar*, *Destacar* (star), *Archivar*, *Correo no deseado* (junk), *Eliminar*, *Configuración*, *Actualizar*.
- Keep product and protocol names untranslated: Mindy, IMAP, SMTP, Gmail, OAuth.

## Adding a new language

Because the UI uses keyed `Catalogue` modules, adding a new locale does not require touching component call sites:

1. **Open an issue first** titled `Add <language> translation` and note whether you can help maintain it.
2. Add the frontend catalog and register the locale:
   - Create `src/lib/i18n/<lang>.ts` exporting a catalog typed with `satisfies Catalogue` (matching every key, entry shape, and `{placeholder}` in `src/lib/i18n/en.ts`).
   - Add one entry to `LOCALES` in `src/lib/i18n/index.ts`.
   - Update `src/lib/locale.svelte.ts` (`Locale` type, `load`, and `read_language` handling).
   - Add the language option (named in its own language, for example `English`, `Español (Latinoamérica)`, `Português (Brasil)`) to the language selectors in `Welcome.svelte` and **Settings → General**.
3. Add the native-side locale in Rust:
   - `src-tauri/src/language.rs` (add the variant to the `Locale` enum, `as_str`, `set` validation, and `export_filter`).
   - `src-tauri/src/notifications.rs` (localized desktop notification text for the new `Locale` variant).
4. Update and run tests: `src/lib/i18n/i18n.test.ts`, `src/lib/locale.test.ts`, and the Rust tests in `src-tauri/src/language.rs`.

## Checklist for translation pull requests

- [ ] Every new or changed key is present in all catalogs (`src/lib/i18n/en.ts`, `src/lib/i18n/es.ts`, and any other registered locale).
- [ ] `{placeholder}` names, plural categories, punctuation, and keyboard hints match across languages.
- [ ] I switched language in **Settings → General** in the running UI and checked the affected screens (including long strings: buttons and dialogs must not overflow).
- [ ] `npm test` and `npm run check` pass.
- [ ] No real addresses or mail content appear in strings or screenshots.

See also: [Contributing](../CONTRIBUTING.md) · [Architecture: Language](ARCHITECTURE.md#language) · [User guide](USER_GUIDE.md#language).
