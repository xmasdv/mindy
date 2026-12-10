# Translating Mindy

Mindy ships in **English (`en`)** and **Spanish, Latin America (`es-419`)**. The default is `es-419`. Translation fixes are among the easiest and most welcome contributions: you do not need to know Rust, and a pull request for wording fixes needs no prior issue.

## How translation works

Everything the user can read in the Svelte UI goes through one helper in [`src/lib/locale.svelte.ts`](../src/lib/locale.svelte.ts):

```ts
import { tr } from "#lib/locale.svelte";

tr("Reply all", "Responder a todos")
```

`tr(en, es)` takes the English text first and the Spanish text second and returns the one for the current locale. The locale is a Svelte 5 rune, so changing the language re-renders the interface immediately without a reload.

There is no external message catalog. The two strings sit next to each other at the place where they are used, which keeps them in sync during code review.

Where the preference is stored:

| Runtime | Storage |
|---|---|
| Desktop app | `language.json` in the app config directory, written by the `set_language` command (validated: only `en` or `es-419`) and read at startup by `read_language` |
| Browser preview (`npm run dev`) | `localStorage` key `mindy.ui.locale` |

Native-side text is translated in Rust from the same preference: desktop notification text in `src-tauri/src/notifications.rs` and the file dialog filter in `src-tauri/src/language.rs` match on the `Locale` enum.

## Fixing or improving an existing string

1. Find it: search for the English text, for example `grep -rn "Reply all" src` (or use your editor).
2. Edit the Spanish (or English) argument of that `tr(...)` call. Keep placeholders and punctuation identical.
3. Preview it: run `npm run dev` (UI only, mock backend) and switch language in **Settings → Language**.
4. Run `npm test` and `npm run check`.
5. Open a pull request with a Conventional Commit subject such as `fix(locale): correct Spanish wording for reply all`.

## Adding a new string

When you add UI text, always add both languages in the same change:

```svelte
<button>{tr("Send again", "Enviar de nuevo")}</button>
```

Rules:

- **Both arguments are required.** Never commit an untranslated placeholder such as `tr("Save", "Save")`. If you cannot write Spanish, write the English and ask for help in the pull request; a maintainer or contributor will supply the Spanish before merge.
- **Interpolation:** use template literals in both arguments so word order can differ per language:
  ```ts
  tr(`Install Mindy ${version}?`, `¿Instalar Mindy ${version}?`)
  tr(`${count} new messages`, `${count} mensajes nuevos`)
  ```
- **Plurals:** there is no plural library yet. Use a small conditional in each language, for example `` tr(`${n} ${n === 1 ? "result" : "results"}`, `${n} ${n === 1 ? "resultado" : "resultados"}`) ``.
- **Data tables:** when text lives in a data structure (for example shortcut labels or provider hints), pass the English from the data and look up the Spanish by key, as `ShortcutsDialog.svelte` does: `tr(s.label, labels[s.id])`.
- **Attributes count too:** translate `aria-label`, `title`, `placeholder`, and alt text, not only visible text. Screen-reader users rely on them.
- **Errors from Rust** (`AppError` messages) are currently English technical messages returned by the backend and shown as-is; user-facing UI wording around them is translated.
- Keep the same keyboard hints (`Ctrl+R`) in both languages.

## Style guide for `es-419`

- Use neutral Latin American Spanish, not Spain-specific vocabulary (for example *correo*, *mensaje*, *carpeta*, *archivo adjunto*, *contraseña*).
- Address the user informally with **tú** forms (*Selecciona*, *Intenta de nuevo*), consistent with existing strings.
- Prefer verbs on buttons (*Enviar*, *Guardar*, *Cancelar*) and sentence case. No trailing period on labels; use a period in full sentences.
- Established terms in the UI: *Bandeja de entrada*, *Responder*, *Responder a todos*, *Reenviar*, *Destacar* (star), *Archivar*, *Correo no deseado* (junk), *Eliminar*, *Configuración*, *Actualizar*.
- Keep product and protocol names untranslated: Mindy, IMAP, SMTP, Gmail, OAuth.

## Adding a new language

The current helper is deliberately small: `tr` has exactly two language arguments and the `Locale` type is `"en" | "es-419"` (mirrored by the Rust `Locale` enum and its validation in `language.rs`). Supporting a third language therefore needs a design change, not just new strings, for example a catalog keyed by the English text, or a variadic `tr`.

If you want to add a language:

1. **Open an issue first** titled `Add <language> translation`. Say whether you can commit to maintaining it.
2. Agree on the catalog design with the maintainers. The change touches:
   - `src/lib/locale.svelte.ts` (the `Locale` type, `load`, `tr`, `setLocale`)
   - `src-tauri/src/language.rs` (the `Locale` enum, `set` validation, `export_filter`)
   - `src-tauri/src/notifications.rs` (notification text per locale)
   - the language selectors in `Welcome.svelte` and `SettingsDialog.svelte`
   - every call to `tr(...)` (mechanical, large diff)
   - tests: `src/lib/locale.test.ts` and the Rust tests in `language.rs`
3. Land the infrastructure in one pull request, then the translation in another, so each is reviewable.
4. Name the language selector entry in its own language (for example `Español (Latinoamérica)`, `English`).

## Checklist for translation pull requests

- [ ] Both languages are present for every new or changed string.
- [ ] Placeholders, punctuation and keyboard hints match between languages.
- [ ] I switched language in the running UI and looked at the affected screens (including long strings: buttons and dialogs must not overflow).
- [ ] `npm test` and `npm run check` pass.
- [ ] No real addresses or mail content appear in strings or screenshots.

See also: [Contributing](../CONTRIBUTING.md) · [Architecture: Language](ARCHITECTURE.md#language) · [User guide](USER_GUIDE.md#language).
