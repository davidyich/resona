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

// Development channel: the canonical mark on a drafting-blue tile. Keep the
// fine construction lines out of small representations so the mark stays clear.
function blueprint(compact = false) {
  // Bend the grid only in the bevel, as if seen through a curved glass edge.
  const grid = [6, 11, 16, 21, 26]
    .map((p) => {
      const edge = p + (16 - p) * 0.31
      const bend = p + (16 - p) * 0.04
      return `M${edge} 2C${bend} 2.65 ${p} 3.25 ${p} 5V27C${p} 28.75 ${bend} 29.35 ${edge} 30
            M2 ${edge}C2.65 ${bend} 3.25 ${p} 5 ${p}H27C28.75 ${p} 29.35 ${bend} 30 ${edge}`
    })
    .join('')
  return `
    <defs>
      <rect id="tileShape" x="2" y="2" width="28" height="28" rx="7"/>
      <clipPath id="tileClip"><rect x="2" y="2" width="28" height="28" rx="7"/></clipPath>
      <clipPath id="frostClip"><path d="${path}"/></clipPath>
      <linearGradient id="paper" x1=".26" y1="0" x2=".64" y2="1">
        <stop stop-color="#55b5ff"/><stop offset=".46" stop-color="#4497fa"/><stop offset="1" stop-color="#406ff1"/>
      </linearGradient>
      <linearGradient id="edge" x1=".08" y1="0" x2=".92" y2="1">
        <stop stop-color="#ecffff"/><stop offset=".23" stop-color="#abecff"/>
        <stop offset=".5" stop-color="#7ed6ff" stop-opacity=".18"/>
        <stop offset=".82" stop-color="#9dcbff"/><stop offset="1" stop-color="#effaff"/>
      </linearGradient>
      <linearGradient id="frost" x1=".15" y1="0" x2=".9" y2="1">
        <stop stop-color="#fff" stop-opacity=".91"/><stop offset=".36" stop-color="#e4f5ff" stop-opacity=".69"/>
        <stop offset=".62" stop-color="#f8fbff" stop-opacity=".84"/><stop offset="1" stop-color="#c5e8ff" stop-opacity=".63"/>
      </linearGradient>
      <linearGradient id="facet" x1="0" y1="0" x2="1" y2="1">
        <stop stop-color="#fff"/><stop offset=".38" stop-color="#dcf4ff"/>
        <stop offset=".56" stop-color="#a8d7ff"/><stop offset=".8" stop-color="#ffffff"/>
        <stop offset="1" stop-color="#d4f5ff"/>
      </linearGradient>
      <filter id="soft" x="-35%" y="-35%" width="170%" height="170%">
        <feGaussianBlur stdDeviation=".52"/>
      </filter>
      <filter id="contact"><feGaussianBlur stdDeviation=".15"/></filter>
    </defs>
    <use href="#tileShape" fill="url(#paper)"/>
    <g clip-path="url(#tileClip)">
      ${
        compact
          ? ''
          : `
      <g fill="none">
        <path d="${grid}" stroke="#225ca8" stroke-width=".11" opacity=".16" transform="translate(0 .075)"/>
        <path d="${grid}" stroke="#cff5ff" stroke-width=".13" opacity=".38"/>
        <use href="#tileShape" stroke="#164fce" stroke-width="2.95" filter="url(#soft)" opacity=".48"/>
        <use href="#tileShape" stroke="url(#edge)" stroke-width="1.6" filter="url(#soft)" opacity=".94"/>
        <rect x="2.52" y="2.52" width="26.96" height="26.96" rx="6.48" stroke="url(#edge)" stroke-width=".33" filter="url(#contact)" opacity=".72"/>
      </g>`
      }
      <path d="M2.42 12Q2.02 2.16 10.96 2.43C5.85 2.96 3.08 4.48 2.42 12Z
               M29.58 20Q29.98 29.84 21.04 29.57C26.15 29.04 28.92 27.52 29.58 20Z"
        fill="url(#edge)" opacity=".78" filter="url(#contact)"/>
      <path d="${path}" transform="translate(0 .64)" fill="#1846b7" opacity=".43" filter="url(#soft)"/>
      <path d="${path}" transform="translate(0 .18)" stroke="#195ca8" stroke-width=".22" fill="none" opacity=".82" filter="url(#contact)"/>
      <g clip-path="url(#frostClip)">
        <use href="#tileShape" fill="url(#paper)"/>
        ${compact ? '' : `<path d="${grid}" fill="none" stroke="#e8faff" stroke-width=".22" opacity=".45" transform="translate(.1 .18)" filter="url(#contact)"/>`}
        <path d="${path}" fill="url(#frost)"/>
        <path d="${path}" fill="none" stroke="url(#facet)" stroke-width="1.65" filter="url(#soft)" opacity=".78"/>
        <path d="${path}" fill="none" transform="translate(0 .22)" stroke="#fff" stroke-width=".29" filter="url(#contact)" opacity=".86"/>
      </g>
      <path d="${path}" fill="none" stroke="url(#facet)" stroke-width="${compact ? 0.52 : 0.12}"/>
    </g>
    <rect x="2.075" y="2.075" width="27.85" height="27.85" rx="6.925" fill="none" stroke="url(#edge)" stroke-width=".15"/>`
}
const testBadge =
  '<circle cx="25" cy="25" r="6" fill="#e32636" stroke="#417bef" stroke-width="1.5"/><rect x="22.5" y="22.5" width="5" height="5" rx=".8" fill="#fff"/>'
draw('icon-test', 1024, blueprint())
draw('icon-test-recording', 1024, blueprint() + testBadge)
draw('tray-test', 64, blueprint(true))
draw('tray-test-recording', 64, blueprint(true) + testBadge)
// Dedicated small ICO representations avoid reducing the construction grid
// into noisy pixels at taskbar and title-bar sizes.
const testIcoFiles = [16, 24, 32, 48, 64, 256].map((size) => {
  const name = 'icon-test-' + size
  draw(name, size, blueprint(size <= 48))
  return 'dist/' + name + '.png'
})
writeFileSync('dist/icon-test.ico', await pngToIco(testIcoFiles))
