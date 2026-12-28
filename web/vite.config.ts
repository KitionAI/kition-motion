import { fileURLToPath } from 'node:url'
import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'
import { devHostWorkspace } from '@kition/base/dev-host/vite'

// The kit package is served from wherever a host puts it, so every asset path is relative.
export default defineConfig({
  base: './',
  // devHostWorkspace serves the dev host's lent workspace (a test's footage) to the engine's ranged reads.
  plugins: [react(), devHostWorkspace()],
  resolve: {
    // @kition/base may be linked from kition-base (KITION_LINK=1); one React for the page.
    dedupe: ['react', 'react-dom'],
  },
  optimizeDeps: {
    exclude: ['@kition/base'],
    // The published SDK's editor reaches a CommonJS shim (through Tessera's UI library); excluded
    // above, it is not scanned, so the shim is named here to be converted for the browser.
    include: ['@kition/base > use-sync-external-store/shim'],
  },
  worker: { format: 'es' },
  server: {
    port: 5188,
    fs: { allow: [fileURLToPath(new URL('..', import.meta.url)), fileURLToPath(new URL('../../kition-base', import.meta.url)), fileURLToPath(new URL('../../kition-tessera', import.meta.url))] },
  },
  build: {
    outDir: 'dist',
    rollupOptions: { input: { index: fileURLToPath(new URL('index.html', import.meta.url)), dev: fileURLToPath(new URL('dev.html', import.meta.url)) } },
  },
})
