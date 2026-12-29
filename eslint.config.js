import js from "@eslint/js";
import reactHooks from "eslint-plugin-react-hooks";
import globals from "globals";
import tseslint from "typescript-eslint";

const tauri = {
  group: ["@tauri-apps/*"],
  message: "Only ui/src/ipc.ts talks to Tauri.",
};

/** Forbids imports from these folders of ui/src. */
function folders(names, message) {
  return { group: names.map((name) => `**/${name}/**`), message };
}

const windows = ["overlay", "lookup", "settings"];

/** The import rules of some files. A later config replaces an earlier one's rule, so each is whole. */
function imports(files, ...patterns) {
  return { files, rules: { "no-restricted-imports": ["error", { patterns }] } };
}

export default tseslint.config(
  { ignores: ["**/dist/", "**/target/", "dist-windows/", "ui/src/bindings/", "src-tauri/gen/"] },
  { linterOptions: { reportUnusedDisableDirectives: "error" } },
  js.configs.recommended,
  {
    files: ["**/*.{js,mjs}"],
    languageOptions: { globals: globals.node },
  },
  { files: ["src-tauri/**/*.js"], languageOptions: { globals: globals.browser } },
  {
    files: ["ui/**/*.{ts,tsx}"],
    extends: [tseslint.configs.strictTypeChecked, reactHooks.configs.flat.recommended],
    languageOptions: {
      parserOptions: { project: "ui/tsconfig.json", tsconfigRootDir: import.meta.dirname },
    },
    rules: {
      // `${count} items` and `onClick={() => run()}` are ordinary code.
      "@typescript-eslint/restrict-template-expressions": ["error", { allowNumber: true }],
      "@typescript-eslint/no-confusing-void-expression": ["error", { ignoreArrowShorthand: true }],
      "@typescript-eslint/switch-exhaustiveness-check": "error",
      eqeqeq: "error",
      "no-console": "error",
      "no-restricted-syntax": [
        "error",
        {
          selector: "JSXAttribute[name.name='dangerouslySetInnerHTML']",
          message: "Text from the server is drawn as text.",
        },
        {
          selector: "JSXOpeningElement[name.name=/^(style|script)$/]",
          message: "The CSP allows no inline style or script: use a CSS module.",
        },
      ],
    },
  },
  imports(["ui/src/**/*.{ts,tsx}"], tauri),
  imports(["ui/src/ipc.ts"], folders([...windows, "shared", "gallery"], "ipc.ts stands alone.")),
  imports(
    ["ui/src/shared/**"],
    tauri,
    folders([...windows, "gallery"], "shared/ knows nothing of the windows that use it."),
  ),
  ...windows.map((own) =>
    imports(
      [`ui/src/${own}/**`],
      tauri,
      folders(
        [...windows.filter((name) => name !== own), "gallery"],
        "Windows don't import each other: move what they share to shared/.",
      ),
    ),
  ),
);
