import { createRequire } from 'node:module'
import { resolve } from 'node:path'
import { defineConfig } from 'vite'
const buildChannel = createRequire(import.meta.url)('./scripts/build-channel.cjs') as () => {
  test: boolean
}
export default defineConfig(({ command }) => ({
  define: { __RESONA_TEST_TOOLS__: JSON.stringify(command === 'serve' || buildChannel().test) },
  root: 'ui',
  base: './',
  build: {
    license: { fileName: 'licenses.md' },
    rollupOptions: {
      input: { app: resolve('ui/index.html'), indicator: resolve('ui/indicator.html') },
    },
    outDir: '../dist/ui',
    emptyOutDir: true,
    target: 'chrome140',
  },
}))
