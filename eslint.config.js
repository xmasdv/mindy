// Flat ESLint config: typescript-eslint + eslint-plugin-svelte over the whole interface (src/).
// `npm run lint` runs with --max-warnings 0, so every rule here is a gate.
import globals from "globals";
import svelte from "eslint-plugin-svelte";
import tseslint from "typescript-eslint";

export default tseslint.config(
  { ignores: [".svelte-kit/**", "build/**", "node_modules/**", "src-tauri/**", "static/**", "scripts/**", "design/**"] },
  ...tseslint.configs.recommended,
  ...svelte.configs["flat/recommended"],
  {
    languageOptions: { globals: { ...globals.browser, ...globals.node } },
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
      // Plain `{#each}` over indices and a href-less anchor are intentional nowhere: keep the plugin's defaults.
      "svelte/no-navigation-without-resolve": "off",
    },
  },
);
