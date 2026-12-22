// Refait icon.ico depuis les deux dessins : ui/logo.svg (40 px et plus) et petit.svg, simplifié (16 à 32 px) ; et installateur/cote.bmp,
// l'image de ses pages d'accueil et de fin.
//   node icons/icone.mjs     (demande Playwright)
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';

const { chromium } = createRequire(import.meta.url)('playwright');
const ici = import.meta.dirname, dessin = f => `data:image/svg+xml;base64,${fs.readFileSync(path.join(ici, f)).toString('base64')}`;
const navigateur = await chromium.launch(), page = await navigateur.newPage();
const images = [];
// 32 en premier : Tauri donne la première image à la fenêtre, donc à la barre des tâches
for (const t of [32, 16, 20, 24, 40, 48, 64, 128, 256]) {
  await page.setViewportSize({ width: t, height: t });
  await page.setContent(`<body style="margin:0"><img style="display:block" width="${t}" height="${t}" src="${dessin(t <= 32 ? 'petit.svg' : '../ui/logo.svg')}">`);
  images.push([t, await page.screenshot({ omitBackground: true })]);
}
// cote.bmp : 164 × 314, la taille de NSIS ; dessinée au double, Windows la réduit ou l'agrandit selon l'écran
const [L, H] = [328, 628];
await page.setViewportSize({ width: L, height: H });
await page.setContent(`<body style="margin:0;height:${H}px;background:linear-gradient(#b8305a,#f2603f 55%,#ffb35c);display:grid;place-items:center">
  <img width="236" height="236" src="${dessin('../ui/logo.svg')}" style="filter:drop-shadow(0 14px 26px rgb(90 16 40/.45))">`);
const pixels = await page.evaluate(async ([src, l, h]) => {
  const im = new Image();
  im.src = src;
  await im.decode();
  const c = new OffscreenCanvas(l, h).getContext('2d');
  c.drawImage(im, 0, 0);
  return [...c.getImageData(0, 0, l, h).data];
}, [`data:image/png;base64,${(await page.screenshot()).toString('base64')}`, L, H]);
await navigateur.close();
const bmp = Buffer.alloc(54 + L * H * 3); // 24 bits, sans compression ; L * 3 est un multiple de 4, donc sans remplissage
bmp.write('BM');
bmp.writeUInt32LE(bmp.length, 2);
bmp.writeUInt32LE(54, 10);
bmp.writeUInt32LE(40, 14);
bmp.writeInt32LE(L, 18);
bmp.writeInt32LE(H, 22);
bmp.writeUInt16LE(1, 26);
bmp.writeUInt16LE(24, 28);
bmp.writeUInt32LE(L * H * 3, 34);
for (let y = 0; y < H; y++) for (let x = 0; x < L; x++) for (let k = 0; k < 3; k++)
  bmp[54 + ((H - 1 - y) * L + x) * 3 + k] = pixels[(y * L + x) * 4 + 2 - k]; // de bas en haut, bleu d'abord
fs.writeFileSync(path.join(ici, '../installateur/cote.bmp'), bmp);

const tete = Buffer.alloc(6 + 16 * images.length);
tete.writeUInt16LE(1, 2);
tete.writeUInt16LE(images.length, 4);
let place = tete.length;
images.forEach(([t, png], i) => {
  const e = 6 + 16 * i;
  tete.writeUInt8(t % 256, e);
  tete.writeUInt8(t % 256, e + 1);
  tete.writeUInt16LE(1, e + 4);
  tete.writeUInt16LE(32, e + 6);
  tete.writeUInt32LE(png.length, e + 8);
  tete.writeUInt32LE(place, e + 12);
  place += png.length;
});
fs.writeFileSync(path.join(ici, 'icon.ico'), Buffer.concat([tete, ...images.map(([, png]) => png)]));
