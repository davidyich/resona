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
// The same black tile is used before launch, in the Dock and under the recording badge.
// A narrow reflection and a softer rim keep the edge visible against a dark desktop.
const blackTile = `
  <defs>
    <linearGradient id="tile" x2="0" y2="1">
      <stop stop-color="#1b1b1c"/>
      <stop offset="1" stop-color="#060607"/>
    </linearGradient>
    <linearGradient id="rim" x2="0" y2="1">
      <stop stop-color="#fff" stop-opacity=".33"/>
      <stop offset=".18" stop-color="#fff" stop-opacity=".09"/>
      <stop offset=".8" stop-color="#fff" stop-opacity=".06"/>
      <stop offset="1" stop-color="#fff" stop-opacity=".15"/>
    </linearGradient>
    <linearGradient id="mark" x2="0" y2="1">
      <stop stop-color="#fff"/>
      <stop offset=".3" stop-color="#f8f8f9"/>
      <stop offset="1" stop-color="#bdbdbf"/>
    </linearGradient>
    <filter id="glow"><feGaussianBlur stdDeviation=".36"/></filter>
  </defs>
  <rect x="2" y="2" width="28" height="28" rx="7" fill="url(#tile)"/>
  <g fill="none" stroke="url(#rim)">
    <rect x="2.16" y="2.16" width="27.68" height="27.68" rx="6.84"
          stroke-width=".58" opacity=".6" filter="url(#glow)"/>
    <rect x="2.1" y="2.1" width="27.8" height="27.8" rx="6.9" stroke-width=".2"/>
  </g>
  <path d="${path}" fill="url(#mark)"/>`

for (const dark of [false, true]) {
  const theme = dark ? 'dark' : 'light'
  const background = dark ? '#ffffff' : '#000000'
  const foreground = dark ? '#000000' : '#ffffff'
  const body = dark
    ? `<rect x="2" y="2" width="28" height="28" rx="7" fill="#fff"/><path d="${path}" fill="#000"/>`
    : blackTile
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
// Windows uses one system overlay badge. Change the live window icon itself
// without embedding another badge, including when small taskbar icons hide overlays.
draw(
  'icon-win-recording',
  1024,
  '<rect x="2" y="2" width="28" height="28" rx="7" fill="#e32636"/><path d="' +
    path +
    '" fill="#fff"/>',
)
draw('icon', 1024, blackTile)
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
