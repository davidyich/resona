import { Resvg } from '@resvg/resvg-js'
import pngToIco from 'png-to-ico'
import { mkdirSync, writeFileSync } from 'node:fs'
mkdirSync('dist', { recursive: true })
import mark from '../assets/mark.json' with { type: 'json' }
const { path } = mark
function draw(name, n, body) {
  const svg =
    '<svg xmlns="http://www.w3.org/2000/svg" width="' +
    n +
    '" height="' +
    n +
    '" viewBox="0 0 32 32">' +
    body +
    '</svg>'
  writeFileSync('dist/' + name + '.png', new Resvg(svg).render().asPng())
}
// Keep packaged identity stable; runtime variants only update in-memory native images.
for (const dark of [false, true]) {
  const theme = dark ? 'dark' : 'light'
  const background = dark ? '#ffffff' : '#000000'
  const foreground = dark ? '#000000' : '#ffffff'
  const body =
    '<rect x="2" y="2" width="28" height="28" rx="7" fill="' +
    background +
    '"/><path d="' +
    path +
    '" fill="' +
    foreground +
    '"/>'
  draw('icon-' + theme, 1024, body)
  draw(
    'icon-' + theme + '-recording',
    1024,
    body +
      '<circle cx="25" cy="25" r="6" fill="#e32636" stroke="' +
      background +
      '" stroke-width="1.5"/><rect x="22.5" y="22.5" width="5" height="5" rx=".8" fill="#fff"/>',
  )
  draw(
    'tray-win-' + theme,
    64,
    '<rect x="3" y="3" width="26" height="26" rx="7" fill="' +
      background +
      '"/><path d="' +
      path +
      '" fill="' +
      foreground +
      '"/>',
  )
}
draw(
  'icon',
  1024,
  '<rect x="2" y="2" width="28" height="28" rx="7" fill="#000"/><path d="' + path + '" fill="#fff"/>',
)
draw(
  'tray-win',
  64,
  '<rect x="3" y="3" width="26" height="26" rx="7" fill="#fff"/><path d="' + path + '" fill="#000"/>',
)
draw('tray', 64, '<path d="' + path + '" transform="translate(-4 -4) scale(1.25)" fill="#191923"/>')
draw(
  'active',
  64,
  '<circle cx="16" cy="16" r="13" fill="#e32636"/><rect x="11" y="11" width="10" height="10" rx="2" fill="#fff"/>',
)
writeFileSync('dist/icon.ico', await pngToIco('dist/icon.png'))
