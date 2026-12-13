import { cpSync, rmSync } from 'node:fs'
import { build } from 'esbuild'
await build({
  entryPoints: {
    main: 'desktop/main.ts',
    cli: 'desktop/cli.ts',
    'indicator-preload': 'desktop/indicator-preload.ts',
    preload: 'desktop/preload.ts',
    'speech-worker': 'speech/worker.ts',
  },
  bundle: true,
  format: 'cjs',
  platform: 'node',
  target: 'node22',
  packages: 'external',
  outdir: 'dist',
  outExtension: { '.js': '.cjs' },
})
// A build over 0.1.2 must not retain its bundled VAD weights.
rmSync('dist/silero', { recursive: true, force: true })
cpSync('assets/licenses', 'dist/assets/licenses', { recursive: true })
cpSync('LICENSE', 'dist/LICENSE')
cpSync('THIRD_PARTY_NOTICES.md', 'dist/THIRD_PARTY_NOTICES.md')
for (const name of ['LICENSE', 'NOTICE']) cpSync('assets/silero/' + name, 'dist/assets/silero/' + name)
