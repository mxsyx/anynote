import { defineConfig } from "vitest/config";

// Retained protocol and Worker regressions run without the desktop runtime.
export default defineConfig({
  test: {
    include: ["tests/**/*.test.{mjs,js,ts}"],
    environment: "node",
    pool: "forks",
    isolate: true,
    fileParallelism: false,
    testTimeout: 15000,
    hookTimeout: 15000,
    coverage: { reportsDirectory: "tmp/coverage" },
    // Exercise the shipped Node modules without Vite rewriting import.meta
    // or creating a second module instance beside workspace package exports.
    server: {
      deps: {
        external: [/[\\/]packages[\\/][^\\/]+[\\/]dist[\\/]/],
      },
    },
  },
});
