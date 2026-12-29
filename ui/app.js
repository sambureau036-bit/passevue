'use strict';
// Passevue — interface. Tout ce qui touche au disque passe par les commandes Rust (invoke).

const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args).catch(e => { throw fromRust(String(e)); });
const $ = (sel, el = document) => el.querySelector(sel);
const view = $('#view'), panel = $('#panel'), dock = $('#dock'), lb = $('#lb'), lbImg = $('#lbImg'), stage = $('#stage');

const S = {
  home: null, cat: '', q: '', homeScroll: 0,   // accueil
  shoot: null, favs: null, favShoot: '', tab: 'exports', filter: 'all',
  list: [],                                    // photos affichées dans la grille
  sel: new Set(), last: null,                  // sélection (clés des photos), dernière cochée
  size: 260,                                   // hauteur de rangée de la grille affichée (voir sizeKey)
  minStars: 0, dev: false,                     // filtres Lightroom : étoiles au moins, développées seulement
  exp: '',                                     // onglet RAW : '' toutes, 'yes' exportées, 'no' sans export
  tops: {}, eye: null,                         // où l'on était dans chaque onglet ; photo du haut avant de filtrer
  lb: -1, shots: [], pre: [], original: null,  // plein écran : `shots`, les photos que les flèches parcourent (S.list, ou les seules cochées), et la place dedans
  help: 0,                                     // aide de la première photo : 1 rien de trié encore, 2 première marque posée, 0 finie
  info: localStorage.info === '1',             // photo ouverte : panneau des informations (touche I)
  film: localStorage.film !== '',              // photo ouverte : pellicule
  mode: localStorage.mode || 'photo',          // grille : 'photo', chacune à ses proportions ; 'square', des cases égales
  find: '',                                    // shooting, favoris : numéros cherchés (« 9349 9351 », ou des noms collés)
};

// ---------- petits outils

const icon = (name, more = '') => `<svg class="ic${more}" aria-hidden="true"><use href="#i-${name}"/></svg>`;
// ce qui défile dans la page affichée : la fenêtre, elle, ne défile pas
const pane = () => $('.pane', view);
const scrolled = () => pane()?.scrollTop ?? 0;
const scrollPane = y => pane() && (pane().scrollTop = y);

const esc = s => String(s ?? '').replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);
// %27 : encodeURIComponent laisse passer l'apostrophe, or cette URL sert aussi dans un url('…') CSS.
// ?v= (date du fichier, ignorée par Rust) : un fichier ré-exporté sous le même nom change d'adresse, l'ancienne image
// gardée en mémoire par la fenêtre ne resservira pas.
const url = (kind, rel, v) =>
  `http://img.localhost/${kind}/${rel.split('/').map(encodeURIComponent).join('/').replace(/'/g, '%27')}${v ? `?v=${v}` : ''}`;
const cap = s => (s ? s[0].toLocaleUpperCase('fr') + s.slice(1) : '');
// « Noël » = « noel », « Cœur » = « coeur », l’apostrophe courbe = celle du clavier
const fold = s => s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase().replace(/œ/g, 'oe').replace(/æ/g, 'ae').replace(/’/g, "'");
const count = (n, word) => `${nb(n)} ${tr(`${word}|${word}s`).split('|')[+(lang === 'fr' ? n > 1 : n !== 1)]}`; // « 0 photo », mais « 0 photos » en anglais
// une écriture par langue et par forme, gardée : `toLocaleDateString` en refabrique une à chaque date, et l'accueil en écrit huit par collection
const DATES = {}, dateAs = (date, month, l) => (isNaN(date) ? String(date) : (DATES[l + month] ??= new Intl.DateTimeFormat(LOCALE[l], { day: 'numeric', month, year: 'numeric' })).format(date));
const longDate = (date, l = lang) => dateAs(date, 'long', l);
// date du dossier ou de prise de vue (« 2026:11:13 22:05:10 »), sinon date du fichier
const when = s => (s.date ? new Date(s.date.replace(/^(\d{4}):(\d\d):(\d\d) /, '$1-$2-$3T')) : new Date(s.mtime * 1000));
const dateText = s => (isNaN(when(s)) ? '' : longDate(when(s)));
// Titre affiché : un dossier daté rangé sous Handball s'appelle « Handball 13/11/2026 » ; on montre « Handball », la date
// est écrite juste en dessous. Seulement si le titre finit par la date du shooting : un titre saisi autrement reste tel quel.
// shortcut: les favoris, le plein écran et la boîte de couverture gardent le titre complet, utile pour distinguer deux matchs
const shownTitle = s => {
  const m = /^(\d{4}):(\d\d):(\d\d)/.exec(s.date || ''), d = m && ` ${m[3]}/${m[2]}/${m[1]}`;
  return cap(d && s.title.length > d.length && s.title.endsWith(d) ? s.title.slice(0, -d.length) : dated(s.title, s.date));
};
// En anglais, la date que Rust écrit à la fin d'un titre (« Handball 10/11/2026 », « 24 décembre 2025 ») : un Américain y lirait
// le 11 octobre. Seulement si c'est celle de la photo ou du dossier : une date tapée à la main reste telle quelle.
const dated = (title, date) => {
  if (lang === 'fr' || !date) return title;
  const day = when({ date }), fr = [dateAs(day, 'numeric', 'fr'), longDate(day, 'fr')].find(d => title.endsWith(d));
  return fr ? title.slice(0, -fr.length) + longDate(day) : title;
};
const shootOf = p => cap(dated(p.shoot, p.date)); // la collection d'une photo
// la catégorie à afficher sous un titre : rien si elle ne ferait que le répéter (Spotting, ou Handball sous Handball)
const category = s => (fold(s.category) === fold(shownTitle(s)) ? '' : cap(s.category));
// cadrage d'une couverture sans réglage : les visages sont en haut d'un portrait, plus près du centre d'un paysage
const DEFAULT_FRAMING = s => [50, s.cover_ratio < 1 ? 15 : 35];
const framing = s => (s.cover_pos ?? DEFAULT_FRAMING(s)).map(v => `${v}%`).join(' ');
const FORMATS = { jpg: 'JPG', webp: 'WebP', png: 'PNG', tif: 'TIFF', raw: 'RAW' };

// ms = 0 : le message reste jusqu'à ce qu'on clique dessus (échecs à lire, copie en cours).
// `button` : [texte, geste] à la fin du message ; un clic n'importe où sur le message le ferme.
let toastTimer, unread = null; // un message à lire, passé derrière un message ordinaire : il revient après lui
function toast(message, ms = 4500, button) {
  const t = $('#toast'), said = $('#saidToast');
  warned = null;
  message = tr(message);
  if (!ms) unread = null;
  else if (!t.hidden && t.classList.contains('stays') && t.dataset.read) unread ??= [t.dataset.read, 0, ['Fermer']];
  said.textContent = said.textContent === message ? `${message}\u00a0` : message; // redit : un texte qui ne change pas n'est pas annoncé
  t.textContent = message;
  if (button) t.append(Object.assign(document.createElement('button'), { className: 'btn', textContent: tr(button[0], 'message'), onclick: button[1] }));
  t.hidden = false;
  t.classList.toggle('stays', !ms);
  t.dataset.read = button?.[0] === 'Fermer' ? message : '';
  clearTimeout(toastTimer);
  if (ms) toastTimer = setTimeout(hideToast, ms);
}
function hideToast() {
  $('#toast').hidden = true;
  if (unread) toast(...unread);
}
// une erreur, une procédure à suivre ailleurs : à lire à son rythme
const notice = message => toast(message, 0, ['Fermer']);

// Pour un lecteur d'écran : la photo atteinte ou marquée, combien sont affichées ou cochées. Flèche tenue : la dernière seulement.
let sayTimer;
function say(text) {
  clearTimeout(sayTimer);
  sayTimer = setTimeout(() => ($('#said').textContent = text), SETTLE);
}

// Une page redessinée emporte ce qui avait le focus : il va à son titre, d'où repartent Tab et le lecteur d'écran.
function refocus(el) {
  if (document.activeElement !== document.body) return;
  if (!el && (el = $('h1', view))) el.tabIndex = -1;
  el?.focus({ preventScroll: true });
}

// Les commandes qui relisent le dossier photo : au-delà de 300 ms (disque lent, lecteur réseau), « Lecture du dossier… ».
// Pas les boîtes de choix de dossier ni la copie, qui ont leur propre attente.
const READS = new Set(['get_home', 'get_shoot', 'get_favorites', 'set_root']);
let reading = 0;
async function call(cmd, args) {
  const slow = READS.has(cmd) && (reading++, setTimeout(() => {
    $('#busy').hidden = false;
    say($('#busy').textContent);
  }, 300));
  try {
    if (READS.has(cmd)) await queue.catch(() => {}); // les marques en route d'abord : la page lue les montre
    return await invoke(cmd, args);
  } catch (e) {
    notice(String(e));
    throw e;
  } finally {
    if (slow) {
      clearTimeout(slow);
      if (!--reading) $('#busy').hidden = true;
    }
  }
}

// ---------- navigation

// La dernière page demandée. Sur un disque lent, une page demandée avant peut être lue après : elle n'écrase pas l'autre.
let turn = 0;
let switched = 0; // dernier changement d'écran (page, photo ouverte ou refermée) ; voir les doubles-clics, plus bas
// Au moment de changer de page : une photo ouverte ou cochée pendant la lecture appartient à la page qui s'en va.
function leave() {
  switched = performance.now();
  closeLb();
  clearSel();
}

// Où l'on en était dans chaque collection, le temps de la séance : onglet, filtres, défilement.
const places = new Map();
const favPlace = '/'; // pas un chemin de collection : ils ne commencent pas ainsi
function stash() {
  if (!$('#grid')?.childElementCount) return; // déjà vidée par une page demandée juste avant
  const at = { tab: S.tab, filter: S.filter, minStars: S.minStars, dev: S.dev, exp: S.exp, favShoot: S.favShoot, y: scrolled() };
  if (document.body.dataset.view === 'shoot' && S.shoot) places.set(S.shoot.rel, at);
  if (document.body.dataset.view === 'favs') places.set(favPlace, at);
}

let routes = 0;
async function route() {
  const mine = ++routes, h = location.hash;
  if (document.body.dataset.view === 'home') S.homeScroll = scrolled();
  if (!lb.hidden) closeLb();
  stash();
  leave();
  if (panel.contains(document.activeElement)) document.activeElement.blur(); // le clavier suit la page demandée
  if (narrow.matches) openPanels.clear();
  drawPanels();
  // la page demandée est nommée tout de suite, et celle d'avant ne prend plus ni clic ni touche : lente à lire, elle en recevrait
  paintPlace();
  S.list = [];
  if ($('#grid')) $('#grid').textContent = '';
  for (const el of [view, dock, $('#filters')]) el.inert = true;
  try {
    if (h.startsWith('#/s/')) await showShoot(decodeURIComponent(h.slice(4)));
    else if (h === '#/favoris') await showFavs();
    else if (h === '#/importer') await showImport();
    else await showHome();
  } finally {
    if (mine === routes) for (const el of [view, dock, $('#filters')]) el.inert = false;
  }
  if (mine !== routes) return;
  paintPlace();
  refocus();
}

// Les flèches du haut. Photo ouverte, « Retour » la ferme.
const goBack = () => (lb.hidden ? history.back() : closeLb());
$('#goBack').onclick = goBack;
$('#goOn').onclick = () => history.forward();
// le bouton « Précédent » de la souris aussi
addEventListener('mouseup', e => e.button === 3 && !lb.hidden && (e.preventDefault(), closeLb()));

/** La page en cours, dans la barre du haut et dans la liste des collections. */
function paintPlace() {
  const h = location.hash, home = h === '#/' || !h;
  for (const a of $('.places').children) a.ariaCurrent = (a.dataset.place === 'favs' ? h === '#/favoris' : home) ? 'page' : null;
  $('#strip .add').ariaCurrent = h === '#/importer' ? 'page' : null;
  $('#goBack').disabled = lb.hidden && !(window.navigation?.canGoBack ?? true);
  $('#goOn').disabled = !(window.navigation?.canGoForward ?? true);
  const rel = h.startsWith('#/s/') ? decodeURIComponent(h.slice(4)) : null;
  for (const row of $('#albumList').querySelectorAll('.row')) {
    const here = row.dataset.rel === undefined ? home : row.dataset.rel === rel;
    if (here && !row.ariaCurrent) row.scrollIntoView({ block: 'nearest' });
    row.ariaCurrent = here ? 'page' : null;
  }
  rove();
}

// ---------- panneaux : les collections, les filtres
// Ouverts ou non, retenu ; dans une fenêtre étroite, ils passent par-dessus la page. Une collection choisie, un clic à côté ou
// Échap les referment ; pas un filtre, qui se combine avec d'autres.
const narrow = matchMedia('(max-width: 999px)'), low = matchMedia('(max-height: 640px)');
// une fenêtre basse n'a pas la hauteur pour deux : elle retient le sien, à part
const panelKey = () => (low.matches ? 'panelsLow' : 'panels');
const keptPanels = () => (narrow.matches ? [] : (localStorage[panelKey()] ?? (low.matches ? 'albums' : 'albums filters')).split(' ').filter(Boolean));
const openPanels = new Set(keptPanels());
const hasFilters = () => ['shoot', 'favs'].includes(document.body.dataset.view);
/** Un panneau est ouvert par-dessus la page. */
const covering = () => narrow.matches && !panel.hidden;
function shutPanels() {
  openPanels.clear();
  drawPanels();
}
function togglePanel(name, on = !openPanels.has(name)) {
  if (on && (low.matches || narrow.matches)) openPanels.clear();
  on ? openPanels.add(name) : openPanels.delete(name);
  if (!narrow.matches) localStorage[panelKey()] = [...openPanels].join(' ');
  drawPanels();
}
function drawPanels() {
  $('#albums').hidden = !openPanels.has('albums');
  $('#filters').hidden = !openPanels.has('filters') || !hasFilters();
  panel.hidden = $('#albums').hidden && $('#filters').hidden;
  for (const b of document.querySelectorAll('[data-panel]')) {
    b.setAttribute('aria-pressed', openPanels.has(b.dataset.panel));
    if (b.dataset.panel === 'filters') b.disabled = !hasFilters();
  }
  $('#albumList [aria-current]')?.scrollIntoView({ block: 'nearest' }); // les filtres viennent de prendre une part de la liste
}
$('#strip').onclick = e => e.target.closest('[data-panel]') && togglePanel(e.target.closest('[data-panel]').dataset.panel);
const refit = () => {
  openPanels.clear();
  keptPanels().forEach(name => openPanels.add(name));
  drawPanels();
};
narrow.onchange = low.onchange = refit;

const folded = new Set(JSON.parse(localStorage.folded || '[]')); // catégories repliées
/** Le tri d'une collection : ce qu'il y reste à trier, une fois commencé. */
const progressText = s => {
  const all = s.n_raws || s.n_exports;
  return !all || s.n_todo >= all ? '' : s.n_todo ? tr`${nb(s.n_todo)} à trier` : tr('triée');
};
const shortDate = s => (isNaN(when(s)) ? '' : dateAs(when(s), 'short', lang));
const NO_CAT = '/'; // la « catégorie » de celles qui n'en ont pas
const catOf = s => fold(s.category) || NO_CAT;
const cats = () => {
  const all = new Map(S.home.shoots.map(s => [catOf(s), s.category ? cap(s.category) : tr('Sans catégorie')]));
  return [...all].sort(([a, x], [b, y]) => (a === NO_CAT) - (b === NO_CAT) || x.localeCompare(y, LOCALE[lang]));
};
// chaque mot tapé doit se trouver quelque part : « hand nov » trouve le match du 13 novembre
function matching() {
  const words = fold(S.q).split(/\s+/).filter(Boolean);
  return S.home.shoots.filter(s => words.every(w => shootText(s).includes(w)));
}
function albumRow(s) {
  return `<a class="row" href="#/s/${encodeURIComponent(s.rel)}" data-rel="${esc(s.rel)}" title="${esc(shownTitle(s))}">
      <span class="pic">${s.cover ? `<img loading="lazy" decoding="async" src="${esc(url('t', s.cover, s.newest))}" alt="">` : ''}</span>
      <b>${esc(shownTitle(s))}</b><span class="n">${nb(s.n_raws + s.n_exports)}</span>
      <small>${esc([shortDate(s), progressText(s)].filter(Boolean).join(' · '))}</small>
    </a>`;
}
function drawAlbums() {
  const shoots = S.home?.shoots ?? [], box = $('#albumList');
  panel.classList.toggle('none', !shoots.length);
  $('#albumCount').textContent = shoots.length ? nb(shoots.length) : '';
  if (!shoots.length) return (box.textContent = '');
  const found = matching(), groups = cats();
  box.innerHTML = `<a class="row all" href="#/"><b>${tr('Toutes les collections')}</b></a>` + (groups.map(([key, name]) => {
    const list = found.filter(s => catOf(s) === key), shut = folded.has(key) && !S.q.trim();
    return !list.length ? '' : `<section>${groups.length > 1 ? `<button class="fold" data-fold="${esc(key)}" aria-expanded="${!shut}">${icon('next', ' chevron')}<b>${esc(name)}</b><span class="n">${nb(list.length)}</span></button>` : ''}
      ${shut ? '' : list.map(albumRow).join('')}</section>`;
  }).join('') || `<p class="hint">${tr`Aucune collection ne correspond à « ${esc(S.q.trim())} ».`}</p>`);
  paintPlace();
}
/** Un seul arrêt Tab pour toute la liste : la page en cours ; les flèches vont d'une ligne à l'autre. */
const albumStops = () => [...$('#albumList').querySelectorAll('.row, .fold')];
function rove(to) {
  const all = albumStops(), at = to ?? all.find(r => r.ariaCurrent) ?? all[0];
  for (const r of all) r.tabIndex = r === at ? 0 : -1;
  to?.focus();
}
$('#albumList').addEventListener('keydown', e => {
  const all = albumStops(), at = all.indexOf(document.activeElement);
  const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: all.length - 1 }[e.key];
  if (at < 0 || to === undefined || e.ctrlKey || e.altKey) return;
  e.preventDefault();
  e.stopPropagation();
  if (all[to]) rove(all[to]);
});
/** Le tri vient de changer dans la collection affichée : sa ligne le dit sans relire le dossier. */
function paintRow() {
  const s = S.shoot && S.home?.shoots.find(x => x.rel === S.shoot.rel);
  if (!s) return;
  const all = [...S.shoot.raws, ...S.shoot.exports], main = S.shoot.raws.length ? S.shoot.raws : S.shoot.exports;
  const now = { n_kept: all.filter(p => p.flag === 1).length, n_todo: main.filter(p => !p.flag).length };
  if (now.n_kept === s.n_kept && now.n_todo === s.n_todo) return;
  Object.assign(s, now);
  const row = albumStops().find(r => r.dataset.rel === s.rel);
  if (row) $('small', row).textContent = [shortDate(s), progressText(s)].filter(Boolean).join(' · ');
}
// une collection ouverte sans passer par l'accueil (dossier d'une seule collection) : la liste reste à lire
async function needAlbums() {
  if (S.home) return;
  const home = await invoke('get_home').catch(() => null);
  if (S.home || !home) return;
  setHome(home);
}
function setHome(home) {
  S.home = home;
  S.version = home.version;
  home.shoots.sort((a, b) => when(b) - when(a));
  drawAlbums();
}
$('#albumFind').addEventListener('input', e => {
  S.q = e.target.value;
  if (document.body.dataset.view === 'home') {
    $('#q').value = S.q;
    if ($('#covers')) drawCovers();
  }
  drawAlbums();
});
$('#albumFind').addEventListener('keydown', e => {
  if (e.key === 'Escape') {
    e.preventDefault();
    if (!e.target.value) return e.target.blur();
    e.target.value = '';
    e.target.dispatchEvent(new Event('input'));
  } else if (e.key === 'Enter') $('#albumList .row[data-rel]')?.click();
  else if (e.key === 'ArrowDown') rove(albumStops()[1]);
});

// ---------- accueil

// `retry` : un second bouton « Réessayer » (dossier introuvable)
function welcome(title, text, button, retry) {
  view.innerHTML = `<section class="welcome pane"><img src="logo.svg" alt="" width="96" height="96"><h1>${esc(tr(title))}</h1><p>${esc(tr(text))}</p>
    ${retry ? `<button class="btn primary" data-do="retry">${tr('Réessayer')}</button> ` : ''}
    <button class="btn${retry ? '' : ' primary'}" data-do="root">${esc(tr(button))}</button>
    ${retry || document.body.dataset.view !== 'home' ? '' : `<a class="btn" href="#/importer">${tr('Nouvelle collection depuis une carte SD')}</a>`}</section>`;
}

// Un autre dossier photo : les clés sont relatives, celles des gestes passés y désigneraient d'autres photos.
function rooted(root) {
  if (root && root !== S.root) {
    gestures.length = 0;
    places.clear();
  }
  S.root = root || S.root;
}

async function showHome() {
  const mine = ++turn, home = await call('get_home');
  if (mine !== turn) return;
  leave();
  S.shoot = S.favs = null; // plus de photos affichées : Ctrl+Z relit l'accueil (voir undo)
  document.body.dataset.view = 'home';
  drawPanels();
  setHome(home);
  S.help = +(home.novice && !localStorage.sorted);
  rooted(home.root);
  remember(home.shoots);
  document.title = 'Passevue';
  searchFor('Rechercher une collection', S.q,
    'Titre, catégorie, date (« hand nov », « 13/11 ») ou dossier. Sur l’accueil, il suffit de taper ; Échap efface, Entrée ouvre la première.');
  if (home.notice) notice(fromRust(home.notice));
  if (!home.root && home.missing) {
    return welcome('Dossier de photos introuvable',
      tr`Vos favoris, votre tri et vos titres sont en sécurité, mais ${home.missing} ne répond pas. Rebranchez le disque (ou réveillez le lecteur réseau), puis cliquez sur « Réessayer ».`,
      'Choisir un autre dossier', true);
  }
  if (!home.root) {
    return welcome('Où sont vos photos ?',
      'Choisissez leur dossier, Passevue s’occupe des sous-dossiers.\nVos photos restent chez vous, intactes. Aucun compte à créer.', 'Choisir le dossier de photos');
  }
  if (!home.shoots.length) {
    const unread = unreadText(home.unread);
    return welcome('Aucune photo dans ce dossier',
      `${unread ? `${tr`${unread} : format inconnu de Passevue.`} ` : ''}${tr`Dossier actuel : ${home.root}`}`, 'Choisir un autre dossier');
  }
  const online = home.shoots.reduce((n, s) => n + s.n_online, 0);
  const all = cats();
  if (!all.some(([key]) => key === S.cat)) S.cat = '';
  view.innerHTML = `<header class="head"><div class="who"><h1>${tr('Toutes les collections')}</h1></div>
      <nav class="cats" aria-label="${tr('Catégories')}">${all.length > 1 ? [['', tr('Toutes')], ...all].map(([key, name]) => `<button data-cat="${esc(key)}" aria-pressed="${key === S.cat}">${esc(name)}</button>`).join('') : ''}</nav>
      <a class="btn primary" id="newBtn" href="#/importer" title="${tr('Importer des photos depuis une carte SD dans un nouveau dossier')}">${icon('plus')}<span>${tr('Nouvelle collection')}</span></a></header>
    <main class="pane"><div class="covers" id="covers"></div>
    ${online ? `<p class="version">${tr`${count(online, 'photo')} en ligne seulement (OneDrive) : chacune se télécharge quand elle s’affiche.`}</p>` : ''}
    ${unreadText(home.unread) ? `<p class="version">${tr`Hors des collections : ${esc(unreadText(home.unread))}`}</p>` : ''}</main>`;
  paintSize();
  drawCovers();
  scrollPane(S.homeScroll);
}

// Les photos d'un format que Passevue ne lit pas : « 3 fichiers non lus (HEIC, NRW) » ; rien s'il n'y en a pas.
const unreadText = u => {
  const n = Object.values(u).reduce((a, b) => a + b, 0);
  return n && tr`${count(n, 'fichier')} non lu${n > 1 ? 's' : ''} (${Object.keys(u).join(', ')})`;
};

// Photos de OneDrive qui ne sont pas sur le disque : ni préparées ni ouvertes d'avance, pour ne pas toutes les télécharger.
const onlineText = n => n && tr`${nb(n)} en ligne seulement`;

// Ce qu'il y a et où en est le tri : « 534 RAW · 33 photos · 3 vidéos · 12 gardées » (les zéros ne s'écrivent pas)
const cardCounts = s => [s.n_raws && `${nb(s.n_raws)} RAW`, s.n_exports && count(s.n_exports, 'photo'),
  s.n_videos && count(s.n_videos, 'vidéo'),
  s.n_kept && tr`${nb(s.n_kept)} gardée${s.n_kept > 1 ? 's' : ''}`, onlineText(s.n_online), unreadText(s.unread)].filter(Boolean).join(' · ');

// Ce que la recherche de l'accueil regarde : titre, catégorie, date en toutes lettres et en chiffres, chemin du dossier.
const shootText = s => fold([shownTitle(s), s.title, s.category, dateText(s),
  ...['fr', lang].map(l => (isNaN(when(s)) ? '' : dateAs(when(s), 'numeric', l))), s.rel].join(' '));

function drawCovers() {
  // une recherche porte sur toutes les catégories : l'une d'elles choisie, on croirait que la collection n'existe pas
  if (S.q.trim()) S.cat = '';
  for (const b of view.querySelectorAll('[data-cat]')) b.setAttribute('aria-pressed', b.dataset.cat === S.cat);
  const list = matching().filter(s => !S.cat || catOf(s) === S.cat);
  // un intertitre par année, seulement quand il y en a plusieurs
  const year = s => (isNaN(when(s)) ? '' : when(s).getFullYear());
  const years = new Set(list.map(year)).size > 1;
  $('#covers').innerHTML = list.map((s, i) => `
    ${years && (i === 0 || year(s) !== year(list[i - 1])) ? `<h2 class="year">${year(s) || tr('Sans date')}</h2>` : ''}
    <a class="cover" href="#/s/${encodeURIComponent(s.rel)}" data-rel="${esc(s.rel)}">
      <div class="frame">${s.cover ? `<img loading="lazy" decoding="async" src="${esc(url('t', s.cover, s.newest))}" alt="" style="object-position:${framing(s)}">` : ''}</div>
      <h2>${esc(shownTitle(s))}</h2>
      <p>${esc([[category(s), dateText(s)].filter(Boolean).join(', '), cardCounts(s)].filter(Boolean).join(' · '))}</p>
    </a>`).join('') || `<p class="empty">${tr`Aucune collection ne correspond à « ${esc(S.q.trim())} ».`}</p>`;
}

// ---------- shooting et favoris : une grille de photos

const FILTERS = {
  all: ['Toutes', () => true, ''],
  kept: ['Gardées', p => p.flag === 1, 'Vos photos gardées apparaîtront ici. Ouvrez une photo ou survolez-la, puis appuyez sur P.'],
  rejected: ['Rejetées', p => p.flag === 2, 'Les photos rejetées apparaîtront ici. Ouvrez une photo ou survolez-la, puis appuyez sur X. Le fichier n’est jamais supprimé.'],
  todo: ['À trier', p => !p.flag, 'Tout est trié. Place aux plus belles.'],
  favs: ['Favoris', p => p.fav, 'Vos favoris apparaîtront ici. Survolez une photo, puis cliquez sur le cœur ou appuyez sur F.'],
};

// Deux tailles retenues : les RAW, qu'on trie, en petit ; les photos finies (onglet Photos, Favoris), qu'on regarde, en grand.
// shortcut: 520 au plus, les miniatures font 800 px de grand côté ; plus grand, elles seraient floues
const sizeKey = () => (document.body.dataset.view === 'home' ? 'sizeCovers' : S.shoot && S.tab === 'raws' || document.body.dataset.view === 'import' ? 'size' : 'sizeFinished');
const sizeFor = () => +localStorage[sizeKey()] || { size: 220, sizeFinished: 320, sizeCovers: 280 }[sizeKey()];

/** La réglette de la barre du bas, à la taille de la page affichée. */
function paintSize() {
  const r = $('#size');
  r.value = S.size = sizeFor();
  r.style.setProperty('--at', (r.value - r.min) / (r.max - r.min));
  $('#covers')?.style.setProperty('--cover', `${Math.max(170, S.size)}px`);
}

// Seulement là où Lightroom est installé, pour une collection qui a des photos à y montrer (voir open_lightroom, src/main.rs).
const toLightroom = s => s.lightroom && s.raws.length + s.exports.length > 0;
// Une demande à la fois : la réponse à un second clic remplacerait la première, avec son avertissement (« Actualisez-y le dossier… »).
let sending = false;
const sendTo = open => async s => {
  if (sending) return;
  sending = true;
  await open(s).finally(() => (sending = false));
};
const openLightroom = sendTo(async ({ rel }) => {
  await queue.catch(() => {}); // les étoiles en route d'abord : Lightroom lit les .xmp en ouvrant le dossier
  const sent = await call('open_lightroom', { rel }).catch(() => null);
  if (!sent) return;
  const opening = sent.classic ? tr`« ${sent.folder} » s’ouvre dans Lightroom Classic…` : tr`« ${sent.folder} » s’ouvre dans Lightroom…`;
  const elsewhere = sent.elsewhere && tr`Il n’ouvre qu’un dossier à la fois. Dans d’autres dossiers : ${count(sent.elsewhere, 'photo')}.`;
  // lancé par ce clic, il lit les étoiles d'aujourd'hui ; déjà ouvert, il garde celles qu'il a lues (essayé avec la 10.1)
  if (!sent.running) reread(rel);
  const stale = restarred.has(rel) && tr('Actualisez-y le dossier avant de retoucher : il peut encore montrer les anciennes étoiles, et les remettre.');
  // fermé, il s'est ouvert une fois sur onze sans le dossier ; un second clic l'a montré
  const again = !sent.running && tr('S’il s’ouvre sans vos photos, cliquez de nouveau.');
  const text = [opening, elsewhere, stale, again].filter(Boolean).join(' ');
  if (stale) {
    $('#lrCloud').hidden = sent.classic;
    $('#lrClassic').hidden = !sent.classic;
    toast(text, 0, ['Comment faire', () => $('#lrDlg').showModal()]);
    warned = rel;
  } else if (elsewhere) notice(text);
  else toast(text, again ? 10000 : undefined);
});
const toLightcraft = s => s.lightcraft && s.raws.length + s.exports.length > 0;
const openLightcraft = sendTo(async ({ rel }) => {
  await queue.catch(() => {}); // les étoiles en route d'abord : elles partent avec la collection
  toast('La collection s’ouvre dans LightCraft…', 0); // sa photothèque se met à jour avant qu'il paraisse
  const sent = await call('open_lightcraft', { rel }).catch(() => null);
  if (!sent) return;
  // une photothèque ne s'ouvre qu'une fois à la fois : relancé, il ne montrerait qu'une erreur
  if (sent.running) return notice('LightCraft est déjà ouvert et ne peut rien recevoir. Fermez-le, puis cliquez de nouveau : la collection et ses étoiles s’y ouvriront.');
  const text = [
    tr('La collection s’ouvre dans LightCraft…'),
    sent.rated && tr`Étoiles mises à jour : ${count(sent.rated, 'photo')}.`,
    sent.kept && tr`LightCraft a déjà d’autres étoiles, et les garde : ${count(sent.kept, 'photo')}.`,
    sent.elsewhere && tr`LightCraft a déjà les mêmes photos dans un autre dossier, et ne les ajoute pas ici : ${count(sent.elsewhere, 'photo')}.`,
    sent.failed && tr('Les étoiles des photos qu’il a déjà n’ont pas pu être mises à jour.'),
  ].filter(Boolean).join(' ');
  if (sent.kept || sent.elsewhere || sent.failed) notice(text);
  else toast(text, 10000);
});
// Collections dont des RAW ont changé d'étoiles sans que Lightroom les ait relues ; retenues d'un lancement à l'autre, car il peut rester ouvert.
const restarred = new Set(JSON.parse(localStorage.restarred || '[]'));
let warned = null; // celle du rappel affiché : un clic dessus, c'est l'avoir lu
const keepRestarred = () => (localStorage.restarred = JSON.stringify([...restarred]));
const reread = rel => restarred.delete(rel) && keepRestarred();

// L'en-tête d'une collection : son titre, ses onglets, ce qu'on fait de toute la collection.
const headHTML = s => {
  const tab = (key, name, n) => (n ? `<button data-tab="${key}">${tr(name)} <span>${nb(n)}</span></button>` : '');
  return `<header class="head">
      <div class="who"><h1><button class="rename" data-do="rename" title="${tr('Renommer cette collection')}">${esc(shownTitle(s))}</button></h1>
        <p>${esc([dateText(s), category(s)].filter(Boolean).join(', '))}</p></div>
      <div class="tabs seg">${tab('exports', 'Photos', s.exports.length)}${tab('raws', 'RAW', s.raws.length)}${tab('videos', 'Vidéos', s.videos.length)}</div>
      <div class="acts">
        <button class="btn primary" id="copyKept" data-do="copyKept"></button>
        ${toLightroom(s) ? `<button class="btn line inLr" data-do="lightroom" title="${tr('Ouvrir dans Lightroom')}"><span>${tr('Ouvrir dans')} </span>Lightroom</button>` : ''}
        ${toLightcraft(s) ? `<button class="btn line inLc" data-do="lightcraft" title="${tr('Ouvrir dans LightCraft')}"><span>${tr('Ouvrir dans')} </span>LightCraft</button>` : ''}
      </div>
    </header>`;
};

function drawHead(s) {
  $('.head').outerHTML = headHTML(s);
  drawGrid();
}

// Le panneau Filtres. Ce qui ne sert pas à la collection ou à l'onglet affichés s'y éteint, rien n'y bouge.
const FILTER_ICONS = { all: 'rows', kept: 'kept', rejected: 'rejected', todo: 'todo', favs: 'heart' };
function drawFilters(shoots) {
  $('#filterList').innerHTML = (shoots ? shoots : Object.entries(FILTERS).map(([k, [name]]) =>
    `<button class="row" data-filter="${k}">${icon(FILTER_ICONS[k])}<b>${tr(name)}</b><span class="n"></span></button>`).join('')) + `
    <div class="lrFilter" id="lrFilter" role="group" aria-label="${tr('Étoiles et retouches')}">
      <span class="stars" title="${tr('Autant d’étoiles, ou plus')}"><span>${tr('Étoiles')} ≥</span>${[1, 2, 3, 4, 5].map(n => `<button data-stars="${n}" aria-label="${tr`${stars(n)} ou plus`}" title="${tr`${stars(n)} ou plus`}">★</button>`).join('')}</span>
      <button class="chip" data-dev title="${tr('Photos retouchées dans Lightroom')}">${tr('Retouchées')}</button>
    </div>` + (shoots ? '' : `
    <div class="expFilter" id="expFilter" role="group" aria-label="${tr('RAW exportés ou non')}">
      <button class="chip" data-exp="yes" title="${tr('RAW qui ont déjà un export')}">${tr('Exportés')}</button>
      <button class="chip" data-exp="no" title="${tr("RAW qui n'ont pas encore d'export")}">${tr('Sans export')}</button>
    </div>`);
}
const filtering = () => S.filter !== 'all' || S.minStars || S.dev || S.exp || S.favShoot;
const NO_FILTER = { filter: 'all', minStars: 0, dev: false, exp: '', favShoot: '' };

// Une marque posée pendant la lecture n'y est peut-être pas : la page est relue, trois fois au plus (trier sans arrêt la repousserait sans fin).
async function readPage(mine, cmd, args) {
  for (let n = 1; ; n++) {
    const before = saves, page = await call(cmd, args);
    if (saves === before || n === 3 || mine !== turn) return page;
  }
}

// `keep` : même page relue (dossier ou titre changé), avec son onglet, ses filtres, son défilement et sa sélection ; reçoit la
// liste et le cadre affichés jusque-là, pour y retrouver la photo ouverte ou encadrée (voir reshow).
async function showShoot(rel, keep) {
  const mine = ++turn;
  let s;
  try {
    s = await readPage(mine, 'get_shoot', { rel });
  } catch {
    if (mine === turn) location.hash = '#/';
    return;
  }
  if (mine !== turn) return;
  if (keep) Object.assign(keep, { list: S.list, y: scrolled(), held: focusedTile()?.dataset.i });
  else leave();
  // un RAW renuméroté a pris le nom d'une photo cochée : lui ne l'est pas
  const ids = new Map(keep && S.shoot?.raws.map(p => [p.key, p.id]));
  for (const p of s.raws) if (ids.has(p.key) && ids.get(p.key) !== p.id) S.sel.delete(p.key);
  S.shoot = s;
  seen?.set(s.rel, sigOf(s));
  S.favs = null;
  findBursts(s.raws.length ? s.raws : s.exports);
  if (!keep) Object.assign(S, { find: '', tops: {} });
  searchFor(FIND_NUMBERS[0], S.find, FIND_NUMBERS[1]);
  // l'onglet de la dernière fois, s'il a des photos ici
  if (!keep || !s[S.tab].length) S.tab = s[localStorage.tab]?.length ? localStorage.tab : s.exports.length ? 'exports' : 'raws';
  // on y revient : ses filtres et sa place
  const was = keep ? null : places.get(s.rel);
  if (!keep) Object.assign(S, NO_FILTER, was);
  if (!s[S.tab].length) S.tab = s.exports.length ? 'exports' : s.raws.length ? 'raws' : 'videos';
  document.body.dataset.view = 'shoot';
  document.title = `${shownTitle(s)} · Passevue`;
  view.innerHTML = `${headHTML(s)}
    <main class="gridWrap pane"><div class="grid" id="grid" aria-label="Photos" aria-multiselectable="true"></div></main>`;
  drawFilters();
  drawPanels();
  drawGrid();
  scrollPane(keep?.y ?? was?.y ?? 0);
  needAlbums();
}

// Recadrage de la couverture, dans la boîte « Modifier » : on fait glisser la photo (ou flèches, quand on y arrive avec Tab).
// Rend de quoi lire la position : elle est enregistrée avec la boîte, et reprise partout où la couverture paraît.
function frameCover(box, s) {
  const img = $('img', box);
  let pos = (s.cover_pos ?? DEFAULT_FRAMING(s)).slice(), drag = null;
  const from = pos.join();
  // ce qui dépasse du cadre, en pixels, dans chaque sens (calculé sur les proportions, sans attendre le chargement)
  const overflow = () => {
    const r = box.getBoundingClientRect(), ratio = s.cover_ratio || 1.5;
    return r.width / r.height > ratio ? [0, r.width / ratio - r.height] : [r.height * ratio - r.width, 0];
  };
  const move = (x, y) => {
    pos = [x, y].map(v => Math.round(Math.min(100, Math.max(0, v)) * 10) / 10);
    img.style.objectPosition = `${pos[0]}% ${pos[1]}%`;
  };
  move(...pos);
  img.src = url('v', s.cover, s.newest);
  box.onpointerdown = e => {
    if (e.button) return;
    drag = { x: e.clientX, y: e.clientY, from: pos };
    box.setPointerCapture(e.pointerId);
  };
  box.onpointermove = e => {
    if (!drag) return;
    const [ox, oy] = overflow(), dx = e.clientX - drag.x, dy = e.clientY - drag.y;
    // tirer la photo vers le bas montre ce qui est plus haut : la position diminue
    move(drag.from[0] - (ox ? (dx / ox) * 100 : 0), drag.from[1] - (oy ? (dy / oy) * 100 : 0));
  };
  box.onpointerup = box.onpointercancel = () => (drag = null);
  box.onkeydown = e => {
    const step = { ArrowUp: [0, -2], ArrowDown: [0, 2], ArrowLeft: [-2, 0], ArrowRight: [2, 0] }[e.key];
    if (!step) return;
    e.preventDefault();
    const [ox, oy] = overflow();
    if (step[0] ? ox : oy) move(pos[0] + step[0], pos[1] + step[1]);
  };
  return () => (pos.join() === from ? null : pos); // rien n'a bougé : on n'épingle pas la couverture pour rien
}

async function showFavs(keep) {
  const mine = ++turn;
  let favs;
  try {
    favs = await readPage(mine, 'get_favorites');
  } catch {
    if (mine === turn) location.hash = '#/'; // disque débranché : l'accueil le nomme et propose « Réessayer »
    return;
  }
  if (mine !== turn) return;
  if (keep) Object.assign(keep, { list: S.list, y: scrolled(), held: focusedTile()?.dataset.i });
  else leave();
  S.shoot = null;
  S.favs = favs;
  const was = keep ? null : places.get(favPlace), chosen = keep ? S.favShoot : was?.favShoot ?? '';
  if (!keep) Object.assign(S, NO_FILTER, { minStars: was?.minStars ?? 0, dev: was?.dev ?? false });
  document.body.dataset.view = 'favs';
  document.title = `${tr('Favoris')} · Passevue`;
  if (!keep) Object.assign(S, { find: '', tops: {} });
  searchFor(FIND_NUMBERS[0], S.find, FIND_NUMBERS[1]);
  // une ligne par shooting, dans l'ordre reçu (du plus récent au plus ancien) ; « / » devant son chemin : celui du dossier choisi
  // lui-même est vide, comme « Toutes »
  const shoots = new Map(S.favs.map(p => [p.shoot_rel, shootOf(p)]));
  S.favShoot = shoots.has(chosen.slice(1)) ? chosen : '';
  const pick = (rel, name, ic) => `<button class="row" data-favshoot="${esc(rel)}" title="${esc(name)}">${icon(ic)}<b>${esc(name)}</b><span class="n"></span></button>`; // le nombre : voir paintCounts
  view.innerHTML = `
    <header class="head"><div class="who"><h1>${tr('Favoris')}</h1><p id="favCount"></p></div></header>
    <main class="gridWrap pane"><div class="grid" id="grid" aria-label="Photos" aria-multiselectable="true"></div></main>`;
  drawFilters(`<div class="favShoots">${pick('', tr('Toutes les collections'), 'heart')}${[...shoots].map(([rel, name]) => pick(`/${rel}`, name, 'albums')).join('')}</div>`);
  drawPanels();
  drawGrid();
  scrollPane(keep?.y ?? was?.y ?? 0);
  needAlbums();
}

// le même cœur pour la marque, le bouton au survol et le plein écran
const HEART = '<svg class="heart" viewBox="0 0 24 24"><use href="#i-heart"/></svg>';
// les drapeaux d'une photo gardée ou rejetée ; celle-ci est aussi en retrait (voir .rej)
const KEPT = icon('keptOn', ' flag kept'), REJECTED = icon('rejected', ' flag');
// « ± », le badge de développement de Lightroom, puis les étoiles : les mêmes que dans Lightroom, dans le .xmp du RAW.
const stars = n => count(n, 'étoile');
const lrText = p => [p.stars && stars(p.stars), p.developed && tr('retouchée dans Lightroom')].filter(Boolean).join(', ');
const lightroom = p => {
  const said = lrText(p);
  if (!said) return '';
  return `<span class="lr"${p.stars ? ` data-n="${p.stars}"` : ''} role="img" aria-label="${said}" title="${said}">${p.developed ? '<i>±</i>' : ''}${'★'.repeat(p.stars)}</span>`;
};
/** Les cinq étoiles à cliquer. `n` allumées ; seule la dernière est « enfoncée » : c'est elle qu'un second clic relâche. */
const starButtons = attrs => [1, 2, 3, 4, 5].map(n => `<button data-rate="${n}"${attrs?.(n) ?? ''} aria-label="${stars(n)}" title="${tr`${stars(n)} (touche ${n}). Un second clic les enlève`}">★</button>`).join('');
function paintStars(box, n) {
  for (const b of box.querySelectorAll('[data-rate]')) {
    b.classList.toggle('on', +b.dataset.rate <= n);
    b.setAttribute(b.role === 'menuitemradio' ? 'aria-checked' : 'aria-pressed', +b.dataset.rate === n);
  }
}

// ---------- rafales
// Vues prises à une seconde d'écart au plus, au moins trois à la suite (l'heure du boîtier est à la seconde).
// Calculées sur tout l'onglet RAW (sur les photos finies s'il n'y a pas de RAW), déjà dans l'ordre de prise de vue, et non sur
// la liste filtrée.
const BURST_GAP = 1, BURST_MIN = 3;
const seconds = d => {
  const m = /^(\d{4}):(\d\d):(\d\d) (\d\d):(\d\d):(\d\d)/.exec(d || '');
  return m ? Date.UTC(m[1], m[2] - 1, m[3], m[4], m[5], m[6]) / 1000 : null;
};
function findBursts(photos) {
  let run = [], prev = null;
  const close = () => {
    if (run.length >= BURST_MIN) run.forEach((p, i) => (p.burst = { id: run[0].key, i: i + 1, n: run.length }));
    run = [];
  };
  for (const p of photos) {
    delete p.burst;
    const t = seconds(p.date);
    if (t === null || prev === null || t < prev || t - prev > BURST_GAP) close();
    run.push(p);
    prev = t;
  }
  close();
}
// une rafale est un groupe ; une vue isolée est un groupe à elle seule
const group = p => p.burst?.id ?? p.key;

// un RAW qui a déjà une photo finie (export de même nom) ; `boitier` est le JPEG que l'appareil a écrit avec lui, pas un export
const exported = p => Object.keys(p.files).some(k => k !== 'raw' && k !== 'boitier');
const hasExport = p => S.shoot && S.tab === 'raws' && exported(p);
const mixed = () => S.shoot.raws.some(exported) && !S.shoot.raws.every(exported);
const exportedTag = () => `<i class="exp" title="${tr('Ce RAW a déjà un export : R le montre dans la photo ouverte')}">${tr('exporté')}</i>`;
// en bas à gauche le drapeau et les étoiles, en bas à droite le cœur, en haut à droite l'export (et le format, en grille carrée)
const rating = p => `${p.flag === 1 ? KEPT : p.flag === 2 ? REJECTED : ''}${lightroom(p)}`;
const formatOf = p => p.src.split('.').pop().toUpperCase();
const marks = p => `<span class="foot">${rating(p)}</span>${p.fav ? HEART : ''}<span class="corner">${hasExport(p) ? exportedTag() : ''}<b class="fmt">${esc(formatOf(p))}</b></span>`;
// Ce qu'un lecteur d'écran dit d'une photo : « DSC00949, gardée, favori ». `rank` : sa place, quand elle est ouverte.
const describe = (p, rank) => [S.shoot ? p.name : `${shootOf(p)}, ${p.name}`, rank, tr(['à trier', 'gardée', 'rejetée'][p.flag]), p.fav && tr('favori'),
  (p.blank || p.unreadable === p.src) && tr('aperçu illisible'), p.burst && tr`rafale, photo ${p.burst.i} sur ${p.burst.n}`, hasExport(p) && tr('exporté'), lrText(p)].filter(Boolean).join(', ');
const tileClass = p => `tile${p.flag === 2 ? ' rej' : ''}${S.sel.has(p.key) ? ' sel' : ''}${p.burst ? ' burst' : ''}`;

// Le nombre de photos de l'onglet derrière chaque filtre : l'avancement du tri sans cliquer. Recompté à chaque marquage (voir mark).
// Page Favoris : leur nombre, en tout et par collection ; une collection qui n'en a plus s'en va.
function paintCounts() {
  const total = $('#favCount');
  if (total) {
    const favs = S.favs.filter(p => p.fav);
    total.textContent = favs.length ? tr`${count(favs.length, 'photo')}, toutes collections confondues` : '';
    for (const b of document.querySelectorAll('[data-favshoot]')) {
      const n = b.dataset.favshoot ? favs.filter(p => `/${p.shoot_rel}` === b.dataset.favshoot).length : favs.length;
      $('.n', b).textContent = nb(n);
      b.hidden = !n && b.dataset.favshoot !== S.favShoot;
    }
  } else if (S.shoot) {
    for (const b of document.querySelectorAll('[data-filter]')) $('.n', b).textContent = S.tab === 'videos' ? '' : nb(S.shoot[S.tab].filter(FILTERS[b.dataset.filter][1]).length);
    paintRow();
    paintKept();
  } else return;
  const all = S.shoot ? S.shoot[S.tab] : S.favs, lr = $('#lrFilter');
  lr.inert = S.tab === 'videos' && !!S.shoot || !all.some(rated); // la première étoile l'allume
}

// Une photo marquée dans la grille y reste jusqu'au prochain dessin, même si les filtres ne la retiennent plus (rejetée dans « Gardées »,
// gardée dans « À trier », favori retiré) : ni « Tout sélectionner », ni la copie, ni la planche ne la prennent.
let passes = () => true; // les filtres du dernier dessin (voir drawGrid)
const stillIn = () => S.list.filter(passes);
function paintKept() {
  const b = $('#copyKept'), n = S.filter === 'kept' ? stillIn().length : 0;
  if (!b) return; // la page n'est plus là (dossier en cours de lecture)
  b.classList.toggle('off', !n); // sa place reste : le titre et les onglets ne bougent pas
  b.disabled = copying;
  b.textContent = n > 1 ? tr`Copier ces ${nb(n)} photos…` : tr('Copier cette photo…');
}

// Onglet Vidéos : une simple liste ; un clic ouvre la vidéo dans le lecteur de Windows.
const megabytes = n => (n >= 1e9 ? tr`${nb(n / 1e9, { maximumFractionDigits: 1 })} Go` : tr`${nb(Math.max(1, Math.round(n / 1e6)))} Mo`);
function drawVideos() {
  if (S.sel.size) clearSel();
  S.list = [];
  $('#grid').role = null; // une simple liste de boutons
  $('#filterList').inert = true;
  document.body.classList.add('videosTab');
  paintCounts();
  paintShown();
  for (const b of view.querySelectorAll('[data-tab]')) b.setAttribute('aria-pressed', b.dataset.tab === S.tab);
  $('#grid').innerHTML = `<ul class="videos">${S.shoot.videos.map(v => `
    <li><button data-video="${esc(v.rel)}" title="${tr('Ouvrir dans le lecteur vidéo')}">
      <b>${esc(v.name)}</b><span>${esc(megabytes(v.size))}</span><small>${esc(v.rel.slice(S.shoot.rel && S.shoot.rel.length + 1, -v.name.length - 1))}</small>
    </button></li>`).join('')}</ul>`;
}

// « Trier par » : un choix retenu pour les collections, un autre pour les favoris, d'abord rangés par collection comme Rust les donne.
const SORTS = { shoot: 'Collection', new: 'Les plus récentes d’abord', old: 'Les plus anciennes d’abord', stars: 'Nombre d’étoiles' };
const SORT_SHORT = { shoot: 'Collection', new: 'Récentes', old: 'Anciennes', stars: 'Étoiles' }; // sur le bouton
const sortKey = () => (S.shoot ? 'sort' : 'sortFavs');
const sortBy = () => localStorage[sortKey()] ?? (S.shoot ? 'old' : 'shoot');
// Sans heure lue, une photo va à la fin, dans les deux sens. À égalité, l'ordre reçu (celui du boîtier, voir capture_order) départage.
function sortPhotos(photos) {
  const by = sortBy(), time = new Map(photos.map(p => [p, seconds(p.date)]));
  const byTime = (list, way) => list.toSorted((a, b) => {
    const s = time.get(a), t = time.get(b);
    return (s === null) - (t === null) || way * (s - t);
  });
  if (by === 'new') return byTime(photos.toReversed(), -1);
  const list = by === 'shoot' || !S.shoot && by === 'stars' ? photos : byTime(photos, 1);
  return by === 'stars' ? list.toSorted((a, b) => b.stars - a.stars) : list;
}
const sortMenu = () => Object.entries(SORTS).filter(([k]) => k !== 'shoot' || !S.shoot).map(([k, text]) => ({
  text, checked: k === sortBy(),
  run: () => {
    localStorage[sortKey()] = k;
    drawGrid();
    scrollPane(0);
  },
}));

const rated = p => p.stars || p.developed;

// Ce qui, dans un message collé, n'est pas un numéro de photo.
const DAY = '(?:0?[1-9]|[12]\\d|3[01])', MONTH = '(?:0?[1-9]|1[0-2])';
const MONTHS = ['fr', 'en'].flatMap(l => Array.from({ length: 12 }, (_, m) => fold(new Date(2026, m).toLocaleDateString(LOCALE[l], { month: 'long' })))).join('|');
const NOT_NUMBERS = new RegExp([
  `(?<![\\d/])(?:${DAY}/${MONTH}|${MONTH}/${DAY})(?:/(?:20)?\\d\\d)?(?![\\d/])`, // 14/11, 14/11/2026
  `(?<!\\d)(?:${DAY}[.-]${MONTH}[.-]20\\d\\d|20\\d\\d-${MONTH}-${DAY})(?!\\d)`,
  `(?<!\\d)${DAY}(?:er)?\\s(?:${MONTHS})(?:\\s20\\d\\d)?(?!\\w)`, // 14 novembre 2026
  `(?:${MONTHS})\\s${DAY}(?:st|nd|rd|th)?(?:,?\\s20\\d\\d)?(?!\\w)`,
  '(?<!\\d)\\d{1,2}(?:\\s?h(?:\\s?\\d{2})?(?!\\w)|:\\d{2}(?!\\d))', // 18h30, 18:30
  '(?<!\\d)(?:\\+33\\s?|0)[1-9](?:[\\s.-]?\\d{2}){4}(?!\\d)', // 06 12 34 56 78
].join('|'), 'g');

// Les numéros d'un message : « n°9349, 51 et 53 » → 9349, 9351, 9353 ; « 9349-9355 », « 9349 à 9355 » → tous ceux qui existent entre les deux.
// Rend [{ t, hit }] : ce qui est demandé, et les photos que cela désigne (aucune : introuvable). Un nom entier ou son début (A7V093,
// IMG_20261002_104600) se cherche tel quel ; sinon, un nombre se compare à ceux du nom, sans les zéros de tête ; plus court que le
// précédent, il le complète ; introuvable ainsi, il se cherche n'importe où dans le nom. Sans aucun nombre, les mots.
function askedFor(text, photos) {
  if (!text.trim()) return [];
  const by = new Map(), out = [], named = t => new Set(photos.filter(p => fold(p.name).includes(t)));
  for (const p of photos) for (const n of p.name.match(/\d+/g) ?? []) by.set(+n, (by.get(+n) ?? new Set()).add(p));
  // le tiret ne sépare pas : des noms en contiennent
  const words = t => t.split(/[\s,;/#]+/).map(w => w.replace(/\.([a-z]\w{1,3})?$/, '')).filter(w => w.length >= 2);
  // tous des numéros d'ici : une collection numérotée de 1 à 30 se cherche aussi par « 14/11 »
  const said = fold(text).replace(NOT_NUMBERS, s => (s.match(/\d+/g).every(n => by.has(+n)) ? s : ' ')).replace(/(\d{2}) +(?:a|to) +(?=\S*\d{2})/g, '$1-').replace(/(^|\s)\d{1,3}[.)]\s+(?=\S*\d{3})/g, ' '); // « 1. » « 2. » : le rang dans une liste
  let full = ''; // le dernier numéro entier
  const whole = n => (full && n.length < full.length ? full.slice(0, -n.length) + n : n);
  for (const w of words(said)) {
    const same = /\d{3}/.test(w) && /\D/.test(w) ? named(w) : new Set();
    if (same.size) {
      out.push({ t: w, hit: same });
      full = String(+w.match(/\d{3,}/g).at(-1));
      continue;
    }
    if (/[a-z]\w*\d[-–—][a-z]\w*\d/.test(w)) { // « A0003-A0004 » : un nom, et personne ne le porte
      out.push({ t: w, hit: same });
      continue;
    }
    const [from, to, more] = w.split(/[-–—]/).map(end => end.match(/\d{2,}/g)?.at(-1));
    if (from && to && !more) {
      const a = String(+whole(from)), b = to.length < a.length ? a.slice(0, -to.length) + to : to;
      if (a.length > 2 && +b > +a) {
        const between = [...by.keys()].filter(n => n >= +a && n <= +b).sort((x, y) => x - y);
        out.push(...(between.length ? between.map(n => ({ t: String(n), hit: by.get(n) })) : [{ t: w, hit: new Set() }]));
        full = a;
        continue;
      }
    }
    for (const [t] of w.matchAll(/(?<![\dx×])\d{2,}(?![\dx×])/g)) {
      const short = whole(t) !== t && by.get(+whole(t));
      const hit = short || by.get(+t) || (t.length > 2 || !full ? named(t) : new Set());
      if (!short && String(+t).length > 2 && hit.size) full = String(+t);
      out.push({ t, hit });
    }
  }
  return out.length ? out : words(fold(text)).map(t => ({ t, hit: named(t) }));
}

function drawGrid() {
  $('.missing')?.remove();
  if (S.shoot && S.tab === 'videos') return drawVideos();
  document.body.classList.remove('videosTab');
  $('#filterList').inert = false;
  const grid = $('#grid');
  const all = S.shoot ? S.shoot[S.tab] : S.favs;
  if (!S.shoot && !all.some(p => p.fav && `/${p.shoot_rel}` === S.favShoot)) S.favShoot = ''; // plus aucun favori dans celle-là
  // plus une étoile dans la collection : le filtre s'éteint, sinon la prochaine posée cacherait tout le reste
  if (!inPage().some(rated)) Object.assign(S, { minStars: 0, dev: false });
  // un filtre éteint pour cet onglet ne filtre pas, mais reste choisi pour l'autre
  const some = all.some(rated), minStars = some ? S.minStars : 0, dev = some && S.dev;
  for (const b of document.querySelectorAll('[data-stars]')) {
    b.classList.toggle('on', +b.dataset.stars <= S.minStars); // allumées jusqu'à l'étoile choisie
    b.setAttribute('aria-pressed', +b.dataset.stars === S.minStars); // seule l'étoile choisie est « enfoncée » : c'est elle qu'un reclic relâche
  }
  $('[data-dev]').setAttribute('aria-pressed', S.dev);
  // RAW exportés ou non : utile quand la collection a des deux
  const ex = $('#expFilter'), exp = S.shoot && S.tab === 'raws' && mixed() ? S.exp : '';
  if (ex) {
    ex.inert = S.tab !== 'raws' || !mixed();
    for (const b of ex.querySelectorAll('[data-exp]')) b.setAttribute('aria-pressed', b.dataset.exp === S.exp);
  }
  paintSize();
  // numéros tapés ou collés (« 9349 9351 », « A7V09349, A7V09351 » de « Copier les noms », « A7V09349.ARW ») : ces photos seulement
  const wanted = askedFor(S.find, inPage());
  const before = S.list, held = focusedTile();
  // page Favoris : un favori retiré disparaît au dessin suivant (fermeture du plein écran, autre shooting choisi)
  passes = p => (S.shoot || (p.fav && (!S.favShoot || `/${p.shoot_rel}` === S.favShoot))) &&
    FILTERS[S.filter][1](p) && p.stars >= minStars && (!dev || p.developed) &&
    (!exp || exported(p) === (exp === 'yes')) && (!wanted.length || wanted.some(w => w.hit.has(p)));
  S.list = sortPhotos(all.filter(passes));
  $('.sort').title = tr`Trier par : ${tr(SORTS[sortBy()])}`;
  $('#sortName').textContent = tr(SORT_SHORT[sortBy()]);
  // des numéros introuvables ici, mais présents dans la collection : le dire, et y mener
  const listed = new Set(S.list), away = wanted.filter(w => ![...w.hit].some(p => listed.has(p))), lost = away.filter(w => !w.hit.size).map(w => w.t);
  S.elsewhere = away.length ? inPage().filter(p => (S.shoot || p.fav) && away.some(w => w.hit.has(p))) : [];
  // une photo sortie de la liste quitte la sélection : un geste ne touche que ce qui se voit coché
  if (S.sel.size) {
    const here = new Set(S.list.map(p => p.key));
    for (const key of S.sel) if (!here.has(key)) S.sel.delete(key);
    drawSel();
  }
  for (const b of view.querySelectorAll('[data-tab]')) b.setAttribute('aria-pressed', b.dataset.tab === S.tab);
  // « Toutes » n'est allumé que si rien ne filtre
  for (const b of document.querySelectorAll('[data-filter]')) b.setAttribute('aria-pressed', b.dataset.filter === S.filter && (S.filter !== 'all' || !filtering()));
  for (const b of document.querySelectorAll('[data-favshoot]')) b.setAttribute('aria-pressed', b.dataset.favshoot === S.favShoot);
  paintCounts();
  paintShown(all.length);
  // la première vue affichée de chaque rafale porte le nombre de vues ; le trait s'arrête sous la dernière
  const same = (p, q) => q?.burst?.id === p.burst.id;
  const starts = S.list.map((p, i) => p.burst && !same(p, S.list[i - 1])), ends = S.list.map((p, i) => p.burst && !same(p, S.list[i + 1]));
  // Une liste d'options : le lecteur d'écran dit la photo, sa place et si elle est cochée, et laisse passer les touches du tri.
  // Un seul arrêt Tab, la dernière photo encadrée (voir focusin) ; coche et cœur sont pour la souris : F et le menu font ces gestes.
  grid.role = S.list.length ? 'listbox' : null;
  grid.classList.toggle('square', S.mode === 'square');
  grid.innerHTML = S.list.map((p, i) => `
    <figure class="${tileClass(p)}${starts[i] ? ' burstStart' : ''}${ends[i] ? ' burstEnd' : ''}" data-i="${i}" tabindex="${i ? -1 : 0}" role="option" aria-selected="${S.sel.has(p.key)}" aria-label="${esc(describe(p))}">
      ${starts[i] ? `<span class="burstN" aria-hidden="true" title="${tr`Rafale de ${p.burst.n} photos`}">${p.burst.n}</span>` : ''}
      <img loading="lazy" decoding="async" src="${esc(url('t', p.src, p.version))}" alt="" draggable="false">
      <button class="check" tabindex="-1" aria-label="${tr`Sélectionner ${esc(p.name)}`}" aria-pressed="${S.sel.has(p.key)}"></button>
      <button class="favBtn" tabindex="-1" aria-label="${tr('Favori')}" title="${tr('Favori (F)')}" aria-pressed="${p.fav}">${icon('heart')}</button>
      <figcaption>${esc(S.shoot ? p.name : `${shootOf(p)}, ${p.name}`)}</figcaption>
      <span class="marks" aria-hidden="true">${marks(p)}</span>
    </figure>`).join('') ||
    `<p class="empty">${S.elsewhere.length ? tr`${count(S.elsewhere.length, 'photo')} trouvée${S.elsewhere.length > 1 ? 's' : ''}, cachée${S.elsewhere.length > 1 ? 's' : ''} par les filtres ou dans un autre onglet.` : wanted.length ? tr('Aucune photo ne porte ces numéros ici.') : S.minStars || S.dev || S.exp ? tr('Aucune photo ne passe ces filtres.') : S.shoot ? tr(FILTERS[S.filter][2]) : tr('Vos favoris apparaîtront ici. Dans une collection, survolez une photo, puis cliquez sur le cœur ou appuyez sur F.')}</p>
    ${S.elsewhere.length ? `<p class="next"><button class="btn primary" data-do="showFound">${tr('Montrer')}</button></p>`
      : S.minStars || S.dev || S.exp ? `<p class="next"><button class="btn primary" data-do="noFilters">${tr('Effacer les filtres')}</button></p>`
      : S.shoot || wanted.length ? '' : `<p class="next noFavs"><a class="btn primary" href="#/">${tr('Voir les collections')}</a></p>`}`;
  // d'autres sont là : ce qui manque se dit au-dessus d'elles
  const hidden = S.list.length && S.elsewhere.length, s = hidden > 1 ? 's' : '';
  if (hidden || S.list.length && lost.length) grid.insertAdjacentHTML('beforebegin', `<p class="version missing">${[
    lost.length && tr`Introuvable${lost.length > 1 ? 's' : ''} ici : ${esc(lost.join(', '))}.`,
    hidden && `${tr`${count(hidden, 'photo')} trouvée${s}, cachée${s} par les filtres ou dans un autre onglet.`} <button class="btn" data-do="showFound">${tr('Montrer')}</button>`].filter(Boolean).join(' ')}</p>`);
  layout();
  if (S.list.length !== before.length) say(S.list.length ? count(S.list.length, 'photo') : $('.empty', grid).textContent);
  if (held) refocus(grid.children[place(before, +held.dataset.i)]);
}

/** Barre du bas : combien de photos sont montrées, sur combien ; le bouton qui les rend toutes dès que quelque chose filtre. */
function paintShown(all = S.shoot?.[S.tab].length ?? 0) {
  $('#shownCount').textContent = S.shoot && S.tab === 'videos' ? count(all, 'vidéo') : S.list.length < all ? tr`${nb(S.list.length)} sur ${nb(all)}` : count(all, 'photo');
  for (const b of document.querySelectorAll('[data-do=noFilters]:not(.primary)')) b.hidden = !filtering() || !!S.shoot && S.tab === 'videos';
  $('[data-panel=filters]').classList.toggle('active', !!filtering());
  for (const b of $('.modes').children) b.setAttribute('aria-pressed', b.dataset.mode === S.mode);
}
function setFilters(change) {
  if (!lb.hidden) closeLb(); // elle peut ne plus passer le filtre : la grille montre ce qu'il donne
  // la photo qu'on avait sous les yeux y reste, ou sa voisine ; tout remontré, celle d'avant les filtres
  const before = S.list, whole = !filtering();
  let at = eyed();
  if (whole) S.eye = before[at]?.key;
  Object.assign(S, change);
  drawGrid();
  if (!whole && !filtering() && at < 0) at = S.list.findIndex(p => p.key === S.eye);
  else at = at < 0 ? -1 : place(before, at);
  at > 0 ? toTop(at) : scrollPane(0);
}
/** La première vignette visible, ou -1 en haut de la page. */
function topTile() {
  const tiles = scrolled() ? view.querySelectorAll('.tile, .cover') : [], top = pane()?.getBoundingClientRect().top;
  let a = 0, b = tiles.length;
  while (a < b) {
    const mid = (a + b) >> 1;
    tiles[mid].getBoundingClientRect().bottom > top + 1 ? (b = mid) : (a = mid + 1);
  }
  return a < tiles.length ? a : -1;
}

// Dans la liste affichée (`list`), la place de la photo `at` de la liste d'avant ; partie, celle qui la suivait, sinon la dernière.
function place(before, at, list = S.list) {
  const here = new Map(list.map((p, i) => [p.key, i]));
  const next = before.slice(at).find(p => here.has(p.key));
  return next ? here.get(next.key) : list.length - 1;
}

// Grille de photos, en rangées justifiées : on remplit une rangée jusqu'à ce que sa hauteur passe sous la hauteur voulue.
// Les proportions de chaque photo sont respectées, sans recadrage. En grille carrée, c'est shoot.css qui range.
function layout() {
  const grid = $('#grid');
  if (document.body.dataset.view === 'import') layoutImport();
  else if (grid && S.list.length) {
    grid.style.setProperty('--cell', `${S.size}px`);
    if (S.mode !== 'square') justify(grid, S.list);
  }
  // taille, panneau ou fenêtre changés : la première photo visible le reste
  if (!eye?.el.isConnected) return;
  const r = eye.el.getBoundingClientRect();
  pane().scrollTop += r.top + eye.part * r.height - pane().getBoundingClientRect().top;
  eye.y = scrolled();
}
let eye = null; // la première vignette visible, et la part d'elle déjà passée sous l'en-tête
const eyed = () => (scrolled() && eye?.el.isConnected ? +eye.el.dataset.i : -1);
function toTop(i) {
  const el = $('#grid').children[i];
  el.scrollIntoView();
  eye = { el, part: 0, y: scrolled() };
}
view.addEventListener('scroll', () => {
  if (eye?.el.isConnected && Math.abs(scrolled() - eye.y) < 1) return; // notre propre défilement : la même photo, sans dériver
  const el = view.querySelectorAll('.tile, .cover')[topTile()], r = el?.getBoundingClientRect();
  eye = el ? { el, part: (pane().getBoundingClientRect().top - r.top) / r.height, y: scrolled() } : null;
}, true);
function justify(grid, photos) {
  const width = grid.getBoundingClientRect().width, gap = 4; // au centième : `clientWidth` arrondit, et une rangée trop large d'un cheveu perd sa dernière photo
  let row = [], sum = 0;
  const flush = h => {
    for (const [tile, r] of row) {
      tile.style.width = `${Math.floor(r * h * 100) / 100}px`; // arrondi vers le bas : la rangée ne déborde jamais
      tile.style.height = `${h}px`;
    }
    row = [];
    sum = 0;
  };
  photos.forEach((p, i) => {
    const r = p.w / p.h;
    row.push([grid.children[i], r]);
    sum += r;
    const h = (width - gap * (row.length - 1)) / sum;
    if (h <= S.size) flush(h);
  });
  flush(S.size); // dernière rangée incomplète : hauteur voulue, alignée à gauche
}

function refreshTile(p) {
  const shot = $('#film').children[S.shots.indexOf(p) - reel];
  if (shot) {
    shot.classList.toggle('rej', p.flag === 2);
    $('.foot', shot).innerHTML = rating(p);
  }
  const tile = $('#grid')?.children[S.list.indexOf(p)];
  if (!tile?.classList.contains('tile')) return;
  tile.classList.toggle('rej', p.flag === 2);
  tile.ariaLabel = describe(p);
  $('.marks', tile).innerHTML = marks(p);
  $('.favBtn', tile).setAttribute('aria-pressed', p.fav);
}

// ---------- sélection et copie

// Les étoiles de la sélection, quand toutes ses photos ont les mêmes.
function paintSelStars() {
  const [first, ...others] = S.list.filter(p => S.sel.has(p.key));
  paintStars($('#selStars'), first && others.every(p => p.stars === first.stars) ? first.stars : 0);
}

function drawSel() {
  document.body.classList.toggle('picking', S.sel.size > 0);
  $('#selbar').inert = !S.sel.size;
  if (!S.sel.size) S.span = [];
  paintSelStars();
  const was = $('#selCount').textContent, now = tr`${count(S.sel.size, 'photo')} sélectionnée${S.sel.size > 1 ? 's' : ''}`;
  if (was && was !== now) say(now);
  $('#selCount').textContent = now;
  $('#selCount').dataset.n = nb(S.sel.size); // tout ce qui tient dans une petite fenêtre
  $('#selCount').dataset.mid = tr`${nb(S.sel.size)} cochée${S.sel.size > 1 ? 's' : ''}`;
  $('#grid')?.classList.toggle('selecting', S.sel.size > 0);
}

function select(i, on) {
  const p = S.list[i], tile = $('#grid').children[i];
  on ? S.sel.add(p.key) : S.sel.delete(p.key);
  tile.classList.toggle('sel', on);
  tile.ariaSelected = on;
  $('.check', tile).setAttribute('aria-pressed', on);
}

/** Un clic coche ou décoche. `range` (Maj) : tout ce qui va de la dernière photo cochée à celle-ci ; plus près, la plage raccourcit. */
function toggleSel(i, range) {
  let last = range ? S.list.findIndex(p => p.key === S.last) : -1; // plus dans la liste : un clic simple
  if (range && last < 0) last = +(focusedTile()?.dataset.i ?? -1); // rien de coché : depuis la photo encadrée
  if (last < 0) {
    select(i, !S.sel.has(S.list[i].key));
    S.span = [];
  } else {
    for (const j of S.span ?? []) if (S.list[j]) select(j, false);
    S.span = [];
    for (let j = Math.min(i, last); j <= Math.max(i, last); j++) {
      if (j !== last && !S.sel.has(S.list[j].key)) S.span.push(j); // celles que la plage ajoute : les siennes seules s'enlèvent
      select(j, true);
    }
  }
  S.last = S.list[last < 0 ? i : last].key;
  drawSel();
}

function clearSel() {
  if ($('#grid')) S.list.forEach((p, i) => S.sel.has(p.key) && select(i, false));
  S.sel.clear();
  S.last = null;
  drawSel();
}

/** La version à copier (voir copyChoices), et si les rejetées en sont. `Entrée` valide le choix de la dernière fois. Rend [choix, photos]. */
function ask(picked) {
  const dlg = $('#askDlg'), rejected = picked.filter(p => p.flag === 2).length, box = $('#askSpare input');
  $('#askSpare').hidden = !rejected || rejected === picked.length;
  $('#askSpare span').textContent = tr(rejected > 1 ? 'Sans les photos rejetées' : 'Sans la photo rejetée');
  $('#askWhat').textContent = count(picked.length, 'photo') + (rejected ? tr`, dont ${nb(rejected)} rejetée${rejected > 1 ? 's' : ''}` : '') + '.';
  box.checked = false;
  const chosen = () => (box.checked ? picked.filter(p => p.flag !== 2) : picked);
  const draw = () => {
    const choices = copyChoices(chosen()), last = localStorage.copyKind;
    const first = choices.some(([value]) => value === last) ? last : choices[0]?.[0];
    $('#askChoices').innerHTML = choices.map(([value, label, about]) =>
      `<button class="btn${value === first ? ' primary' : ''}" value="${value}">${esc(label)}${about ? `<small>${esc(about)}</small>` : ''}</button>`).join('');
  };
  box.onchange = draw;
  draw();
  dlg.returnValue = '';
  dlg.showModal();
  $('#askChoices .primary')?.focus();
  return new Promise(done => dlg.addEventListener('close', () => done([dlg.returnValue, chosen()]), { once: true }));
}

// Ce que chaque choix copie pour une photo. « send » : l'export qui s'ouvre partout, sinon l'image de l'appareil, à côté du RAW ou
// rangée dedans. « camera » : l'image de l'appareil même quand un export existe.
const COPIED = {
  send: p => p.files.jpg || p.files.png || p.files.webp || COPIED.camera(p),
  camera: p => p.files.boitier || p.files.raw,
};
const copied = kind => COPIED[kind] ?? (p => p.files[kind]);

function copyChoices(picked) {
  const total = picked.length, n = f => picked.filter(f).length;
  const bare = p => COPIED.camera(p) && COPIED.send(p) === COPIED.camera(p); // rien de retouché à envoyer
  const camera = n(bare), small = n(p => bare(p) && p.real);
  const formats = ['png', 'webp'].filter(k => n(p => p.files[k] && COPIED.send(p) === p.files[k]));
  if (n(p => bare(p) || p.files.jpg)) formats.unshift('jpg');
  const about = [tr('S’ouvre partout.')];
  if (camera) about.push(tr`${camera === total ? tr('C’est l’image de l’appareil') : tr`Pour ${count(camera, 'photo')}, c’est l’image de l’appareil`}, sans retouche${!small ? '' : small === total ? tr(', en taille réduite') : tr`, en taille réduite pour ${count(small, 'photo')}`}.`);
  const same = k => picked.every(p => copied(k)(p) === COPIED.send(p)); // déjà ce que donne « Pour envoyer »
  return [
    ['send', tr`Pour envoyer : ${formats.map(k => (k === 'jpg' ? 'JPEG' : FORMATS[k])).join(tr(' ou '))}`, about.join(' ')],
    ['raw', tr('Pour retoucher : RAW'), tr('Le fichier d’origine et ses notes Lightroom. S’il n’en a pas : 1 étoile si la photo est gardée, 5 si elle est aussi en favori.')],
    ...['jpg', 'webp', 'png', 'tif'].filter(k => !same(k)).map(k => [k, FORMATS[k]]),
    ...(same('camera') ? [] : [['camera', tr('JPEG de l’appareil, sans retouche')]]),
  ].map(([k, label, why]) => [k, label, why, n(copied(k))]).filter(c => c[3])
    .map(([k, label, why, has]) => [k, has === total ? label : tr`${label} (${count(has, 'photo')} sur ${total})`, why]);
}

async function copyPhotos(all) {
  const [kind, picked] = await ask(all);
  if (!kind) return;
  localStorage.copyKind = kind;
  const dest = await call('pick_folder', { title: tr('Choisir un dossier') });
  if (!dest || copying) return;
  const rels = [...new Set(picked.map(copied(kind)).filter(Boolean))];
  const ids = Object.fromEntries(picked.filter(p => p.key === p.src).map(p => [p.src, p.id])); // les RAW, tels qu'ils ont été cochés
  // pendant la copie : avancement affiché, boutons bloqués (un second clic relancerait la même copie)
  setCopying(true);
  showWork(tr`Copie de ${count(rels.length, 'fichier')} en cours…`);
  const progress = setInterval(async () => {
    const [done, total] = await invoke('copy_progress').catch(() => [0, 0]);
    if (copying && total) showWork(tr`Copie en cours : ${nb(done)} sur ${nb(total)}`);
  }, 400);
  let r;
  try {
    await queue.catch(() => {}); // des étoiles encore en route : la copie emporte leur .xmp
    r = await call('copy_files', { rels, dest, camera: kind === 'send' || kind === 'camera', ids });
  } catch {
    return; // call() a affiché la raison
  } finally {
    clearInterval(progress);
    showWork('');
    $('#closeDlg').close(''); // copie finie pendant la question : son résultat s'affiche, fermer redevient immédiat
    setCopying(false);
  }
  const parts = [tr`${count(r.copied, 'photo')} copiée${r.copied > 1 ? 's' : ''} dans ${dest.split(/[\\/]/).pop()}`];
  if (r.skipped) parts.push(tr`${r.skipped} déjà présente${r.skipped > 1 ? 's' : ''}`);
  if (r.notes) parts.push(tr`${count(r.notes, 'note')} pour Lightroom à côté`);
  if (r.notes_kept) parts.push(r.notes_kept > 1 ? tr`${r.notes_kept} notes différentes déjà là, laissées telles quelles` : tr('une note différente déjà là, laissée telle quelle'));
  if (!r.failed) {
    toast(parts.join(', '), r.notes_kept ? 9000 : undefined);
    // seulement les photos copiées : d'autres ont pu être cochées pendant la copie
    const gone = new Set(picked.map(p => p.key));
    if ($('#grid')) S.list.forEach((p, i) => gone.has(p.key) && S.sel.has(p.key) && select(i, false));
    return drawSel();
  }
  // des échecs : le message reste, avec les fichiers concernés ; la sélection aussi, pour réessayer
  const listed = r.failures.slice(0, 5).map(fromRust).join(tr(' ; ')) + (r.failed > 5 ? tr` ; et ${r.failed - 5} de plus` : '');
  notice(tr`${parts.join(', ')}, ${r.failed} en échec. ${listed}.`);
}
let copying = false;
function setCopying(on) {
  copying = on;
  $('#selCopy').disabled = on;
  if ($('#copyKept')) $('#copyKept').disabled = on;
}

// Avancement d'un travail demandé (copie, planche-contact), à la place de celui des miniatures : `toast` reste aux réponses et aux erreurs.
let work = '';
function showWork(text) {
  const pill = $('#pill');
  work = text;
  pill.hidden = !text;
  pill.textContent = text;
  pill.classList.toggle('asked', !!text);
}

// Appelée par Rust quand on ferme la fenêtre pendant une copie ou un import.
function askClose() {
  const dlg = $('#closeDlg'), importing = $('#impRun').open, done = tr(importing ? 'importées' : 'copiées');
  if (dlg.open) return;
  $('h2', dlg).textContent = tr(importing ? 'Un import est en cours' : 'Une copie est en cours');
  $('.hint', dlg).textContent = tr`« Attendre la fin » : Passevue reste ouverte et ${tr(importing ? 'l’import' : 'la copie')} continue. « Arrêter et fermer » : les photos déjà ${done} restent, les autres ne sont pas ${done}. Aucune photo incomplète n’est laissée.`;
  dlg.returnValue = '';
  dlg.showModal();
  $('.primary', dlg).focus(); // Entrée attend, ne coupe rien
}
$('#closeDlg').addEventListener('close', e => {
  if (e.target.returnValue !== 'stop') return;
  toast($('#impRun').open ? 'Arrêt de l’import…' : 'Arrêt de la copie…', 0);
  call('stop_and_close').catch(() => {});
});

// Noms pour Lightroom : celui du RAW quand la photo en a un (c'est lui qu'on y retouche), sinon celui du fichier.
// Dans Lightroom, filtre Texte, « Nom de fichier », « Contient », puis coller : seules ces photos restent affichées.
const lrName = p => (p.files.raw ? p.files.raw.split('/').pop().replace(/\.[^.]+$/, '') : p.name);

async function copyNames() {
  const names = [...new Set(S.list.filter(p => S.sel.has(p.key)).map(lrName))];
  const text = names.join(', ');
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    // repli : l'ancienne commande de copie, qui passe par un champ de texte
    const area = Object.assign(document.createElement('textarea'), { value: text });
    document.body.append(area);
    area.select();
    const ok = document.execCommand('copy');
    area.remove();
    if (!ok) return notice('Les noms n’ont pas pu être copiés. Réessayez dans un instant.');
  }
  notice(tr`${count(names.length, 'nom')} copié${names.length > 1 ? 's' : ''}. Dans Lightroom, Bibliothèque : Ctrl+F, « Nom de fichier », « Contient », puis Ctrl+V.`);
}

// ---------- plein écran

const Z = { z: 1, x: 0, y: 0, drag: null };
let pointer = null; // dernière position du pointeur sur la photo : Espace y zoome

// `shots` : la grille entière, ou la sélection seule (voir openSel). La photo ouverte se lit toujours dans S.shots, une vignette dans S.list.
function openLb(i, shots = S.list) {
  S.lb = i;
  S.only = shots !== S.list;
  S.shots = shots;
  switched = performance.now();
  lb.hidden = false;
  view.inert = dock.inert = true;
  $('#goBack').disabled = false;
  $('#lbInfo').hidden = !S.info;
  S.marked = 0; // marques posées depuis, moins celles annulées ou refusées (voir closeLb)
  lb.focus();
  Object.assign(Z, { z: 1, x: 0, y: 0 }); // une photo ouverte depuis la grille se montre entière
  showLb();
}

// Entrée, des photos cochées : elles seules, en grand. Une flèche passe de l'une à l'autre, sans tout ce qui les sépare dans la grille.
const onlySel = () => S.only;
const openSel = () => openLb(0, S.list.filter(p => S.sel.has(p.key)));
const openSelItem = () => ({ text: 'Ouvrir seulement ces photos', hint: 'Entrée', run: openSel, disabled: S.sel.size < 2 });

function closeLb() {
  if (lb.hidden) return;
  stopShow();
  clearTimeout(settle);
  const p = S.shots[S.lb], compared = onlySel() && S.marked > 0;
  switched = performance.now();
  lb.hidden = true;
  view.inert = dock.inert = false;
  if (compared) clearSel(); // comparées et triées : encore cochées, la touche suivante les remarquerait toutes
  S.lb = -1;
  S.shots = [];
  lbImg.removeAttribute('src');
  lbImg.ariaLabel = null;
  // les voisines et l'original, décodés en pleine définition (plus de 100 Mo chacun), ne restent pas en mémoire
  S.pre = S.near = [];
  S.original = null;
  $('#film').textContent = '';
  S.filmOf = null;
  paintPlace();
  // le tri a pu faire sortir des photos du filtre en cours (ou des favoris), les étoiles changer leur place : la grille se remet à jour à la fermeture
  const before = S.list, at = before.indexOf(p);
  if ((S.filter !== 'all' || S.minStars || !S.shoot || sortBy() === 'stars') && $('#grid')) drawGrid();
  const tile = $('#grid')?.children[place(before, at)];
  if (!tile) return lb.blur(), refocus(); // plus aucune photo ici
  frame(tile);
}

// D'une photo à l'autre, le zoom et sa position restent : on compare les vues d'une rafale au même endroit.
// L'autre version d'une photo : la retouche d'un RAW, le RAW d'une retouche (R en plein écran).
const altOf = p => (p.files.raw !== p.src ? p.files.raw : ['jpg', 'webp', 'png', 'tif'].map(k => p.files[k]).find(Boolean));
const shown = p => (S.alt && altOf(p)) || p.src;
// L'image nette d'une photo. Un RAW dont l'aperçu est réduit montre le JPEG de l'appareil : c'est alors lui que donne `full`.
const sharpUrl = p => url('v', p.src === p.files.raw ? p.full : p.src, p.version);

// Pas encore arrivée : rien à l'écran, plutôt que la photo d'avant sous le nom de celle-ci (onload la montre)
function showImage(src) {
  lbImg.src = src;
  lbImg.style.visibility = lbImg.complete ? '' : 'hidden';
}

// l'image affichée : sa miniature, déjà là, en attendant l'image nette
function loadShown(p) {
  showImage(url('t', shown(p), p.version));
  S.original = null;
  S.wide = 0; // largeur de l'image nette affichée
  sharpen(p, S.alt ? url('v', shown(p), p.version) : sharpUrl(p));
}

// Une image arrivée ne remplace celle qui est affichée que si elle est plus fine : un TIFF, montré en 2560 points, ne prend pas la
// place d'un JPEG de 6000. À largeur égale, l'original (`original`) passe : un PNG n'a pas les défauts de sa version écran.
function sharpen(p, src, original) {
  const im = Object.assign(new Image(), { src }), alt = S.alt;
  im.decode().then(() => {
    if (S.shots[S.lb] !== p || S.alt !== alt || im.naturalWidth + !!original <= S.wide) return;
    S.wide = im.naturalWidth;
    showImage(src);
  }).catch(() => {});
  return im;
}

// Photo illisible : si c'est un RAW qui a un JPEG de même nom, c'est lui qui s'affiche ; sinon la barre le dit.
lbImg.onerror = () => {
  const p = S.shots[S.lb];
  if (!p || lb.hidden) return;
  if (p.files.raw === p.src && altOf(p) && !S.alt) return toggleAlt();
  lbImg.style.visibility = 'hidden'; // pas d'icône cassée
  if (p.full === p.files.boitier && !S.wide) return; // la miniature seule manque : le JPEG de l'appareil arrive
  p.unreadable = shown(p);
  paintLb();
};
lbImg.onload = () => {
  lbImg.style.visibility = '';
  if (!lb.hidden) paintLevel();
};

// Flèche maintenue : les pas s'enchaînent en miniatures, et seule la photo où l'on s'arrête est chargée en grand
// (après 150 ms de calme), au lieu d'empiler des décodages de 30 mégapixels pour des photos déjà dépassées.
// Appui par appui, même à dix photos par seconde, l'image nette est demandée tout de suite.
const SETTLE = 150, BURSTING = 70; // deux pas plus rapprochés : pas un doigt
let lastStep = 0, settle;

function showLb() {
  const p = S.shots[S.lb];
  if (S.help === 2) S.help = 0; // une photo triée, puis une autre : le geste est appris
  S.original = null;
  S.wide = 0;
  S.alt = false; // chaque photo s'ouvre sur elle-même ; R montre l'autre version
  applyZoom();
  showImage(url('t', p.src, p.version)); // la miniature, tout de suite
  // celles des voisines, demandées d'avance : pellicule fermée, personne d'autre ne le fait
  S.near = [1, 2, 3, 4, -1].map(d => S.shots[S.lb + d]).filter(Boolean).map(n => Object.assign(new Image(), { src: url('t', n.src, n.version) }));
  clearTimeout(settle);
  const now = performance.now(), hurried = window.event?.repeat || now - lastStep < BURSTING;
  lastStep = now;
  const sharp = () => {
    if (lb.hidden || S.shots[S.lb] !== p) return;
    loadShown(p);
    // voisines chargées d'avance (gardées dans S.pre pour ne pas être abandonnées), la suivante déjà décodée
    S.pre = [1, -1, 2].map(d => S.shots[S.lb + d]).filter(Boolean).map(n => Object.assign(new Image(), { src: sharpUrl(n) }));
    if (S.shots[S.lb + 1]) S.pre[0].decode().catch(() => {});
    if (Z.z > 1) loadOriginal();
  };
  hurried ? (settle = setTimeout(sharp, SETTLE)) : sharp();
  paintLb();
}

// ---------- réglages de prise de vue (touche I) : lus dans le RAW (ou le JPEG sans RAW), seulement pour la photo affichée
const INFO = new Map(); // fichier → réglages (null : rien à lire)
let infoWait;
const num = v => nb(v, { maximumFractionDigits: 1 });
// 1/1000 s ou 1/3 s ; à partir de 0,4 s, comme l'écrit le boîtier : 0,4 s, 1,3 s, 4 s
const speed = t => {
  const inv = 1 / t;
  return t < 0.4 && Math.abs(inv - Math.round(inv)) < 0.05 * inv ? `1/${Math.round(inv)} s` : `${num(t)} s`;
};
// Le panneau de droite : prise de vue, puis le fichier.
function infoHTML(x, p) {
  const day = x?.date || p.date, lines = (rows, name) => `<dl${name ? ` class="${name}"` : ''}>${rows.filter(([, v]) => v).map(([k, v]) => `<dt>${tr(k)}</dt><dd>${esc(v)}</dd>`).join('')}</dl>`;
  const shot = x && [x.exposure && speed(x.exposure), x.aperture && `f/${num(x.aperture)}`, x.iso && `ISO ${x.iso}`, x.focal && `${num(x.focal)} mm`];
  const none = x !== undefined && !shot?.some(Boolean) && !x?.lens;
  return `<h2>${tr('Informations')}</h2>
    <div class="shot">${none ? `<p class="hint">${tr('Aucun réglage de prise de vue dans ce fichier')}</p>` : `<ul>${(shot || ['…', '…', '…', '…']).map(v => `<li>${esc(v || '–')}</li>`).join('')}</ul><p>${esc(x?.lens || '')}</p>`}</div>
    ${lines([['Nom', p.name], ['Format', Object.values(p.files).map(f => f.split('.').pop().toUpperCase()).join(', ')], ['Dimensions', p.real ? p.real.join(' × ') : `${p.w} × ${p.h}`],
      ['Prise le', day && !isNaN(when({ date: day })) ? longDate(when({ date: day })) : ''], ['Heure', day?.slice(11, 19)], ['Collection', shootOf(p)],
      ['Lightroom', p.developed && tr('Retouchée')], ['Dossier', p.src.split('/').slice(0, -1).join(' › ')]])}`;
}
function paintInfo(p) {
  const el = $('#lbInfo');
  el.hidden = !S.info;
  $('#lbInfoBtn').setAttribute('aria-pressed', S.info);
  if (!S.info) return;
  const file = p.files.raw || p.src;
  el.innerHTML = infoHTML(INFO.get(file), p);
  // flèche maintenue : on attend que la photo se pose avant de lire le fichier
  clearTimeout(infoWait);
  if (INFO.has(file)) return;
  infoWait = setTimeout(async () => {
    INFO.set(file, await invoke('get_info', { rel: file }).catch(() => null));
    if (S.shots[S.lb] === p) paintInfo(p);
  }, SETTLE);
}
function toggleInfo() {
  S.info = !S.info;
  localStorage.info = S.info ? '1' : '';
  paintLb();
}

// ---------- pellicule : les photos que les flèches parcourent
const SHOT = 96; // largeur d'une case (voir #film, overlay.css)
const REEL = 81; // cases présentes à la fois : au-delà de 2 000 photos, les avoir toutes ralentit chaque touche
let reel = 0; // rang de la première
/** Les cases autour de la photo `at`, si celles qui sont là n'y vont pas. Une marge de chaque côté tient la place des autres. */
function fillFilm(at) {
  const film = $('#film'), n = S.shots.length, end = reel + film.childElementCount;
  const edge = film.clientWidth / SHOT / 2 + 8; // de la case du milieu au bord de l'écran, et un peu d'avance
  if (S.filmOf === S.shots && (!reel || at >= reel + edge) && (end === n || at < end - edge)) return;
  S.filmOf = S.shots;
  reel = Math.max(0, Math.min(at - (REEL >> 1), n - REEL));
  film.innerHTML = S.shots.slice(reel, reel + REEL).map((p, k) => `<button tabindex="-1" data-shot="${reel + k}"${p.flag === 2 ? ' class="rej"' : ''}><img loading="lazy" decoding="async" src="${esc(url('t', p.src, p.version))}" alt="" draggable="false"><span class="foot">${rating(p)}</span></button>`).join('');
  film.firstChild.style.marginLeft = `${reel * SHOT}px`;
  film.lastChild.style.marginRight = `${Math.max(0, n - reel - REEL) * SHOT}px`;
  film.children[S.lb - reel]?.classList.add('here');
}
$('#film').addEventListener('scroll', e => S.filmOf && fillFilm(Math.floor((e.target.scrollLeft + e.target.clientWidth / 2) / SHOT)));
function drawFilm() {
  const film = $('#film');
  film.hidden = !S.film;
  $('#lbFilm').setAttribute('aria-pressed', S.film);
  if (!S.film) return;
  fillFilm(S.lb);
  $('.here', film)?.classList.remove('here');
  film.children[S.lb - reel]?.classList.add('here');
  film.scrollLeft = 6 + S.lb * SHOT - (film.clientWidth - SHOT) / 2; // 6 : marge de #film
}
$('#film').addEventListener('click', e => {
  const shot = e.target.closest('[data-shot]');
  if (shot) step(+shot.dataset.shot - S.lb);
});
$('#film').addEventListener('wheel', e => {
  e.preventDefault();
  e.currentTarget.scrollLeft += e.deltaY || e.deltaX;
}, { passive: false });
$('#lbFilm').onclick = () => {
  S.film = !S.film;
  localStorage.film = S.film ? '1' : '';
  drawFilm();
};

function paintLb() {
  const p = S.shots[S.lb], at = S.lb + 1, n = S.shots.length;
  const rank = onlySel() ? tr`${at} sur ${n} sélectionnée${n > 1 ? 's' : ''}` : tr`${at} sur ${n}`;
  const state = p.flag === 1 ? `<b>${tr('Gardée')}</b>` : p.flag === 2 ? `<b class="rej">${tr('Rejetée')}</b>` : '';
  const burst = p.burst ? ` <span>${tr`rafale, photo ${p.burst.i} sur ${p.burst.n}`}</span>` : '';
  const raw = p.files.raw === p.src;
  const alt = p.unreadable === shown(p) ? `<em>${tr('aperçu illisible')}</em>` : S.alt ? `<em>${tr(raw ? 'export' : 'RAW, avant retouche')}</em>`
    : p.real ? `<em>${tr`Aperçu ${p.w} × ${p.h}, la photo fait ${p.real.join(' × ')}`}</em>` : '';
  // dans les favoris, le nom du shooting mène à ce shooting
  const where = S.shoot ? '' : `<a class="toShoot" href="#/s/${encodeURIComponent(p.shoot_rel)}" title="${tr('Ouvrir cette collection')}">${esc(shootOf(p))}</a> `;
  $('#lbName').innerHTML = `<span class="who">${where}<span>${esc(p.name)}</span>${alt}</span> <span class="state"><span>${rank}</span>${burst} ${state}${lightroom({ ...p, stars: 0 })}</span>`;
  paintInfo(p);
  drawFilm();
  // le même texte nomme l'image et s'annonce quand il change : autre photo, autre marque
  const said = describe(p, rank);
  if (lbImg.ariaLabel !== said) say((lbImg.ariaLabel = said));
  const lbAlt = $('#lbAlt');
  lbAlt.hidden = !altOf(p);
  lbAlt.firstChild.textContent = `${tr(raw ? 'Voir l’export' : 'Voir le RAW')} `;
  lbAlt.setAttribute('aria-pressed', !!S.alt);
  $('#lbFav').setAttribute('aria-pressed', p.fav);
  $('#lbBurst').disabled = !p.burst;
  $('#lbKeep').setAttribute('aria-pressed', p.flag === 1);
  $('#lbRej').setAttribute('aria-pressed', p.flag === 2);
  paintStars($('#lbStars'), p.stars);
  $('#lbStars').title = p.files.raw ? '' : tr('Cette photo n’a pas de RAW : ses étoiles restent dans Passevue.');
  for (const b of lb.querySelectorAll('[data-step]')) b.disabled = !S.shots[S.lb + +b.dataset.step];
  const arrow = `<svg class="ic" role="img" aria-label="${tr('flèche droite')}"><use href="#i-forward"/></svg>`;
  const help = $('#lbHelp'), next = S.lb < S.shots.length - 1 ? ` ${tr`Et maintenant, ${arrow} pour la suivante.`}` : '';
  help.hidden = !S.help;
  help.innerHTML = !S.help ? ''
    : p.flag === 1 ? tr`Gardée.${next} À la fin, le filtre « Gardées » réunit toutes les photos gardées.`
    : p.flag === 2 ? tr`Rejetée, mais toujours sur le disque.${next}`
    : p.fav ? tr`En favori.${next} La page « Favoris » les réunit.`
    : tr`Gardez les bonnes photos, rejetez les autres, ${arrow} pour la suivante. Aucun fichier n’est supprimé.`;
}

function step(d) {
  const i = S.lb + d;
  if (i >= S.shots.length) return theEnd();
  if (i < 0) return;
  // d'une verticale à une horizontale, le même zoom ne montre plus la même chose : photo entière
  const landscape = p => p.w > p.h;
  if (landscape(S.shots[S.lb]) !== landscape(S.shots[i])) Object.assign(Z, { z: 1, x: 0, y: 0 });
  S.lb = i;
  showLb();
}

/** Marquer, puis photo suivante : la marque s'annonce avec elle (`say` ne dit que le dernier texte). */
function stepMarked() {
  const marked = lbImg.ariaLabel;
  step(1);
  if (lbImg.ariaLabel !== marked) say(`${marked}. ${lbImg.ariaLabel}`);
}

// Avancer après la dernière photo : où en est le tri de l'onglet, et de quoi reprendre ce qui reste. Une seule fois si la touche est tenue.
function theEnd() {
  const all = onlySel() ? S.shots : S.shoot?.[S.tab] ?? S.favs, n = k => all.filter(FILTERS[k][1]).length, kept = n('kept'), left = n('todo');
  const text = tr`Dernière photo : ${nb(kept)} gardée${kept > 1 ? 's' : ''}, ${nb(left)} à trier.`;
  if (!$('#toast').hidden && $('#saidToast').textContent.trimEnd() === text) return;
  const more = left && left < all.length && S.shoot && !onlySel() && S.filter !== 'todo';
  toast(text, more ? 10000 : undefined, more ? ['Voir ce qui reste', () => (setFilters({ ...NO_FILTER, filter: 'todo' }), S.list.length && openLb(0))] : undefined);
}

// ---------- diaporama
// D en plein écran : tout l'écran (sans barre de titre), barre et flèches cachées, curseur caché après 2 s d'immobilité,
// photo suivante toutes les 4 s, en boucle, sur la liste affichée (onglet, filtres, favoris) ou les seules photos cochées. ← → avancent à la main et le
// compte repart. Échap, D, un clic ou toute autre touche : fin du diaporama, la photo reste ouverte.
const SLIDE = 4000, IDLE = 2000;
const show = { on: false, timer: 0, idle: 0 };

function startShow() {
  if (show.on) return;
  show.on = true;
  Object.assign(Z, { z: 1, x: 0, y: 0 }); // photo entière
  applyZoom();
  lb.classList.add('slideshow');
  invoke('fullscreen', { on: true }).catch(() => {}); // à défaut, le diaporama tourne dans la fenêtre
  wake();
  nextSlide();
}

function stopShow() {
  if (!show.on) return;
  show.on = false;
  clearTimeout(show.timer);
  clearTimeout(show.idle);
  lb.classList.remove('slideshow', 'idle');
  invoke('fullscreen', { on: false }).catch(() => {});
}

// curseur visible tant que la souris bouge
function wake() {
  lb.classList.remove('idle');
  clearTimeout(show.idle);
  show.idle = setTimeout(() => show.on && lb.classList.add('idle'), IDLE);
}

// La suivante n'est montrée qu'une fois décodée en version écran : jamais sa miniature floue.
function showSlide(i) {
  const p = S.shots[i], im = new Image();
  im.src = sharpUrl(p);
  return im.decode().catch(() => {}).then(() => {
    if (!show.on || lb.hidden) return;
    S.lb = i;
    showLb();
    showImage(im.src);
  });
}

function nextSlide() {
  clearTimeout(show.timer);
  show.timer = setTimeout(() => show.on && showSlide((S.lb + 1) % S.shots.length).then(() => show.on && nextSlide()), SLIDE);
}

function slideStep(d) {
  showSlide((S.lb + d + S.shots.length) % S.shots.length);
  nextSlide();
}

lb.addEventListener('pointermove', () => show.on && wake());
// la souris ne donne pas le focus aux boutons : après un clic sur « Garder », Espace zoome encore, et Entrée ouvre la sélection
// (mais un champ le perd, pour la photo ouverte s'il y en a une : après un numéro cherché puis « Gardées », P trie au lieu de s'écrire)
const keepFocus = e => {
  e.preventDefault();
  if (document.activeElement.matches('input')) lb.hidden ? document.activeElement.blur() : lb.focus();
};
for (const bar of [lb, dock, panel, $('#strip')]) bar.addEventListener('mousedown', e => e.target.closest('button, a') && keepFocus(e));
view.addEventListener('mousedown', e => e.target.closest('.head button, .head a') && keepFocus(e));
// le cœur et la case d'une vignette le lui laissent : Entrée et Espace l'ouvrent, au lieu de refaire le clic
view.addEventListener('mousedown', e => {
  const tile = e.target.closest('.favBtn, button.check')?.closest('.tile');
  if (!tile) return;
  keepFocus(e);
  tile.focus({ preventScroll: true });
});
// un clic rend la main (sans rien déclencher d'autre)
lb.addEventListener('click', e => {
  if (!show.on) return;
  e.stopPropagation();
  stopShow();
}, true);

// Bas / Haut : première vue de la rafale (ou de la vue isolée) suivante / précédente, photo entière.
function jumpGroup(d) {
  // rangée par étoiles, une rafale peut être en morceaux : chacun compte pour un groupe
  const start = i => {
    while (i && group(S.shots[i - 1]) === group(S.shots[i])) i--;
    return i;
  };
  let i = S.lb;
  if (d > 0) {
    while (i < S.shots.length && group(S.shots[i]) === group(S.shots[S.lb])) i++;
  } else {
    i = start(i);
    if (i === 0) return;
    i = start(i - 1);
  }
  if (i >= S.shots.length) return theEnd();
  Object.assign(Z, { z: 1, x: 0, y: 0 });
  S.lb = i;
  showLb();
}

// G : garder la vue affichée, rejeter les autres vues affichées et encore non triées de sa rafale, passer à la suivante.
// Les vues déjà gardées, rejetées, en favori, notées ou retouchées ne sont pas touchées. Exception : dans « Gardées », la seconde passe, où G
// départage les vues gardées ; les favoris y restent à l'abri.
// `key` : par la touche. La toute première fois, elle dit ce qu'elle fait : ailleurs (Lightroom), G ramène à la grille.
function keepBestOfBurst(key) {
  const p = S.shots[S.lb], spared = o => o.fav || S.filter !== 'kept' && (o.flag || o.stars || o.developed);
  const rest = p.burst ? S.shots.filter(o => group(o) === group(p) && o !== p) : [], others = rest.filter(o => !spared(o));
  if (key && others.length && !localStorage.burst) {
    localStorage.burst = 1;
    if (others.length < rest.length) {
      return toast(tr`G garde cette photo et rejette ${others.length} des ${rest.length} autres de la rafale. ${S.filter === 'kept' ? tr('Celles en favori ne changent pas.') : tr('Celles déjà triées, notées, retouchées ou en favori ne changent pas.')} Appuyez encore pour le faire.`, 10000);
    }
    return toast(tr`G garde cette photo et rejette ${others.length > 1 ? tr`les ${others.length} autres` : tr('l’autre')} de la rafale. Appuyez encore pour le faire.`, 10000);
  }
  if (others.length) localStorage.burst = 1;
  const left = rest.filter(o => spared(o) && !o.flag).length; // épargnées, mais toujours « à trier »
  act([{ key: p.key, flag: 1 }, ...others.map(o => ({ key: o.key, flag: 2 }))], changed => {
    const n = changed.filter(m => m.key !== p.key).length, s = n > 1 ? 's' : '';
    return [tr`${p.name} gardée, ${n} autre${s} photo${s} de la rafale rejetée${s}.`, left && tr`${left} reste${left > 1 ? 'nt' : ''} à trier (étoiles, retouche ou favori).`].filter(Boolean).join(' ');
  });
  p.burst ? jumpGroup(1) : step(1);
}

// ---------- favori et tri : poser une marque, annuler
// Tout passe par `save` : l'affichage change tout de suite, l'enregistrement suit, en une seule écriture par geste, et les gestes
// s'enregistrent l'un après l'autre (lancés ensemble, le plus ancien pourrait finir le dernier).
// shortcut: dans une vue filtrée, une photo marquée dans la grille y reste jusqu'au prochain changement de filtre
let queue = Promise.resolve();
let saving = 0, moved = 0; // gestes en cours d'enregistrement ; photos refusées, page à relire
let saves = 0; // gestes depuis l'ouverture
const inPage = () => (S.shoot ? [...S.shoot.raws, ...S.shoot.exports] : S.favs || []);
const sure = new Map(); // photos en cours d'enregistrement → leur dernier état connu sur le disque
// Les gestes de la séance, du plus ancien au plus récent : { marks: ce qui les annule, name: la première photo }.
// Par clé et non par photo : chaque page relue refait ses objets.
const gestures = [];

/** `marks` : [{ key, fav?, flag?, stars?, id? }] (`id` : pour annuler, l'empreinte de la photo du geste). Rend `done`, ce que Rust a fait de chacune (null : rien d'enregistré), et `back`, de quoi annuler. */
async function save(marks, undoing) {
  const inGrid = lb.hidden;
  saves++;
  S.marked = Math.max(0, S.marked + (undoing ? -1 : 1));
  if (S.help && !undoing && marks.some(m => m.stars == null)) {
    S.help = 2;
    localStorage.sorted = 1; // même si tout est annulé ensuite, l'aide ne revient pas
  }
  if ($('#toast button')?.onclick === undo) $('#toast').hidden = true; // son « Annuler » ne viserait plus le geste annoncé
  const page = new Map(inPage().map(p => [p.key, p]));
  // un RAW et ses exports ont les mêmes étoiles
  const kin = Map.groupBy(marks.some(m => m.stars != null) ? page.values() : [], p => p.files.raw ?? p.key);
  const touched = marks.map(({ key, stars }) => (page.has(key) ? stars == null ? [page.get(key)] : kin.get(page.get(key).files.raw ?? key) : []));
  const photos = marks.map(m => page.get(m.key)), ids = marks.map((m, i) => m.id ?? photos[i]?.id);
  const paint = changed => {
    changed.forEach(refreshTile);
    paintCounts();
    paintSelStars();
    if (!lb.hidden) paintLb();
    else if (marks.length === 1 && photos[0]) say(describe(photos[0]));
  };
  marks.forEach(({ fav, flag, stars }, i) => {
    const p = photos[i];
    if (!p) return; // annulé depuis une autre page
    for (const o of touched[i]) {
      if (!sure.has(o)) sure.set(o, { fav: o.fav, flag: o.flag, stars: o.stars });
      o.stars = Math.max(0, stars ?? o.stars); // -1 : rejetée dans Bridge, rendue par « Annuler »
    }
    Object.assign(p, { fav: fav ?? p.fav, flag: flag ?? p.flag });
  });
  paint(touched.flat());

  saving++;
  queue = queue.catch(() => {}).then(() => call('mark_photos', { marks: marks.map((m, i) => ({ ...m, id: ids[i] })) }));
  const done = await queue.catch(() => null);
  const back = []; // de quoi annuler : le champ changé, avec sa valeur d'avant
  done?.forEach((r, i) => {
    if (!r) return moved++;
    const { was, now } = r, before = field => (was[field] === now[field] ? null : was[field]);
    for (const o of touched[i]) Object.assign(sure.get(o), { stars: Math.max(0, now.stars ?? sure.get(o).stars) });
    if (photos[i]) Object.assign(sure.get(photos[i]), { fav: now.fav, flag: now.flag });
    const undo = { fav: before('fav'), flag: before('flag'), stars: before('stars') };
    if (undo.stars !== null && photos[i]?.files.raw) restarred.add(photos[i].shoot_rel), keepRestarred();
    if (Object.values(undo).some(v => v !== null)) back.push({ key: marks[i].key, id: ids[i], ...undo, left: now });
  });
  const failed = done?.filter(r => r?.trouble) ?? [];
  if (failed.length) notice(tr`Étoiles non enregistrées pour ${count(failed.length, 'photo')}. ${fromRust(failed[0].trouble)}`);

  if (!back.length && !undoing) S.marked = Math.max(0, S.marked - 1); // refusée, ou déjà posée
  if (back.length && !undoing) gestures.push({ marks: back, name: page.get(back[0].key)?.name, rel: S.shoot?.rel, from: S.shoot && cap(dated(S.shoot.title, S.shoot.date)), inGrid }); // le titre avec sa date

  if (!--saving) {
    // non enregistré, refusé ou trié ailleurs : l'écran dit la même chose que le disque
    const wrong = [...sure].filter(([p, s]) => p.fav !== s.fav || p.flag !== s.flag || p.stars !== s.stars);
    sure.clear();
    wrong.forEach(([p, s]) => Object.assign(p, s));
    if (wrong.length) paint(wrong.map(([p]) => p));
    // une seule relecture, après la dernière marque en route : elle ne doit pas montrer un état d'avant
    if (moved) {
      const n = moved;
      moved = 0;
      await reshow();
      notice(n > 1 ? tr`${n} photos ne sont plus à leur place (renommées, déplacées ou supprimées) : marque non enregistrée. L’affichage est à jour, la marque peut être refaite.`
        : 'Cette photo n’est plus à sa place (renommée, déplacée ou supprimée) : marque non enregistrée. L’affichage est à jour, la marque peut être refaite.');
    }
  }
  return { done, back };
}

/** Un geste. S'il a changé plusieurs photos, `said` le dit, avec un bouton « Annuler ». */
async function act(marks, said) {
  const { done, back } = await save(marks);
  if (!done?.every(r => r && !r.trouble)) return;
  const tip = await lightroomTip(marks, done);
  // un geste plus récent est déjà en route : c'est lui que le bouton annulerait
  if (marks.length > 1 && back.length && !saving) toast([said(back), tip].filter(Boolean).join(' '), 10000, ['Annuler', undo]);
  else if (tip) toast(tip, 15000, ['Comment faire', () => $('#lrDlg').showModal()]);
}

// Lightroom ne relit pas les étoiles d'une photo qu'il a déjà affichée, et remet les siennes s'il la retouche (essayé avec la 10.1).
// Classic ne les relit que sur demande (d'après Adobe, pas essayé). Si un seul des deux est ouvert, seule sa marche est montrée.
// La marche à suivre se propose à la toute première photo notée, sans rien ouvrir par-dessus le tri. Ensuite, si Lightroom est ouvert, un rappel aux premières étoiles
// depuis le dernier retour dans Passevue : à chaque photo, ce serait trop.
let tipped = false;
async function lightroomTip(marks, done) {
  const raws = new Set(inPage().filter(p => p.files.raw).map(p => p.key));
  if (tipped || !done.some(({ was, now }, i) => was.stars !== now.stars && raws.has(marks[i].key))) return '';
  const [cloud, classic] = await invoke('lightroom_open').catch(() => [false, false]);
  if (tipped) return ''; // une autre photo notée pendant la question
  $('#lrCloud').hidden = classic && !cloud;
  $('#lrClassic').hidden = cloud && !classic;
  tipped = cloud || classic;
  if (!localStorage.lrHelp && S.shoot?.lightroom !== false) { // sans Lightroom sur ce PC, rien à expliquer
    localStorage.lrHelp = tipped = true;
    return tr('Lightroom ne relit pas tout seul un dossier qu’il a déjà affiché.');
  }
  return cloud ? tr('Lightroom est ouvert : actualisez-y le dossier avant de retoucher, sinon il remet les anciennes étoiles.')
    : classic ? tr('Lightroom Classic est ouvert : il ne montre ces étoiles qu’après avoir relu les fichiers.') : '';
}

/** La même marque sur la photo ouverte ou sur des photos de la grille. */
function mark(change, photos = [S.shots[S.lb]]) {
  return act(photos.map(p => ({ key: p.key, ...change })), changed => {
    const s = changed.length > 1 ? 's' : '';
    if (change.stars != null) return tr`${count(changed.length, 'photo')} : ${change.stars ? stars(change.stars) : tr('aucune étoile')}.`;
    return `${count(changed.length, 'photo')} ${change.fav ? tr`mise${s} en favori` : change.fav === false ? tr`retirée${s} des favoris`
      : [tr`remise${s} à trier`, tr`gardée${s}`, tr`rejetée${s}`][change.flag]}.`;
  });
}

// Un même geste, touche ou clic, pose la marque puis l'enlève ; sur plusieurs photos, il ne l'enlève que si toutes l'ont déjà.
// `toggle` faux (Maj : marquer, puis photo suivante) : une marque déjà là reste, on ne la verrait pas partir.
/** Gardée (1), rejetée (2), à trier (0). */
const flagAs = (flag, photos = [S.shots[S.lb]], toggle = true) => mark({ flag: toggle && photos.every(p => p.flag === flag) ? 0 : flag }, photos);
/** Des étoiles, de 0 à 5. */
const rate = (n, photos, toggle = true) => mark({ stars: toggle && photos.every(p => p.stars === n) ? 0 : n }, photos);

// Lightroom a pu changer des étoiles pendant que cette page était affichée : seules ses photos sont relues, et rien ne bouge
// autour, même photo ouverte ou sélection en cours.
let noting = false;
async function syncNotes() {
  if (noting || !$('#grid')) return;
  noting = true;
  try {
    await queue.catch(() => {});
    const photos = inPage(), raws = [...new Set(photos.map(p => p.files.raw).filter(Boolean))], before = saves;
    const notes = await invoke('get_notes', { raws }).catch(() => null);
    if (!notes || saves !== before) return; // un geste est parti pendant la lecture : elle ne le montre peut-être pas
    const now = new Map(raws.map((r, i) => [r, notes[i]]));
    const changed = photos.filter(p => {
      const note = now.get(p.files.raw);
      return note && (note.stars !== p.stars || note.developed !== p.developed) && Object.assign(p, note);
    });
    if (!changed.length) return;
    changed.forEach(refreshTile);
    paintCounts();
    paintSelStars();
    if (!lb.hidden) paintLb();
    return true;
  } finally {
    noting = false;
  }
}

// Ctrl+Z, ou le bouton du message : annule le dernier geste, puis celui d'avant…
// Ce qui a été trié depuis dans une autre fenêtre reste tel quel (voir `left`, côté Rust).
async function undo() {
  if (document.body.dataset.view === 'import') return toast('Rien à annuler sur cette page.'); // le tri, lui, n'y est pas affiché
  await queue.catch(() => {}); // un geste encore en route s'annule aussi
  const at = gestures.length - 1;
  if (at < 0) return toast('Rien à annuler.');
  const [gesture] = gestures.splice(at, 1), { marks, name, rel, from, inGrid } = gesture;
  const { done, back } = await save(marks, true);
  // rien d'enregistré, ou pas tout : ce qui manque est à refaire, `call` ou `save` a dit pourquoi
  const again = done ? marks.filter((_, i) => done[i]?.trouble) : marks;
  if (again.length) return gestures.splice(at, 0, { ...gesture, marks: again, name: inPage().find(p => p.key === again[0].key)?.name ?? name });

  // montrer ce qui a changé : l'accueil recompte, un favori retiré revient, la photo ouverte redevient celle du geste
  const inTab = () => new Set((S.shoot ? S.shoot[S.tab] : S.favs || []).map(p => p.key));
  const leaving = view.inert && lb.hidden; // une autre page s'ouvre : celle-ci, redessinée par-dessus, ferait perdre le clic
  if (!S.shoot && !leaving && !marks.every(m => inTab().has(m.key))) await reshow();
  const here = inTab(), places = marks.map(m => (lb.hidden ? S.list : S.shots).findIndex(p => p.key === m.key));
  if (!lb.hidden) {
    const i = places.find(i => i >= 0) ?? S.lb;
    if (!places.includes(S.lb)) step(i - S.lb);
  } else {
    if (marks.some((m, i) => places[i] < 0 && here.has(m.key))) drawGrid();
    // marquée ici au clavier, le cadre y revient aussi : la touche suivante est pour elle, pas pour sa voisine
    const tile = inGrid && marks.length === 1 && focusedTile() && $('#grid').children[S.list.findIndex(p => p.key === marks[0].key)];
    if (tile) frame(tile);
  }

  if (!done.every(Boolean)) return; // des photos ne sont plus à leur place : `save` l'a dit
  const left = marks.length - back.length, s = left > 1 ? 's' : '';
  const what = marks.length > 1 ? count(back.length, 'photo') : name;
  toast([back.length && (from && document.body.dataset.view !== 'favs' && rel !== S.shoot?.rel ? tr`Annulé dans « ${from} » : ${what}.` : tr`Annulé : ${what}.`),
    left && tr`${count(left, 'photo')} changée${s} depuis, ailleurs : laissée${s} telle${s} quelle${s}.`].filter(Boolean).join(' '));
}

// Dans la grille, F, P, X, U et les boutons de la barre visent la sélection ; sans sélection, une seule vignette : l'encadrée (clavier,
// retour d'une photo ouverte) tant qu'elle se voit, sinon celle sous la souris. Que la souris entre dans une autre, et le cadre s'en va :
// jamais deux photos désignées. Les flèches partent de cette même vignette.
let mouseAt = '', over = null;
addEventListener('mousemove', e => {
  const at = `${e.screenX} ${e.screenY}`; // le navigateur en envoie aussi quand c'est la page qui bouge sous la souris
  if (at === mouseAt || !lb.hidden) return;
  mouseAt = at;
  const tile = e.target.closest?.('#view .tile') ?? null, framed = focusedTile();
  if (tile !== over && tile && framed && framed !== tile && over !== undefined) framed.blur();
  over = tile;
});
view.addEventListener('focusin', e => {
  const tile = e.target.closest('.tile');
  if (!tile) return;
  for (const t of view.querySelectorAll('.tile[tabindex="0"]')) t.tabIndex = -1;
  tile.tabIndex = 0;
});
const focusedTile = () => document.activeElement?.closest('#view .tile');
/** Encadre une vignette, et la montre entière. */
function frame(tile) {
  tile.scrollIntoView({ block: 'nearest' });
  tile.focus({ preventScroll: true });
  tile.classList.add('framed'); // après un clic aussi, le cadre se voit : P vise cette photo
  over = $('.tile:hover', view); // déjà sous la souris au moment du cadre : il faut en entrer dans une autre pour le reprendre
}
function aimed() {
  const focused = focusedTile(), r = focused?.getBoundingClientRect(), room = pane()?.getBoundingClientRect();
  return r && r.bottom > room.top && r.top < room.bottom ? focused : $('.tile:hover', view); // sortie de l'écran, elle n'est plus visée
}
function gridTargets() {
  if (S.sel.size) return S.list.filter(p => S.sel.has(p.key));
  const tile = aimed();
  return tile ? [S.list[+tile.dataset.i]] : [];
}

// Les flèches, dans la grille (et sur la page d'import). Rangées de largeurs inégales : en haut et en bas, la vignette la plus proche
// de la colonne de départ, pour que ↓ puis ↑ ramène à la même photo.
let column = {};
function moveTile(key) {
  const tiles = [...view.querySelectorAll('.tile')], box = t => t.getBoundingClientRect(), mid = r => r.left + r.width / 2, top = pane().getBoundingClientRect().top;
  const from = aimed(), at = tiles.indexOf(from);
  let to, x;
  if (!from) to = tiles.find(t => (box(t).top + box(t).bottom) / 2 > top); // rien de visé : la première photo visible
  else if (key === 'arrowright') to = tiles[at + 1];
  else if (key === 'arrowleft') to = tiles[at - 1];
  else {
    const d = key === 'arrowdown' ? 1 : -1, row = t => Math.round(box(t).top);
    let i = at + d;
    x = (column.tile === from && column.x) || mid(box(from));
    while (tiles[i] && row(tiles[i]) === row(from)) i += d;
    for (const top = tiles[i] && row(tiles[i]); tiles[i] && row(tiles[i]) === top; i += d) {
      if (!to || Math.abs(mid(box(tiles[i])) - x) < Math.abs(mid(box(to)) - x)) to = tiles[i];
    }
  }
  to ??= from; // au bord : la même, encadrée
  column = { tile: to, x };
  if (to) frame(to);
}

/** `toggle` faux (Maj) : la marque reste si elle y est déjà, et le cadre passe à la photo suivante, comme photo ouverte. */
function markGrid(what, toggle = true) {
  const photos = gridTargets();
  if (!photos.length) return false;
  if (what === 'f') mark({ fav: !toggle || !photos.every(p => p.fav) }, photos);
  else flagAs({ p: 1, x: 2, u: 0 }[what], photos, toggle);
  if (!toggle && !S.sel.size) moveTile('arrowright');
  return true;
}

/** Les étoiles de la touche, sur les photos visées dans la grille. */
function rateGrid(n, toggle = true) {
  const photos = gridTargets();
  if (photos.length) rate(n, photos, toggle);
  if (photos.length && !toggle && !S.sel.size) moveTile('arrowright');
  return photos.length > 0;
}

// zoom 1 = photo entière dans la scène ; `pixel` = 1 pixel de la photo pour 1 pixel de l'écran
const fit = (r, p) => Math.min(r.width / p.w, r.height / p.h);
function pixelZoom() {
  return Math.max(1, 1 / (fit(stage.getBoundingClientRect(), S.shots[S.lb]) * devicePixelRatio));
}

function applyZoom() {
  const r = stage.getBoundingClientRect(), p = S.shots[S.lb], f = fit(r, p);
  // la photo couvre toujours la place qu'elle occupe entière : elle ne sort jamais de l'écran
  // (l'autre version, R, peut être recadrée autrement : toute la scène)
  const [w, h] = S.alt ? [r.width, r.height] : [p.w * f, p.h * f];
  const mx = (w * (Z.z - 1)) / 2, my = (h * (Z.z - 1)) / 2;
  Z.x = Math.min(mx, Math.max(-mx, Z.x));
  Z.y = Math.min(my, Math.max(-my, Z.y));
  // agrandie : sa vraie taille et sa place, au point d'écran près ; étirée par `scale`, elle tomberait entre deux points et paraîtrait molle
  const big = Z.z > 1, d = devicePixelRatio, dot = v => Math.round(v * d) / d;
  const W = dot(p.w * f * Z.z), H = dot(p.h * f * Z.z);
  const left = dot(r.left + (r.width - W) / 2 + Z.x) - r.left, top = dot(r.top + (r.height - H) / 2 + Z.y) - r.top;
  Object.assign(lbImg.style, big ? { inset: '0 auto auto 0', width: `${W}px`, height: `${H}px`, objectFit: S.alt ? '' : 'fill', transform: `translate(${left}px, ${top}px)` }
    : { inset: '', width: '', height: '', objectFit: '', transform: '' });
  lb.classList.toggle('zoomed', big);
  for (const b of $('#lbZoom').children) b.setAttribute('aria-pressed', (b.dataset.zoom === 'full') === big);
  paintLevel();
}

/** Dans le bouton « Agrandir », une fois la photo agrandie : combien de points de l'écran pour un point de l'image montrée. */
function paintLevel() {
  const p = S.shots[S.lb], { width, height } = lbImg.style, full = $('[data-zoom=full]');
  // l'image nette arrivée, c'est elle qui compte : l'autre version (R) ou la version écran d'un TIFF n'ont pas la taille de la photo
  const [w, h] = S.wide ? [lbImg.naturalWidth, lbImg.naturalHeight] : S.alt ? [] : [p?.w, p?.h];
  full.toggleAttribute('data-level', Z.z > 1 && !!w);
  if (Z.z > 1 && w) full.dataset.level = nb(Math.min(parseFloat(width) / w, parseFloat(height) / h) * devicePixelRatio, { style: 'percent' });
}

// La scène change de taille (fenêtre, ligne des réglages) : une photo zoomée garde sa taille et sa place à l'écran.
let room = stage.getBoundingClientRect();
new ResizeObserver(() => {
  const was = room, r = (room = stage.getBoundingClientRect()), p = S.shots[S.lb];
  if (!p || Z.z <= 1 || !was.width || !r.width) return;
  Z.z = Math.max(1, (Z.z * fit(was, p)) / fit(r, p));
  Z.x += was.left + was.width / 2 - r.left - r.width / 2;
  Z.y += was.top + was.height / 2 - r.top - r.height / 2;
  applyZoom();
}).observe(stage);

function zoomAt(z, e) {
  const r = stage.getBoundingClientRect();
  const cx = e.clientX - r.left - r.width / 2, cy = e.clientY - r.top - r.height / 2;
  z = Math.min(Math.max(z, 1), Math.max(3, pixelZoom() * 2));
  const k = z / Z.z; // le point sous le pointeur reste sous le pointeur
  Object.assign(Z, { x: cx - (cx - Z.x) * k, y: cy - (cy - Z.y) * k, z });
  applyZoom();
  if (z > 1) loadOriginal();
}

// Au premier zoom seulement : le PNG d'origine (28 Mo) remplace la version écran.
// Avant / après : même zoom, même endroit (si la retouche est recadrée, les deux ne se superposent pas exactement).
function toggleAlt() {
  const p = S.shots[S.lb];
  if (!altOf(p)) return;
  S.alt = !S.alt;
  applyZoom();
  loadShown(p);
  if (Z.z > 1) loadOriginal();
  paintLb();
}

function loadOriginal() {
  const p = S.shots[S.lb];
  // shortcut: l'autre version (R) reste en version écran au zoom
  if (S.alt || S.original || p.src === p.files.raw || !(p.full !== p.src || /\.png$/i.test(p.src))) return;
  S.original = sharpen(p, url('o', p.full, p.version), true);
}

// ---------- boîte « Modifier »

// `field` : le champ à préparer (titre cliqué dans le bandeau : son texte est sélectionné, prêt à être remplacé).
// `s` : le shooting ouvert, ou une carte de l'accueil (clic droit).
let editing = null, editedFrame = null;
function openEdit(field, s = S.shoot) {
  const dlg = $('#editDlg');
  editing = s;
  dlg.querySelector('[name=title]').value = shownTitle(s);
  dlg.querySelector('[name=category]').value = cap(s.category);
  $('#catList').innerHTML = [...new Set((S.home?.shoots || []).map(x => cap(x.category)).filter(Boolean))]
    .map(c => `<option value="${esc(c)}">`).join('');
  dlg.returnValue = '';
  dlg.showModal();
  $('#editCover').hidden = !s.cover;
  editedFrame = s.cover ? frameCover($('#editCover'), s) : null;
  $('[name=title]', dlg).focus();
  if (field) dlg.querySelector(`[name=${field}]`).select();
}

$('#editDlg').addEventListener('close', async e => {
  const dlg = e.target, s = editing;
  if (dlg.returnValue !== 'ok') return;
  // seuls les champs modifiés sont envoyés ; vide = retour au nom du dossier
  const changed = (name, shown) => {
    const v = dlg.querySelector(`[name=${name}]`).value.trim();
    return v === shown ? null : v;
  };
  // la couverture part avec le cadrage : il reste attaché à cette photo, même si d'autres exports arrivent
  const pos = editedFrame?.() ?? null, framed = pos ? { cover: s.cover, pos } : { cover: null, pos: null };
  await call('set_shoot', { rel: s.rel, title: changed('title', shownTitle(s)), category: changed('category', cap(s.category)), ...framed });
  if (document.body.dataset.view !== 'home') S.home = null; // la liste aussi montre le titre et la couverture : needAlbums la relit
  reshow();
});

// ---------- dossier photo modifié pendant que Passevue est ouverte (export Lightroom)

// Empreinte d'un shooting : tous ses fichiers (noms, poids, dates), calculée par Rust.
const sigOf = s => s.sig;
let seen = null; // empreintes de tous les shootings à la dernière lecture de l'accueil
const remember = shoots => (seen = new Map(shoots.map(s => [s.rel, sigOf(s)])));

// Relit la page en cours et la réaffiche à l'identique : onglet, filtres, défilement, sélection, photo ouverte.
async function reshow() {
  const kind = document.body.dataset.view, keep = {};
  if (kind === 'shoot') await showShoot(S.shoot.rel, keep);
  else if (kind === 'favs') await showFavs(keep);
  else if (kind === 'home') {
    S.homeScroll = scrolled();
    await showHome();
    return refocus();
  }
  if (!keep.list) return; // une autre page a été demandée entre-temps
  if (lb.hidden) return refocus(keep.held && $('#grid').children[place(keep.list, +keep.held)]);
  // seules des photos cochées étaient montrées : elles seules encore, et pas un RAW renuméroté qui a pris le nom de l'une d'elles
  const was = S.shots, ids = new Map(was.map(p => [p.key, p.id]));
  S.shots = was === keep.list ? S.list : S.list.filter(p => ids.has(p.key) && (p.key !== p.src || ids.get(p.key) === p.id));
  if (!S.shots.length) return closeLb();
  S.only = S.shots !== S.list;
  S.lb = place(was, S.lb, S.shots);
  showLb();
}

// Au retour dans la fenêtre : si le dossier a changé, la page en cours est réaffichée à l'identique (voir reshow). Jamais pendant qu'une photo est ouverte, une sélection en cours ou une boîte ouverte.
// `asked` : F5, avec sa relecture des étoiles (voir syncNotes). On l'a demandé : la photo ouverte et la sélection n'empêchent plus rien, et « rien de nouveau » se dit.
let checking = false;
async function refreshIfChanged(asked) {
  // une lecture en route (le dossier vient d'être choisi) : elle affichera d'elle-même ce qui est sur le disque
  const busy = () => reading || !asked && (!lb.hidden || S.sel.size) || $('dialog[open]') || ctx.matches(':popover-open') || document.body.dataset.view === 'import';
  if (checking || busy()) return;
  checking = true;
  try {
    const page = location.hash, kind = document.body.dataset.view;
    const home = await invoke('get_home').catch(() => null);
    // le clic qui a rendu la main a pu ouvrir une photo ou changer de page pendant la lecture
    if (!home || busy() || location.hash !== page) return;
    if (home.notice) notice(fromRust(home.notice));
    const now = new Map(home.shoots.map(s => [s.rel, sigOf(s)]));
    const changed = kind === 'shoot'
      ? S.shoot && now.get(S.shoot.rel) !== sigOf(S.shoot)
      : seen && (now.size !== seen.size || [...now].some(([rel, sig]) => seen.get(rel) !== sig));
    if (home.shoots.some(s => seen?.get(s.rel) !== sigOf(s)) || home.shoots.length !== S.home?.shoots.length) setHome(home);
    remember(home.shoots);
    if (!changed) return asked && !await asked && toast('Rien de nouveau dans le dossier.');
    if (kind === 'shoot' && !now.has(S.shoot.rel)) {
      location.hash = '#/';
      return toast('Cette collection n’existe plus : son dossier a été déplacé, renommé ou supprimé.');
    }
    await reshow();
    toast('Le dossier de photos a changé : affichage mis à jour.');
  } finally {
    checking = false;
  }
}
function cameBack() {
  tipped = false;
  syncNotes();
  refreshIfChanged();
}
addEventListener('focus', cameBack);
document.addEventListener('visibilitychange', () => document.visibilityState === 'visible' && cameBack());

// ---------- événements

addEventListener('hashchange', route);

// Double-clic là où un seul clic suffit : le second tomberait sur ce qui vient de s'afficher (titre, bouton, autre photo).
for (const type of ['click', 'dblclick']) {
  addEventListener(type, e => e.detail > 1 && performance.now() - switched < 600 && (e.preventDefault(), e.stopPropagation()), true);
}

// Les clics de la page, des panneaux et de la barre du bas.
function clicked(e) {
  const t = e.target.closest('button, a') ?? e.target;
  if (t.dataset.cat !== undefined) {
    S.cat = t.dataset.cat;
    S.q = $('#q').value = $('#albumFind').value = '';
    drawAlbums();
    drawCovers();
    return scrollPane(0);
  }
  if (t.dataset.fold !== undefined) {
    const key = t.dataset.fold;
    folded.delete(key) || folded.add(key);
    localStorage.folded = JSON.stringify([...folded]);
    drawAlbums();
    return rove(albumStops().find(r => r.dataset.fold === key));
  }
  if (t.dataset.mode) {
    const first = eyed();
    S.mode = localStorage.mode = t.dataset.mode;
    if (!$('#grid')) return;
    drawGrid();
    if (first > 0) toTop(first); // les mêmes photos sous les yeux
    return;
  }
  const video = t.closest('[data-video]');
  if (video) return call('open_video', { rel: video.dataset.video }).catch(() => {});
  // la sélection suit : ce qui sort de la liste la quitte (voir drawGrid)
  if (t.dataset.favshoot !== undefined) return setFilters({ favShoot: t.dataset.favshoot });
  if (t.dataset.tab) {
    S.tops[S.tab] = scrolled();
    S.tab = t.dataset.tab;
    if (S.tab !== 'videos') localStorage.tab = S.tab;
    drawGrid();
    return scrollPane(S.tops[S.tab] ?? 0);
  }
  if (t.dataset.filter) return setFilters(t.dataset.filter === 'all' ? NO_FILTER : { filter: t.dataset.filter });
  // recliquer un de ces filtres l'enlève
  if (t.dataset.exp) return setFilters({ exp: S.exp === t.dataset.exp ? '' : t.dataset.exp });
  if (t.dataset.stars) return setFilters({ minStars: S.minStars === +t.dataset.stars ? 0 : +t.dataset.stars });
  if (t.dataset.dev !== undefined) return setFilters({ dev: !S.dev });
  if (t.dataset.do === 'noFilters') return setFilters(NO_FILTER);
  if (t.dataset.do === 'showFound') {
    if (S.shoot && !S.shoot[S.tab].includes(S.elsewhere[0])) S.tab = S.shoot.raws.includes(S.elsewhere[0]) ? 'raws' : 'exports';
    return setFilters(NO_FILTER);
  }
  if (t.dataset.do === 'copyKept') return copyPhotos(stillIn());
  if (t.dataset.do === 'more') return moreMenu(e, toolsMenu());
  if (t.dataset.do === 'sort') return moreMenu(e, sortMenu());
  if (t.dataset.do === 'lightroom') return e.detail < 2 && openLightroom(S.shoot); // le second clic d'un double-clic ne compte pas
  if (t.dataset.do === 'lightcraft') return e.detail < 2 && openLightcraft(S.shoot);
  if (t.dataset.do === 'rename') return openEdit('title');
  if (t.dataset.do === 'root') return $('#folder').click();
  if (t.dataset.do === 'retry') return route();
  const tile = t.closest('.tile');
  if (!tile) return;
  const i = +tile.dataset.i;
  if (t.closest('.favBtn')) return mark({ fav: !S.list[i].fav }, [S.list[i]]);
  if (t.closest('.check') || S.sel.size || e.ctrlKey || e.shiftKey) toggleSel(i, e.shiftKey);
  else openLb(i);
}
for (const el of [view, dock, panel]) el.addEventListener('click', clicked);
// une sélection en cours : le double-clic ouvre quand même (ses deux clics ont coché, puis décoché)
view.addEventListener('dblclick', e => {
  const tile = e.target.closest('#grid .tile');
  if (tile && lb.hidden && !e.target.closest('button') && !e.ctrlKey && !e.shiftKey) openLb(+tile.dataset.i);
});
// un panneau ouvert par-dessus la page se referme au premier clic à côté, qui ne fait que cela
for (const el of [view, lb]) el.addEventListener('click', e => {
  if (!covering()) return;
  e.stopPropagation();
  e.preventDefault();
  shutPanels();
}, true);
// un lien vers la page déjà affichée : elle revient à son début, photo refermée, collections toutes montrées
addEventListener('click', e => {
  const a = e.target.closest?.('a[href^="#/"]');
  if (!a || a.hash !== (location.hash || '#/') || e.defaultPrevented) return;
  if (!lb.hidden) closeLb();
  if (narrow.matches) shutPanels();
  if (!$('#covers')) return;
  S.cat = S.q = $('#q').value = $('#albumFind').value = '';
  drawAlbums();
  drawCovers();
  scrollPane(0);
});

$('#size').addEventListener('pointerup', e => e.target.blur()); // les flèches reviennent aux photos
$('#size').addEventListener('input', e => {
  localStorage[sizeKey()] = S.size = +e.target.value;
  paintSize();
  layout();
});

// Une image illisible laisse un fond neutre plutôt qu'une icône cassée. Dans la grille, un RAW illisible montre le JPEG de même
// nom ; à défaut, la vignette dit que la photo ne se lit pas.
view.addEventListener('error', e => {
  const img = e.target, tile = img.closest('.tile'), p = tile && S.list[tile.dataset.i];
  if (img.tagName !== 'IMG') return;
  const jpeg = p?.files.raw === p?.src && p && (altOf(p) || p.files.boitier);
  if (jpeg && !img.dataset.jpeg) return (img.dataset.jpeg = img.src = url('t', jpeg, p.version));
  img.style.visibility = 'hidden';
  if (!p) return;
  tile.classList.add('unreadable');
  p.blank = true;
  tile.ariaLabel = describe(p);
  $('figcaption', tile).textContent = tr`${p.name} · Aperçu illisible (${p.src.split('.').pop().toUpperCase()})`;
}, true);
for (const el of [panel, $('#film')]) el.addEventListener('error', e => (e.target.style.visibility = 'hidden'), true);
new ResizeObserver(layout).observe(view);

// Le champ du haut : sur l'accueil, cherche un shooting ; dans un shooting ou les favoris, des photos par leur numéro.
function searchFor(placeholder, value, title) {
  const q = $('#q');
  q.placeholder = q.ariaLabel = tr(placeholder);
  q.title = tr(title);
  q.value = value;
}
const FIND_NUMBERS = ['Rechercher un numéro', 'Un ou plusieurs numéros de photo, séparés par des espaces : 9349 9351 (Ctrl+F). Échap efface.'];
$('#q').addEventListener('keydown', e => {
  const q = e.target;
  if (e.key === 'Escape') {
    // Échap efface ; une seconde fois, rend la main aux raccourcis
    e.preventDefault();
    if (q.value) {
      q.value = '';
      q.dispatchEvent(new Event('input'));
    } else if (lb.hidden) q.blur();
    else lb.focus(); // venu d'une photo ouverte : on y revient
  } else if (!lb.hidden) {
    if (e.key === 'Enter') lb.focus(); // rien de tapé (la photo se serait fermée) : pareil
  } else if (e.key === 'Enter' && document.body.dataset.view === 'home') {
    const first = $('#covers .cover');
    if (first) {
      q.blur(); // dans le shooting, les lettres redeviennent des raccourcis de tri
      first.click(); // le premier shooting trouvé
    }
  } else if (e.key === 'Enter') {
    q.blur(); // les numéros restent, les touches reviennent au tri, sur la première trouvée
    if ($('#grid .tile')) frame($('#grid .tile'));
  } else if (e.key.toLowerCase() === 'a' && e.ctrlKey && q.value.trim() && $('#grid') && S.list.length) {
    // des numéros sont là : Ctrl+A prend les photos trouvées, pas le texte (Ctrl+F le reprend)
    e.preventDefault();
    q.blur();
    selectAll();
  }
});
$('#q').addEventListener('input', e => {
  if (document.body.dataset.view === 'home') {
    S.q = $('#albumFind').value = e.target.value;
    if (S.home?.shoots.length && $('#covers')) {
      drawCovers();
      scrollPane(0);
    }
    drawAlbums();
  } else if ($('#grid')) {
    S.find = e.target.value;
    if (!lb.hidden) closeLb();
    drawGrid();
    scrollPane(0);
    e.target.focus();
  }
});

$('#folder').onclick = async () => {
  const dir = await call('pick_folder', { title: tr('Choisir un dossier') });
  if (!dir) return;
  $('#setDlg').close();
  // une lecture longue remplace la page : le choix est pris, il n'y a plus rien à choisir
  // (sauf l'import et ses photos cochées)
  const slow = $('#import') || setTimeout(() => (view.innerHTML = `<section class="welcome reading" role="status"><h1>${tr('Lecture du dossier…')}</h1><p>${esc(dir)}</p></section>`), 300);
  let only;
  try {
    only = await call('set_root', { dir });
  } catch {
    return $('.reading') && route(); // `call` a dit pourquoi
  } finally {
    clearTimeout(slow);
  }
  rooted(dir);
  S.homeScroll = 0;
  S.home = null;
  drawAlbums();
  // un seul shooting : il s'ouvre aussitôt ; au milieu d'un import, la page reste
  const page = location.hash === '#/importer' ? '#/importer' : only === null ? '#/' : `#/s/${encodeURIComponent(only)}`;
  (location.hash || '#/') === page ? route() : (location.hash = page);
};

function setTheme(t) {
  document.documentElement.dataset.theme = localStorage.theme = t;
  for (const b of $('#theme').children) b.setAttribute('aria-pressed', b.dataset.look === t);
}
$('#theme').onclick = e => e.target.dataset.look !== undefined && setTheme(e.target.dataset.look);

// ---------- réglages : le dossier de photos, le thème, la copie du tri, les miniatures

// Un message sous la boîte ne se lirait pas : tout se dit dedans, erreurs comprises.
const tell = text => ($('#setSaid').textContent = text);
const inSettings = job => async e => {
  tell('');
  try {
    await job(e);
  } catch (e) {
    tell(String(e));
  }
};
const paintCache = bytes => {
  $('#setCache').textContent = bytes ? tr`${megabytes(bytes)} sur le disque` : tr('Aucune sur le disque');
  $('#setClear').disabled = !bytes;
};
const paintSettings = async () => {
  $('#setRoot').textContent = S.root || S.home?.missing || tr('Aucun dossier choisi');
  $('#setVersion').textContent = `Passevue ${S.version}`;
  $('#setCache').textContent = '…';
  paintCache(await invoke('cache_size'));
};
$('#setBtn').onclick = inSettings(() => {
  $('#setDlg').showModal();
  return paintSettings();
});
// Sans relancer : les Réglages, puis la page derrière. Le tri et « Annuler » n'y perdent rien.
// shortcut: une carte en cours de lecture garde son titre dans l'autre langue jusqu'à la prochaine visite de la page, à revoir si cela gêne.
$('#langs').onclick = inSettings(async e => {
  const l = e.target.dataset.lang;
  if (!l || l === lang) return;
  setLang(l);
  $('#toast').hidden = true; // écrit dans l'autre langue
  unread = null;
  drawAlbums();
  await paintSettings();
  await (document.body.dataset.view === 'import' ? imp.reading || showImport() : reshow());
});
$('#setClear').onclick = inSettings(async () => paintCache(await invoke('clear_cache')));
$('#setData').onclick = inSettings(() => invoke('open_data'));
$('#setHelp').onclick = () => {
  $('#setDlg').close();
  showHelp();
};
const fileName = path => path.split(/[\\/]/).pop();
const copyNaming = () => ({ kind: tr('Copie du tri de Passevue'), name: tr('Tri de Passevue') });
$('#setSave').onclick = inSettings(async () => {
  const file = await call('pick_copy', { save: true, ...copyNaming() });
  if (!file) return;
  await queue.catch(() => {}); // les marques en route comptent aussi
  await invoke('save_copy', { file });
  tell(tr`Copie enregistrée : ${fileName(file)}`);
});
$('#setBack').onclick = inSettings(async () => {
  const file = await call('pick_copy', { save: false, ...copyNaming() });
  if (!file) return;
  await queue.catch(() => {});
  const [n, now] = await invoke('check_copy', { file });
  const dlg = $('#backDlg'), marked = n => tr`${count(n, 'photo')} marquée${n > 1 ? 's' : ''}`;
  $('#backText').textContent = tr`« ${fileName(file)} » contient ${marked(n)}. Elle remplace le tri actuel : ${marked(now)}.`;
  dlg.returnValue = '';
  dlg.showModal();
  dlg.onclose = inSettings(async () => {
    if (dlg.returnValue !== 'ok') return;
    await invoke('restore_copy', { file });
    gestures.length = 0; // ils annuleraient des marques qui ne sont plus celles-là
    $('#setDlg').close();
    await reshow();
    toast(tr`Tri repris : ${marked(n)}.`);
  });
});

$('#selNone').onclick = () => {
  clearSel();
  refocus($('#grid .tile[tabindex="0"]')); // le bouton vient de s'en aller
  focusedTile()?.classList.add('framed'); // le clavier vise cette photo : elle se voit, sans faire défiler (voir frame)
};
$('#selCopy').onclick = () => copyPhotos(S.list.filter(p => S.sel.has(p.key)));
$('#selMore').onclick = e => moreMenu(e, selMenu());
$('#toast').addEventListener('click', () => {
  if (warned) reread(warned);
  hideToast();
  if (!lb.hidden) return lb.contains(document.activeElement) || lb.focus();
  refocus($('#grid .tile[tabindex="0"]'));
});
$('#selFav').onclick = () => markGrid('f');
$('#selKeep').onclick = () => markGrid('p');
$('#selRej').onclick = () => markGrid('x');
for (const [box, photos] of [['#selStars', gridTargets], ['#lbStars', () => [S.shots[S.lb]]]]) {
  $(box).innerHTML = starButtons();
  $(box).onclick = e => e.target.dataset.rate && rate(+e.target.dataset.rate, photos());
}

// Maj : marquer, puis photo suivante, comme au clavier. Le second clic d'un double-clic déferait le premier : il ne compte pas.
const lbMark = (id, run) => ($(id).onclick = e => {
  if (e.detail > 1) return;
  run(e.shiftKey);
  if (e.shiftKey) stepMarked();
});
lbMark('#lbFav', next => mark({ fav: next || !S.shots[S.lb].fav }));
lbMark('#lbKeep', next => flagAs(1, undefined, !next));
lbMark('#lbRej', next => flagAs(2, undefined, !next));
$('#lbBurst').onclick = () => keepBestOfBurst();
$('#lbGrid').onclick = closeLb;
$('#lbInfoBtn').onclick = toggleInfo;
$('#lbZoom').onclick = e => {
  const z = e.target.dataset.zoom;
  if (z && (z === 'full') !== Z.z > 1) toggleZoom(centre());
};
for (const b of lb.querySelectorAll('[data-step]')) b.onclick = () => step(+b.dataset.step);
$('#lbClose').onclick = closeLb;
$('#lbAlt').onclick = toggleAlt;
$('#lbMore').onclick = e => moreMenu(e, lbMenu(), e.detail ? lb : e.currentTarget); // à la souris, Espace reste le zoom
async function useAsCover(p) {
  await call('set_shoot', { rel: p.shoot_rel, title: null, category: null, cover: p.src, pos: null });
  if (S.shoot?.rel === p.shoot_rel) {
    // sans cela, le bandeau garderait l'ancienne photo, et la recadrer la remettrait en couverture
    const same = S.shoot.cover === p.src;
    Object.assign(S.shoot, { cover: p.src, cover_ratio: p.w / p.h, cover_pos: same ? S.shoot.cover_pos : null });
  }
  S.home = null; // sa ligne et sa carte montrent l'ancienne
  needAlbums();
  toast(tr`Couverture de « ${shootOf(p)} » mise à jour`);
}

// ---------- planche-contact : les photos affichées (ou la sélection), cinq par rangée avec leur numéro, sans recadrage.
// La boîte d'impression de Windows propose « Enregistrer au format PDF » : de quoi faire choisir quelqu'un loin de l'écran.
let printing = false;
async function contactSheet() {
  const photos = S.sel.size ? S.list.filter(p => S.sel.has(p.key)) : stillIn();
  if (printing) return;
  if (!photos.length) return toast('Aucune photo à mettre sur la planche-contact.');
  printing = true;
  const s = S.shoot;
  $('#sheet')?.remove();
  const sheet = Object.assign(document.createElement('section'), { id: 'sheet' });
  const about = [s && dateText(s), s && category(s), count(photos.length, 'photo')].filter(Boolean).join(' · ');
  sheet.innerHTML = `<header><h1>${esc(s ? shownTitle(s) : tr('Favoris'))}</h1><p>${esc(about)}</p></header>
    <div class="sheetGrid">${photos.map(p => `<figure><img src="${esc(url('t', p.src, p.version))}" alt="">
      <figcaption>${esc(s ? p.name : `${shootOf(p)}, ${p.name}`)}</figcaption></figure>`).join('')}</div>`;
  document.body.append(sheet);
  // toutes les images chargées avant d'imprimer (les miniatures d'un shooting jamais ouvert se préparent à ce moment)
  const imgs = [...sheet.querySelectorAll('img')];
  let ready = 0;
  const say = () => showWork(tr`Planche-contact : ${nb(ready)} sur ${nb(imgs.length)}`);
  say();
  await Promise.all(imgs.map(im => im.decode().catch(() => (im.style.visibility = 'hidden')).finally(() => ++ready % 20 || say())));
  showWork('');
  addEventListener('afterprint', () => {
    sheet.remove();
    printing = false;
  }, { once: true });
  print();
}

// ---------- Ctrl+C : les fichiers dans le presse-papiers de Windows, à coller dans un dossier, un mail, une conversation.
// La version légère de chaque photo (l'export JPG, sinon celui de l'appareil) ; le choix du format reste dans « Copier vers un dossier… ».
async function clipPhotos(photos) {
  if (!photos.length) return;
  const n = await call('clip_files', { rels: photos.map(p => p.files.jpg || p.files.boitier || p.src) }).catch(() => null);
  if (n === null) return;
  const missed = photos.length - n, raws = photos.filter(p => !p.files.jpg && !p.files.boitier && p.src === p.files.raw).length;
  toast([n > 1 ? tr`${n} photos copiées. Ctrl+V les colle dans un dossier ou un message.` : tr('Photo copiée. Ctrl+V la colle dans un dossier ou un message.'),
    raws && (raws === photos.length ? tr('Fichier RAW : pour donner un JPEG, « Copier vers un dossier… ».') : tr`Dont ${raws} RAW : pour donner un JPEG, « Copier vers un dossier… ».`),
    missed && (missed > 1 ? tr`${missed} fichiers introuvables n’ont pas été copiés.` : tr('Un fichier introuvable n’a pas été copié.'))].filter(Boolean).join(' '));
}

// ---------- menus (clic droit, « Plus ») : les gestes, avec leur touche (on y découvre F, P, X, U)
const ctx = $('#ctx');
let ctxAt = null, ctxRated = null; // d'où il sort (voir openMenu) ; les photos que ses étoiles visent
let ctxFrom = null; // la vignette ou la carte d'où vient le menu : elle reprend le focus à la fermeture
// `at` : un point, ou le bouton d'où sort le menu.
function openMenu(at, items, from) {
  items = items.filter(Boolean);
  ctxFrom = from;
  ctxAt = at;
  ctx.innerHTML = items.map((it, i) => it === '-' ? '<li role="separator"></li>'
    : it.note ? `<li role="none" class="note">${esc(tr(it.note))}</li>`
    : it.rate ? `<li role="none" class="stars"><span>${tr('Étoiles')}</span>${starButtons(n => ` role="menuitemradio" data-i="${i}"`)}</li>`
    : `<li role="none"><button ${it.checked === undefined ? 'role="menuitem"' : `role="menuitemradio" aria-checked="${it.checked}"`} data-i="${i}"${it.key ? ` data-key="${it.key}"` : ''}${it.disabled ? ' disabled' : ''}>${esc(tr(it.text))}${it.key || it.hint ? `<kbd>${it.key?.toUpperCase() ?? tr(it.hint)}</kbd>` : ''}</button></li>`).join('');
  ctx.onclick = e => {
    const b = e.target.closest('button');
    if (!b) return;
    ctx.hidePopover();
    const it = items[+b.dataset.i];
    it.rate ? rate(+b.dataset.rate, it.rate) : it.run();
  };
  ctxRated = items.find(it => it.rate)?.rate;
  if (ctxRated) paintStars(ctx, ctxRated.every(p => p.stars === ctxRated[0].stars) ? ctxRated[0].stars : 0);
  ctx.showPopover();
  // au pointeur, ou aligné sous son bouton (au-dessus en bas de la fenêtre), sans déborder de la fenêtre
  const r = at.getBoundingClientRect?.(), up = r && r.top > innerHeight / 2;
  const x = r ? r.right - ctx.offsetWidth : at.x, y = !r ? at.y : up ? r.top - 12 - ctx.offsetHeight : r.bottom + 12;
  ctx.style.left = `${Math.max(4, Math.min(x, innerWidth - ctx.offsetWidth - 4))}px`;
  ctx.style.top = `${Math.max(4, Math.min(y, innerHeight - ctx.offsetHeight - 4))}px`;
  ($('[role="menuitemradio"][aria-checked="true"]:only-child', ctx) ?? $('button:not(:disabled)', ctx))?.focus();
}
// Clic sur « Plus » ou « Trier par » : ouvre son menu, ou le referme s'il est ouvert ; celui de l'autre bouton lui laisse la place.
function moreMenu(e, items, from = e.target) {
  e.preventDefault(); // popovertarget ouvrirait le menu lui-même, vide
  const open = ctx.matches(':popover-open');
  if (open) ctx.hidePopover();
  if (open && ctxAt === e.target) return;
  openMenu(e.target, items, from);
}
ctx.addEventListener('toggle', e => {
  // fermé au clavier (Échap) : le focus revient d'où l'on vient ; fermé par un clic ailleurs : il reste où l'on a cliqué
  if (e.newState === 'closed' && (document.activeElement === document.body || ctx.contains(document.activeElement))) {
    ctxFrom?.isConnected && ctxFrom.focus({ preventScroll: true });
  }
});
ctx.addEventListener('keydown', e => {
  const buttons = [...ctx.querySelectorAll('button:not(:disabled)')], at = buttons.indexOf(document.activeElement);
  const move = { ArrowDown: 1, ArrowUp: -1, ArrowRight: 1, ArrowLeft: -1 }[e.key];
  if (move) {
    e.preventDefault();
    buttons[(at + move + buttons.length) % buttons.length]?.focus();
  } else if (e.key === 'Tab') {
    e.preventDefault();
    ctx.hidePopover();
  } else if (!e.ctrlKey && !e.altKey && e.key.length === 1) {
    e.stopPropagation(); // le menu se ferme : la grille referait le geste, et F retirerait le favori qu'il vient de poser
    const n = digit(e);
    if (n <= 5 && ctxRated) {
      ctx.hidePopover();
      rate(+n, ctxRated);
    } else buttons.find(b => b.dataset.key === e.key.toLowerCase())?.click();
  }
});

// Sur une photo de la sélection, le menu vise toute la sélection ; sur une autre, cette photo seule.
function tileMenu(at, tile) {
  const p = S.list[tile.dataset.i], i = () => S.list.findIndex(q => q.key === p.key); // la page a pu être relue sous le menu
  const photos = S.sel.has(p.key) ? S.list.filter(q => S.sel.has(q.key)) : [p];
  const one = photos.length === 1, all = f => photos.every(f);
  const items = [
    ...(one ? [{ text: 'Ouvrir', hint: 'Entrée', run: () => i() >= 0 && openLb(i()) },
      ...(S.shoot ? [] : [{ text: 'Ouvrir sa collection', run: () => (location.hash = `#/s/${encodeURIComponent(p.shoot_rel)}`) }]), '-']
      : [{ note: tr`${count(photos.length, 'photo')} sélectionnées` }, openSelItem()]),
    { text: all(q => q.fav) ? 'Retirer des favoris' : 'Favori', key: 'f', run: () => mark({ fav: !all(q => q.fav) }, photos) },
    { text: all(q => q.flag === 1) ? 'Ne plus garder' : 'Garder', key: 'p', run: () => flagAs(1, photos) },
    { text: all(q => q.flag === 2) ? 'Ne plus rejeter' : 'Rejeter', key: 'x', run: () => flagAs(2, photos) },
    { text: 'Enlever la marque', key: 'u', run: () => mark({ flag: 0 }, photos), disabled: all(q => !q.flag) },
    { rate: photos },
    '-',
    { text: one ? 'Copier la photo' : 'Copier les photos', hint: 'Ctrl+C', run: () => clipPhotos(photos) },
    { text: 'Copier vers un dossier…', run: () => copyPhotos(photos), disabled: copying },
  ];
  if (!one) {
    items.push({ text: 'Copier les noms, pour Lightroom', run: copyNames });
  } else {
    items.push(
      { text: S.sel.has(p.key) ? 'Désélectionner' : 'Sélectionner', run: () => i() >= 0 && toggleSel(i()) },
      { text: 'Utiliser en couverture', run: () => useAsCover(p) },
      { text: 'Montrer dans l’explorateur', run: () => call('reveal', { rel: p.src }) });
  }
  openMenu(at, items, tile);
}

function showHelp() {
  $('#helpDlg').showModal();
  $('#helpDlg').focus(); // pas « Fermer », tout en bas
  $('#helpDlg').scrollTop = 0; // une petite fenêtre, ou une page agrandie, montrerait la fin
}
$('#helpBtn').onclick = showHelp;
const HELP = { text: 'Aide et touches', key: '?', run: showHelp };

function selectAll() {
  const all = new Set(stillIn());
  if (!all.size) return drawGrid(); // tout est trié : la grille le dit, et la touche suivante ne vise plus aucune photo
  S.list.forEach((p, i) => select(i, all.has(p))); // celles qu'on vient de trier se décochent
  drawSel();
}

// « Plus », dans la barre du bas d'une collection ou des favoris.
function toolsMenu() {
  const s = S.shoot, none = !stillIn().length;
  const photos = S.tab !== 'videos' || !s;
  return [
    ...(photos ? [
      { text: 'Planche-contact…', hint: 'Ctrl+P', run: contactSheet, disabled: none },
      { text: 'Chercher des numéros de photo', hint: 'Ctrl+F', run: () => $('#q').select() },
      { text: 'Tout sélectionner', hint: 'Ctrl+A', run: selectAll, disabled: none },
      '-'] : []),
    ...(s ? [
      { text: 'Modifier le titre, la catégorie…', run: () => openEdit() },
      { text: 'Montrer le dossier dans l’explorateur', run: () => call('reveal', { rel: s.rel }).catch(() => {}) },
      ...(toLightroom(s) ? [{ text: 'Ouvrir dans Lightroom', run: () => openLightroom(s) }] : []),
      ...(toLightcraft(s) ? [{ text: 'Ouvrir dans LightCraft', run: () => openLightcraft(s) }] : []),
      '-'] : []),
    HELP,
  ];
}

const selMenu = () => [
  openSelItem(),
  { text: 'Enlever la marque', key: 'u', run: () => markGrid('u') },
  '-',
  { text: 'Copier, pour coller ailleurs', hint: 'Ctrl+C', run: () => clipPhotos(gridTargets()) },
  { text: 'Copier les noms, pour Lightroom', run: copyNames },
  { text: 'Planche-contact…', hint: 'Ctrl+P', run: contactSheet },
];

// Photo ouverte : « Plus » et le clic droit.
function lbMenu() {
  const p = S.shots[S.lb];
  return [
    ...(p.burst ? [
      { note: tr`Rafale, photo ${p.burst.i} sur ${p.burst.n}` },
      { text: 'Garder celle-ci, rejeter les autres', key: 'g', run: () => keepBestOfBurst() },
      { text: 'Rafale suivante', hint: '↓', run: () => jumpGroup(1) },
      '-'] : []),
    { text: 'Enlever la marque', key: 'u', run: () => mark({ flag: 0 }), disabled: !p.flag },
    { text: Z.z > 1 ? 'Photo entière' : 'Agrandir', hint: 'Espace', run: spaceZoom },
    { text: S.info ? 'Cacher les informations' : 'Montrer les informations', key: 'i', run: toggleInfo },
    { text: 'Diaporama', key: 'd', run: startShow },
    '-',
    { text: 'Copier la photo', hint: 'Ctrl+C', run: () => clipPhotos([p]) },
    { text: 'Copier vers un dossier…', run: () => copyPhotos([p]), disabled: copying },
    { text: 'Utiliser en couverture', run: () => useAsCover(p) },
    { text: 'Montrer dans l’explorateur', run: () => call('reveal', { rel: shown(p) }).catch(() => {}) }, // la version affichée
    '-',
    HELP,
  ];
}

function cardMenu(at, card) {
  const s = S.home?.shoots.find(x => x.rel === card.dataset.rel);
  if (!s) return;
  openMenu(at, [
    { text: 'Ouvrir', hint: 'Entrée', run: () => card.click() },
    { text: 'Modifier…', run: () => openEdit(null, s) },
    { text: 'Montrer le dossier dans l’explorateur', run: () => call('reveal', { rel: s.rel }) },
  ], card);
}

for (const el of [view, panel]) el.addEventListener('contextmenu', e => {
  const tile = e.target.closest('#grid .tile'), card = e.target.closest('.cover, .row[data-rel]');
  if (!tile && !card) return;
  // touche Menu ou Maj+F10 : pas de pointeur, le menu se pose sur l'élément
  const r = (tile || card).getBoundingClientRect();
  const at = e.clientX || e.clientY ? { x: e.clientX, y: e.clientY } : { x: r.left + 16, y: r.top + 16 };
  tile ? tileMenu(at, tile) : cardMenu(at, card);
});

lb.addEventListener('contextmenu', e => {
  if (show.on || e.target.closest('#lbInfo')) return;
  // touche Menu : pas de pointeur, le menu sort du bouton
  openMenu(e.clientX || e.clientY ? { x: e.clientX, y: e.clientY } : $('#lbMore'), lbMenu(), lb);
});

stage.addEventListener('wheel', e => {
  e.preventDefault();
  zoomAt(Z.z * Math.exp(-e.deltaY / 400), e);
}, { passive: false });
// photo entière ↔ 100 % (au moins ×2) au point visé
const toggleZoom = at => zoomAt(Z.z > 1 ? 1 : Math.max(2, pixelZoom()), at);
// Un clic sur la photo zoome, le suivant revient à la photo entière. Ne comptent pas : le second d'un double-clic (il déferait le
// premier), la fin d'un glissement, et le clic qui ne fait que fermer un menu.
let press = null; // où le bouton de la souris s'est enfoncé, tant que ce peut être un clic
stage.addEventListener('pointerdown', e => (press = ctx.matches(':popover-open') ? null : { x: e.clientX, y: e.clientY }));
stage.addEventListener('pointermove', e => {
  if (press && e.buttons && Math.hypot(e.clientX - press.x, e.clientY - press.y) > 4) press = null;
});
stage.addEventListener('click', e => {
  if (e.target === lbImg && press && e.detail < 2) toggleZoom(e);
});
stage.addEventListener('pointermove', e => (pointer = { clientX: e.clientX, clientY: e.clientY }));
stage.addEventListener('pointerleave', () => (pointer = null));
// Espace : comme le clic, sous le pointeur, ou au centre s'il n'est pas sur la photo
const centre = () => {
  const r = stage.getBoundingClientRect();
  return { clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 };
};
const spaceZoom = () => toggleZoom(pointer ?? centre());
stage.addEventListener('pointerdown', e => {
  if (Z.z <= 1 || e.target !== lbImg) return;
  Z.drag = { x: e.clientX - Z.x, y: e.clientY - Z.y };
  lbImg.setPointerCapture(e.pointerId);
});
stage.addEventListener('pointermove', e => {
  if (!Z.drag) return;
  Z.x = e.clientX - Z.drag.x;
  Z.y = e.clientY - Z.drag.y;
  applyZoom();
});
stage.addEventListener('pointerup', () => (Z.drag = null));
stage.addEventListener('pointercancel', () => (Z.drag = null));

// Ce que les autres logiciels mettent sur 6 à 9 (couleurs) et sur T.
const KEYS = 'Dans Passevue : P garde, X rejette, F met en favori, U enlève la marque, 0 à 5 donne les étoiles.';
// « Digit1 », la position : sur un clavier français, les chiffres du haut demandent Maj.
// Maj et le pavé numérique : Windows en fait Fin, Bas… et cache Maj ; seul le verrouillage numérique dit que c'était un chiffre.
const padShift = e => (/^Numpad\d$/.test(e.code) && !/^\d$/.test(e.key) && e.getModifierState('NumLock') ? e.code.at(-1) : undefined); // pas `null` : null <= 5
const digit = e => /^\d$/.exec(e.key)?.[0] ?? /^Digit(\d)$/.exec(e.code)?.[1] ?? padShift(e);
/** F6 : d'une partie de la fenêtre à la suivante, comme dans l'explorateur. */
function nextRegion(back) {
  const all = [$('.bar'), $('#strip'), panel, ...(lb.hidden ? [view, dock] : [lb])].filter(el => !el.hidden);
  const at = all.findIndex(el => el.contains(document.activeElement)), way = back ? -1 : 1;
  for (let n = 1; n <= all.length; n++) {
    const el = all[((at < 0 ? (back ? 0 : -1) : at) + way * n + all.length * 2) % all.length];
    if (el === lb) return lb.focus();
    const stops = [...el.querySelectorAll('a, button, input, [tabindex="0"]')].filter(s => s.tabIndex >= 0 && !s.disabled && !s.closest('[inert]') && s.checkVisibility());
    const to = stops.find(s => s.classList.contains('tile') || s.ariaCurrent) ?? stops[0]; // la photo, ou la ligne de la page en cours
    if (to) return to.focus();
  }
}
addEventListener('keydown', e => {
  const key = e.key.toLowerCase();
  // Imprimer, recharger ou chercher dans la page n'ont pas de sens ici, même depuis un champ ou une boîte.
  if (/^f[35]$/.test(key) || (e.ctrlKey && !e.altKey && /^[pfrg]$/.test(key))) e.preventDefault();
  const typing = e.target.matches?.('input:not([type=range])');
  if ((typing && key !== 'f6' && !(key === 'p' && e.ctrlKey)) || $('dialog[open]') || ctx.matches(':popover-open')) return;
  // touche tenue : flèches et défilement continuent, un geste ne se fait qu'une fois
  if (e.repeat && !/^(arrow|page|home|end|tab)/.test(key) && !(key === ' ' && lb.hidden)) return e.preventDefault();
  if (key === 'z' && e.ctrlKey && !e.shiftKey && !e.altKey && !show.on) {
    e.preventDefault();
    undo();
  } else if (key === 'p' && e.ctrlKey) {
    // jamais l'impression de la page elle-même : la planche-contact, depuis une grille
    if ($('#grid') && lb.hidden) contactSheet();
  } else if (key === '?' && !show.on) {
    e.preventDefault();
    showHelp();
  } else if (!lb.hidden && key === 'c' && e.ctrlKey) {
    e.preventDefault();
    clipPhotos([S.shots[S.lb]]);
  } else if (!lb.hidden && show.on) {
    if (['shift', 'control', 'alt', 'meta'].includes(key)) return;
    e.preventDefault();
    if (key === 'arrowright' || key === 'arrowleft') return slideStep(key === 'arrowright' ? 1 : -1);
    stopShow();
    // Échap et D ne font que finir le diaporama ; une autre touche fait aussi son geste, barre revenue
    if (key !== 'escape' && key !== 'd') dispatchEvent(new KeyboardEvent('keydown', e));
  } else if (key === 'f6') {
    e.preventDefault();
    nextRegion(e.shiftKey);
  } else if (key === 'f' && e.ctrlKey && !e.altKey) {
    $('#q').select();
  } else if (key === 'f5' || (key === 'r' && e.ctrlKey)) {
    refreshIfChanged(syncNotes()); // relire le dossier, sans perdre l'onglet, les filtres ni de quoi annuler
  } else if (key === 'arrowleft' && e.altKey && !lb.hidden) {
    e.preventDefault();
    closeLb();
  } else if ((!lb.hidden || $('#grid')) && !e.ctrlKey && !e.altKey && (key === 't' || digit(e))) {
    if (!(digit(e) <= 5)) return toast(KEYS);
    e.preventDefault();
    const next = e.shiftKey || !!padShift(e);
    if (lb.hidden) return rateGrid(+digit(e), !next);
    rate(+digit(e), [S.shots[S.lb]], !next);
    if (next) stepMarked();
  } else if (!lb.hidden) {
    const actions = {
      arrowright: () => step(1),
      arrowleft: () => step(-1),
      arrowdown: () => jumpGroup(1),
      arrowup: () => jumpGroup(-1),
      g: () => keepBestOfBurst(true),
      r: toggleAlt,
      i: toggleInfo,
      d: startShow,
      escape: covering() ? shutPanels : closeLb,
      f: () => mark({ fav: e.shiftKey || !S.shots[S.lb].fav }),
      p: () => flagAs(1, undefined, !e.shiftKey),
      x: () => flagAs(2, undefined, !e.shiftKey),
      u: () => mark({ flag: 0 }),
      ' ': spaceZoom,
      z: spaceZoom, // comme dans les autres logiciels
    };
    if (!actions[key] || e.ctrlKey || e.altKey) return;
    if (key === ' ' && e.target.matches?.('button')) return; // bouton atteint avec Tab : Espace appuie dessus
    e.preventDefault();
    if (!' z'.includes(key)) pointer = null; // le tri est au clavier : la souris, laissée là, ne dit plus où zoomer
    actions[key]();
    // Maj+F, P, X ou U : marquer puis passer à la suivante (comme Maj+P dans Lightroom)
    if (e.shiftKey && 'fpxu'.includes(key)) stepMarked();
  } else if (key === ' ' && e.ctrlKey && e.target.classList?.contains('tile') && $('#grid')) {
    e.preventDefault();
    toggleSel(+e.target.dataset.i);
  } else if (key === 'enter' && S.sel.size > 1 && $('#grid') && !e.target.closest?.('a, button:not(.tile *), input')) {
    e.preventDefault(); // la case qu'on vient de cocher a le focus : Entrée la décocherait
    openSel();
  } else if ((key === 'enter' || key === ' ') && e.target.classList?.contains('tile')) {
    e.preventDefault(); // Espace ne fait pas défiler la page
    openLb(+e.target.dataset.i);
  } else if (key === 'enter' && $('#grid') && S.list.length && !e.target.closest?.('a, button, input')) {
    // aucune photo encadrée : reprendre à la première non triée ; dans une liste où tout l'est déjà (« Gardées »), à la première
    const i = S.list.findIndex(p => !p.flag), all = S.filter === 'todo' || !filtering() && !S.find;
    i < 0 && all ? toast(FILTERS.todo[2]) : openLb(Math.max(0, i));
  } else if (/^arrow/.test(key) && $('.tile', view) && !e.ctrlKey && !e.altKey && !e.target.matches?.('input')) {
    e.preventDefault();
    const from = focusedTile();
    if (e.shiftKey && $('#grid') && from && !S.sel.size) toggleSel(+from.dataset.i); // la plage part de la photo encadrée
    moveTile(key);
    if (e.shiftKey && $('#grid') && focusedTile()) toggleSel(+focusedTile().dataset.i, true);
  } else if (/^[fpxu]$/.test(key) && !e.ctrlKey && !e.altKey && $('#grid')) {
    if (markGrid(key, !e.shiftKey)) e.preventDefault();
  } else if (/^(page(up|down)|home|end)$/.test(key) && !e.altKey && pane() && !pane().contains(e.target) && !e.target.matches?.('input')
    || key === ' ' && pane() && e.target === document.body) {
    // la page n'a pas le focus : ces touches la font défiler quand même
    e.preventDefault();
    const h = pane().clientHeight * 0.9;
    pane().scrollBy({ top: { pageup: -h, pagedown: h, ' ': e.shiftKey ? -h : h, home: -1e9, end: 1e9 }[key] });
  } else if (key === 'escape' && covering()) {
    shutPanels();
  } else if (key === 'escape' && S.sel.size) {
    clearSel();
  } else if (key === 'c' && e.ctrlKey && $('#grid')) {
    const photos = gridTargets();
    if (photos.length) e.preventDefault();
    clipPhotos(photos);
  } else if (key === 'a' && e.ctrlKey && $('#grid') && S.list.length) {
    e.preventDefault();
    selectAll();
  } else if (document.body.dataset.view === 'home' && $('#covers') && e.key.length === 1 && e.key !== ' '
    && !e.ctrlKey && !e.altKey && !e.metaKey) {
    // sur l'accueil, taper écrit directement dans la recherche (la lettre suit le focus)
    $('#q').focus();
  }
});

addEventListener('contextmenu', e => e.preventDefault());
// « Annuler » n'est pas un bouton d'envoi : Entrée dans un champ enregistre au lieu d'annuler
addEventListener('click', e => e.target.dataset.close !== undefined && e.target.closest('dialog').close(''));

// Temps que prendront encore les miniatures, d'après la vitesse des 30 dernières secondes ; rien avant 5 secondes de recul.
const pace = [];
function timeLeft(done, total, now = performance.now()) {
  if (done < pace.at(-1)?.[1]) pace.length = 0; // autre dossier photo
  pace.push([now, done]);
  while (now - pace[0][0] > 30000) pace.shift();
  const [since, before] = pace[0];
  if (now - since < 5000 || done === before) return '';
  const minutes = ((total - done) * (now - since)) / (done - before) / 60000;
  return tr`, encore ${minutes < 90 ? `${Math.max(1, Math.round(minutes))} min` : `${Math.round(minutes / 60)} h`}`;
}

// Avancement de la préparation des miniatures (premier lancement surtout), et ce qui les empêche de s'enregistrer, dit une fois.
let trouble = null;
async function pollProgress() {
  const [done, total, problem] = await invoke('progress').catch(() => [0, 0, trouble]);
  if (problem && problem !== trouble) notice(fromRust(problem));
  trouble = problem;
  const pill = $('#pill');
  if (!work) {
    pill.hidden = done >= total;
    pill.textContent = tr`Miniatures : ${nb(done)} sur ${nb(total)}${timeLeft(done, total)}`;
  }
  // Passevue à côté de Lightroom, ses étoiles suivent sans y revenir ; au premier plan aussi : il écrit parfois après coup
  if (!document.hidden) syncNotes();
  setTimeout(pollProgress, done < total ? 700 : 3000);
}

setTheme(document.documentElement.dataset.theme);
localStorage.look = 1;
// la fenêtre, cachée jusqu'ici, apparaît sur la couleur de la page (thème choisi compris) : pas d'éclair blanc
invoke('show_window', { rgb: getComputedStyle(document.body).backgroundColor.match(/\d+/g).map(Number) }).catch(() => {});
route().then(pollProgress).then(askResume);
