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
draw(
  'icon',
  1024,
  '<rect x="2" y="2" width="28" height="28" rx="7" fill="#353638"/><path d="' +
    path +
    '" fill="#fff"/>',
)
draw(
  'tray-win',
  64,
  '<path d="' +
    path +
    '" transform="translate(-4 -4) scale(1.25)" stroke="#171717" stroke-width="1.25" fill="#ffffff"/>',
)
draw('tray', 64, '<path d="' + path + '" transform="translate(-4 -4) scale(1.25)" fill="#191923"/>')
draw(
  'active',
  64,
  '<circle cx="16" cy="16" r="13" fill="#fa4449"/><rect x="11" y="11" width="10" height="10" rx="2" fill="#fff"/>',
)
writeFileSync('dist/icon.ico', await pngToIco('dist/icon.png'))
