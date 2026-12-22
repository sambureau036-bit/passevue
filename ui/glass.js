'use strict';
// Le verre des barres et des menus : chaque élément .glass déforme, sur ses bords, ce qui passe dessous.
// Un filtre SVG par élément, à sa taille exacte : une carte de déplacement (rouge = x, vert = y, 128 = immobile).
// WebView2 (Chromium) accepte ce filtre dans backdrop-filter ; style.css garde un flou simple tant qu'il n'est pas prêt.

const LENS = { bezel: 18, scale: 64, blur: 7 };
const lenses = new Map(); // élément → { filter, timer }
const lensBox = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
lensBox.setAttribute('width', 0);
lensBox.setAttribute('height', 0);
lensBox.style.position = 'absolute';
lensBox.ariaHidden = 'true';
document.body.append(lensBox);

function lensMap(w, h, r) {
  const c = Object.assign(document.createElement('canvas'), { width: w, height: h }), g = c.getContext('2d');
  const im = g.createImageData(w, h), bezel = Math.min(LENS.bezel, h / 2.6);
  for (let y = 0, i = 0; y < h; y++) for (let x = 0; x < w; x++, i += 4) {
    const cx = x + .5 - w / 2, cy = y + .5 - h / 2;
    const qx = Math.abs(cx) - (w / 2 - r), qy = Math.abs(cy) - (h / 2 - r);
    const corner = Math.hypot(Math.max(qx, 0), Math.max(qy, 0));
    const depth = r - (corner || Math.max(qx, qy)); // distance au bord, vers l'intérieur
    const t = Math.max(0, 1 - Math.max(depth, 0) / bezel), bend = t * t * (3 - 2 * t) * 127;
    const nx = corner ? Math.max(qx, 0) / corner : qx > qy ? 1 : 0, ny = corner ? Math.max(qy, 0) / corner : qx > qy ? 0 : 1;
    im.data[i] = 128 - nx * Math.sign(cx) * bend;
    im.data[i + 1] = 128 - ny * Math.sign(cy) * bend;
    im.data[i + 2] = 128;
    im.data[i + 3] = 255;
  }
  g.putImageData(im, 0, 0);
  return c.toDataURL();
}

let lensId = 0;
function grind(el) {
  const it = lenses.get(el), w = el.offsetWidth, h = el.offsetHeight;
  if (!it || !w || !h) return; // caché : refait quand il s'affiche (sa taille change)
  const r = Math.min(parseFloat(getComputedStyle(el).borderRadius) || 0, w / 2, h / 2), id = `lens${++lensId}`;
  it.filter?.remove();
  lensBox.insertAdjacentHTML('beforeend', `<filter id="${id}" x="0" y="0" width="${w}" height="${h}" filterUnits="userSpaceOnUse" color-interpolation-filters="sRGB">
    <feGaussianBlur in="SourceGraphic" stdDeviation="${LENS.blur}" result="soft"/>
    <feImage href="${lensMap(w, h, r)}" x="0" y="0" width="${w}" height="${h}" preserveAspectRatio="none" result="map"/>
    <feDisplacementMap in="soft" in2="map" scale="${LENS.scale}" xChannelSelector="R" yChannelSelector="G"/></filter>`);
  it.filter = lensBox.lastElementChild;
  el.style.setProperty('--lens', `url(#${id})`);
}

// Taille changée (fenêtre, barre qui se déplie) : flou simple pendant le mouvement, réfraction refaite une fois posé.
const lensResize = new ResizeObserver(entries => {
  for (const { target } of entries) {
    const it = lenses.get(target);
    if (!it) continue;
    target.style.removeProperty('--lens');
    clearTimeout(it.timer);
    it.timer = setTimeout(grind, 90, target);
  }
});

// À appeler après avoir ajouté des éléments .glass à la page. Ceux qui en sont partis sont oubliés.
function glass() {
  for (const [el, it] of lenses) {
    if (el.isConnected) continue;
    lensResize.unobserve(el);
    clearTimeout(it.timer);
    it.filter?.remove();
    lenses.delete(el);
  }
  for (const el of document.querySelectorAll('.glass')) {
    if (lenses.has(el)) continue;
    lenses.set(el, { filter: null, timer: 0 });
    lensResize.observe(el);
  }
}
