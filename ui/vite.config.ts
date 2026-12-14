/**
 * @version 1.0.1
 * Changelog:
 * - 1.0.1 (2026-12-13): Add multi-page Vite inputs for main desktop window (index.html) and Floating Status Notch (notch.html).
 * - 1.0.0 (2026-12-13): Initial Vite configuration for SAM Svelte 5 UI.
 */
import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { resolve } from 'node:path';

export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
  },
  build: {
    target: 'es2022',
    minify: 'esbuild',
    outDir: 'dist',
    emptyOutDir: true,
    rollupOptions: {
      input: {
        main: resolve(__dirname, 'index.html'),
        notch: resolve(__dirname, 'notch.html'),
      },
    },
  },
});
