// L'interface seule, dans Chromium, avec un faux Rust et de fausses collections : pour voir une page ou une taille de fenêtre sans
// Windows ni compilation. Ne remplace pas scenario.mjs, qui conduit la vraie appli.
//   node essais/apercu.mjs sortie/            photographie les écrans principaux
//   PHOTOS=dossier  des .jpg à montrer (sinon des aplats de couleur)    PLAYWRIGHT=chemin du module, s'il n'est pas installé ici
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';

const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT || 'playwright');
const UI = path.join(import.meta.dirname, '..', 'ui');
const CSP = JSON.parse(fs.readFileSync(path.join(UI, '..', 'tauri.conf.json'), 'utf8')).app.security.csp;
const TYPES = { html: 'text/html', js: 'text/javascript', css: 'text/css', svg: 'image/svg+xml', woff2: 'font/woff2' };

/** Largeur et hauteur d'un JPEG, lues dans son en-tête. */
function taille(f) {
  const b = fs.readFileSync(f);
  for (let i = 2; i < b.length;) {
    if (b[i] !== 0xff) return [3, 2];
    if (b[i + 1] >= 0xc0 && b[i + 1] <= 0xc3) return [b.readUInt16BE(i + 7), b.readUInt16BE(i + 5)];
    i += 2 + b.readUInt16BE(i + 2);
  }
  return [3, 2];
}
const dossier = process.env.PHOTOS;
const fichiers = dossier ? fs.readdirSync(dossier).filter(f => /\.jpe?g$/i.test(f)).sort().map(f => ({ f: path.join(dossier, f), wh: taille(path.join(dossier, f)) }))
  : Array.from({ length: 60 }, (_, i) => ({ teinte: (i * 47) % 360, wh: i % 4 === 3 ? [2, 3] : [3, 2] }));
const du = theme => {
  const l = fichiers.map((x, i) => i).filter(i => fichiers[i].f && path.basename(fichiers[i].f).startsWith(theme));
  return l.length ? l : fichiers.map((_, i) => i);
};

/** Le faux Rust, dans la page. `D` : les collections, avec leurs photos. */
function fauxRust(D) {
  const at = new Map(), ecoute = [];
  for (const s of D.shoots) for (const p of [...s.raws, ...s.exports]) at.set(p.key, p);
  window.__appels = ecoute;
  const total = s => s.raws.length + s.exports.length;
  const carte = s => ({ rel: s.rel, title: s.title, category: s.category, date: s.date, mtime: s.mtime, newest: 1, sig: `${s.rel}${total(s)}`, cover: s.cover,
    cover_ratio: s.cover_ratio, cover_pos: s.cover_pos, n_exports: s.exports.length, n_raws: s.raws.length, n_videos: s.videos.length,
    n_kept: s.raws.filter(p => p.flag === 1).length, n_todo: (s.raws.length ? s.raws : s.exports).filter(p => !p.flag).length, n_online: 0, unread: {} });
  const cartes = [{ path: 'E:\\', name: 'Carte (E:)', dcim: true }];
  const F = {
    get_home: () => ({ root: D.vide ? null : 'D:\\Photos', missing: D.absent || null, shoots: D.vide ? [] : D.shoots.map(carte), unread: {}, notice: null, novice: !!D.novice, version: '0.5.0' }),
    get_shoot: ({ rel }) => {
      const s = D.shoots.find(x => x.rel === rel);
      return structuredClone({ ...carte(s), raws: s.raws, exports: s.exports, videos: s.videos, lightroom: true, lightcraft: true });
    },
    get_favorites: () => structuredClone(D.shoots.flatMap(s => [...s.exports, ...s.raws].filter(p => p.fav))),
    mark_photos: ({ marks }) => marks.map(m => {
      const p = at.get(m.key), was = { fav: p.fav, flag: p.flag, stars: p.stars };
      for (const k of ['fav', 'flag', 'stars']) if (m[k] != null) p[k] = m[k];
      return { was, now: { fav: p.fav, flag: p.flag, stars: p.stars } };
    }),
    get_notes: ({ raws }) => raws.map(r => (at.has(r) ? { stars: at.get(r).stars, developed: at.get(r).developed } : null)),
    set_shoot: a => {
      const s = D.shoots.find(x => x.rel === a.rel);
      if (a.title != null) s.title = a.title || s.rel.split('/').pop();
      if (a.category != null) s.category = a.category;
      if (a.cover) Object.assign(s, { cover: a.cover, cover_pos: a.pos });
    },
    progress: () => [100, 100, null], lightroom_open: () => [false, false], cache_size: () => 734e6, clear_cache: () => 0,
    get_info: ({ rel }) => (rel.length % 7 ? { exposure: 1 / 1000, aperture: 5.6, iso: 400, focal: 412, lens: 'FE 200-600mm F5.6-6.3 G OSS', date: at.get(rel)?.date } : null),
    pick_folder: () => null, pick_copy: () => null, copy_progress: () => [0, 0], clip_files: ({ rels }) => rels.length,
    open_lightroom: ({ rel }) => ({ folder: rel, classic: false, running: true, elsewhere: 0 }), open_lightcraft: () => ({ running: false, rated: 3, kept: 0, elsewhere: 0, failed: 0 }),
    import_cards: () => (D.sansCarte ? [] : cartes), import_progress: () => ({ read: 0, to_read: 0, photos: 12, to_copy: 40, bytes: 3e8, all_bytes: 1e9 }),
    import_open: () => ({ id: 1, path: 'E:\\', name: 'Carte (E:)', items: structuredClone(D.carte), left: {}, unread: [] }),
    import_check: ({ name }) => { if (!name) throw ''; return { path: `D:\\Photos\\${name}`, name, exists: false, free: 9e11 }; },
    import_run: ({ items }) => new Promise(r => setTimeout(() => r({ rel: D.shoots[0].rel, name: 'Essai', done: items, copied: items.length, already: 0, failures: [], renamed: [], kept: [], halted: null }), 1500)),
  };
  window.__TAURI__ = { core: { invoke: async (cmd, a = {}) => { ecoute.push([cmd, a]); return F[cmd]?.(a); } }, event: { listen: async () => () => {} } };
}

const z = (n, l = 2) => String(n).padStart(l, '0');
/** De fausses collections : [titre, catégorie, jour, thème des photos, RAW, exports, part triée]. */
export function donnees() {
  const liste = [
    ['Meeting aérien', 'Spotting', '2026:12:12', 'Airplane', 96, 24, .7], ['Finale régionale', 'Football', '2026:11:28', 'Football', 72, 14, 1],
    ['Port au petit matin', 'Paysage', '2026:11:13', 'Boat', 48, 0, .3], ['Oiseaux de l’étang', 'Nature', '2026:10:04', 'Bird', 60, 11, .5],
    ['Vieux châteaux', 'Voyage', '2026:08:19', 'Castle', 40, 26, 1], ['Jardin botanique', 'Nature', '2026:06:02', 'Flower', 52, 0, 0],
    ['Trains de nuit', 'Voyage', '2026:03:21', 'Train', 38, 9, .2], ['Aérodrome', 'Spotting', '2025:09:14', 'Airplane', 64, 18, 1],
    ['Tournoi en salle', 'Football', '2025:05:18', 'Football', 30, 12, 1], ['Régate', 'Paysage', '2025:04:06', 'Boat', 44, 20, .9],
    ['Printemps', 'Nature', '2025:03:30', 'Flower', 26, 8, 1], ['Week-end en ville', '', '2025:02:15', 'Castle', 0, 26, 0],
  ];
  const images = {};
  const shoots = liste.map(([title, category, jour, theme, nr, ne, part], n) => {
    const rel = `${jour.replaceAll(':', '-')} ${title}`, pris = du(theme), dbl = i => pris[(i * 5 + n) % pris.length];
    const photo = (i, ext) => {
      const im = dbl(i), name = `DSC0${1200 + n * 300 + i}`, src = ext === 'jpg' ? `${rel}/export/${name}.jpg` : `${rel}/${name}.${ext}`, r = (i * 7919 + n) % 100 / 100;
      images[src] = im;
      const [w, h] = fichiers[im].wh, trie = i < nr * part;
      return { key: src, src, full: src, name, version: 1, id: `${name}|1`, w: w * 6, h: h * 6, files: { [ext === 'jpg' ? 'jpg' : 'raw']: src }, fav: trie && r > .85,
        flag: !trie ? 0 : r > .6 ? 1 : r < .35 ? 2 : 0, stars: trie && r > .6 ? 1 + Math.floor(r * 12) % 5 : 0, developed: trie && r > .75, real: null, unreadable: null,
        shoot: title, shoot_rel: rel, date: `${jour} ${z(9 + Math.floor(i / 20))}:${z((i % 9 > 5 ? i - i % 3 : i) % 60)}:${z(i % 9 > 5 ? 10 + i % 3 : (i * 13) % 60)}` }; // une rafale de trois, de temps en temps
    };
    const raws = Array.from({ length: nr }, (_, i) => photo(i, 'arw'));
    const exports = Array.from({ length: ne }, (_, i) => photo(i * 3 % (nr || ne), 'jpg'));
    for (const e of exports) { const r = raws.find(p => p.name === e.name); if (r) { r.files.jpg = e.src; e.files.raw = r.src; } }
    const cover = (exports[0] ?? raws[0]).src;
    return { rel, title, category, date: `${jour} 09:00:00`, mtime: 1.79e9, raws, exports: [...new Map(exports.map(e => [e.key, e])).values()], cover, cover_ratio: fichiers[images[cover]].wh[0] / fichiers[images[cover]].wh[1], cover_pos: null,
      videos: n % 5 ? [] : [{ name: 'C0012.MP4', rel: `${rel}/C0012.MP4`, size: 812e6 }, { name: 'C0013.MP4', rel: `${rel}/clips/C0013.MP4`, size: 2.4e9 }] };
  });
  const carte = Array.from({ length: 70 }, (_, i) => ({ name: `DSC0${5200 + i}`, rel: `DCIM/100MSDCF/DSC0${5200 + i}.ARW`, size: 33e6, mtime: 1.79e9 + i, date: `2026:12:${i < 30 ? 24 : 26} 10:${z(i % 60)}:00`,
    w: fichiers[i % fichiers.length].wh[0], h: fichiers[i % fichiers.length].wh[1], thumb: true, video: false, kinds: i % 3 ? 'RAW' : 'RAW + JPEG', known: i < 8 ? '2026-12-12 Meeting aérien' : null, missing: [] }));
  return { shoots, carte, images };
}

/** Une page prête. `reglages` : ce que l'appli a retenu (localStorage) ; `D` : à changer avant d'ouvrir. */
export async function ouvre({ largeur = 1400, hauteur = 900, echelle = 1, langue = 'fr', reglages = {}, D = donnees(), sombre = true, hash = '', ...autres } = {}) {
  const nav = await chromium.launch(), ctx = await nav.newContext({ viewport: { width: largeur, height: hauteur }, deviceScaleFactor: echelle, locale: langue === 'fr' ? 'fr-FR' : 'en-GB',
    colorScheme: sombre ? 'dark' : 'light', ...autres });
  const page = await ctx.newPage(), erreurs = [];
  page.on('pageerror', e => erreurs.push(String(e)));
  page.on('console', m => m.type() === 'error' && erreurs.push(m.text()));
  await ctx.route('http://tauri.localhost/**', r => {
    const f = path.join(UI, new URL(r.request().url()).pathname.replace(/^\/$/, '/index.html'));
    if (!fs.existsSync(f)) return r.fulfill({ status: 404 });
    r.fulfill({ body: fs.readFileSync(f), contentType: TYPES[f.split('.').pop()] ?? 'text/plain', headers: f.endsWith('.html') ? { 'content-security-policy': `${CSP}; script-src 'self' 'unsafe-inline'` } : {} });
  });
  await ctx.route('http://img.localhost/**', r => {
    const [, kind, ...reste] = new URL(r.request().url()).pathname.split('/'), rel = decodeURIComponent(reste.join('/'));
    const x = fichiers[kind === 'c' ? +reste[1] % fichiers.length : D.images[rel] ?? 0];
    r.fulfill(x.f ? { path: x.f, contentType: 'image/jpeg' } : { contentType: 'image/svg+xml',
      body: `<svg xmlns="http://www.w3.org/2000/svg" width="${x.wh[0] * 400}" height="${x.wh[1] * 400}"><rect width="100%" height="100%" fill="hsl(${x.teinte} 35% 45%)"/><circle cx="50%" cy="45%" r="18%" fill="hsl(${x.teinte} 45% 70%)"/></svg>` });
  });
  await page.addInitScript(l => { if (!sessionStorage.pret) { Object.assign(localStorage, l); sessionStorage.pret = 1; } }, { lang: langue, lrHelp: 'true', sorted: '1', ...reglages });
  await page.addInitScript(fauxRust, { ...D, images: undefined });
  await page.goto(`http://tauri.localhost/${hash}`);
  await page.waitForTimeout(500);
  return { nav, page, erreurs, D };
}

if (process.argv[1] === import.meta.filename) {
  const sortie = process.argv[2] ?? 'apercu', { nav, page, erreurs, D } = await ouvre({ echelle: 2 });
  fs.mkdirSync(sortie, { recursive: true });
  const photo = async nom => (await page.waitForTimeout(700), page.screenshot({ path: path.join(sortie, `${nom}.png`) }));
  await photo('1-accueil');
  await page.goto(`http://tauri.localhost/#/s/${encodeURIComponent(D.shoots[0].rel)}`);
  await page.click('[data-tab=raws]');
  await photo('2-collection');
  await page.click('[data-mode=square]');
  await photo('3-grille-carree');
  await page.click('.tile >> nth=8');
  await page.keyboard.press('i');
  await photo('4-photo');
  await page.goto('http://tauri.localhost/#/importer');
  await photo('5-import');
  await nav.close();
  if (erreurs.length) throw new Error(erreurs.join('\n'));
}
