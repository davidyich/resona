import { cpSync, existsSync, rmSync } from 'node:fs'
import { build } from 'esbuild'
import buildChannel from './build-channel.cjs'
const { test, version } = buildChannel()
await build({
  define: { __RESONA_TEST_TOOLS__: JSON.stringify(test) },
  minifySyntax: true,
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
  // Ship the Markdown parser with the app. Electron and native modules load at runtime.
  external: ['electron', 'koffi', 'transcribe-cpp'],
  outdir: 'dist',
  outExtension: { '.js': '.cjs' },
})
// A build over 0.1.2 must not retain its bundled VAD weights.
rmSync('dist/silero', { recursive: true, force: true })
cpSync('assets/licenses', 'dist/assets/licenses', { recursive: true })
cpSync('LICENSE', 'dist/LICENSE')
cpSync('THIRD_PARTY_NOTICES.md', 'dist/THIRD_PARTY_NOTICES.md')
// Local previews may share the upcoming release notes until they have their own.
const notes = `releases/v${version}.md`
const baseNotes = `releases/v${buildChannel({}).version}.md`
cpSync(existsSync(notes) ? notes : baseNotes, 'dist/release-notes.md')
for (const name of ['LICENSE', 'NOTICE']) cpSync('assets/silero/' + name, 'dist/assets/silero/' + name)
