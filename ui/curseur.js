'use strict';
// Le curseur des sélecteurs (onglets, filtres, pages, réglages) : une pastille qui glisse d'un choix à l'autre.
// Deux ressorts, un par bord : le bord avant part plus vite que l'autre, la pastille s'étire puis se pose, en moins d'une demi-seconde.
// Le choix en cours reste celui du bouton (aria-pressed, aria-current) : le curseur le suit, il ne décide de rien.

const calm = matchMedia('(prefers-reduced-motion: reduce)');
const sliders = new Map(); // sélecteur → { snap, stop }

function slider(el) {
  const thumb = Object.assign(document.createElement('i'), { className: 'thumb', ariaHidden: 'true' });
  let left = 0, right = 0, vl = 0, vr = 0, frame = 0, placed = false;
  const chosen = () => el.querySelector('[aria-pressed="true"], [aria-current="page"]');
  const put = () => {
    const speed = Math.abs(vl + vr) / 2;
    thumb.style.width = `${Math.max(8, right - left)}px`;
    thumb.style.transform = `translateX(${left}px) scaleY(${1 - Math.min(.16, speed / 7000)})`;
  };
  const stop = () => {
    cancelAnimationFrame(frame);
    frame = 0;
  };
  // sans mouvement : première apparition, fenêtre redimensionnée, animations coupées dans Windows
  const snap = () => {
    stop();
    const b = chosen();
    placed = !!b?.offsetWidth; // caché : placé quand il s'affiche (sa taille change)
    thumb.hidden = !b;
    if (!placed) return;
    left = b.offsetLeft;
    right = left + b.offsetWidth;
    vl = vr = 0;
    thumb.style.top = `${b.offsetTop}px`;
    thumb.style.height = `${b.offsetHeight}px`;
    put();
  };
  const go = () => {
    const b = chosen();
    if (!b || !placed || calm.matches) return snap();
    const a = b.offsetLeft, z = a + b.offsetWidth, toRight = a > left;
    if (!frame && a === left && z === right) return;
    stop();
    let before = performance.now();
    const step = now => {
      const dt = Math.min(.032, Math.max(0, now - before) / 1000) / 4;
      before = now;
      for (let k = 0; k < 4; k++) { // quatre petits pas par image : stable même quand l'affichage saccade
        vl += ((a - left) * (toRight ? 230 : 520) - vl * (toRight ? 26 : 36)) * dt;
        vr += ((z - right) * (toRight ? 520 : 230) - vr * (toRight ? 36 : 26)) * dt;
        left += vl * dt;
        right += vr * dt;
      }
      if (Math.abs(a - left) + Math.abs(z - right) < .3 && Math.abs(vl) + Math.abs(vr) < 4) return snap();
      put();
      frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
  };
  el.prepend(thumb);
  el.classList.add('slides');
  const sizes = new ResizeObserver(snap), choices = new MutationObserver(go);
  sizes.observe(el);
  choices.observe(el, { subtree: true, attributeFilter: ['aria-pressed', 'aria-current'] });
  snap();
  sliders.set(el, () => {
    stop();
    sizes.disconnect();
    choices.disconnect();
  });
}

// À appeler après avoir ajouté des sélecteurs à la page (voir glass). Ceux qui en sont partis sont oubliés.
function slide() {
  for (const [el, forget] of sliders) if (!el.isConnected) {
    forget();
    sliders.delete(el);
  }
  for (const el of document.querySelectorAll('.tabs, .filters, .places')) if (!sliders.has(el)) slider(el);
}

// Une vue sort, la suivante entre, du côté où va le curseur. Seules les photos visibles sortent, en copie : la grille est déjà la nouvelle.
const PASS = { duration: 420, easing: 'cubic-bezier(.22, .9, .24, 1)' };
function pass(grid, way, draw) {
  if (calm.matches) return draw();
  const wrap = grid.parentElement, box = wrap.getBoundingClientRect();
  const old = Object.assign(document.createElement('div'), { className: `${grid.className} leaving`, inert: true });
  for (const el of grid.children) {
    const r = el.getBoundingClientRect();
    if (r.bottom < 0 || r.top > innerHeight) continue;
    const copy = el.cloneNode(true);
    delete copy.dataset.i; // elle ne désigne plus une photo de la liste
    copy.style.cssText += `;position:absolute;margin:0;left:${r.left - box.left}px;top:${r.top - box.top}px;width:${r.width}px;height:${r.height}px`;
    old.append(copy);
  }
  draw();
  wrap.querySelector('.leaving')?.remove(); // un second clic avant la fin
  for (const a of grid.getAnimations()) a.cancel();
  wrap.append(old);
  wrap.classList.add('passing');
  const done = () => {
    old.remove();
    if (!wrap.querySelector('.leaving')) wrap.classList.remove('passing');
  };
  old.animate([{ transform: 'none' }, { transform: `translateX(${-way * 100}%)` }], { ...PASS, fill: 'forwards' }).finished.then(done, done);
  grid.animate([{ transform: `translateX(${way * 100}%)` }, { transform: 'none' }], PASS);
}
