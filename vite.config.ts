import { resolve } from 'node:path'
import { defineConfig } from 'vite'
export default defineConfig({
  root: 'ui',
  base: './',
  build: {
    rollupOptions: {
      input: { app: resolve('ui/index.html'), indicator: resolve('ui/indicator.html') },
    },
    outDir: '../dist/ui',
    emptyOutDir: true,
    target: 'chrome140',
  },
})
