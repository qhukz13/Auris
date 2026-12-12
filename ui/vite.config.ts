import { defineConfig } from "vite";

export default defineConfig({
  clearScreen: false,
  build: { target: "safari16", outDir: "dist", emptyOutDir: true, sourcemap: false, cssMinify: true },
});
