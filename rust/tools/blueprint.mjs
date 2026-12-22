// Rust Test keeps the B3 construction grid and mark with a green glass palette.
// Run with --update-art only to regenerate the PNGs embedded by Cargo.
import { Resvg } from '@resvg/resvg-js'
import pngToIco from 'png-to-ico'
import { mkdirSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import mark from '../../assets/mark.json' with { type: 'json' }

const { path } = mark
const dist = new URL('../../dist/', import.meta.url)
mkdirSync(dist, { recursive: true })

function render(size, body) {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 32 32">${body}</svg>`
  return new Resvg(svg).render().asPng()
}

function emit(name, bytes) {
  const file = fileURLToPath(new URL(name, dist))
  writeFileSync(file, bytes)
  return file
}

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
        <stop stop-color="#47de99"/><stop offset=".46" stop-color="#16bf71"/><stop offset="1" stop-color="#049759"/>
      </linearGradient>
      <linearGradient id="edge" x1=".08" y1="0" x2=".92" y2="1">
        <stop stop-color="#f0fffa"/><stop offset=".23" stop-color="#adffda"/>
        <stop offset=".5" stop-color="#78fabb" stop-opacity=".18"/>
        <stop offset=".82" stop-color="#8eeac1"/><stop offset="1" stop-color="#effff8"/>
      </linearGradient>
      <linearGradient id="frost" x1=".15" y1="0" x2=".9" y2="1">
        <stop stop-color="#fff" stop-opacity=".91"/><stop offset=".36" stop-color="#e3fff1" stop-opacity=".69"/>
        <stop offset=".62" stop-color="#f7fffa" stop-opacity=".84"/><stop offset="1" stop-color="#baffdb" stop-opacity=".63"/>
      </linearGradient>
      <linearGradient id="facet" x1="0" y1="0" x2="1" y2="1">
        <stop stop-color="#fff"/><stop offset=".38" stop-color="#dcfff0"/>
        <stop offset=".56" stop-color="#9bf7c5"/><stop offset=".8" stop-color="#ffffff"/>
        <stop offset="1" stop-color="#d4ffe5"/>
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
        <path d="${grid}" stroke="#00733e" stroke-width=".11" opacity=".16" transform="translate(0 .075)"/>
        <path d="${grid}" stroke="#cdffe0" stroke-width=".13" opacity=".38"/>
        <use href="#tileShape" stroke="#007844" stroke-width="2.95" filter="url(#soft)" opacity=".48"/>
        <use href="#tileShape" stroke="url(#edge)" stroke-width="1.6" filter="url(#soft)" opacity=".94"/>
        <rect x="2.52" y="2.52" width="26.96" height="26.96" rx="6.48" stroke="url(#edge)" stroke-width=".33" filter="url(#contact)" opacity=".72"/>
      </g>`
      }
      <path d="M2.42 12Q2.02 2.16 10.96 2.43C5.85 2.96 3.08 4.48 2.42 12Z
               M29.58 20Q29.98 29.84 21.04 29.57C26.15 29.04 28.92 27.52 29.58 20Z"
        fill="url(#edge)" opacity=".78" filter="url(#contact)"/>
      <path d="${path}" transform="translate(0 .64)" fill="#006234" opacity=".43" filter="url(#soft)"/>
      <path d="${path}" transform="translate(0 .18)" stroke="#007440" stroke-width=".22" fill="none" opacity=".82" filter="url(#contact)"/>
      <g clip-path="url(#frostClip)">
        <use href="#tileShape" fill="url(#paper)"/>
        ${compact ? '' : `<path d="${grid}" fill="none" stroke="#e8fff4" stroke-width=".22" opacity=".45" transform="translate(.1 .18)" filter="url(#contact)"/>`}
        <path d="${path}" fill="url(#frost)"/>
        <path d="${path}" fill="none" stroke="url(#facet)" stroke-width="1.65" filter="url(#soft)" opacity=".78"/>
        <path d="${path}" fill="none" transform="translate(0 .22)" stroke="#fff" stroke-width=".29" filter="url(#contact)" opacity=".86"/>
      </g>
      <path d="${path}" fill="none" stroke="url(#facet)" stroke-width="${compact ? 0.52 : 0.12}"/>
    </g>
    <rect x="2.075" y="2.075" width="27.85" height="27.85" rx="6.925" fill="none" stroke="url(#edge)" stroke-width=".15"/>`
}
const testBadge =
  '<circle cx="25" cy="25" r="6" fill="#e32636" stroke="#0bb668" stroke-width="1.5"/><rect x="22.5" y="22.5" width="5" height="5" rx=".8" fill="#fff"/>'

const large = blueprint()
const small = blueprint(true)
emit('icon-gpui.png', render(1024, large))
const sizes = [16, 24, 32, 48, 64, 256].map(size =>
  emit(`icon-gpui-${size}.png`, render(size, size <= 64 ? small : large))
)
emit('icon-gpui.ico', await pngToIco(sizes))

if (process.argv.includes('--update-art')) {
  const art = new URL('../desktop/art/', import.meta.url)
  writeFileSync(new URL('test.png', art), render(256, large))
  writeFileSync(new URL('tray-test.png', art), render(64, small))
  writeFileSync(new URL('tray-test-recording.png', art), render(64, small + testBadge))
}
