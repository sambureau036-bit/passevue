'use strict';
// Passevue — interface. Tout ce qui touche au disque passe par les commandes Rust (invoke).

const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args).catch(e => { throw fromRust(String(e)); });
const $ = (sel, el = document) => el.querySelector(sel);
const view = $('#view'), lb = $('#lb'), lbImg = $('#lbImg'), stage = $('#stage');

const S = {
  home: null, cat: '', q: '', homeScroll: 0,   // accueil
  shoot: null, favs: null, favShoot: '', tab: 'exports', filter: 'all',
  list: [],                                    // photos affichées dans la grille
  sel: new Set(), last: null,                  // sélection (clés des photos), dernière cochée
  size: 260,                                   // hauteur de rangée de la grille affichée (voir sizeKey)
  minStars: 0, dev: false,                     // filtres Lightroom : étoiles au moins, développées seulement
  exp: '',                                     // onglet RAW : '' toutes, 'yes' exportées, 'no' sans export
  lb: -1, shots: [], pre: [], original: null,  // plein écran : `shots`, les photos que les flèches parcourent (S.list, ou les seules cochées), et la place dedans
  help: 0,                                     // aide de la première photo : 1 rien de trié encore, 2 première marque posée, 0 finie
  info: localStorage.info === '1',             // plein écran : ligne des réglages de prise de vue (touche I)
  find: '',                                    // shooting, favoris : numéros cherchés (« 9349 9351 », ou des noms collés)
};

// ---------- petits outils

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
const longDate = (date, l = lang) => date.toLocaleDateString(LOCALE[l], { day: 'numeric', month: 'long', year: 'numeric' });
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
  const day = when({ date }), fr = [day.toLocaleDateString(LOCALE.fr), longDate(day, 'fr')].find(d => title.endsWith(d));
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
let toastTimer;
function toast(message, ms = 4500, button) {
  const t = $('#toast'), said = $('#saidToast');
  message = tr(message);
  said.textContent = said.textContent === message ? `${message}\u00a0` : message; // redit : un texte qui ne change pas n'est pas annoncé
  t.textContent = message;
  if (button) t.append(Object.assign(document.createElement('button'), { className: 'btn', textContent: tr(button[0], 'message'), onclick: button[1] }));
  placeToast();
  t.hidden = false;
  t.classList.toggle('stays', !ms);
  clearTimeout(toastTimer);
  if (ms) toastTimer = setTimeout(() => (t.hidden = true), ms);
}
// la barre d'outils collée en haut peut tenir sur deux lignes : le message se pose dessous
function placeToast() {
  const bar = $('.tools.stuck');
  $('#toast').style.setProperty('--top', bar ? `${bar.offsetHeight + 20}px` : ''); // collée à 12 px, 8 px d'écart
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

async function route() {
  leave();
  if (document.body.dataset.view === 'home') S.homeScroll = scrollY;
  const h = location.hash;
  if (h.startsWith('#/s/')) await showShoot(decodeURIComponent(h.slice(4)));
  else if (h === '#/favoris') await showFavs();
  else if (h === '#/importer') await showImport();
  else await showHome();
  for (const a of $('.places').children) if (a.dataset.place) a.ariaCurrent = a.dataset.place === document.body.dataset.view ? 'page' : null;
  glass();
  slide();
  refocus();
}

// ---------- accueil

// `retry` : un second bouton « Réessayer » (dossier introuvable)
function welcome(title, text, button, retry) {
  view.innerHTML = `<section class="welcome"><div class="sun" aria-hidden="true"><i></i></div><h1>${esc(tr(title))}</h1><p>${esc(tr(text))}</p>
    ${retry ? `<button class="btn primary" data-do="retry">${tr('Réessayer')}</button> ` : ''}
    <button class="btn${retry ? '' : ' primary'}" data-do="root">${esc(tr(button))}</button>
    ${retry || document.body.dataset.view !== 'home' ? '' : `<a class="btn" href="#/importer">${tr('Nouvelle collection depuis une carte SD')}</a>`}</section>`;
}

// Un autre dossier photo : les clés sont relatives, celles des gestes passés y désigneraient d'autres photos.
function rooted(root) {
  if (root && root !== S.root) gestures.length = 0;
  S.root = root || S.root;
}

async function showHome() {
  const mine = ++turn, home = await call('get_home');
  if (mine !== turn) return;
  leave();
  S.home = home;
  S.version = home.version;
  S.help = +(home.novice && !localStorage.sorted);
  // filtres d'export : ouverts d'office pour qui a déjà trié ; ceux d'étoiles, dès la première. Ensuite « Plus » retient le choix
  localStorage.expFilter ??= S.help ? '' : '1';
  rooted(home.root);
  remember(home.shoots);
  document.body.dataset.view = 'home';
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
  home.shoots.sort((a, b) => when(b) - when(a));
  const online = home.shoots.reduce((n, s) => n + s.n_online, 0);
  const cats = new Map(home.shoots.filter(s => s.category).map(s => [fold(s.category), cap(s.category)]));
  if (!cats.has(S.cat)) S.cat = '';
  view.innerHTML = `<h1 class="unseen">Collections</h1><nav class="cats" aria-label="${tr('Catégories')}">${[['', tr('Toutes')], ...cats]
    .map(([key, name]) => `<button data-cat="${esc(key)}" aria-pressed="${key === S.cat}">${esc(name)}</button>`)
    .join('')}</nav><main class="covers" id="covers"></main>
    ${online ? `<p class="version">${tr`${count(online, 'photo')} en ligne seulement (OneDrive) : chacune se télécharge quand elle s’affiche.`}</p>` : ''}
    ${unreadText(home.unread) ? `<p class="version">${tr`Hors des collections : ${esc(unreadText(home.unread))}`}</p>` : ''}`;
  drawCovers();
  scrollTo(0, S.homeScroll);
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
  ...['fr', lang].map(l => (isNaN(when(s)) ? '' : when(s).toLocaleDateString(LOCALE[l]))), s.rel].join(' '));

function drawCovers() {
  // chaque mot tapé doit se trouver quelque part : « hand nov » trouve le match du 13 novembre
  const words = fold(S.q).split(/\s+/).filter(Boolean);
  const list = S.home.shoots.filter(s =>
    (!S.cat || fold(s.category) === S.cat) && words.every(w => shootText(s).includes(w)));
  // un intertitre par année, seulement quand il y en a plusieurs
  const year = s => (isNaN(when(s)) ? '' : when(s).getFullYear());
  const years = new Set(list.map(year)).size > 1;
  // La première carte est en grand s'il y a de quoi remplir à côté d'elle : au moins trois cartes avant l'intertitre suivant.
  // Une ou deux cartes en tout : côte à côte, une demi-largeur chacune (voir home.css).
  const n = years ? list.findIndex(s => year(s) !== year(list[0])) : list.length, lead = n > 2;
  const covers = $('#covers');
  covers.className = `covers${lead ? ' lead' : years ? '' : ' few'}`;
  covers.dataset.n = n;
  // en grand, la miniature (800 px) serait floue : elle passe en fond, l'image nette arrive dessus, comme dans le bandeau d'un shooting
  const photo = (s, big) => {
    const pos = s.cover_pos ? framing(s) : '50% 20%', thumb = url('t', s.cover, s.newest);
    return `<div class="frame"${big ? ` style="background-image:url('${esc(thumb)}');background-position:${pos}"` : ''}>
        <img loading="lazy" decoding="async" src="${esc(big ? url('v', s.cover, s.newest) : thumb)}" alt="" style="object-position:${pos}"></div>`;
  };
  covers.innerHTML = list.map((s, i) => `
    ${years && (i === 0 || year(s) !== year(list[i - 1])) ? `<h2 class="year">${year(s) || tr('Sans date')}</h2>` : ''}
    <a class="cover" href="#/s/${encodeURIComponent(s.rel)}" data-rel="${esc(s.rel)}">
      ${s.cover ? photo(s, lead ? !i : !years) : '<div class="frame"></div>'}
      <div class="cap">
        <h2>${esc(shownTitle(s))}</h2>
        <p>${esc([[category(s), dateText(s)].filter(Boolean).join(', '), cardCounts(s)].filter(Boolean).join(' · '))}</p>
      </div>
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
const sizeKey = () => (S.shoot && S.tab === 'raws' || document.body.dataset.view === 'import' ? 'size' : 'sizeFinished');
const sizeFor = () => +localStorage[sizeKey()] || (sizeKey() === 'size' ? 260 : 440);

const sizeTool = () => `<label class="size" title="${tr('Taille des miniatures')}"><span>${tr('Taille')}</span>
  <input id="size" type="range" aria-label="${tr('Taille')}" min="120" max="520" step="10" value="${S.size}"></label>`;

// le rail est corail jusqu'à la pastille
function paintSize() {
  const r = $('#size');
  r?.style.setProperty('--at', (r.value - r.min) / (r.max - r.min));
}

// Fin d'une barre : ce qui sert moins souvent (voir toolsMenu). popovertarget : un second clic referme le menu.
const sortTool = () => `<button class="sort" data-do="sort" popovertarget="ctx" aria-haspopup="menu">${tr('Trier par')}</button>`;
const more = () => `<button class="plus" data-do="more" popovertarget="ctx" aria-haspopup="menu">${tr('Plus')}</button>`;

// Seulement là où Lightroom est installé, pour une collection qui a des photos à y montrer (voir open_lightroom, src/main.rs).
const toLightroom = s => s.lightroom && s.raws.length + s.exports.length > 0;
async function openLightroom({ rel }) {
  await queue.catch(() => {}); // les étoiles en route d'abord : Lightroom lit les .xmp en ouvrant le dossier
  const sent = await call('open_lightroom', { rel }).catch(() => null);
  if (!sent) return;
  const opening = sent.classic ? tr`« ${sent.folder} » s’ouvre dans Lightroom Classic…` : tr`« ${sent.folder} » s’ouvre dans Lightroom…`;
  const elsewhere = sent.elsewhere && tr`Il n’ouvre qu’un dossier à la fois. Dans d’autres dossiers : ${count(sent.elsewhere, 'photo')}.`;
  // lancé par ce clic, il lit les étoiles d'aujourd'hui ; déjà ouvert, il garde celles qu'il a lues (essayé avec la 10.1)
  const stale = restarred.delete(rel) && sent.running && tr('Actualisez-y le dossier avant de retoucher : il peut encore montrer les anciennes étoiles, et les remettre.');
  // fermé, il s'est ouvert une fois sur onze sans le dossier ; un second clic l'a montré
  const again = !sent.running && tr('S’il s’ouvre sans vos photos, cliquez de nouveau.');
  const text = [opening, elsewhere, stale, again].filter(Boolean).join(' ');
  if (stale) {
    $('#lrCloud').hidden = sent.classic;
    $('#lrClassic').hidden = !sent.classic;
    toast(text, 0, ['Comment faire', () => $('#lrDlg').showModal()]);
  } else if (elsewhere) notice(text);
  else toast(text, again ? 10000 : undefined);
}
const toLightcraft = s => s.lightcraft && s.raws.length + s.exports.length > 0;
async function openLightcraft({ rel }) {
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
}
const restarred = new Set(); // collections dont des RAW ont changé d'étoiles depuis leur dernière ouverture dans Lightroom

// Bandeau d'un shooting : la couverture, recadrable (voir frameCover).
// La miniature posée en fond, déjà chargée, suit le même cadrage en attendant l'image nette.
const heroHTML = s => `
    <section class="hero" ${s.cover ? `tabindex="0" aria-label="${tr('Couverture : faire glisser la photo, ou utiliser les flèches, pour la recadrer')}" style="background-image:url('${esc(url('t', s.cover, s.newest))}');background-position:${framing(s)}"` : ''}>
      ${s.cover ? `<img src="${esc(url('v', s.cover, s.newest))}" alt="" draggable="false" style="object-position:${framing(s)}">` : ''}
      <div class="heroText">
        <h1><button class="rename" data-do="rename" title="${tr('Renommer cette collection')}">${esc(shownTitle(s))}</button></h1>
        <p>${esc([dateText(s), category(s)].filter(Boolean).join(', '))}</p>
      </div>
      <div class="corner">
        ${s.cover ? `<span class="hint">${tr('Faire glisser la photo pour la recadrer')}</span>` : ''}
        ${toLightroom(s) ? `<button class="btn inLr" data-do="lightroom">${tr('Ouvrir dans Lightroom')}</button>` : ''}
        ${toLightcraft(s) ? `<button class="btn inLc" data-do="lightcraft">${tr('Ouvrir dans LightCraft')}</button>` : ''}
      </div>
    </section>`;

function drawHero(s) {
  $('.hero').outerHTML = heroHTML(s);
  if (s.cover) frameCover($('.hero'), s);
  glass();
}

// `keep` : même page relue (dossier ou titre changé), avec son onglet, ses filtres, son défilement et sa sélection ; reçoit la
// liste affichée jusque-là, pour y retrouver la photo ouverte (voir reshow).
async function showShoot(rel, keep) {
  const mine = ++turn;
  let s;
  try {
    s = await call('get_shoot', { rel });
  } catch {
    if (mine === turn) location.hash = '#/';
    return;
  }
  if (mine !== turn) return;
  if (keep) Object.assign(keep, { list: S.list, y: scrollY });
  else leave();
  // un RAW renuméroté a pris le nom d'une photo cochée : lui ne l'est pas
  const ids = new Map(keep && S.shoot?.raws.map(p => [p.key, p.id]));
  for (const p of s.raws) if (ids.has(p.key) && ids.get(p.key) !== p.id) S.sel.delete(p.key);
  S.shoot = s;
  seen?.set(s.rel, sigOf(s));
  S.favs = null;
  findBursts(s.raws.length ? s.raws : s.exports);
  if (!keep) S.find = '';
  searchFor(FIND_NUMBERS[0], S.find, FIND_NUMBERS[1]);
  // l'onglet de la dernière fois, s'il a des photos ici
  if (!keep || !s[S.tab].length) S.tab = s[localStorage.tab]?.length ? localStorage.tab : s.exports.length ? 'exports' : 'raws';
  if (!keep) Object.assign(S, { filter: 'all', minStars: 0, dev: false, exp: '' });
  document.body.dataset.view = 'shoot';
  document.title = `${shownTitle(s)} · Passevue`;
  const tab = (key, name, n) => (n ? `<button data-tab="${key}">${tr(name)} <span>${nb(n)}</span></button>` : '');
  view.innerHTML = `
    ${heroHTML(s)}
    <div class="tools glass">
      ${crumb(shownTitle(s))}
      <div class="tabs">${tab('exports', 'Photos', s.exports.length)}${tab('raws', 'RAW', s.raws.length)}${tab('videos', 'Vidéos', s.videos.length)}</div>
      <div class="filters">${Object.entries(FILTERS).map(([k, [name]]) => `<button data-filter="${k}">${tr(name)}<span class="n"></span></button>`).join('')}</div>
      <div class="lrFilter" id="lrFilter" role="group" aria-label="${tr('Étoiles et retouches')}" hidden>
        <span>${tr('Étoiles')}</span>
        ${[1, 2, 3, 4, 5].map(n => `<button data-stars="${n}" aria-label="${tr`${stars(n)} ou plus`}" title="${tr`${stars(n)} ou plus`}">★</button>`).join('')}
        <button data-dev title="${tr('Photos retouchées dans Lightroom')}">${tr('Retouchées')}</button>
      </div>
      <div class="expFilter" id="expFilter" role="group" aria-label="${tr('RAW exportés ou non')}" hidden>
        <button data-exp="yes" title="${tr('RAW qui ont déjà un export')}">${tr('Exportés')}</button>
        <button data-exp="no" title="${tr("RAW qui n'ont pas encore d'export")}">${tr('Sans export')}</button>
      </div>
      ${sortTool()}
      ${sizeTool()}
      ${more()}
    </div>
    <div class="gridWrap"><div class="grid" id="grid" aria-label="Photos" aria-multiselectable="true"></div></div>
    <button class="btn primary" id="copyKept" data-do="copyKept" hidden></button>`;
  drawGrid();
  watchStuck();
  scrollTo(0, keep?.y ?? 0);
  if (s.cover) frameCover($('.hero'), s);
}

// Retour et titre, dans la barre d'outils une fois collée en haut : la barre du haut est partie avec le défilement.
const crumb = title => `<a class="crumb" href="#/" title="${tr('Retour aux collections')}"><span aria-hidden="true">←</span><b>${esc(title)}</b></a>`;
let stuckObserver;
function watchStuck() {
  stuckObserver?.disconnect();
  const tools = $('.tools'), mark = Object.assign(document.createElement('div'), { className: 'stuckMark' });
  tools.before(mark);
  stuckObserver = new IntersectionObserver(([e]) => {
    tools.classList.toggle('stuck', !e.isIntersecting && e.boundingClientRect.top < 0);
    placeToast();
  });
  stuckObserver.observe(mark);
  glass(); // la page est aussi redessinée sans passer par route() (dossier modifié, titre changé)
  slide();
}

// Recadrage de la couverture : on fait glisser la photo dans le bandeau (ou flèches, quand on y arrive avec Tab).
// La position est enregistrée avec la couverture, et reprise sur la carte de l'accueil.
function frameCover(hero, s) {
  const img = $('img', hero);
  let pos = (s.cover_pos ?? DEFAULT_FRAMING(s)).slice(), saved = pos.join(), drag = null, saving;
  // ce qui dépasse du bandeau, en pixels, dans chaque sens (calculé sur les proportions, sans attendre le chargement)
  const overflow = () => {
    const r = hero.getBoundingClientRect(), ratio = s.cover_ratio || 1.5;
    return r.width / r.height > ratio ? [0, r.width / ratio - r.height] : [r.height * ratio - r.width, 0];
  };
  const move = (x, y) => {
    pos = [x, y].map(v => Math.round(Math.min(100, Math.max(0, v)) * 10) / 10);
    img.style.objectPosition = hero.style.backgroundPosition = `${pos[0]}% ${pos[1]}%`;
  };
  const save = () => {
    if (pos.join() === saved) return; // rien n'a bougé : on n'épingle pas la couverture pour rien
    saved = pos.join();
    s.cover_pos = pos;
    // la couverture part avec le cadrage : il reste attaché à cette photo, même si d'autres exports arrivent
    call('set_shoot', { rel: s.rel, title: null, category: null, cover: s.cover, pos }).catch(() => {});
  };
  // la souris ne donne pas le focus au bandeau : sinon les flèches recadreraient ensuite au lieu de faire défiler la page
  hero.addEventListener('mousedown', e => e.target.closest('button') || e.preventDefault());
  hero.addEventListener('pointerdown', e => {
    // shortcut: recadrage à la souris seulement ; au doigt, le bandeau laisse défiler la page
    if (e.button || e.pointerType !== 'mouse' || e.target.closest('button')) return;
    drag = { x: e.clientX, y: e.clientY, from: pos, moved: false };
    hero.setPointerCapture(e.pointerId);
  });
  hero.addEventListener('pointermove', e => {
    if (!drag) return;
    const [ox, oy] = overflow(), dx = e.clientX - drag.x, dy = e.clientY - drag.y;
    if (!drag.moved && Math.hypot(dx, dy) < 4) return; // un simple clic ne recadre pas
    drag.moved = true;
    hero.classList.add('framing');
    // tirer la photo vers le bas montre ce qui est plus haut : la position diminue
    move(drag.from[0] - (ox ? (dx / ox) * 100 : 0), drag.from[1] - (oy ? (dy / oy) * 100 : 0));
  });
  const drop = () => {
    if (drag?.moved) save();
    drag = null;
    hero.classList.remove('framing');
  };
  hero.addEventListener('pointerup', drop);
  hero.addEventListener('pointercancel', drop);
  hero.addEventListener('keydown', e => {
    const step = { ArrowUp: [0, -2], ArrowDown: [0, 2], ArrowLeft: [-2, 0], ArrowRight: [2, 0] }[e.key];
    if (!step || e.target !== hero || e.altKey || e.ctrlKey || e.metaKey) return;
    const [ox, oy] = overflow();
    if (!(step[0] ? ox : oy)) return; // rien ne dépasse dans ce sens : la touche garde son rôle habituel
    e.preventDefault();
    move(pos[0] + step[0], pos[1] + step[1]);
    clearTimeout(saving);
    saving = setTimeout(save, 500); // une seule écriture quand les flèches s'arrêtent
  });
}

async function showFavs(keep) {
  const mine = ++turn;
  let favs;
  try {
    favs = await call('get_favorites');
  } catch {
    if (mine === turn) location.hash = '#/'; // disque débranché : l'accueil le nomme et propose « Réessayer »
    return;
  }
  if (mine !== turn) return;
  if (keep) Object.assign(keep, { list: S.list, y: scrollY });
  else leave();
  S.shoot = null;
  S.favs = favs;
  Object.assign(S, { filter: 'all', minStars: 0, dev: false });
  document.body.dataset.view = 'favs';
  document.title = `${tr('Favoris')} · Passevue`;
  if (!keep) S.find = '';
  searchFor(FIND_NUMBERS[0], S.find, FIND_NUMBERS[1]);
  // un bouton par shooting, dans l'ordre reçu (du plus récent au plus ancien) ; « / » devant son chemin : celui du dossier choisi
  // lui-même est vide, comme « Toutes »
  const shoots = new Map(S.favs.map(p => [p.shoot_rel, shootOf(p)]));
  if (!keep || !shoots.has(S.favShoot.slice(1))) S.favShoot = '';
  const pick = (rel, name) => `<button data-favshoot="${esc(rel)}">${esc(name)}<span class="n"></span></button>`; // le nombre : voir paintCounts
  view.innerHTML = `
    <header class="page"><h1>${tr('Favoris')}</h1><p id="favCount"></p></header>
    ${shoots.size > 1 ? `<nav class="cats favShoots" aria-label="Collections">${pick('', tr('Toutes'))}${[...shoots].map(([rel, name]) => pick(`/${rel}`, name)).join('')}</nav>` : ''}
    <div class="tools glass">${crumb(tr('Favoris'))}${sortTool()}${sizeTool()}${more()}</div>
    <div class="gridWrap"><div class="grid" id="grid" aria-label="Photos" aria-multiselectable="true"></div></div>`;
  drawGrid();
  watchStuck();
  scrollTo(0, keep?.y ?? 0);
}

// le même cœur pour la marque, le bouton au survol et le plein écran
const HEART_PATH = '<path d="M12 20.8C9 18.4 2.8 14 2.8 8.9c0-3 2.2-5.1 4.9-5.1 1.8 0 3.4 1 4.3 2.5.9-1.5 2.5-2.5 4.3-2.5 2.7 0 4.9 2.1 4.9 5.1 0 5.1-6.2 9.5-9.2 11.9z"/>';
const HEART = `<svg class="heart" viewBox="0 0 24 24">${HEART_PATH}</svg>`;
// cadre d'une photo gardée (il suit l'arrondi), barre d'une photo rejetée (étirée à la taille de la vignette)
const KEPT = '<i class="pencil"></i>';
const REJECTED = '<svg class="slash" viewBox="0 0 100 100" preserveAspectRatio="none"><path d="M9 9 91 91"/></svg>';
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
const marks = p => (p.flag === 1 ? KEPT : p.flag === 2 ? REJECTED : '') + (p.fav ? HEART : '') +
  `<span class="corner">${hasExport(p) ? exportedTag() : ''}${lightroom(p)}</span>`;
// Ce qu'un lecteur d'écran dit d'une photo : « DSC00949, gardée, favori ». `rank` : sa place, quand elle est ouverte.
const describe = (p, rank) => [S.shoot ? p.name : `${shootOf(p)}, ${p.name}`, rank, tr(['à trier', 'gardée', 'rejetée'][p.flag]), p.fav && tr('favori'),
  (p.blank || p.unreadable === p.src) && tr('aperçu illisible'), p.burst && tr`rafale, photo ${p.burst.i} sur ${p.burst.n}`, hasExport(p) && tr('exporté'), lrText(p)].filter(Boolean).join(', ');
const tileClass = p => `tile${p.flag === 2 ? ' rej' : ''}${S.sel.has(p.key) ? ' sel' : ''}${p.burst ? ' burst' : ''}`;

// Le nombre de photos de l'onglet derrière chaque filtre : l'avancement du tri sans cliquer.
// Rien tant que rien n'est trié ; sinon le même nombre de chiffres dans chaque onglet, pour que la barre ne bouge pas de l'un à
// l'autre. Recompté à chaque marquage (voir mark).
// Page Favoris : leur nombre, en tout et par collection ; une collection qui n'en a plus s'en va.
function paintCounts() {
  const total = $('#favCount');
  if (total) {
    const favs = S.favs.filter(p => p.fav);
    total.textContent = favs.length ? tr`${count(favs.length, 'photo')}, toutes collections confondues` : '';
    for (const b of view.querySelectorAll('[data-favshoot]:not([data-favshoot=""])')) {
      const n = favs.filter(p => `/${p.shoot_rel}` === b.dataset.favshoot).length;
      $('.n', b).textContent = nb(n);
      b.hidden = !n && b.dataset.favshoot !== S.favShoot;
    }
    return;
  }
  if (!S.shoot) return;
  paintLightroom(); // la première étoile montre son filtre
  for (const b of view.querySelectorAll('[data-filter]')) {
    const k = b.dataset.filter, n = $('.n', b);
    const counts = k === 'all' ? [] : lists().map(all => all.filter(FILTERS[k][1]).length);
    const told = k === 'todo' ? lists().some((all, i) => counts[i] < all.length) : counts.some(Boolean);
    n.textContent = told && S.tab !== 'videos' ? nb(S.shoot[S.tab].filter(FILTERS[k][1]).length) : '';
    n.dataset.wide = told ? nb(Math.max(...counts)) : '';
  }
}

// La barre d'une collection garde sa taille d'un onglet à l'autre : ce qui ne sert pas à l'onglet affiché s'y éteint (inert) au lieu
// de partir, et un nombre y a la place du plus long (data-wide).
const lists = () => [S.shoot.exports, S.shoot.raws].filter(all => all.length);
const lightroomed = () => lists().some(all => all.some(rated));
function paintLightroom() {
  const lr = $('#lrFilter');
  if (!lr) return;
  lr.hidden = localStorage.lrFilter === '' || !lightroomed();
  lr.inert = S.tab === 'videos' || !S.shoot[S.tab].some(rated);
}

// Onglet Vidéos : une simple liste ; un clic ouvre la vidéo dans le lecteur de Windows.
const megabytes = n => (n >= 1e9 ? tr`${nb(n / 1e9, { maximumFractionDigits: 1 })} Go` : tr`${nb(Math.max(1, Math.round(n / 1e6)))} Mo`);
function drawVideos() {
  S.list = [];
  $('#grid').role = null; // une simple liste de boutons
  $('.tools').classList.add('videosTab');
  for (const el of $('.tools').querySelectorAll('.filters, .lrFilter, .expFilter, .sort, .size')) el.inert = true;
  $('#copyKept').hidden = true;
  paintCounts();
  for (const b of view.querySelectorAll('[data-tab]')) b.setAttribute('aria-pressed', b.dataset.tab === S.tab);
  $('#grid').innerHTML = `<ul class="videos">${S.shoot.videos.map(v => `
    <li><button data-video="${esc(v.rel)}" title="${tr('Ouvrir dans le lecteur vidéo')}">
      <b>${esc(v.name)}</b><span>${esc(megabytes(v.size))}</span><small>${esc(v.rel.slice(S.shoot.rel && S.shoot.rel.length + 1, -v.name.length - 1))}</small>
    </button></li>`).join('')}</ul>`;
}

// « Trier par » : un choix retenu pour les collections, un autre pour les favoris, d'abord rangés par collection comme Rust les donne.
const SORTS = { shoot: 'Collection', new: 'Les plus récentes d’abord', old: 'Les plus anciennes d’abord', stars: 'Nombre d’étoiles' };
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
  },
}));

const rated = p => p.stars || p.developed;
function drawGrid() {
  if (S.shoot && S.tab === 'videos') return drawVideos();
  $('.tools')?.classList.remove('videosTab');
  for (const el of view.querySelectorAll('.tools [inert]')) el.inert = false;
  const grid = $('#grid');
  const all = S.shoot ? S.shoot[S.tab] : S.favs;
  if (!S.shoot && !all.some(p => p.fav && `/${p.shoot_rel}` === S.favShoot)) S.favShoot = ''; // plus aucun favori dans celle-là
  // filtres Lightroom : proposés quand la collection a des photos notées ou développées ; « Plus » les replie
  const lr = $('#lrFilter');
  if (lr) {
    paintLightroom();
    if (lr.hidden || lr.inert) Object.assign(S, { minStars: 0, dev: false });
    for (const b of lr.querySelectorAll('[data-stars]')) {
      b.classList.toggle('on', +b.dataset.stars <= S.minStars); // allumées jusqu'à l'étoile choisie
      b.setAttribute('aria-pressed', +b.dataset.stars === S.minStars); // seule l'étoile choisie est « enfoncée » : c'est elle qu'un reclic relâche
    }
    $('[data-dev]', lr).setAttribute('aria-pressed', S.dev);
  }
  // RAW exportés ou non : proposé quand la collection a des deux
  const ex = $('#expFilter');
  if (ex) {
    ex.hidden = localStorage.expFilter === '' || !mixed();
    ex.inert = S.tab !== 'raws';
    if (ex.hidden || ex.inert) S.exp = '';
    for (const b of ex.querySelectorAll('[data-exp]')) b.setAttribute('aria-pressed', b.dataset.exp === S.exp);
  }
  S.size = sizeFor();
  if ($('#size')) $('#size').value = S.size;
  paintSize();
  // numéros tapés ou collés (« 9349 9351 », « A7V09349, A7V09351 » de « Copier les noms », « A7V09349.ARW ») : ces photos seulement
  // le tiret ne sépare pas : des noms en contiennent
  const wanted = fold(S.find).split(/[\s,;/#]+/).map(t => t.replace(/\.([a-z]\w{1,3})?$/, '')).filter(t => t.length >= 2);
  const before = S.list, held = focusedTile();
  // page Favoris : un favori retiré disparaît au dessin suivant (fermeture du plein écran, autre shooting choisi)
  S.list = sortPhotos(all.filter(p => (S.shoot || (p.fav && (!S.favShoot || `/${p.shoot_rel}` === S.favShoot))) &&
    FILTERS[S.filter][1](p) && p.stars >= S.minStars && (!S.dev || p.developed) &&
    (!S.exp || exported(p) === (S.exp === 'yes')) && (!wanted.length || wanted.some(t => fold(p.name).includes(t)))));
  $('.sort').title = tr`Trier par : ${tr(SORTS[sortBy()])}`;
  // une photo sortie de la liste quitte la sélection : un geste ne touche que ce qui se voit coché
  if (S.sel.size) {
    const here = new Set(S.list.map(p => p.key));
    for (const key of S.sel) if (!here.has(key)) S.sel.delete(key);
    drawSel();
  }
  for (const b of view.querySelectorAll('[data-tab]')) b.setAttribute('aria-pressed', b.dataset.tab === S.tab);
  for (const b of view.querySelectorAll('[data-filter]')) b.setAttribute('aria-pressed', b.dataset.filter === S.filter);
  for (const b of view.querySelectorAll('[data-favshoot]')) b.setAttribute('aria-pressed', b.dataset.favshoot === S.favShoot);
  paintCounts();
  const kept = $('#copyKept');
  if (kept) {
    kept.hidden = S.filter !== 'kept' || !S.list.length;
    kept.disabled = copying;
    kept.textContent = S.list.length > 1 ? tr`Copier ces ${nb(S.list.length)} photos…` : tr('Copier cette photo…');
  }
  // la première vue affichée de chaque rafale porte le nombre de vues ; le trait s'arrête sous la dernière
  const same = (p, q) => q?.burst?.id === p.burst.id;
  const starts = S.list.map((p, i) => p.burst && !same(p, S.list[i - 1])), ends = S.list.map((p, i) => p.burst && !same(p, S.list[i + 1]));
  // Une liste d'options : le lecteur d'écran dit la photo, sa place et si elle est cochée, et laisse passer les touches du tri.
  // Un seul arrêt Tab, la dernière photo encadrée (voir focusin) ; coche et cœur sont pour la souris : F et le menu font ces gestes.
  grid.role = S.list.length ? 'listbox' : null;
  grid.innerHTML = S.list.map((p, i) => `
    <figure class="${tileClass(p)}${starts[i] ? ' burstStart' : ''}${ends[i] ? ' burstEnd' : ''}" data-i="${i}" tabindex="${i ? -1 : 0}" role="option" aria-selected="${S.sel.has(p.key)}" aria-label="${esc(describe(p))}">
      ${starts[i] ? `<span class="burstN" aria-hidden="true" title="${tr`Rafale de ${p.burst.n} photos`}">${p.burst.n}</span>` : ''}
      <img loading="lazy" decoding="async" src="${esc(url('t', p.src, p.version))}" alt="" draggable="false">
      <button class="check" tabindex="-1" aria-label="${tr`Sélectionner ${esc(p.name)}`}" aria-pressed="${S.sel.has(p.key)}"></button>
      <button class="favBtn" tabindex="-1" aria-label="${tr('Favori')}" title="${tr('Favori (F)')}" aria-pressed="${p.fav}"><svg viewBox="0 0 24 24" aria-hidden="true">${HEART_PATH}</svg></button>
      <figcaption>${esc(S.shoot ? p.name : `${shootOf(p)}, ${p.name}`)}</figcaption>
      <span class="marks" aria-hidden="true">${marks(p)}</span>
    </figure>`).join('') ||
    `<p class="empty">${wanted.length ? tr('Aucune photo ne porte ces numéros ici.') : S.minStars || S.dev || S.exp ? tr('Aucune photo ne passe ces filtres.') : S.shoot ? tr(FILTERS[S.filter][2]) : `${tr('Vos favoris apparaîtront ici. Dans une collection, survolez une photo, puis cliquez sur le cœur ou appuyez sur F.')}</p>
    <p class="noFavs"><a class="btn primary" href="#/">${tr('Voir les collections')}</a>`}</p>`;
  layout();
  if (S.list.length !== before.length) say(S.list.length ? count(S.list.length, 'photo') : $('.empty', grid).textContent);
  if (held) refocus(grid.children[place(before, +held.dataset.i)]);
}

// Dans la liste affichée (`list`), la place de la photo `at` de la liste d'avant ; partie, celle qui la suivait, sinon la dernière.
function place(before, at, list = S.list) {
  const here = new Map(list.map((p, i) => [p.key, i]));
  const next = before.slice(at).find(p => here.has(p.key));
  return next ? here.get(next.key) : list.length - 1;
}

// Rangées justifiées : on remplit une rangée jusqu'à ce que sa hauteur passe sous la hauteur voulue.
// Les proportions de chaque photo sont respectées, sans recadrage.
function layout() {
  if (document.body.dataset.view === 'import') return layoutImport();
  const grid = $('#grid');
  // de quoi garder la barre collée en haut quand un filtre ne laisse que quelques photos : sinon la page remonte, et la barre redescend
  if (grid && S.shoot) grid.parentElement.style.minHeight = `calc(100vh - ${$('.tools').offsetHeight + 12}px)`;
  if (grid && S.list.length) justify(grid, S.list);
}
function justify(grid, photos) {
  const width = grid.clientWidth, gap = 6;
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
  $('#selbar').hidden = !S.sel.size;
  paintSelStars();
  const was = $('#selCount').textContent, now = tr`${count(S.sel.size, 'photo')} sélectionnée${S.sel.size > 1 ? 's' : ''}`;
  if (was && was !== now) say(now);
  $('#selCount').textContent = now;
  $('#grid')?.classList.toggle('selecting', S.sel.size > 0);
}

function select(i, on) {
  const p = S.list[i], tile = $('#grid').children[i];
  on ? S.sel.add(p.key) : S.sel.delete(p.key);
  tile.classList.toggle('sel', on);
  tile.ariaSelected = on;
  $('.check', tile).setAttribute('aria-pressed', on);
}

function toggleSel(i, range) {
  const on = !S.sel.has(S.list[i].key);
  const last = range ? S.list.findIndex(p => p.key === S.last) : -1; // plus dans la liste : un clic simple
  const from = last < 0 ? i : Math.min(i, last), to = Math.max(i, last);
  for (let j = from; j <= to; j++) select(j, on);
  S.last = S.list[i].key;
  drawSel();
}

function clearSel() {
  if ($('#grid')) S.list.forEach((p, i) => S.sel.has(p.key) && select(i, false));
  S.sel.clear();
  S.last = null;
  drawSel();
}

/** `choices` : [valeur, texte, explication]. `last` : le choix proposé d'office, qu'`Entrée` valide. */
function ask(choices, last) {
  const dlg = $('#askDlg');
  const first = choices.some(([value]) => value === last) ? last : choices[0]?.[0];
  $('#askChoices').innerHTML = choices.map(([value, label, about]) =>
    `<button class="btn${value === first ? ' primary' : ''}" value="${value}">${esc(label)}${about ? `<small>${esc(about)}</small>` : ''}</button>`).join('');
  dlg.returnValue = '';
  dlg.showModal();
  $('#askChoices .primary')?.focus();
  return new Promise(done => dlg.addEventListener('close', () => done(dlg.returnValue), { once: true }));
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

async function copyPhotos(picked) {
  const kind = await ask(copyChoices(picked), localStorage.copyKind);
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

// Avancement d'un travail demandé (copie, planche-contact), dans la pastille : `toast` reste aux réponses et aux erreurs.
let work = '';
function showWork(text) {
  work = text;
  $('#pill').hidden = !text;
  $('#pill').textContent = text;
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
  S.shots = shots;
  switched = performance.now();
  lb.hidden = false;
  view.inert = $('.bar').inert = $('#selbar').inert = true;
  lb.focus();
  Object.assign(Z, { z: 1, x: 0, y: 0 }); // une photo ouverte depuis la grille se montre entière
  showLb();
}

// Entrée, des photos cochées : elles seules, en grand. Une flèche passe de l'une à l'autre, sans tout ce qui les sépare dans la grille.
const onlySel = () => S.shots !== S.list;
const openSel = () => openLb(0, S.list.filter(p => S.sel.has(p.key)));
const openSelItem = () => ({ text: 'Ouvrir seulement ces photos', hint: 'Entrée', run: openSel, disabled: S.sel.size < 2 });

function closeLb() {
  if (lb.hidden) return;
  stopShow();
  clearTimeout(settle);
  const p = S.shots[S.lb];
  switched = performance.now();
  lb.hidden = true;
  view.inert = $('.bar').inert = $('#selbar').inert = false;
  S.lb = -1;
  S.shots = [];
  lbImg.removeAttribute('src');
  lbImg.ariaLabel = null;
  // les voisines et l'original, décodés en pleine définition (plus de 100 Mo chacun), ne restent pas en mémoire
  S.pre = [];
  S.original = null;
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

// l'image affichée : sa miniature, déjà là, en attendant l'image nette
function loadShown(p) {
  lbImg.src = url('t', shown(p), p.version);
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
    lbImg.src = src;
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
lbImg.onload = () => (lbImg.style.visibility = '');

// Flèche maintenue : les pas s'enchaînent en miniatures, et seule la photo où l'on s'arrête est chargée en grand
// (après 150 ms de calme), au lieu d'empiler des décodages de 30 mégapixels pour des photos déjà dépassées.
const SETTLE = 150;
let lastStep = 0, settle;

function showLb() {
  const p = S.shots[S.lb];
  if (S.help === 2) S.help = 0; // une photo triée, puis une autre : le geste est appris
  S.original = null;
  S.wide = 0;
  S.alt = false; // chaque photo s'ouvre sur elle-même ; R montre l'autre version
  applyZoom();
  lbImg.src = url('t', p.src, p.version); // la miniature, tout de suite
  clearTimeout(settle);
  const now = performance.now(), hurried = now - lastStep < SETTLE;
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
function shotText(x, p) {
  if (x === undefined) return '…';
  const time = (x?.date || p.date)?.slice(11, 19);
  const parts = x ? [x.exposure && speed(x.exposure), x.aperture && `f/${num(x.aperture)}`, x.iso && `ISO ${x.iso}`,
    x.focal && `${num(x.focal)} mm`, time, x.lens] : [time];
  return parts.filter(Boolean).join(' · ') || tr('Aucun réglage de prise de vue dans ce fichier');
}
function paintInfo(p) {
  const el = $('#lbName .info');
  if (!el) return;
  const file = p.files.raw || p.src;
  el.textContent = shotText(INFO.get(file), p);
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
  $('#lbName').innerHTML = `<span class="who">${where}<span>${esc(p.name)}</span>${alt}</span> <span class="state"><span>${rank}</span>${burst} ${state}${lightroom({ ...p, stars: 0 })}</span>${S.info ? '<small class="info"></small>' : ''}`;
  if (S.info) paintInfo(p);
  // le même texte nomme l'image et s'annonce quand il change : autre photo, autre marque
  const said = describe(p, rank);
  if (lbImg.ariaLabel !== said) say((lbImg.ariaLabel = said));
  const lbAlt = $('#lbAlt');
  lbAlt.hidden = !altOf(p);
  lbAlt.firstChild.textContent = `${tr(raw ? 'Voir l’export' : 'Voir le RAW')} `;
  lbAlt.setAttribute('aria-pressed', !!S.alt);
  $('#lbFav').setAttribute('aria-pressed', p.fav);
  $('#lbKeep').setAttribute('aria-pressed', p.flag === 1);
  $('#lbRej').setAttribute('aria-pressed', p.flag === 2);
  paintStars($('#lbStars'), p.stars);
  $('#lbStars').title = p.files.raw ? '' : tr('Cette photo n’a pas de RAW : ses étoiles restent dans Passevue.');
  for (const b of lb.querySelectorAll('[data-step]')) b.disabled = !S.shots[S.lb + +b.dataset.step];
  const arrow = `<svg class="ic" role="img" aria-label="${tr('flèche droite')}"><use href="#i-next"/></svg>`;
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

// Avancer après la dernière photo : où en est le tri de l'onglet. Une seule fois si la touche est tenue.
function theEnd() {
  const all = onlySel() ? S.shots : S.shoot?.[S.tab] ?? S.favs, n = k => all.filter(FILTERS[k][1]).length, kept = n('kept');
  const text = tr`Dernière photo : ${nb(kept)} gardée${kept > 1 ? 's' : ''}, ${nb(n('todo'))} à trier.`;
  if ($('#toast').hidden || $('#toast').textContent !== text) toast(text);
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
    lbImg.src = im.src;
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
for (const bar of [lb, $('#selbar')]) bar.addEventListener('mousedown', e => e.target.closest('button') && e.preventDefault());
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
  if (i >= S.shots.length) return;
  Object.assign(Z, { z: 1, x: 0, y: 0 });
  S.lb = i;
  showLb();
}

// G : garder la vue affichée, rejeter les autres vues affichées et encore non triées de sa rafale, passer à la suivante.
// Les vues déjà gardées, rejetées ou en favori ne sont pas touchées. Exception : dans « Gardées », la seconde passe, où G
// départage les vues gardées ; les favoris y restent à l'abri.
function keepBestOfBurst() {
  const p = S.shots[S.lb];
  const others = p.burst ? S.shots.filter(o => group(o) === group(p) && o !== p && (!o.flag || S.filter === 'kept') && !o.fav) : [];
  act([{ key: p.key, flag: 1 }, ...others.map(o => ({ key: o.key, flag: 2 }))], changed => {
    const n = changed.filter(m => m.key !== p.key).length, s = n > 1 ? 's' : '';
    return tr`${p.name} gardée, ${n} autre${s} photo${s} de la rafale rejetée${s}.`;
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
  saves++;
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
    if (undo.stars !== null && photos[i]?.files.raw) restarred.add(photos[i].shoot_rel);
    if (Object.values(undo).some(v => v !== null)) back.push({ key: marks[i].key, id: ids[i], ...undo, left: now });
  });
  const failed = done?.filter(r => r?.trouble) ?? [];
  if (failed.length) notice(tr`Étoiles non enregistrées pour ${count(failed.length, 'photo')}. ${fromRust(failed[0].trouble)}`);

  if (back.length && !undoing) gestures.push({ marks: back, name: page.get(back[0].key)?.name });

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
  if (marks.length > 1 && back.length && !saving) toast([said(back), tip].filter(Boolean).join(' '), tip ? 0 : 10000, ['Annuler', undo]);
  else if (tip) toast(tip, 0, ['Comment faire', () => $('#lrDlg').showModal()]);
}

// Lightroom ne relit pas les étoiles d'une photo qu'il a déjà affichée, et remet les siennes s'il la retouche (essayé avec la 10.1).
// Classic ne les relit que sur demande (d'après Adobe, pas essayé). Si un seul des deux est ouvert, seule sa marche est montrée.
// La marche à suivre se montre à la toute première photo notée. Ensuite, si Lightroom est ouvert, un rappel aux premières étoiles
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
    $('#lrDlg').showModal();
    return '';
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
  const [gesture] = gestures.splice(at, 1), { marks, name } = gesture;
  const { done, back } = await save(marks, true);
  // rien d'enregistré, ou pas tout : ce qui manque est à refaire, `call` ou `save` a dit pourquoi
  const again = done ? marks.filter((_, i) => done[i]?.trouble) : marks;
  if (again.length) return gestures.splice(at, 0, { marks: again, name: inPage().find(p => p.key === again[0].key)?.name ?? name });

  // montrer ce qui a changé : l'accueil recompte, un favori retiré revient, la photo ouverte redevient celle du geste
  const inTab = () => new Set((S.shoot ? S.shoot[S.tab] : S.favs || []).map(p => p.key));
  if (!S.shoot && !marks.every(m => inTab().has(m.key))) await reshow();
  const here = inTab(), places = marks.map(m => (lb.hidden ? S.list : S.shots).findIndex(p => p.key === m.key));
  if (!lb.hidden) {
    const i = places.find(i => i >= 0) ?? S.lb;
    if (!places.includes(S.lb)) step(i - S.lb);
  } else if (marks.some((m, i) => places[i] < 0 && here.has(m.key))) drawGrid();

  if (!done.every(Boolean)) return; // des photos ne sont plus à leur place : `save` l'a dit
  const left = marks.length - back.length, s = left > 1 ? 's' : '';
  toast([back.length && tr`Annulé : ${marks.length > 1 ? count(back.length, 'photo') : name}.`,
    left && tr`${count(left, 'photo')} changée${s} depuis, ailleurs : laissée${s} telle${s} quelle${s}.`].filter(Boolean).join(' '));
}

// Dans la grille, F, P, X, U et les boutons de la barre visent la sélection ; sans sélection, la dernière vignette désignée :
// par la souris (bougée, ou molette), ou par le clavier et le retour d'une photo ouverte (le focus, encadré). Les flèches partent
// de cette même vignette.
let byMouse = true, mouseAt = '';
addEventListener('mousemove', e => {
  const at = `${e.screenX} ${e.screenY}`; // le navigateur en envoie aussi quand c'est la page qui bouge sous la souris
  if (at !== mouseAt) byMouse = true;
  mouseAt = at;
});
view.addEventListener('wheel', () => (byMouse = true), { passive: true });
view.addEventListener('focusin', e => {
  byMouse = false;
  const tile = e.target.closest('.tile');
  if (!tile) return;
  for (const t of view.querySelectorAll('.tile[tabindex="0"]')) t.tabIndex = -1;
  tile.tabIndex = 0;
});
const focusedTile = () => document.activeElement?.closest('#view .tile');
// Le bas de la barre d'outils collée en haut, qui a une ou deux lignes.
const toolsEnd = () => $('.tools', view).offsetHeight + 24;
/** Encadre une vignette, et la montre entière : ni sous la barre d'outils, ni sous celle de la sélection. */
function frame(tile) {
  const low = $('#selbar:not([hidden])') || $('#impbar:not([hidden])') || $('#copyKept:not([hidden])');
  tile.style.scrollMargin = `${toolsEnd()}px 0 ${low ? low.offsetHeight + 34 : 24}px`;
  tile.scrollIntoView({ block: 'nearest' });
  tile.focus({ preventScroll: true });
}
function aimed() {
  const under = $('.tile:hover', view), focused = focusedTile(), r = focused?.getBoundingClientRect();
  const seen = r && r.bottom > toolsEnd() && r.top < innerHeight ? focused : null; // sortie de l'écran, elle n'est plus visée
  return byMouse ? under || seen : seen || under;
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
  const tiles = [...view.querySelectorAll('.tile')], box = t => t.getBoundingClientRect(), mid = r => r.left + r.width / 2, top = toolsEnd();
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

function markGrid(what) {
  const photos = gridTargets();
  if (!photos.length) return false;
  if (what === 'f') mark({ fav: !photos.every(p => p.fav) }, photos);
  else flagAs({ p: 1, x: 2, u: 0 }[what], photos);
  return true;
}

/** Les étoiles de la touche, sur les photos visées dans la grille. */
function rateGrid(n) {
  const photos = gridTargets();
  if (photos.length) rate(n, photos);
  return photos.length > 0;
}

// La scène est la place laissée libre entre les capsules ; zoomée, la photo en déborde et passe sous le verre.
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
  lbImg.style.transform = `translate(${Z.x}px, ${Z.y}px) scale(${Z.z})`;
  lb.classList.toggle('zoomed', Z.z > 1);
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
let editing = null;
function openEdit(field, s = S.shoot) {
  const dlg = $('#editDlg');
  editing = s;
  dlg.querySelector('[name=title]').value = shownTitle(s);
  dlg.querySelector('[name=category]').value = cap(s.category);
  $('#catList').innerHTML = [...new Set((S.home?.shoots || []).map(x => cap(x.category)).filter(Boolean))]
    .map(c => `<option value="${esc(c)}">`).join('');
  dlg.returnValue = '';
  dlg.showModal();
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
  await call('set_shoot', { rel: s.rel, title: changed('title', shownTitle(s)), category: changed('category', cap(s.category)), cover: null, pos: null });
  reshow();
});

// ---------- dossier photo modifié pendant que Passevue est ouverte (export Lightroom)

// Empreinte d'un shooting : tous ses fichiers (noms, poids, dates), calculée par Rust.
const sigOf = s => s.sig;
let seen = null; // empreintes de tous les shootings à la dernière lecture de l'accueil
const remember = shoots => (seen = new Map(shoots.map(s => [s.rel, sigOf(s)])));

// Relit la page en cours et la réaffiche à l'identique : onglet, filtres, défilement, sélection, photo ouverte.
async function reshow() {
  const kind = document.body.dataset.view, keep = {}, held = focusedTile()?.dataset.i;
  if (kind === 'shoot') await showShoot(S.shoot.rel, keep);
  else if (kind === 'favs') await showFavs(keep);
  else if (kind === 'home') {
    S.homeScroll = scrollY;
    await showHome();
    return refocus();
  }
  if (!keep.list) return; // une autre page a été demandée entre-temps
  if (lb.hidden) return refocus(held && $('#grid').children[place(keep.list, +held)]);
  // seules des photos cochées étaient montrées : elles seules encore, et pas un RAW renuméroté qui a pris le nom de l'une d'elles
  const was = S.shots, ids = new Map(was.map(p => [p.key, p.id]));
  S.shots = was === keep.list ? S.list : S.list.filter(p => ids.has(p.key) && (p.key !== p.src || ids.get(p.key) === p.id));
  if (!S.shots.length) return closeLb();
  S.lb = place(was, S.lb, S.shots);
  showLb();
}

// Au retour dans la fenêtre : si le dossier a changé, la page en cours est réaffichée à l'identique (voir reshow). Jamais pendant qu'une photo est ouverte, une sélection en cours ou une boîte ouverte.
let checking = false;
async function refreshIfChanged() {
  // une lecture en route (le dossier vient d'être choisi) : elle affichera d'elle-même ce qui est sur le disque
  const busy = () => reading || !lb.hidden || S.sel.size || $('dialog[open]') || document.body.dataset.view === 'import';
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
    remember(home.shoots);
    if (!changed) return;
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

view.addEventListener('click', async e => {
  const t = e.target;
  if (t.dataset.cat !== undefined) {
    S.cat = t.dataset.cat;
    for (const b of view.querySelectorAll('[data-cat]')) b.setAttribute('aria-pressed', b === t);
    return drawCovers();
  }
  const video = t.closest('[data-video]');
  if (video) return call('open_video', { rel: video.dataset.video }).catch(() => {});
  const fs = t.closest('[data-favshoot]');
  if (fs) {
    clearSel();
    S.favShoot = fs.dataset.favshoot;
    return drawGrid();
  }
  if (t.closest('[data-tab], [data-filter]')) {
    clearSel();
    const tabs = [...view.querySelectorAll('[data-tab]')].map(b => b.dataset.tab), from = tabs.indexOf(S.tab);
    S.tab = t.closest('[data-tab]')?.dataset.tab || S.tab;
    if (S.tab !== 'videos') localStorage.tab = S.tab;
    const way = Math.sign(tabs.indexOf(S.tab) - from);
    if (way) return pass($('#grid'), way, drawGrid);
    S.filter = t.closest('[data-filter]')?.dataset.filter || S.filter;
    return drawGrid();
  }
  if (t.dataset.exp) {
    clearSel();
    S.exp = S.exp === t.dataset.exp ? '' : t.dataset.exp;
    return drawGrid();
  }
  if (t.dataset.stars || t.dataset.dev !== undefined) {
    clearSel();
    // recliquer la même étoile enlève le filtre
    if (t.dataset.stars) S.minStars = S.minStars === +t.dataset.stars ? 0 : +t.dataset.stars;
    else S.dev = !S.dev;
    return drawGrid();
  }
  if (t.dataset.do === 'copyKept') return copyPhotos(S.list.slice());
  if (t.dataset.do === 'more') return moreMenu(e, toolsMenu());
  if (t.dataset.do === 'sort') return moreMenu(e, sortMenu());
  if (t.dataset.do === 'lightroom') return openLightroom(S.shoot);
  if (t.dataset.do === 'lightcraft') return openLightcraft(S.shoot);
  if (t.dataset.do === 'rename') return openEdit('title');
  if (t.dataset.do === 'root') return $('#folder').click();
  if (t.dataset.do === 'retry') return route();
  const tile = t.closest('.tile');
  if (!tile) return;
  const i = +tile.dataset.i;
  if (t.closest('.favBtn')) return mark({ fav: !S.list[i].fav }, [S.list[i]]);
  if (t.closest('.check') || S.sel.size) toggleSel(i, e.shiftKey);
  else openLb(i);
});

view.addEventListener('input', e => {
  if (e.target.id !== 'size') return;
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
    } else q.blur();
  } else if (e.key === 'Enter' && document.body.dataset.view === 'home') {
    const first = $('#covers .cover');
    if (first) {
      q.blur(); // dans le shooting, les lettres redeviennent des raccourcis de tri
      first.click(); // le premier shooting trouvé
    }
  } else if (e.key === 'Enter') {
    q.blur(); // les numéros restent, les touches reviennent au tri
  } else if (e.key.toLowerCase() === 'a' && e.ctrlKey && q.value.trim() && $('#grid') && S.list.length) {
    // des numéros sont là : Ctrl+A prend les photos trouvées, pas le texte (Ctrl+F le reprend)
    e.preventDefault();
    q.blur();
    selectAll();
  }
});
$('#q').addEventListener('input', e => {
  if (document.body.dataset.view === 'home') {
    S.q = e.target.value;
    if (S.home?.shoots.length && $('#covers')) drawCovers();
  } else if ($('#grid')) {
    S.find = e.target.value;
    clearSel();
    drawGrid();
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
  scrollTo(0, 0);
  S.home = null;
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
    // premier lancement sur ce PC : la copie dit que l'on a déjà trié (voir showHome)
    if (!now) for (const k of ['lrFilter', 'expFilter']) localStorage.removeItem(k);
    $('#setDlg').close();
    await reshow();
    toast(tr`Tri repris : ${marked(n)}.`);
  });
});

$('#selAll').onclick = selectAll;
$('#selNone').onclick = clearSel;
$('#selCopy').onclick = () => copyPhotos(S.list.filter(p => S.sel.has(p.key)));
$('#selMore').onclick = e => moreMenu(e, selMenu());
$('#toast').addEventListener('click', e => (e.currentTarget.hidden = true));
$('#selFav').onclick = () => markGrid('f');
$('#selKeep').onclick = () => markGrid('p');
$('#selRej').onclick = () => markGrid('x');
for (const [box, photos] of [['#selStars', gridTargets], ['#lbStars', () => [S.shots[S.lb]]]]) {
  $(box).innerHTML = starButtons();
  $(box).onclick = e => e.target.dataset.rate && rate(+e.target.dataset.rate, photos());
}

// état lisible sans deviner : cœur plein quand c'est un favori, « Garder » en jaune plein, « Rejeter » en clair
$('#lbFav').insertAdjacentHTML('afterbegin', `<svg class="ico" viewBox="0 0 24 24" aria-hidden="true">${HEART_PATH}</svg>`);
$('#lbFav').onclick = () => mark({ fav: !S.shots[S.lb].fav });
$('#lbKeep').onclick = () => flagAs(1);
$('#lbRej').onclick = () => flagAs(2);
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
    drawHero(S.shoot);
  }
  toast(tr`Couverture de « ${shootOf(p)} » mise à jour`);
}

// ---------- planche-contact : les photos affichées (ou la sélection), cinq par rangée avec leur numéro, sans recadrage.
// La boîte d'impression de Windows propose « Enregistrer au format PDF » : de quoi faire choisir quelqu'un loin de l'écran.
let printing = false;
async function contactSheet() {
  const photos = S.sel.size ? S.list.filter(p => S.sel.has(p.key)) : S.list;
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
  const say = () => showWork(tr`Planche-contact : préparation des images, ${nb(ready)} sur ${nb(imgs.length)}`);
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
  const i = +tile.dataset.i, p = S.list[i];
  const photos = S.sel.has(p.key) ? S.list.filter(q => S.sel.has(q.key)) : [p];
  const one = photos.length === 1, all = f => photos.every(f);
  const items = [
    ...(one ? [] : [{ note: tr`${count(photos.length, 'photo')} sélectionnées` }, openSelItem()]),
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
      { text: S.sel.has(p.key) ? 'Désélectionner' : 'Sélectionner', run: () => toggleSel(i) },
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
const HELP = { text: 'Aide et touches', key: '?', run: showHelp };

function selectAll() {
  S.list.forEach((_, i) => select(i, true));
  drawSel();
}

// La barre d'une collection ou des favoris. Un groupe de filtres se cache éteint : rien ne filtre sans se voir.
function toolsMenu() {
  const s = S.shoot, none = !S.list.length;
  const fold = (key, name) => ({
    text: tr`${tr(localStorage[key] === '' ? 'Montrer' : 'Cacher')} les filtres ${tr(name)}`,
    run: () => {
      localStorage[key] = localStorage[key] === '' ? '1' : '';
      clearSel();
      drawGrid();
    },
  });
  const photos = S.tab !== 'videos' || !s;
  const filters = s && photos && [lightroomed() && fold('lrFilter', 'd’étoiles'), mixed() && fold('expFilter', 'd’export')].filter(Boolean);
  return [
    ...(photos ? [
      { text: 'Planche-contact…', hint: 'Ctrl+P', run: contactSheet, disabled: none },
      { text: 'Chercher des numéros de photo', hint: 'Ctrl+F', run: () => $('#q').select() },
      { text: 'Tout sélectionner', hint: 'Ctrl+A', run: selectAll, disabled: none },
      '-'] : []),
    ...(filters?.length ? [...filters, '-'] : []),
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
      { text: 'Garder celle-ci, rejeter les autres', key: 'g', run: keepBestOfBurst },
      { text: 'Rafale suivante', hint: '↓', run: () => jumpGroup(1) },
      '-'] : []),
    { text: 'Enlever la marque', key: 'u', run: () => mark({ flag: 0 }), disabled: !p.flag },
    { text: Z.z > 1 ? 'Photo entière' : 'Agrandir', hint: 'Espace', run: spaceZoom },
    { text: tr`${tr(S.info ? 'Cacher' : 'Montrer')} les réglages de prise de vue`, key: 'i', run: toggleInfo },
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
    { text: 'Modifier…', run: () => openEdit(null, s) },
    { text: 'Montrer le dossier dans l’explorateur', run: () => call('reveal', { rel: s.rel }) },
  ], card);
}

view.addEventListener('contextmenu', e => {
  const tile = e.target.closest('#grid .tile'), card = e.target.closest('.cover');
  if (!tile && !card) return;
  // touche Menu ou Maj+F10 : pas de pointeur, le menu se pose sur l'élément
  const r = (tile || card).getBoundingClientRect();
  const at = e.clientX || e.clientY ? { x: e.clientX, y: e.clientY } : { x: r.left + 16, y: r.top + 16 };
  tile ? tileMenu(at, tile) : cardMenu(at, card);
});

lb.addEventListener('contextmenu', e => {
  if (show.on) return;
  // touche Menu : pas de pointeur, le menu sort du bouton
  openMenu(e.clientX || e.clientY ? { x: e.clientX, y: e.clientY } : $('#lbMore'), lbMenu(), lb);
});

// aussi au-dessus des capsules : zoomée, la photo passe dessous
lb.addEventListener('wheel', e => {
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
function spaceZoom() {
  const r = stage.getBoundingClientRect();
  toggleZoom(pointer ?? { clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 });
}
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
const digit = e => /^\d$/.exec(e.key)?.[0] ?? /^Digit(\d)$/.exec(e.code)?.[1];
addEventListener('keydown', e => {
  const key = e.key.toLowerCase();
  // Imprimer, recharger ou chercher dans la page n'ont pas de sens ici, même depuis un champ ou une boîte.
  if (/^f[35]$/.test(key) || (e.ctrlKey && !e.altKey && /^[pfrg]$/.test(key))) e.preventDefault();
  const typing = e.target.matches?.('input:not([type=range])');
  if ((typing && !(key === 'p' && e.ctrlKey)) || $('dialog[open]') || ctx.matches(':popover-open')) return;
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
  } else if ((!lb.hidden || $('#grid')) && !e.ctrlKey && !e.altKey && (key === 't' || digit(e))) {
    if (!(digit(e) <= 5)) return toast(KEYS);
    e.preventDefault();
    if (lb.hidden) return rateGrid(+digit(e));
    rate(+digit(e), [S.shots[S.lb]], !e.shiftKey);
    if (e.shiftKey) step(1);
  } else if (!lb.hidden) {
    const actions = {
      arrowright: () => step(1),
      arrowleft: () => step(-1),
      arrowdown: () => jumpGroup(1),
      arrowup: () => jumpGroup(-1),
      g: keepBestOfBurst,
      r: toggleAlt,
      i: toggleInfo,
      d: startShow,
      escape: closeLb,
      f: () => mark({ fav: !S.shots[S.lb].fav }),
      p: () => flagAs(1, undefined, !e.shiftKey),
      x: () => flagAs(2, undefined, !e.shiftKey),
      u: () => mark({ flag: 0 }),
      ' ': spaceZoom,
      z: spaceZoom, // comme dans les autres logiciels
    };
    if (!actions[key] || e.ctrlKey || e.altKey) return;
    if (key === ' ' && e.target.matches?.('button')) return; // bouton atteint avec Tab : Espace appuie dessus
    e.preventDefault();
    actions[key]();
    // Maj+F, P, X ou U : marquer puis passer à la suivante (comme Maj+P dans Lightroom)
    if (e.shiftKey && 'fpxu'.includes(key)) step(1);
  } else if (key === 'enter' && S.sel.size > 1 && $('#grid') && !e.target.closest?.('a, button:not(.tile *), input')) {
    e.preventDefault(); // la case qu'on vient de cocher a le focus : Entrée la décocherait
    openSel();
  } else if ((key === 'enter' || key === ' ') && e.target.classList?.contains('tile')) {
    e.preventDefault(); // Espace ne fait pas défiler la page
    openLb(+e.target.dataset.i);
  } else if (key === 'enter' && $('#grid') && S.list.length && !e.target.closest?.('a, button, input')) {
    // aucune photo encadrée : reprendre à la première non triée
    const i = S.list.findIndex(p => !p.flag);
    i < 0 ? toast(FILTERS.todo[2]) : openLb(i);
  } else if (/^arrow/.test(key) && $('.tile', view) && !e.ctrlKey && !e.altKey && !e.target.matches?.('.hero, input')) {
    e.preventDefault();
    moveTile(key);
  } else if (/^[fpxu]$/.test(key) && !e.ctrlKey && !e.altKey && $('#grid')) {
    if (markGrid(key)) e.preventDefault();
  } else if (key === 'escape' && S.sel.size) {
    clearSel();
  } else if (key === 'c' && e.ctrlKey && $('#grid')) {
    const photos = gridTargets();
    if (photos.length) e.preventDefault();
    clipPhotos(photos);
  } else if (key === 'a' && e.ctrlKey && $('#grid') && S.list.length) {
    e.preventDefault();
    selectAll();
  } else if (key === 'f' && e.ctrlKey && !e.altKey) {
    $('#q').select();
  } else if (key === 'f5' || (key === 'r' && e.ctrlKey)) {
    syncNotes();
    refreshIfChanged(); // relire le dossier, sans perdre l'onglet, les filtres ni de quoi annuler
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
    pill.textContent = tr`Préparation des miniatures : ${nb(done)} sur ${nb(total)}${timeLeft(done, total)}. Tri déjà possible.`;
  }
  // Passevue à côté de Lightroom, ses étoiles suivent sans y revenir ; au premier plan aussi : il écrit parfois après coup
  if (!document.hidden) syncNotes();
  setTimeout(pollProgress, done < total ? 700 : 3000);
}

setTheme(localStorage.theme || '');
// la fenêtre, cachée jusqu'ici, apparaît sur la couleur de la page (thème choisi compris) : pas d'éclair blanc
invoke('show_window', { rgb: getComputedStyle(document.body).backgroundColor.match(/\d+/g).map(Number) }).catch(() => {});
route().then(pollProgress);
