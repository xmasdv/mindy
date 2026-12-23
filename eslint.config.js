// Flat ESLint config: typescript-eslint + eslint-plugin-svelte over the whole interface (src/).
// `npm run lint` runs with --max-warnings 0, so every rule here is a gate.
import globals from "globals";
import svelte from "eslint-plugin-svelte";
import tseslint from "typescript-eslint";

export default tseslint.config(
  { ignores: [".svelte-kit/**", "build/**", "node_modules/**", "src-tauri/**", "static/**", "scripts/**", "design/**", "playwright-report/**", "test-results/**"] },
  ...tseslint.configs.recommended,
  ...svelte.configs["flat/recommended"],
  {
    languageOptions: { globals: { ...globals.browser, ...globals.node } },
  },
  {
    files: ["worker/**/*.js"],
    languageOptions: {
      globals: { FixedLengthStream: "readonly" },
    },
  },
  {
    files: ["**/*.svelte", "**/*.svelte.ts"],
    languageOptions: {
      parserOptions: { parser: tseslint.parser, extraFileExtensions: [".svelte"] },
    },
  },
  {
    rules: {
      "@typescript-eslint/no-unused-vars": ["error", { argsIgnorePattern: "^_", varsIgnorePattern: "^_", caughtErrorsIgnorePattern: "^_" }],
      "svelte/no-navigation-without-resolve": "off",
      // The plugin reads the words of a `-- reason` suffix as ignore codes and calls them unused; every
      // svelte-ignore here carries such a reason (src/lib/ui-guards.test.ts enforces it) and svelte-check validates the codes.
      "svelte/no-unused-svelte-ignore": "off",
    },
  },
);
