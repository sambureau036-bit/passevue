'use strict';
// Nouvelle collection : choisir des photos sur une carte, les copier dans un nouveau dossier du dossier photo (src/import.rs).
// Chargé avant app.js, dont il se sert : rien ici ne s'exécute avant l'ouverture de la page, sauf l'écoute du clavier.

const imp = {
  id: 0, path: '', name: '',        // lecture en cours d'affichage : numéro donné par Rust, carte ou dossier
  items: [], days: [],              // photos dans l'ordre affiché ; jours : { title, from, to }
  sel: new Set(), last: -1,         // cochées, par `impKey` : elles survivent à un départ de la page et à une relecture
  cards: [], visit: 0,              // cartes branchées ; numéro de visite, pour oublier une lecture finie trop tard
  left: {}, unread: [],             // ce que l'import ne sait pas copier, par sorte ; dossiers illisibles
  resume: null,                     // import coupé à reprendre dès que ses photos sont là (voir askResume)
};
const impKey = p => `${p.rel}|${p.size}|${p.mtime}`;
const impPicked = () => imp.items.filter(p => imp.sel.has(impKey(p)));
const onImport = visit => document.body.dataset.view === 'import' && imp.visit === visit;

async function showImport() {
  const mine = ++turn, home = await call('get_home');
  if (mine !== turn) return;
  leave();
  rooted(home.root);
  setHome(home);
  remember(home.shoots);
  if ($('#toast button')?.onclick === undo) $('#toast').hidden = true; // ce geste s'annule depuis sa page
  document.body.dataset.view = 'import';
  drawPanels();
  document.title = `${tr('Nouvelle collection')} · Passevue`;
  const visit = ++imp.visit;
  S.shoot = null;
  if (!home.root) {
    if (home.missing) {
      return welcome('Dossier de photos introuvable', tr`${home.missing} ne répond pas. Rebranchez le disque (ou réveillez le lecteur réseau), puis cliquez sur « Réessayer ».`, 'Choisir un autre dossier', true);
    }
    return welcome('Où ranger vos photos ?',
      'Choisissez ou créez le dossier qui réunira toutes vos collections. Chacune y aura son propre dossier.', 'Choisir le dossier de photos');
  }
  view.innerHTML = `<header class="head" id="impHead"><div class="who"><h1>${tr('Nouvelle collection')}</h1><p id="impSay" role="status"></p><p id="impLeft" role="status" hidden></p></div>
      <nav class="cats" id="impFrom" aria-label="${tr('Où sont les photos')}"></nav>
      <button class="btn line" data-imp="all" hidden></button></header>
    <main id="import" class="pane"><div class="gridWrap" id="impDays"></div></main>`;
  $('#impbar').hidden = false;
  $('#impbar').onclick = impClick;
  paintSize();
  paintImport();
  // la page cache déjà l'image cassée ; la case dit pourquoi elle est vide, et se coche comme les autres
  for (const el of [$('#impHead'), $('#import')]) el.addEventListener('click', impClick);
  $('#import').addEventListener('error', e => {
    const tile = e.target.closest('.tile');
    if (tile) $('figcaption', tile).textContent = tr`${imp.items[tile.dataset.n].name} · Aperçu illisible`;
  }, true);
  imp.cards = await invoke('import_cards').catch(() => []);
  if (!onImport(visit)) return;
  watchCards(visit);
  // la source de la dernière fois, sinon la première carte d'appareil photo
  const away = imp.resume?.card && !imp.cards.some(c => c.path === imp.path);
  await openSource(!away && imp.path || imp.cards.find(c => c.dcim)?.path || '');
}

// Cartes branchées ou retirées pendant que la page est ouverte.
function watchCards(visit) {
  setTimeout(async () => {
    if (!onImport(visit)) return;
    const cards = $('dialog[open]') ? imp.cards : await invoke('import_cards').catch(() => imp.cards);
    if (!onImport(visit)) return;
    const had = path => imp.cards.some(c => c.path === path), has = path => cards.some(c => c.path === path);
    const back = has(imp.path) && !had(imp.path), gone = had(imp.path) && !has(imp.path);
    const fresh = cards.find(c => c.dcim && !had(c.path));
    const changed = JSON.stringify(cards) !== JSON.stringify(imp.cards);
    imp.cards = cards;
    if (changed) drawSources();
    if (gone) toast('La carte n’est plus branchée. Vos photos cochées le restent : remettez-la pour continuer.', 9000);
    if (!imp.reading && (back || (fresh && (!imp.id || imp.resume)))) openSource(back ? imp.path : fresh.path);
    watchCards(visit);
  }, 2000);
}

function drawSources() {
  const cards = imp.cards.some(c => c.path === imp.path) || !imp.path ? imp.cards : [{ path: imp.path, name: imp.name || imp.path }, ...imp.cards];
  $('#impFrom').innerHTML = cards.map(c =>
    `<button data-card="${esc(c.path)}" aria-pressed="${c.path === imp.path}" title="${esc(c.path)}">${esc(fromRust(c.name))}</button>`).join('') +
    `<button data-imp="folder" title="${tr('Carte non détectée, disque, photos déjà copiées sur ce PC : choisir le dossier où elles sont')}">${tr('Autre dossier…')}</button>`;
}

// `path` : une carte ou le dossier déjà ouvert ; null : la boîte de Windows ; '' : rien à ouvrir
async function openSource(path) {
  if (imp.reading) return;
  const before = imp.path;
  if (path === '') {
    imp.id = 0;
    imp.path = '';
    imp.items = [];
    return drawImport();
  }
  imp.reading = true;
  if (path !== null) {
    imp.path = path;
    drawSources();
  }
  // au-delà d'un instant, où en est la lecture ; la boîte de Windows, elle, laisse la page comme elle est
  const progress = setInterval(async () => {
    const { read, to_read } = await invoke('import_progress').catch(() => ({}));
    if (!imp.reading || !$('#import') || (path === null && read === to_read)) return;
    $('#impSay').textContent = to_read ? tr`Lecture : ${nb(read)} sur ${count(to_read, 'photo')}…` : tr('Lecture…');
  }, 250);
  let opened = null;
  try {
    opened = await call('import_open', { path, title: tr('Choisir le dossier où sont les photos à importer') });
  } catch {
    // call() a affiché la raison
    opened = undefined;
  } finally {
    clearInterval(progress);
    imp.reading = false;
  }
  if (!$('#import')) return; // quittée puis rouverte pendant la lecture, la page l'attend toujours
  if (opened === null) return drawImport(); // boîte refermée : la page reste comme elle était
  if (!opened) {
    imp.path = path === null ? before : '';
    imp.id = path === null ? imp.id : 0;
    if (!imp.id) imp.items = [];
    return drawImport();
  }
  Object.assign(imp, { id: opened.id, path: opened.path, name: opened.name, left: opened.left, unread: opened.unread, last: -1 });
  // du jour le plus récent au plus ancien ; dans un jour, dans l'ordre de prise de vue
  const time = p => +when(p), day = p => (isNaN(when(p)) ? '' : when(p).toDateString());
  opened.items.forEach((p, i) => (p.i = i)); // rang chez Rust
  const byDay = new Map();
  for (const p of opened.items.sort((a, b) => time(a) - time(b) || a.i - b.i)) byDay.set(day(p), [...(byDay.get(day(p)) || []), p]);
  imp.items = [];
  imp.days = [...byDay.values()].reverse().map(photos => {
    const from = imp.items.length;
    imp.items.push(...photos);
    return { title: dateText(photos[0]) || tr('Sans date'), from, to: imp.items.length };
  });
  // une autre carte, ou des photos effacées depuis : elles ne sont plus cochées
  const here = new Set(imp.items.map(impKey));
  for (const key of imp.sel) if (!here.has(key)) imp.sel.delete(key);
  drawImport();
  if (imp.resume) resumeImport();
}

/** Ce que l'import laisse sur la carte : à lire avant de l'effacer. Vide : rien. */
function impLeft() {
  const kinds = Object.entries(imp.left).sort((a, b) => b[1] - a[1]), more = kinds.slice(5).reduce((n, k) => n + k[1], 0);
  const list = kinds.slice(0, 5).map(([kind, n]) => `${nb(n)} ${kind}`).join(', ') + (more ? tr` et ${nb(more)} de plus` : '');
  return [list && (imp.cards.some(c => c.path === imp.path)
    ? tr`À copier vous-même avant d’effacer la carte : ${list}. Passevue n’importe pas ce genre de fichier.` : tr`Passevue n’importe pas ce genre de fichier : ${list}.`),
    imp.unread.length && tr`Dossier illisible : ${imp.unread.join(', ')}.`].filter(Boolean).join(' ');
}

const impKnown = p => (p.known === null ? '' : p.missing.length ? tr`déjà importée, sans ${p.missing.join(', ')}` : tr('déjà importée'));

const impTile = (p, i) => {
  const known = impKnown(p) && `<i class="exp" title="${esc(tr`Même nom et même poids dans ${p.known || tr('le dossier de photos')}`)}">${esc(impKnown(p))}</i>`;
  const kinds = p.kinds === 'RAW' || p.missing.length ? '' : `<i class="exp">${esc(p.kinds)}</i>`; // « sans JPG » le dit déjà
  const about = [p.name, p.kinds, impKnown(p)].filter(Boolean).join(', ');
  return `<figure class="tile${known ? ' known' : ''}" data-n="${i}" tabindex="${i ? -1 : 0}" role="checkbox" aria-checked="false" aria-label="${esc(about)}">
      ${p.thumb ? `<img loading="lazy" decoding="async" src="http://img.localhost/c/${imp.id}/${p.i}" alt="" draggable="false">` : ''}
      <span class="check"></span>
      <figcaption>${esc(p.name)}</figcaption>
      <span class="marks"><span class="corner">${known}${kinds}</span></span>
    </figure>`;
};

function drawImport() {
  drawSources();
  const fresh = imp.items.filter(p => p.known === null).length, days = $('#impDays');
  $('[data-imp=all]').hidden = !imp.items.length;
  const videos = imp.items.filter(p => p.video).length, photos = imp.items.length - videos;
  const partial = imp.items.filter(p => p.missing.length), missing = [...new Set(partial.flatMap(p => p.missing))].join(', ');
  const say = [photos && count(photos, 'photo'), videos && count(videos, 'vidéo'),
    imp.items.length > fresh && count(imp.items.length - fresh, 'déjà importée') + (missing && tr`, dont ${nb(partial.length)} sans ${missing}`)].filter(Boolean).join(' · ');
  $('#impSay').textContent = say || tr('Choisissez vos photos sur la carte : elles sont copiées dans un dossier au nom de la collection. La carte n’est jamais modifiée.');
  if (!imp.items.length) {
    days.innerHTML = `<p class="empty">${imp.id
      ? tr`Aucune photo lisible dans ${esc(fromRust(imp.name))}.`
      : imp.resume?.card ? tr`Branchez ${esc(fromRust(imp.resume.card))} : l’import de « ${esc(impName(imp.resume))} » reprendra ici.`
      : imp.cards.length ? tr('Choisissez ci-dessus où sont les photos.')
      : tr('Branchez une carte, elle s’ouvrira ici d’elle-même. Pour un disque : « Autre dossier… ». Pour un téléphone, copiez d’abord ses photos sur ce PC.')}</p>`;
  } else {
    days.innerHTML = imp.days.map((d, n) => `
      <section class="day">
        <header><h2>${esc(d.title)}</h2><button class="btn" data-day="${n}"></button></header>
        <div class="grid selecting">${imp.items.slice(d.from, d.to).map((p, i) => impTile(p, d.from + i)).join('')}</div>
      </section>`).join('');
  }
  $('#impLeft').textContent = imp.id ? impLeft() : '';
  $('#impLeft').hidden = !$('#impLeft').textContent;
  imp.tiles = [...days.querySelectorAll('.tile')];
  layoutImport();
  paintImport();
}

function layoutImport() {
  $('#impDays')?.querySelectorAll('.grid').forEach((grid, n) => justify(grid, imp.items.slice(imp.days[n].from, imp.days[n].to)));
}

// Les coches, les boutons des jours et la barre du bas, d'après imp.sel.
function paintImport() {
  imp.items.forEach((p, i) => {
    const on = imp.sel.has(impKey(p)), tile = imp.tiles[i];
    if (tile.classList.toggle('sel', on) !== (tile.ariaChecked === 'true')) tile.ariaChecked = on;
  });
  const isOn = p => imp.sel.has(impKey(p));
  // qui le lit efface la carte : seulement s'il n'y reste rien qui ne soit qu'elle
  const whole = imp.id && !impLeft() && !imp.items.some(p => p.missing.length);
  for (const b of view.querySelectorAll('[data-day], [data-imp="all"]')) {
    const all = impGroup(b), done = all.length && all.every(isOn);
    b.disabled = !all.length;
    b.textContent = !all.length ? tr(whole ? 'Tout est déjà importé' : 'Rien d’autre à cocher') : `${tr(done ? 'Décocher' : 'Cocher')} ${tr(b.dataset.day ? 'ce jour' : 'tout')} (${nb(all.length)})`;
  }
  const picked = impPicked();
  $('#impbar').inert = !picked.length;
  $('#impCount').textContent = picked.length ? tr`${count(picked.length, 'photo')} cochée${picked.length > 1 ? 's' : ''}, ${megabytes(impWeight(picked))}` : tr('Aucune photo cochée');
}

const impWeight = photos => photos.reduce((sum, p) => sum + p.size, 0);
// ce que coche le bouton d'un jour, ou « Cocher tout » : pas les photos déjà importées
const impGroup = b => {
  const d = imp.days[b.dataset.day];
  return (d ? imp.items.slice(d.from, d.to) : imp.items).filter(p => p.known === null);
};

function impSet(photos, on) {
  for (const p of photos) on ? imp.sel.add(impKey(p)) : imp.sel.delete(impKey(p));
  paintImport();
}

// Maj : de la dernière photo cochée à celle-ci, comme dans la grille ; au passage, les photos déjà importées restent décochées.
function impToggle(i, range) {
  const p = imp.items[i], on = !imp.sel.has(impKey(p));
  const from = range && imp.last >= 0 ? imp.last : i;
  const span = imp.items.slice(Math.min(from, i), Math.max(from, i) + 1);
  imp.last = i;
  impSet(span.filter(q => q === p || !on || q.known === null), on);
}

function impClick(e) {
  const b = e.target.closest('button'), tile = e.target.closest('.tile');
  if (tile) {
    e.stopPropagation(); // la page d'un shooting ouvrirait la photo en plein écran
    return impToggle(+tile.dataset.n, e.shiftKey);
  }
  if (!b) return;
  if (b.dataset.card !== undefined) return openSource(b.dataset.card);
  if (b.dataset.day || b.dataset.imp === 'all') {
    const group = impGroup(b);
    return impSet(group, !group.every(p => imp.sel.has(impKey(p))));
  }
  if (b.dataset.imp === 'folder') openSource(null);
  if (b.dataset.imp === 'none') impSet(imp.items, false);
  if (b.dataset.imp === 'import') askCollection();
}

addEventListener('keydown', e => {
  if (document.body.dataset.view !== 'import' || $('dialog[open]')) return;
  const tile = e.target.closest?.('#import .tile');
  if (tile && (e.key === ' ' || e.key === 'Enter')) {
    e.preventDefault();
    e.stopImmediatePropagation(); // Entrée ouvrirait la photo en plein écran
    if (!e.repeat) impToggle(+tile.dataset.n, e.shiftKey); // touche tenue : une seule fois
  } else if (e.key.toLowerCase() === 'a' && e.ctrlKey && imp.items.length) {
    e.preventDefault();
    impSet(imp.items.filter(p => p.known === null), true);
  } else if (e.key === 'Escape' && !e.target.matches?.('input') && (!narrow.matches || panel.hidden)) {
    // des photos cochées : Échap ne quitte pas la page, « Tout décocher » d'abord
    if (imp.sel.size) return toast(tr`${count(imp.sel.size, 'photo')} encore cochée${imp.sel.size > 1 ? 's' : ''}. Pour quitter la page : « Collections », elles le resteront.`);
    location.hash = '#/';
  }
});

// ---------- le nom, puis la copie

// Dossiers qui rangent déjà des collections (« shootings », « shootings/sport »…).
function impPlaces() {
  const out = new Set();
  for (const { rel } of S.home.shoots) {
    const parts = rel.split('/');
    for (let n = 1; n < parts.length; n++) out.add(parts.slice(0, n).join('/'));
  }
  return [...out].sort((a, b) => a.localeCompare(b, LOCALE[lang]));
}

function askCollection() {
  const dlg = $('#impDlg'), picked = impPicked(), need = impWeight(picked), places = impPlaces();
  if (!picked.length) return;
  const name = $('[name=name]', dlg), place = $('[name=place]', dlg), go = $('[value=ok]', dlg);
  place.innerHTML = `<option value="">${esc(S.home.root.split(/[\\/]/).filter(Boolean).pop())}</option>` +
    places.map(p => `<option value="${esc(p)}">${esc(p.replaceAll('/', ' › '))}</option>`).join('');
  place.value = places.includes(imp.place) ? imp.place : '';
  place.parentElement.hidden = !places.length;
  let asked = 0, answer = null;
  const check = async () => {
    const n = ++asked;
    answer = null;
    go.disabled = true;
    let said, warn = false;
    try {
      const c = await invoke('import_check', { id: imp.id, place: place.value, name: name.value });
      if (n !== asked) return;
      const short = c.free !== null && need > c.free;
      warn = short;
      said = short ? tr`Pas assez de place : il faut ${megabytes(need)}, il reste ${megabytes(c.free)}.`
        : c.exists ? tr`« ${c.name} » existe déjà : les photos s’y ajouteront, sans rien remplacer.`
        : tr`Nouveau dossier : ${c.path}`;
      if (!short) answer = c;
      go.textContent = c.exists ? tr('Ajouter à cette collection') : tr`Importer ${count(picked.length, 'photo')}`;
    } catch (e) {
      if (n !== asked) return;
      said = String(e);
      warn = !!said;
    }
    go.disabled = !answer;
    $('#impWhere').textContent = said || `${count(picked.length, 'photo')}, ${megabytes(need)}.`;
    $('#impWhere').classList.toggle('warn', warn);
  };
  name.oninput = place.onchange = check;
  go.textContent = tr`Importer ${count(picked.length, 'photo')}`;
  dlg.returnValue = '';
  dlg.onclose = () => {
    if (dlg.returnValue !== 'ok' || !answer) return; // le nom tapé reste, pour une prochaine fois
    imp.place = place.value;
    runImport(name.value, place.value, answer.exists);
  };
  dlg.showModal();
  name.select();
  check();
}

// Les boutons de la boîte où l'import se fait : ils changent à chaque étape.
function impButton(text, run, primary) {
  const b = Object.assign(document.createElement('button'), { type: 'button', className: `btn${primary ? ' primary' : ''}`, textContent: tr(text, 'import'), onclick: run });
  $('#impRun menu').append(b);
  return b;
}

async function runImport(name, place, add) {
  const dlg = $('#impRun'), picked = impPicked(), menu = $('menu', dlg), bar = $('progress', dlg), say = $('#impDone'), title = $('h2', dlg);
  let running = true, stopped = false;
  const stop = () => {
    stopped = true;
    say.textContent = tr('Arrêt…');
    invoke('import_stop').catch(() => {});
  };
  title.textContent = tr('Import en cours');
  say.textContent = tr('Préparation…');
  bar.hidden = false;
  bar.removeAttribute('value');
  menu.textContent = '';
  $('#impMore').textContent = '';
  impButton('Arrêter', stop);
  // Échap ne coupe pas une copie, même deux fois de suite. Rien à rendre : un `false` annulerait toutes les touches de la boîte
  dlg.oncancel = e => {
    if (running) e.preventDefault();
  };
  dlg.onkeydown = e => {
    if (running && e.key === 'Escape') e.preventDefault();
  };
  if (!dlg.open) dlg.showModal();
  dlg.focus(); // pas sur « Arrêter » : Entrée, tapée une fois de trop après le nom, couperait l'import
  const progress = setInterval(async () => {
    if (stopped) return stop(); // cliqué avant que Rust ait commencé : son départ l'efface
    const p = await invoke('import_progress').catch(() => null);
    if (!running || stopped || !p?.all_bytes) return;
    bar.max = p.all_bytes;
    bar.value = p.bytes;
    say.textContent = tr`${nb(p.photos)} sur ${count(p.to_copy, 'photo')}, ${megabytes(p.bytes)} sur ${megabytes(p.all_bytes)}`;
  }, 250);
  let r, failed;
  try {
    r = await invoke('import_run', { id: imp.id, items: picked.map(p => p.i), place, name, add });
  } catch (e) {
    failed = String(e);
  }
  running = false;
  clearInterval(progress);
  $('#closeDlg').close(''); // fermer la fenêtre redevient immédiat
  bar.hidden = true;
  menu.textContent = '';
  const close = () => dlg.close();
  if (failed) {
    title.textContent = tr('Import impossible');
    say.textContent = failed;
    impButton('Fermer', close, true).focus();
    return;
  }

  // ce qui est arrivé n'est plus coché : relancer ne reprend que le reste
  const done = new Set(r.done);
  for (const p of picked) if (done.has(p.i)) {
    imp.sel.delete(impKey(p));
    p.known ??= r.rel;
    if (!r.kept.some(name => name.startsWith(p.name))) p.missing = [];
  }
  if (document.body.dataset.view === 'import') drawImport();
  const left = picked.length - r.done.length;
  const home = await invoke('get_home').catch(() => null);
  if (home) setHome(home);
  const opens = home?.shoots.some(s => s.rel === r.rel);
  const open = () => {
    close();
    location.hash = `#/s/${encodeURIComponent(r.rel)}`;
  };
  const summary = [tr`${count(r.copied, 'photo')} copiée${r.copied > 1 ? 's' : ''} dans « ${r.name} »`,
    r.already && tr`${nb(r.already)} déjà présente${r.already > 1 ? 's' : ''}`].filter(Boolean).join(', ') + '.';
  if (!left) $('#impDlg [name=name]').value = ''; // la prochaine collection aura le sien
  if (!left && opens && !r.renamed.length && !r.kept.length && !impLeft()) {
    open();
    return toast(summary);
  }

  const list = (lead, names) => (names.length ? `${tr(lead)} ${names.slice(0, 5).join(', ')}${names.length > 5 ? tr` et ${names.length - 5} de plus` : ''}.` : '');
  title.textContent = left ? (r.halted ? fromRust(r.halted) : tr(stopped ? 'Import arrêté' : 'Import incomplet')) : tr('Import terminé');
  say.textContent = r.done.length ? summary : r.files ? tr('Aucune photo n’a été copiée en entier.')
    : add ? tr('Rien n’a été copié.') : tr('Rien n’a été copié, aucun dossier n’a été créé.');
  $('#impMore').innerHTML = [
    left && (left > 1 ? tr`${count(left, 'photo')} restent à copier et sont encore cochées. Reprendre ne copie rien deux fois.`
      : tr('1 photo reste à copier et est encore cochée. Reprendre ne copie rien deux fois.')),
    list('En échec :', r.failures.map(fromRust)),
    list('Une autre photo portait déjà ce nom, un numéro a été ajouté :', r.renamed),
    list('Fichiers déjà là et différents, laissés comme ils sont :', r.kept),
    !left && impLeft(),
    !left && !opens && tr('L’accueil montre les dossiers qui contiennent des photos : celui-ci n’a que des vidéos et n’y paraît pas, mais elles sont bien copiées.'),
  ].filter(Boolean).map(t => `<p class="hint">${esc(t)}</p>`).join('');
  impButton('Fermer', close);
  if (r.done.length) impButton(opens ? 'Ouvrir la collection' : 'Montrer le dossier', opens ? open : () => call('reveal', { rel: r.rel }).catch(() => {}), !left);
  if (left) {
    impButton('Reprendre', async () => {
      const c = await invoke('import_check', { id: imp.id, place, name }).catch(() => null);
      runImport(name, place, c?.exists ?? add);
    }, true);
  }
  $('.primary', menu).focus();
}

// ---------- un import coupé : panne de courant, PC éteint, programme arrêté

const impName = cut => cut.rel.split('/').pop();

// Au lancement : la collection entamée a l'air entière, et la carte serait effacée. Échap : la question revient au prochain.
async function askResume() {
  const cut = await invoke('import_cut').catch(() => null), dlg = $('#impRun');
  if (!cut || $('dialog[open]')) return;
  const n = cut.missing.length;
  $('h2', dlg).textContent = tr('Import coupé');
  $('#impDone').textContent = n > 1 ? tr`L’import de « ${impName(cut)} » a été coupé : ${nb(n)} photos sur ${nb(cut.all)} n’y sont pas.`
    : tr`L’import de « ${impName(cut)} » a été coupé : 1 photo sur ${nb(cut.all)} n’y est pas.`;
  $('#impMore').innerHTML = `<p class="hint">${esc(cut.card ? tr`À reprendre depuis ${fromRust(cut.card)}. N’effacez pas cette carte d’ici là.` : tr`À reprendre depuis ${cut.path}.`)}</p>`;
  $('progress', dlg).hidden = true;
  $('menu', dlg).textContent = '';
  impButton('Ne pas reprendre', () => {
    invoke('import_forget').catch(() => {});
    dlg.close();
  });
  const go = impButton('Reprendre', () => {
    dlg.close();
    Object.assign(imp, { resume: cut, path: cut.path });
    location.hash = '#/importer';
  }, true);
  dlg.showModal();
  go.focus();
}

// La source est lue : les photos qui manquent sont cochées, il ne reste qu'à confirmer le nom.
function resumeImport() {
  const { rel, missing } = imp.resume, keys = new Set(missing), found = imp.items.filter(p => keys.has(impKey(p))), lost = missing.length - found.length;
  if (lost) toast(tr`${count(lost, 'photo')} de l’import coupé introuvable${lost > 1 ? 's' : ''} ici.`, 9000);
  if (!found.length) return; // une autre carte : la bonne peut encore venir
  $('#impDlg [name=name]').value = impName(imp.resume);
  Object.assign(imp, { resume: null, place: rel.split('/').slice(0, -1).join('/') });
  impSet(found, true);
  if (!lost) askCollection();
}
