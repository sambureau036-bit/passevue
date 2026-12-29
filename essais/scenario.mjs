// Scénario court dans la vraie application, sur une petite photothèque fabriquée dans le dossier temporaire (une minute au plus) :
//   cargo build --release ; node essais/scenario.mjs [autre.exe] [dossier pour des captures]
// LANGUE=en : le même, en anglais, où aucun mot français ne doit paraître à l'écran.
// À relancer avant chaque livraison. Il vérifie les gestes et ce qui est enregistré, pas les textes de l'interface.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { EXE, lance, LANGUE, PORT, sleep } from './pilote.mjs';
import { charge } from './textes.mjs';

const exe = process.argv[2] || EXE, captures = process.argv[3];
const base = fs.mkdtempSync(path.join(os.tmpdir(), 'planche-scenario-'));
const photos = path.join(base, 'photos'), autres = path.join(base, 'autres'), seul = path.join(base, 'Baptême'), sortie = path.join(base, 'sortie'), data = path.join(base, 'donnees');
const JPEG = Buffer.from('/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAA0JCgsKCA0LCgsODg0PEyAVExISEyccHhcgLikxMC4pLSwzOko+MzZGNywtQFdBRkxOUlNSMj5aYVpQYEpRUk//2wBDAQ4ODhMREyYVFSZPNS01T09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT0//wAARCABAAGADASIAAhEBAxEB/8QAFgABAQEAAAAAAAAAAAAAAAAAAAQG/8QAGhABAAEFAAAAAAAAAAAAAAAAAAEDBTWCsv/EABgBAQEBAQEAAAAAAAAAAAAAAAADBQYE/8QAGxEBAAICAwAAAAAAAAAAAAAAAAECM3EDBLH/2gAMAwEAAhEDEQA/AIAHveIAAAAAAAAAAAAW2bK0duZRLbNlaO3Mo9jDfU+KcWSu4akByrbAAZa85WtrzCJbecrW15hE6rr4aajxicuS25AFkwABbZsrR25lEts2Vo7cyj2MN9T4pxZK7hqQHKtsABlrzla2vMIlt5ytbXmETquvhpqPGJy5LbkAWTAAAAAAAAAAAAf/2Q==', 'base64');

// ---------- la photothèque

/** Un faux RAW Sony : un en-tête TIFF (orientation, date) et le JPEG de l'appareil. `n` octets de plus à la fin. */
function raw(date, n) {
  const t = Buffer.alloc(82);
  t.write('II*\0\x08\0\0\0\x04\0', 'latin1');
  [[0x0112, 3, 1, 1], [0x0132, 2, 20, 62], [0x0201, 4, 1, 82], [0x0202, 4, 1, JPEG.length]].forEach(([tag, type, count, value], i) => {
    t.writeUInt16LE(tag, 10 + i * 12);
    t.writeUInt16LE(type, 12 + i * 12);
    t.writeUInt32LE(count, 14 + i * 12);
    t.writeUInt32LE(value, 18 + i * 12);
  });
  t.write(date, 62, 'latin1');
  return Buffer.concat([t, JPEG, Buffer.alloc(n, n)]);
}
/** Le JPEG que l'appareil écrit à côté : le même instant dans 0x0132 (dernière écriture) et 0x9003 (prise de vue). */
function jpegAppareil(date) {
  const t = Buffer.alloc(76);
  t.write('II*\0\x08\0\0\0\x02\0', 'latin1');
  const entree = (at, tag, type, count, value) => { t.writeUInt16LE(tag, at); t.writeUInt16LE(type, at + 2); t.writeUInt32LE(count, at + 4); t.writeUInt32LE(value, at + 8); };
  entree(10, 0x0132, 2, 20, 56);
  entree(22, 0x8769, 4, 1, 38);
  t.writeUInt16LE(1, 38);
  entree(40, 0x9003, 2, 20, 56);
  t.write(date, 56, 'latin1');
  const tete = Buffer.from([0xFF, 0xE1, 0, t.length + 8]);
  return Buffer.concat([JPEG.subarray(0, 2), tete, Buffer.from('Exif\0\0', 'latin1'), t, JPEG.subarray(2)]);
}
let jour = 0;
function pose(dossier, rel, contenu) {
  const fichier = path.join(dossier, rel), date = new Date(Date.UTC(2026, 0, ++jour));
  fs.mkdirSync(path.dirname(fichier), { recursive: true });
  fs.writeFileSync(fichier, contenu);
  fs.utimesSync(fichier, date, date); // des dates différentes, comme de vraies photos : Planche les reconnaît à nom, poids et date
}
// plage : 8 RAW, dont une rafale de trois (A0004 à A0006), et deux photos finies ; soirée : 2 RAW, mêmes numéros et même poids
const heures = ['10:00:00', '10:01:00', '10:02:00', '10:05:00', '10:05:00', '10:05:01', '10:08:00', '10:09:00'];
heures.forEach((h, i) => pose(photos, `plage/A000${i + 1}.ARW`, raw(`2026:07:14 ${h}`, i + 1)));
for (const n of [1, 2]) pose(photos, `plage/export/A000${n}.jpg`, Buffer.concat([JPEG, Buffer.alloc(n)]));
for (const n of [1, 2]) pose(photos, `soirée/A000${n}.ARW`, raw(`2026:08:0${n} 21:00:00`, n));
pose(autres, 'plage/A0001.ARW', raw('2024:01:01 09:00:00', 50));
pose(autres, 'Corse/IMG_1.jpg', JPEG);
// un dossier choisi qui est lui-même la collection : un RAW Canon illisible avec son JPEG, un autre sans, une photo d'iPhone
for (const f of ['IMG_1.CR3', 'IMG_2.CR3', 'IMG_3.HEIC']) pose(seul, f, 'illisible');
pose(seul, 'IMG_1.JPG', JPEG);
fs.mkdirSync(sortie);

// ---------- les gestes

process.env.GALERIE_CARTE = 'aucune'; // la page d'import ne cherche pas les cartes branchées sur ce PC
let app;
const fait = async (quoi, geste) => { await geste(); console.log(`ok  ${quoi}`); };
const image = nom => captures && app.capture(path.join(captures, `${nom}.png`));
const marques = () => Object.fromEntries(Object.entries(app.etat().photos).map(([cle, p]) => [cle, `${p.flag}${p.fav ? 'F' : ''}`]));
const enregistre = () => app.jusqu('!saving');
const annule = async () => { await app.touche('z', { ctrl: true }); await enregistre(); };
const accueil = async () => { await app.ev(`location.hash='#/'`); await app.jusqu(`document.body.dataset.view==='home' && !!document.querySelector('#covers')`); };
const onglet = nom => app.ev(`document.querySelector('[data-tab=${nom}]').click()`);
/** Le bouton du dossier photo et celui de la copie, sans la boîte de Windows : elle répond `dossier`. */
const choisit = dossier => app.ev(`window.vraiCall ??= call; call = (c, a) => c === 'pick_folder' ? Promise.resolve(${JSON.stringify(dossier)}) : vraiCall(c, a); 0`);
const change = async dossier => {
  await choisit(dossier);
  await app.ev(`document.querySelector('#folder').click()`);
  await app.jusqu(`S.home?.root===${JSON.stringify(dossier)} && document.body.dataset.view==='home'`);
};
/** Windows refuse de renommer un dossier dont un fichier est en cours de lecture (miniatures en préparation) : on insiste. */
async function renomme(de, vers) {
  for (let essai = 1; ; essai++) {
    try { return fs.renameSync(path.join(photos, de), path.join(photos, vers)); } catch (e) { if (essai === 50) throw e; }
    await sleep(100);
  }
}
// Les textes attendus sont écrits en français, et traduits comme le fait l'écran.
const { tr } = charge(LANGUE);
const nom = s => s.replace(/gardée|rejetée|exporté|à trier|favori/g, m => tr(m)).replace(/rafale, photo (\d) sur (\d)/, (_, i, n) => tr`rafale, photo ${i} sur ${n}`).replace(/(\d) sur (\d)/, (_, i, n) => tr`${i} sur ${n}`);
/** `lance`, qui en anglais relève tout ce que la page montre ou fait lire : à la fermeture, rien de français hors des noms de l'essai. */
async function demarre(options) {
  const a = await lance(options), { ferme } = a;
  assert.equal(await a.ev('document.documentElement.lang'), LANGUE);
  if (LANGUE === 'en') await a.ev(`{
    window.oublis = new Set();
    const voit = t => /[àâçéèêëîïôùûœÀÉÈ«»]|\\b(le|la|les|des|du|une|et|sur|dans|pas|est|aucune?|rien|tout|pour|avec)\\b/i.test(t.replace(/soirée|Baptême|La mer|\\w:\\\\\\S*( débranchées)?|Français/gi, '')) && oublis.add(t.trim());
    const lit = n => n.nodeType === 3 ? voit(n.data) : n.nodeType === 1 && !['SCRIPT', 'STYLE'].includes(n.tagName)
      && (['title', 'aria-label', 'placeholder'].forEach(k => voit(n.getAttribute(k) ?? '')), n.childNodes.forEach(lit));
    lit(document.body);
    new MutationObserver(l => l.forEach(m => m.type === 'childList' ? m.addedNodes.forEach(lit) : lit(m.target))).observe(document.documentElement,
      { subtree: true, childList: true, characterData: true, attributeFilter: ['title', 'aria-label', 'placeholder'] });
  } 0`);
  a.ferme = async () => {
    const oublis = LANGUE === 'en' && !a.proc.killed ? await a.ev('[...oublis]') : [];
    await ferme();
    assert.deepEqual(oublis, [], 'textes restés en français');
  };
  return a;
}
const retour = () => app.ev('refreshIfChanged()'); // ce que fait le retour dans la fenêtre

const TRI = { 'plage/A0001.ARW': '1', 'plage/A0002.ARW': '2', 'plage/A0003.ARW': '0F', 'plage/A0004.ARW': '1', 'plage/A0005.ARW': '2', 'plage/A0006.ARW': '2', 'plage|a0001': '1F' };

async function scenario() {
  app = await demarre({ data, root: photos, exe });
  await fait('accueil : deux dossiers ; réglages : dossier, thème, numéro de version', async () => {
    assert.equal(await app.ev(`document.querySelectorAll('.cover').length`), 2);
    await image('1-accueil');
    await app.clic('#setBtn');
    assert.equal(await app.ev(`document.querySelector('#setRoot').textContent`), photos);
    assert.match(await app.ev(`document.querySelector('#setVersion').textContent`), /\d+\.\d+\.\d+/);
    assert.equal(await app.ev(`getComputedStyle(document.body).colorScheme`), 'dark', 'sombre d’origine');
    await app.clic('[data-look=light]');
    assert.equal(await app.ev(`getComputedStyle(document.body).colorScheme`), 'light');
    await image('1-reglages-clair');
    await app.clic('[data-look=dark]');
    await image('1-reglages');
    // l'autre langue, puis retour : la page suit sans relancer, et revient exactement comme avant (sauf l'avancement des miniatures, dans la barre du haut)
    const page = () => app.ev(`[...document.querySelectorAll('main, #view *, .bar :not(.right, #pill), dialog *')].map(e => [e.title, e.ariaLabel, e.placeholder, e.id === 'setCache' || e.textContent])`), avant = await page(), autre = LANGUE === 'fr' ? 'en' : 'fr';
    await app.clic(`[data-lang=${autre}]`);
    await app.jusqu(`document.querySelector('#setCache').textContent !== '…'`);
    assert.deepEqual(await app.ev(`[document.documentElement.lang, document.querySelector('#setDlg h2').textContent, document.querySelector('[data-place=favs]').textContent.includes('${autre === 'en' ? 'Favorites' : 'Favoris'}')]`),
      [autre, autre === 'en' ? 'Settings' : 'Réglages', true]);
    await app.clic(`[data-lang=${LANGUE}]`);
    await app.jusqu(`document.querySelector('#setCache').textContent !== '…'`);
    if (LANGUE === 'en') await app.ev('oublis.clear()'); // l'aller-retour montre du français, à raison
    assert.deepEqual(await page(), avant);
    await app.touche('Escape');
    assert.equal(await app.ev(`document.activeElement.id`), 'setBtn');
    await app.clic('#helpBtn');
    assert.equal(await app.ev(`document.querySelector('#helpDlg').open`), true);
    await app.touche('Escape');
  });
  await fait('première photo : l’aide ne cache rien, s’en va et ne revient pas ; « Garder » ne bouge jamais', async () => {
    const aide = () => app.ev(`document.querySelector('#lbHelp').innerText`), place = () => app.ev(`document.querySelector('#lbKeep').getBoundingClientRect().left`);
    await app.ouvre('plage');
    await onglet('raws');
    await app.ev('openLb(0)');
    await app.jusqu(`document.querySelector('#lbImg').naturalWidth>0`);
    const debut = await aide(), gauche = await place();
    assert.ok(debut);
    assert.ok(await app.ev(`document.querySelector('#stage').getBoundingClientRect().bottom <= document.querySelector('#lbHelp').getBoundingClientRect().top`));
    await image('0-premiere-photo');
    for (let i = 1; i < 8; i++) { // avec et sans export
      await app.clic('#lbDock [data-step="1"]');
      assert.deepEqual([await app.ev('S.lb'), await place()], [i, gauche]);
    }
    assert.equal(await app.ev(`document.querySelector('#lbDock [data-step="1"]').disabled`), true);
    await app.clic('#lbDock [data-step="-1"]');
    await app.clic('#lbKeep');
    await enregistre();
    assert.equal(await app.ev('S.lb'), 6, 'garder ne change pas de photo');
    assert.notEqual(await aide(), debut);
    await image('0-premiere-gardee');
    await app.clic('#lbDock [data-step="1"]');
    assert.equal(await aide(), '');
    await annule();
    await app.touche('Escape');
    assert.deepEqual(marques(), {});
    await accueil();
    await app.ouvre('plage');
    await app.ev('openLb(0)');
    assert.equal(await aide(), '', 'tout est annulé, mais le geste est connu');
    await app.touche('Escape');
  });
  await fait('ouvrir, garder, rejeter, favori, rafale (G)', async () => {
    await app.ouvre('plage');
    await onglet('raws');
    await app.ev('openLb(0)');
    await app.touche('p', { shift: true });
    await app.touche('x', { shift: true });
    await app.touche('f', { shift: true });
    await app.touche('g');
    assert.deepEqual([await app.ev('S.list.slice(3, 6).map(p => p.flag)'), await app.ev(`document.querySelector('#toast').hidden`)], [[0, 0, 0], false], 'la toute première fois, G dit d’abord ce qu’il va faire');
    await app.touche('g');
    await enregistre();
    assert.equal(await app.ev('S.list[S.lb].name'), 'A0007', 'G passe à la suite de la rafale');
    await app.touche('p');
    await app.touche('u');
    await app.touche('Escape');
    await onglet('exports');
    await app.ev('openLb(0)');
    await app.touche('p');
    await app.touche('f');
    await enregistre();
    await app.touche('Escape');
    assert.deepEqual(marques(), TRI);
  });
  await fait('la même touche enlève ce qu’elle a posé (P, X), photo ouverte et sélection ; avec Maj, elle laisse', async () => {
    await onglet('raws');
    await app.ev('openLb(6)');
    const photo = () => app.ev('[S.shoot.raws[6].flag, S.shoot.raws[6].stars]');
    for (const [k, pose] of [['p', [1, 0]], ['x', [2, 0]]]) {
      await app.touche(k);
      assert.deepEqual(await photo(), pose, k);
      await app.touche(k);
      assert.deepEqual(await photo(), [0, 0], `${k}, une seconde fois`);
    }
    await app.touche('p');
    await app.touche('p', { shift: true });
    assert.deepEqual([await photo(), await app.ev('S.lb')], [[1, 0], 7], 'Maj+P sur une gardée : elle le reste');
    await app.touche('Escape');
    await app.ev('[6, 7].forEach(i => toggleSel(i))'); // l'une gardée, l'autre non : d'abord toutes les deux
    await app.touche('p');
    assert.deepEqual(await app.ev('S.list.slice(6).map(p => p.flag)'), [1, 1]);
    await app.touche('p');
    assert.deepEqual(await app.ev('S.list.slice(6).map(p => p.flag)'), [0, 0]);
    await enregistre();
    await app.touche('Escape');
    assert.deepEqual(marques(), TRI);
  });
  await fait('photo ouverte : un clic zoome, un second revient ; ni un double-clic, ni un glissement, ni un menu qui se ferme ne le défont', async () => {
    await app.ev('openLb(6)');
    await sleep(700); // au-delà du double-clic qui aurait ouvert la photo
    const agrandie = () => app.ev('Z.z > 1'), milieu = await app.ev(`(() => { const r = stage.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
    await app.clic(milieu);
    assert.equal(await agrandie(), true);
    await app.clic(milieu);
    assert.equal(await agrandie(), false);
    await app.clic(milieu, { double: 110 });
    assert.equal(await agrandie(), true, 'double-clic : agrandie, et elle le reste');
    const souris = (type, dx) => app.send('Input.dispatchMouseEvent', { type, x: milieu.x + dx, y: milieu.y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: type === 'mouseMoved' ? 0 : 1 });
    await souris('mousePressed', 0);
    for (const dx of [20, 40]) await souris('mouseMoved', dx);
    await souris('mouseReleased', 40);
    assert.equal(await agrandie(), true, 'glisser ne fait que déplacer');
    await app.touche(' ');
    await app.ev(`openMenu({ x: 40, y: 40 }, lbMenu(), lb)`);
    await app.clic(milieu);
    assert.deepEqual([await agrandie(), await app.ev(`ctx.matches(':popover-open')`)], [false, false]);
    await app.touche('Escape');
  });
  await fait('filtrer', async () => {
    await onglet('raws');
    for (const [filtre, n] of [['kept', 2], ['rejected', 3], ['todo', 3], ['favs', 1], ['all', 8]]) {
      await app.ev(`document.querySelector('[data-filter=${filtre}]').click()`);
      assert.equal(await app.ev('S.list.length'), n, filtre);
    }
  });
  const encadree = () => app.ev(`+(document.activeElement.closest('.tile')?.dataset.i ?? -1)`), ouverte = () => app.ev('S.lb');
  const dit = async texte => app.jusqu(`document.querySelector('#said').textContent === ${JSON.stringify(texte)}`, 2000);
  await fait('grille au clavier : flèches, Espace, Entrée, un seul arrêt Tab ; la photo encadrée est celle que P garde', async () => {
    await app.ouvre('soirée');
    await app.ouvre('plage');
    assert.equal(await app.ev('S.tab'), 'raws', 'l’onglet de la dernière fois');
    assert.equal(await app.ev(`document.activeElement.tagName + document.title`), 'H1plage · Passevue'.replace('plage', 'Plage'), 'le focus va au titre de la page');
    await app.survole({ x: 3, y: 3 });
    await app.touche('Enter');
    assert.equal(await app.ev('S.list[S.lb].name'), 'A0003', 'Entrée, rien d’encadré : la première non triée');
    await app.touche('Escape');
    await accueil();
    await app.ouvre('plage');
    for (const [k, i] of [['ArrowRight', 0], ['ArrowRight', 1], ['ArrowRight', 2], ['ArrowLeft', 1], ['ArrowUp', 1]]) {
      await app.touche(k);
      assert.equal(await encadree(), i, k);
    }
    await app.touche('ArrowDown');
    const dessous = await encadree();
    const [depart, plusBas] = await app.ev(`(() => { const r = [...document.querySelectorAll('.tile')].map(t => t.getBoundingClientRect()), milieu = i => r[i].left + r[i].width / 2;
      return [milieu(1), r.map((b, i) => [i, b.top, milieu(i)]).filter(([, top]) => top > r[1].top)]; })()`);
    const proche = plusBas.filter(([, top]) => top === plusBas[0][1]).sort((a, b) => Math.abs(a[2] - depart) - Math.abs(b[2] - depart))[0][0];
    assert.equal(dessous, proche, 'la photo du dessous');
    await image('7-grille-au-clavier');
    await app.touche('ArrowDown');
    assert.equal(await encadree(), dessous, 'rien plus bas');
    await app.touche('ArrowUp');
    assert.equal(await encadree(), 1);
    assert.equal(await app.ev(`document.querySelectorAll('#grid [tabindex="0"], #grid button:not([tabindex="-1"])').length`), 1);
    await app.touche(' ');
    assert.equal(await ouverte(), 1);
    await app.touche('Escape');
    // la souris se pose ailleurs : P vise ce qu'elle montre, et la flèche en repart
    await app.survole('.tile[data-i="6"]');
    await app.touche('p');
    await app.touche('ArrowRight');
    await app.touche('p');
    await enregistre();
    assert.deepEqual(marques(), { ...TRI, 'plage/A0007.ARW': '1', 'plage/A0008.ARW': '1' });
    await annule();
    await annule();
    // une sélection : les gestes la visent, la flèche déplace seulement le cadre
    await app.ev('toggleSel(2)');
    await app.touche('ArrowLeft');
    await app.touche('x');
    await enregistre();
    assert.equal(marques()['plage/A0003.ARW'], '2F');
    await annule();
    await app.touche('Escape');
    assert.deepEqual(marques(), TRI);
  });
  await fait('photo sortie du filtre pendant qu’elle est ouverte : le cadre va à sa voisine', async () => {
    await app.ev(`document.querySelector('[data-filter=todo]').click(); openLb(0)`);
    await app.touche('p');
    await enregistre();
    await app.touche('Escape');
    assert.deepEqual(await app.ev('[S.list.length, S.list[document.activeElement.dataset.i].name]'), [2, 'A0007']);
    await annule();
    assert.equal(await app.ev('S.list[document.activeElement.dataset.i].name'), 'A0007', 'la grille redessinée garde le cadre');
    await app.ev(`document.querySelector('[data-filter=all]').click()`);
    assert.deepEqual(marques(), TRI);
  });
  await fait('lecteur d’écran : chaque photo a un nom et un état, chaque geste s’annonce', async () => {
    const options = (await app.arbre()).filter(n => n.role === 'option');
    assert.deepEqual(options.map(o => o.nom), ['A0001, gardée, exporté', 'A0002, rejetée, exporté', 'A0003, à trier, favori', 'A0004, gardée, rafale, photo 1 sur 3',
      'A0005, rejetée, rafale, photo 2 sur 3', 'A0006, rejetée, rafale, photo 3 sur 3', 'A0007, à trier', 'A0008, à trier'].map(nom));
    await app.ev('toggleSel(1)');
    await dit(tr`${'1 photo'} sélectionnée${''}`);
    assert.deepEqual((await app.arbre()).filter(n => n.role === 'option').map(o => o.etats.selected), [0, 1, 0, 0, 0, 0, 0, 0].map(Boolean));
    await app.touche('Escape');
    await app.ev('openLb(6)');
    await dit(nom('A0007, 7 sur 8, à trier'));
    assert.ok((await app.arbre()).some(n => n.role === 'image' && n.nom === nom('A0007, 7 sur 8, à trier')), 'la photo ouverte est dans l’arbre');
    await app.touche('p');
    await dit(nom('A0007, 7 sur 8, gardée'));
    await app.touche('ArrowRight');
    await dit(nom('A0008, 8 sur 8, à trier'));
    await app.touche('ArrowRight');
    assert.equal(await app.ev(`document.querySelector('#saidToast').textContent`), tr`Dernière photo : ${3} gardée${'s'}, ${2} à trier.`);
    await app.touche('Escape');
    await annule();
    await dit(nom('A0007, à trier'));
    assert.deepEqual(marques(), TRI);
    const sansNom = async () => assert.deepEqual((await app.arbre()).filter(n => ['button', 'link', 'option', 'searchbox', 'slider', 'image', 'dialog', 'listbox', 'menu', 'menuitem'].includes(n.role) && !n.nom), []);
    await sansNom();
    await app.send('Emulation.setDeviceMetricsOverride', { width: 700, height: 450, deviceScaleFactor: 2, mobile: false }); // page agrandie à 200 %
    for (const [bouton, titre] of [['.tools .plus', 'Actions'], ['#setBtn', tr('Réglages')], ['#setHelp', tr('Aide et touches')]]) {
      await app.ev(`document.querySelector('${bouton}').click()`);
      assert.ok((await app.arbre()).some(n => ['menu', 'dialog'].includes(n.role) && n.nom === titre), titre);
      await sansNom();
      if (bouton === '#setHelp') assert.equal(await app.ev(`document.querySelector('#helpDlg').scrollTop`), 0, 'l’aide s’ouvre à son début');
      if (bouton !== '#setBtn') await app.touche('Escape');
    }
    await app.send('Emulation.clearDeviceMetricsOverride');
  });
  await fait('sélection, puis Entrée : ces photos seules ; G, Annuler, la fin et le diaporama s’y tiennent ; la grille revient comme avant', async () => {
    const compteur = () => app.ev(`document.querySelector('#lbName .state span').textContent`), photo = () => app.ev('S.shots[S.lb].name');
    await app.ev('mark({ flag: 0 }, S.list.slice(3, 6))'); // la rafale, à trier de nouveau
    await enregistre();
    await app.ev('scrollPane(0)');
    for (const i of [3, 5, 7]) await app.clic(`.tile[data-i="${i}"] .check`);
    await image('8-selection');
    await app.touche('Enter');
    assert.deepEqual([await app.ev('S.shots.map(p => p.name)'), await photo(), await compteur()], [['A0004', 'A0006', 'A0008'], 'A0004', tr`${1} sur ${3} sélectionnée${'s'}`]);
    await image('8-selection-ouverte');
    // la flèche garde le zoom et sa place
    await app.touche(' ');
    await app.ev('Z.x = 20; Z.y = 10; applyZoom()');
    const zoom = await app.ev('[Z.z, Z.x, Z.y]');
    assert.ok(zoom[0] > 1);
    await app.touche('ArrowRight');
    assert.deepEqual([await photo(), await app.ev('[Z.z, Z.x, Z.y]')], ['A0006', zoom]);
    await app.touche('ArrowLeft');
    // G : A0005, de la même rafale mais pas montrée, reste à trier
    await app.touche('g');
    await enregistre();
    assert.deepEqual([await app.ev('S.list.slice(3, 6).map(p => p.flag)'), await photo()], [[1, 0, 2], 'A0008']);
    await app.touche('ArrowRight');
    assert.equal(await app.ev(`document.querySelector('#saidToast').textContent`), tr`Dernière photo : ${1} gardée${''}, ${1} à trier.`);
    await annule();
    assert.deepEqual([await app.ev('S.list.slice(3, 6).map(p => p.flag)'), await photo()], [[0, 0, 0], 'A0004']);
    await app.ev('show.on = true; slideStep(-1)');
    await app.jusqu(`S.shots[S.lb].name === 'A0008'`);
    await app.ev('stopShow()');
    await app.touche('Escape');
    const grille = () => app.ev(`[S.list.length, [...document.querySelectorAll('.tile.sel')].map(t => +t.dataset.i), S.sel.size, +document.activeElement.dataset.i]`);
    assert.deepEqual(await grille(), [8, [3, 5, 7], 3, 7]);
    // Espace : la photo encadrée, parmi toutes
    await app.touche(' ');
    assert.deepEqual([await photo(), await app.ev('S.shots.length')], ['A0008', 8]);
    await app.touche('Escape');
    // un clic sur la barre ne prend pas Entrée ; « Plus » donne le même geste
    await app.clic('#selKeep');
    await enregistre();
    await app.touche('Enter');
    assert.deepEqual([await app.ev('S.shots.map(p => p.flag)'), await compteur()], [[1, 1, 1], tr`${1} sur ${3} sélectionnée${'s'}`]);
    await app.touche('Escape');
    await annule();
    await app.clic('#selMore');
    await image('8-selection-plus');
    assert.ok((await app.ev(`ctx.querySelector('button').innerText`)).startsWith(tr('Ouvrir seulement ces photos')));
    await app.clic('#ctx button');
    assert.equal(await app.ev('S.shots.length'), 3);
    // une des photos disparaît du disque pendant ce temps : la marque est refusée, les autres restent seules
    await app.touche('ArrowRight');
    await renomme('plage/A0006.ARW', 'plage/A0066.ARW');
    await app.touche('x');
    await app.jusqu(`!saving && S.shoot.raws.some(p => p.name === 'A0066')`);
    await sleep(100);
    assert.deepEqual([await app.ev('S.shots.map(p => p.name)'), await photo(), await compteur()], [['A0004', 'A0008'], 'A0008', tr`${2} sur ${2} sélectionnée${'s'}`]);
    await app.touche('Escape');
    assert.deepEqual(await grille(), [8, [3, 7], 2, 7]);
    await app.touche('Escape');
    await renomme('plage/A0066.ARW', 'plage/A0006.ARW');
    await retour();
    await annule();
    assert.deepEqual(marques(), TRI);
  });
  await fait('thème de contraste de Windows : le filtre choisi, « Garder » et la photo cochée se voient', async () => {
    const fond = s => app.ev(`getComputedStyle(document.querySelector('${s}')).backgroundColor`);
    await app.send('Emulation.setEmulatedMedia', { features: [{ name: 'forced-colors', value: 'active' }] });
    assert.notEqual(await fond('[data-filter=all]'), await fond('[data-filter=kept]'));
    await app.ev('toggleSel(6)');
    assert.match(await app.ev(`getComputedStyle(document.querySelector('.tile.sel .marks'), '::after').border`), /^4px solid/);
    await image('8-contraste');
    await app.ev('clearSel(); openLb(0)');
    assert.notEqual(await fond('#lbKeep'), await fond('#lbRej'));
    await app.touche('Escape');
    await app.send('Emulation.setEmulatedMedia', { features: [] });
  });
  await fait('étoiles : touches, clic, sélection, annuler ; dans le .xmp du RAW, et rien d’autre n’y change', async () => {
    const xmp = n => path.join(photos, `plage/A000${n}.xmp`), lit = n => fs.existsSync(xmp(n)) ? fs.readFileSync(xmp(n), 'utf8') : null;
    const etoiles = n => { const t = lit(n); return t === null ? null : +/xmp:Rating="(.)"/.exec(t)[1]; };
    const lightroom = n => `<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Adobe XMP Core 7.0">\n <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">\n  <rdf:Description rdf:about=""\n    xmlns:xmp="http://ns.adobe.com/xap/1.0/"\n   xmp:Rating="${n}"\n   crs:Exposure2012="+0.35"\n   crs:HasSettings="True"/>\n </rdf:RDF>\n</x:xmpmeta>\n`;
    const montre = () => app.ev(`document.querySelectorAll('#lbStars .on').length`);
    // la plus petite fenêtre : rien ne sort de l'écran, rien n'est coupé
    const tient = async barre => {
      await app.send('Emulation.setDeviceMetricsOverride', { width: 704, height: 441, deviceScaleFactor: 2, mobile: false });
      await image(`etoiles-etroit-${barre.slice(1)}`);
      assert.deepEqual(await app.ev(`[...document.querySelectorAll('${barre} button')].filter(b => { const r = b.getBoundingClientRect(); return r.left < 0 || r.right > innerWidth || r.bottom > innerHeight || b.scrollWidth > b.clientWidth + 1; }).map(b => b.id || b.ariaLabel)`), []);
      await app.send('Emulation.clearDeviceMetricsOverride');
    };
    const raws = Object.fromEntries(fs.readdirSync(path.join(photos, 'plage')).filter(f => f.endsWith('.ARW')).map(f => [f, fs.readFileSync(path.join(photos, 'plage', f))]));
    fs.writeFileSync(xmp(1), lightroom(2));
    await app.ouvre('plage');
    await app.ev('reshow()');
    await onglet('raws');
    // photo ouverte : une touche, un clic, le même clic pour les enlever, Maj pour passer à la suivante
    await app.ev('openLb(0)');
    assert.equal(await montre(), 2);
    await app.touche('4');
    await enregistre();
    // toute première photo notée : comment les voir dans Lightroom, une seule fois
    await app.jusqu(`!document.querySelector('#toast').hidden`);
    assert.equal(await app.ev(`document.querySelector('#lrDlg').open`), false, 'rien ne s’ouvre par-dessus le tri');
    await app.clic('#toast button');
    await app.jusqu(`document.querySelector('#lrDlg').open`);
    await image('etoiles-lightroom');
    await app.send('Emulation.setDeviceMetricsOverride', { width: 704, height: 441, deviceScaleFactor: 2, mobile: false });
    await image('etoiles-lightroom-etroit');
    await app.send('Emulation.clearDeviceMetricsOverride');
    await app.touche('Escape');
    assert.deepEqual([await montre(), lit(1), await app.ev(`document.querySelector('#lrDlg').open || lb.hidden`)], [4, lightroom(4), false]);
    await app.clic('#lbStars [data-rate="3"]');
    await enregistre();
    assert.equal(etoiles(1), 3);
    await image('etoiles-photo');
    await tient('#lbDock');
    await app.clic('#lbStars [data-rate="3"]');
    await enregistre();
    assert.equal(etoiles(1), 0);
    await app.ev(`dispatchEvent(new KeyboardEvent('keydown', { key: 'é', code: 'Digit2' }))`); // clavier français, sans Maj
    await app.ev(`dispatchEvent(new KeyboardEvent('keydown', { key: '5', code: 'Digit5', shiftKey: true }))`);
    await enregistre();
    assert.deepEqual([etoiles(1), await app.ev('S.lb')], [5, 1]);
    await annule();
    assert.deepEqual([etoiles(1), await app.ev('S.lb')], [2, 0], 'annuler revient à la photo');
    // Lightroom les change pendant que la photo est ouverte : elles suivent, sans rien fermer
    // Planche au premier plan : la note arrive aussi, sans quitter la fenêtre
    fs.writeFileSync(xmp(1), lightroom(2));
    await app.jusqu(`S.shots[S.lb]?.stars===2 || S.list[0].stars===2`);
    fs.writeFileSync(xmp(1), lightroom(5));
    await app.ev(`dispatchEvent(new Event('focus'))`);
    await app.jusqu(`document.querySelectorAll('#lbStars .on').length === 5`);
    await app.touche('Escape');
    // une sélection, d'un coup ; ce qui a changé ailleurs entre-temps reste quand on annule
    await app.ev('clearSel(); [0, 1, 2].forEach(i => toggleSel(i))');
    await app.clic('#selStars [data-rate="3"]');
    await enregistre();
    assert.deepEqual([1, 2, 3, 4].map(etoiles), [3, 3, 3, null]);
    assert.equal(await app.ev(`document.querySelectorAll('#selStars .on').length`), 3);
    await image('etoiles-selection');
    await tient('#selbar');
    fs.writeFileSync(xmp(2), lightroom(1));
    await annule();
    assert.deepEqual([1, 2, 3].map(etoiles), [5, 1, 0]);
    // le filtre s'allume avec elles ; l'export montre celles de son RAW, et en donner à l'un en donne à l'autre
    await app.ev('clearSel()');
    assert.equal(await app.ev(`document.querySelector('#lrFilter').inert`), false);
    await onglet('exports');
    await app.ev(`rate(4, [S.list.find(p => p.name === 'A0002')])`);
    await enregistre();
    assert.deepEqual([etoiles(2), await app.ev(`S.shoot.raws.find(p => p.name === 'A0002').stars`)], [4, 4]);
    // un .xmp que Planche ne peut pas écrire : elle le dit, et l'écran montre ce qui est sur le disque
    fs.chmodSync(xmp(2), 0o444);
    await app.ev(`rate(1, [S.list.find(p => p.name === 'A0002')])`);
    await enregistre();
    assert.deepEqual([etoiles(2), await app.ev(`S.list.find(p => p.name === 'A0002').stars`)], [4, 4]);
    assert.match(await app.ev(`document.querySelector('#toast').textContent`), LANGUE === 'fr' ? /protégé en écriture/ : /write-protected/);
    await app.ev(`document.querySelector('#toast').hidden = true`);
    fs.chmodSync(xmp(2), 0o666);
    // annuler avec un .xmp protégé sur deux : l'autre photo est rendue, et le second essai ne parle que de celle qui restait
    await app.ev(`rate(2, S.shoot.raws.filter(p => ['A0001', 'A0002'].includes(p.name)))`);
    await enregistre();
    fs.chmodSync(xmp(2), 0o444);
    await annule();
    assert.deepEqual([1, 2].map(etoiles), [5, 2]);
    fs.chmodSync(xmp(2), 0o666);
    await annule();
    assert.deepEqual([1, 2].map(etoiles), [5, 4]);
    assert.match(await app.ev(`document.querySelector('#toast').textContent`), /^(Annulé : |Undone: )A0002\.$/);
    // menu du clic droit : la touche marche aussi menu ouvert
    await app.ev(`tileMenu({ x: 300, y: 300 }, document.querySelector('#grid .tile'))`);
    await image('etoiles-menu');
    await app.touche('1');
    await enregistre();
    assert.equal(etoiles(1), 1);
    for (const [f, avant] of Object.entries(raws)) assert.deepEqual(fs.readFileSync(path.join(photos, 'plage', f)), avant, f);
    assert.deepEqual(fs.readdirSync(path.join(photos, 'plage')).filter(f => !/^A000\d\.(ARW|xmp)$|^export$/.test(f)), []);
    assert.deepEqual(marques(), TRI, 'ni favori ni tri n’ont bougé');
    // Lightroom ouvert (un programme de Windows à son nom) : le rappel d'« Actualiser » vient une fois, et revient avec le retour dans Planche
    const programme = nom => {
      const faux = path.join(fs.mkdtempSync(path.join(base, 'lr-')), nom);
      fs.copyFileSync(path.join(process.env.SystemRoot, 'System32/ping.exe'), faux);
      return spawn(faux, ['-n', '600', '127.0.0.1'], { stdio: 'ignore' });
    };
    const marches = () => app.ev(`['#lrCloud', '#lrClassic'].map(s => !document.querySelector(s).hidden)`);
    const ouvert = programme('lightroom.exe');
    try {
      const rappel = () => app.ev(`!document.querySelector('#toast').hidden && /actualisez-y le dossier|refresh the folder/.test(document.querySelector('#toast').textContent)`);
      const note = async (n, i) => { await app.ev(`document.querySelector('#toast').hidden = true; rate(${n}, ${i}.map(i => S.list[i]))`); await enregistre(); return rappel(); };
      await app.ev(`dispatchEvent(new Event('focus'))`);
      await onglet('raws');
      await app.ev('openLb(0)');
      assert.equal(await note(4, '[0]'), true);
      await image('etoiles-rappel');
      await app.clic('#toast button');
      assert.equal(await app.ev(`document.querySelector('#lrDlg').open`), true);
      assert.deepEqual(await marches(), [true, false], 'la seule marche de Lightroom');
      await image('etoiles-lightroom-seul');
      await app.clic('#lrDlg .btn');
      assert.equal(await note(5, '[0]'), false, 'une seule fois');
      await app.touche('Escape');
      await app.ev(`dispatchEvent(new Event('focus'))`);
      assert.equal(await note(2, '[0, 1, 2]'), true);
      await image('etoiles-rappel-selection');
      await app.clic('#toast button');
      await enregistre();
      assert.equal(etoiles(1), 5, 'le même message garde « Annuler »');
      await app.ev(`document.querySelector('#toast').hidden = true`);
    } finally {
      ouvert.kill();
    }
    // Lightroom Classic (le même nom, à une majuscule près) : son propre rappel, sa propre marche
    const classic = programme('Lightroom.exe');
    try {
      await app.ev(`dispatchEvent(new Event('focus')); rate(3, [S.list[0]])`);
      await app.jusqu(`/Lightroom Classic/.test(document.querySelector('#toast:not([hidden])')?.textContent)`);
      await app.clic('#toast button');
      assert.deepEqual(await marches(), [false, true], 'la seule marche de Classic');
      await image('etoiles-classic');
      await app.clic('#lrDlg .btn');
      await app.ev(`document.querySelector('#toast').hidden = true`);
    } finally {
      classic.kill();
    }
    for (const n of [1, 2, 3]) fs.rmSync(xmp(n));
    await app.ev(`gestures.length = 0; dispatchEvent(new Event('focus'))`);
    await app.jusqu(`inPage().every(p => !p.stars)`);
    await onglet('raws');
  });
  await fait('« Ouvrir dans Lightroom » : le bouton et « Plus » ouvrent la collection affichée, seulement si Lightroom est installé', async () => {
    // Lightroom lui-même n'est pas lancé : la commande est remplacée par sa réponse
    await app.ev(`{ window.vraiCall = call; window.ouvertes = []; window.ailleurs = 0; window.tourne = false; restarred.clear();
      call = (n, a) => n === 'open_lightroom' ? (ouvertes.push(a.rel), Promise.resolve({ classic: false, running: tourne, folder: 'plage', elsewhere: ailleurs })) : vraiCall(n, a);
      S.shoot.lightroom = false; drawHead(S.shoot); scrollPane(0); }`);
    const message = () => app.ev(`document.querySelector('#toast').firstChild.data`);
    try {
      assert.equal(await app.ev(`!!document.querySelector('.inLr') || toolsMenu().some(m => m.text === 'Ouvrir dans Lightroom')`), false);
      await app.ev('S.shoot.lightroom = true; drawHead(S.shoot)');
      await image('ouvrir-lightroom');
      await app.clic('.head .inLr');
      await app.jusqu('ouvertes.length === 1');
      assert.equal(await message(), `${tr`« ${'plage'} » s’ouvre dans Lightroom…`} ${tr('S’il s’ouvre sans vos photos, cliquez de nouveau.')}`);
      await app.ev('ailleurs = 1; tourne = true');
      await app.clic('.tools .plus');
      await app.ev(`[...ctx.querySelectorAll('button')].find(b => b.textContent === ${JSON.stringify(tr('Ouvrir dans Lightroom'))}).click()`);
      await app.jusqu('ouvertes.length === 2');
      assert.ok((await message()).endsWith(tr`Il n’ouvre qu’un dossier à la fois. Dans d’autres dossiers : ${'1 photo'}.`));
      assert.deepEqual(await app.ev('ouvertes'), ['plage', 'plage']);
      // étoiles changées, Lightroom déjà ouvert : le rappel d'actualiser, une seule fois
      const rappel = tr('Actualisez-y le dossier avant de retoucher : il peut encore montrer les anciennes étoiles, et les remettre.');
      await app.ev(`tipped = true; ailleurs = 0; rate(2, [S.shoot.raws[0]])`);
      await enregistre();
      await app.clic('.head .inLr');
      await app.jusqu('ouvertes.length === 3');
      assert.ok((await message()).endsWith(rappel));
      await app.clic('#toast button');
      assert.equal(await app.ev(`document.querySelector('#lrDlg').open && document.querySelector('#lrClassic').hidden`), true);
      await app.clic('#lrDlg .btn');
      await app.clic('.head .inLr');
      await app.jusqu('ouvertes.length === 4');
      assert.ok(!(await message()).endsWith(rappel));
      await annule();
    } finally {
      await app.ev(`call = vraiCall; document.querySelector('#toast').hidden = true`);
      await retour();
    }
  });
  await fait('« Ouvrir dans LightCraft » : le bouton et « Plus », seulement s’il est installé ; ce que dit chaque réponse', async () => {
    // LightCraft lui-même n'est pas lancé : la commande est remplacée par sa réponse
    await app.ev(`{ window.vraiCall = call; window.ouvertes = []; window.reponse = { running: false, rated: 0, kept: 0, elsewhere: 0, failed: false };
      call = (n, a) => n === 'open_lightcraft' ? (ouvertes.push(a.rel), Promise.resolve(reponse)) : vraiCall(n, a);
      S.shoot.lightcraft = false; drawHead(S.shoot); scrollPane(0); }`);
    const message = () => app.ev(`document.querySelector('#toast').firstChild.data`);
    const ouvre = tr('La collection s’ouvre dans LightCraft…');
    const clique = async (reponse, attendu) => {
      await app.ev(`Object.assign(reponse, { running: false, rated: 0, kept: 0, elsewhere: 0, failed: false }, ${JSON.stringify(reponse)}); ouvertes.length = 0`);
      await app.clic('.head .inLc');
      await app.jusqu('ouvertes.length === 1');
      assert.equal(await message(), attendu);
    };
    try {
      assert.equal(await app.ev(`!!document.querySelector('.inLc') || toolsMenu().some(m => m.text === 'Ouvrir dans LightCraft')`), false);
      await app.ev('S.shoot.lightcraft = S.shoot.lightroom = true; drawHead(S.shoot)');
      await image('ouvrir-lightcraft');
      await clique({}, ouvre);
      await clique({ rated: 1 }, `${ouvre} ${tr`Étoiles mises à jour : ${'1 photo'}.`}`);
      await clique({ kept: 1 }, `${ouvre} ${tr`LightCraft a déjà d’autres étoiles, et les garde : ${'1 photo'}.`}`);
      await clique({ elsewhere: 1 }, `${ouvre} ${tr`LightCraft a déjà les mêmes photos dans un autre dossier, et ne les ajoute pas ici : ${'1 photo'}.`}`);
      await clique({ failed: true }, `${ouvre} ${tr('Les étoiles des photos qu’il a déjà n’ont pas pu être mises à jour.')}`);
      await clique({ running: true }, tr('LightCraft est déjà ouvert et ne peut rien recevoir. Fermez-le, puis cliquez de nouveau : la collection et ses étoiles s’y ouvriront.'));
      await app.clic('.tools .plus');
      await app.ev(`[...ctx.querySelectorAll('button')].find(b => b.textContent === ${JSON.stringify(tr('Ouvrir dans LightCraft'))}).click()`);
      await app.jusqu('ouvertes.length === 2');
      assert.deepEqual(await app.ev('ouvertes'), ['plage', 'plage']);
    } finally {
      await app.ev(`call = vraiCall; document.querySelector('#toast').hidden = true`);
      await retour();
    }
  });
  await fait('« Trier par » : récentes, anciennes, étoiles ; retenu, suivi à la fermeture de la photo, favoris à part', async () => {
    const noms = () => app.ev('S.list.map(p => p.name)');
    const trie = async (texte, bouton = '.tools .sort') => {
      await app.clic(bouton);
      await app.ev(`[...ctx.querySelectorAll('button')].find(b => b.textContent === ${JSON.stringify(tr(texte))}).click()`);
      assert.match(await app.ev(`document.querySelector('.tools .sort').title`), new RegExp(tr(texte)));
    };
    const avant = await noms();
    await app.clic('.tools .sort');
    await image('trier-menu');
    assert.deepEqual(await app.ev(`[...ctx.querySelectorAll('button')].map(b => b.ariaChecked)`), ['false', 'true', 'false']);
    await app.touche('Escape');
    await trie('Les plus récentes d’abord');
    assert.deepEqual(await noms(), avant.toReversed());
    await app.ev('reshow()');
    assert.deepEqual(await noms(), avant.toReversed(), 'retenu');
    await onglet('exports');
    const recents = await noms();
    await trie('Les plus anciennes d’abord');
    assert.deepEqual(await noms(), recents.toReversed());
    await onglet('raws');
    assert.deepEqual(await noms(), avant);
    // par étoiles : à égalité, l'ordre de prise de vue ; la photo notée ne bouge qu'une fois refermée
    await trie('Nombre d’étoiles');
    assert.deepEqual(await noms(), avant);
    await app.ev('openLb(4)');
    await app.touche('5');
    await enregistre();
    assert.deepEqual([await app.ev('S.lb'), await noms()], [4, avant]);
    await app.touche('Escape');
    const parEtoiles = [avant[4], ...avant.filter((_, i) => i !== 4)];
    assert.deepEqual(await noms(), parEtoiles);
    // la rafale 3-4-5 est coupée : Bas avance quand même, Haut revient
    await app.ev('openLb(4)');
    await app.touche('ArrowDown');
    assert.equal(await app.ev('S.lb'), 6);
    await app.touche('ArrowUp');
    assert.equal(await app.ev('S.lb'), 4);
    await app.touche('Escape');
    // sans heure lue : à la fin, dans les deux sens
    assert.deepEqual(await app.ev(`['old', 'new'].map(by => { localStorage.sort = by; return sortPhotos([{ name: 'sans', files: {} }, { name: 'a', files: {}, date: '2026:01:01 10:00:00' }, { name: 'b', files: {}, date: '2026:01:01 11:00:00' }]).map(p => p.name).join(' '); })`), ['a b sans', 'b a sans']);
    await app.ev(`localStorage.removeItem('sort'); drawGrid()`);
    await annule();
    fs.rmSync(path.join(photos, 'plage', `${avant[4]}.xmp`), { force: true });
    // favoris : par collection, tant qu'on ne choisit pas autre chose
    await app.ev(`location.hash = '#/favoris'`);
    await app.jusqu(`document.body.dataset.view==='favs' && document.querySelectorAll('.tile').length===2`);
    const favoris = await noms();
    await app.clic('.tools .sort');
    assert.equal(await app.ev(`ctx.querySelector('[aria-checked=true]').textContent`), tr('Collection'));
    await image('trier-favoris');
    await app.touche('Escape');
    await trie('Les plus récentes d’abord');
    const dates = await app.ev('S.list.map(p => p.date)');
    assert.ok(dates[0] >= dates[1]);
    await trie('Collection');
    assert.deepEqual([await noms(), await app.ev('localStorage.sort ?? null')], [favoris, null]);
    await app.ev(`localStorage.removeItem('sortFavs')`);
    await app.ouvre('plage');
    await onglet('raws');
    assert.deepEqual([await noms(), marques()], [avant, TRI]);
  });
  await fait('étoiles et menus : une photo sortie du filtre d’étoiles quitte la grille ; d’un menu à l’autre en un clic ; les chiffres dans le menu', async () => {
    await app.ev('rate(3, S.list.slice(0, 2))');
    await enregistre();
    await app.clic('.lrFilter [data-stars="3"]');
    assert.equal(await app.ev('S.list.length'), 2);
    await app.ev('openLb(0)');
    const etoiles = async k => { await app.touche(k); await enregistre(); return app.ev('S.shots[S.lb].stars'); };
    assert.deepEqual([await etoiles('4'), await etoiles('4'), await etoiles('1')], [4, 0, 1], 'la même touche les enlève');
    await app.touche('Escape');
    assert.deepEqual(await app.ev('[S.list.map(p => p.name), document.activeElement.dataset.i]'), [['A0002'], '0']);
    // au menu aussi, la même touche pose ses étoiles puis les enlève ; 0 les enlève
    const auMenu = async k => { await app.ev(`document.querySelector('.tile').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 300, clientY: 300 }))`); await app.touche(k); await enregistre(); return app.ev(`[S.list[0].stars, ctx.matches(':popover-open')]`); };
    assert.deepEqual([await auMenu('5'), await auMenu('5'), await auMenu('4'), await auMenu('0')], [[5, false], [0, false], [4, false], [0, false]]);
    await app.clic('.tools .sort');
    await app.clic('.tools .plus');
    assert.deepEqual(await app.ev(`[ctx.matches(':popover-open'), !!ctx.querySelector('[role=menuitemradio]')]`), [true, false], '« Plus » remplace « Trier par »');
    await app.clic('.tools .plus');
    assert.equal(await app.ev(`ctx.matches(':popover-open')`), false);
    await app.ev(`document.querySelector('.tile').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 300, clientY: 300 }))`);
    await app.clic('.tools .plus');
    assert.equal(await app.ev(`ctx.querySelector('button').innerText.startsWith(${JSON.stringify(tr('Planche-contact…'))})`), true, 'le clic droit lui laisse aussi la place');
    await app.clic('.tools .plus');
    for (let i = 0; i < 8; i++) await annule();
    for (const n of [1, 2]) fs.rmSync(path.join(photos, `plage/A000${n}.xmp`), { force: true });
    await app.ev(`gestures.length = 0; dispatchEvent(new Event('focus'))`);
    await app.jusqu('inPage().every(p => !p.stars)');
    await onglet('raws');
    assert.deepEqual([await app.ev('S.minStars'), marques()], [0, TRI]);
  });
  await fait('touches des autres logiciels : Z zoome ; T, et 6 à 9, rappellent celles de Passevue', async () => {
    const message = () => app.ev(`document.querySelector('#toast').hidden ? '' : document.querySelector('#toast').textContent`);
    const oublie = () => app.ev(`document.querySelector('#toast').hidden = true`);
    await oublie();
    await app.ev('openLb(2)');
    await app.touche('z');
    assert.ok(await app.ev('Z.z > 1'));
    await app.touche('z');
    assert.equal(await app.ev('Z.z'), 1);
    for (const k of ['6', '9', 't']) {
      await app.touche(k);
      assert.match(await message(), LANGUE === 'fr' ? /P garde/ : /P keeps/, k);
      await oublie();
    }
    await app.ev(`dispatchEvent(new KeyboardEvent('keydown', { key: 'è', code: 'Digit7' }))`); // clavier français, sans Maj
    assert.match(await message(), LANGUE === 'fr' ? /P garde/ : /P keeps/);
    await oublie();
    await app.ev(`dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', code: 'Numpad6' }))`); // pavé sans « Verr num »
    assert.deepEqual([await message(), await app.ev('S.lb')], ['', 3], 'le pavé numérique garde ses flèches');
    await app.touche('Escape');
    assert.deepEqual(marques(), TRI);
  });
  await fait('recherche : œ, apostrophe, numéros avec extension ; Ctrl+P depuis le champ', async () => {
    const cherche = texte => app.ev(`(() => { const q = document.querySelector('#q'); q.value = ${JSON.stringify(texte)}; q.dispatchEvent(new Event('input')); return S.list.map(p => p.name); })()`);
    for (const [texte, n] of [['A0003.ARW', 1], ['0003/0004', 2], ['#0003', 1], ['A0003.ARW, A0004.arw A0005', 3], ['0003.', 1], ['A0003-A0004', 0]]) assert.equal((await cherche(texte)).length, n, texte);
    await cherche('0003 0004');
    await app.ev(`window.imprimees = 0; window.print = () => { imprimees = document.querySelectorAll('#sheet figure').length; }; document.querySelector('#q').focus()`);
    await app.touche('p', { ctrl: true });
    await app.jusqu('imprimees === 2', 5000);
    await app.ev(`dispatchEvent(new Event('afterprint'))`);
    // un clic sur un filtre rend les touches au tri : P ne s'écrit pas dans le champ
    await app.clic('[data-filter=kept]');
    assert.equal(await app.ev(`document.activeElement.id === 'q'`), false);
    await app.clic('[data-filter=all]');
    await cherche('');
    await app.ev(`document.querySelector('#q').blur()`);
    assert.deepEqual(await app.ev(`['Cœur d’été', 'ŒUVRE', 'Noël'].map(fold)`), ["coeur d'ete", 'oeuvre', 'noel']);
  });
  await fait('barre du bas : « Plus » s’ouvre et se referme ; rien n’y bouge d’un onglet ou d’un filtre à l’autre ; panneaux ; place gardée', async () => {
    const ouvert = () => app.ev(`ctx.matches(':popover-open')`), taille = (width, height = 900) => app.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
    const choix = async texte => { await app.ev(`[...ctx.querySelectorAll('button')].find(b => b.textContent.startsWith(${JSON.stringify(texte)})).click()`); assert.equal(await ouvert(), false); };
    const plus = '.tools .plus';
    await app.clic(plus);
    await image('7-plus');
    await app.clic(plus);
    assert.equal(await ouvert(), false);
    // d'un onglet à l'autre, avec « Gardées », avec une sélection, ni la barre ni l'en-tête ne bougent
    const barre = () => app.ev(`[...document.querySelectorAll('.head h1, .head .tabs button, .head .line, .tools, .tools > *, .tools .tool:not(#selNone), .tools .btn, #size')].map(e => { const r = e.getBoundingClientRect(); return [e.id || e.dataset.tab || e.ariaLabel || e.className, r.x, r.y, r.width, r.height].join(' '); })`);
    for (const width of [2200, 1500, 1100, 720]) {
      await taille(width);
      await sleep(200);
      const vues = [];
      for (const [tab, filtre, choisies] of [['raws', 'all'], ['exports', 'all'], ['exports', 'kept'], ['raws', 'kept'], ['raws', 'all', true]]) {
        await onglet(tab);
        await app.ev(`document.querySelector('[data-filter=${filtre}]').click()`);
        assert.equal(await app.ev(`document.querySelector('#expFilter').inert`), tab === 'exports');
        if (choisies) await app.ev('selectAll()');
        vues.push(await barre());
        await image(`barre-${width}-${tab}-${filtre}${choisies ? '-selection' : ''}`);
      }
      for (const vue of vues) assert.deepEqual(vue, vues[0], `barre à ${width}`);
      await app.ev('clearSel()');
    }
    // le bouton d'un panneau le ferme, puis le rouvre ; la photo du haut reste en haut
    await taille(1100, 520);
    await sleep(200);
    await app.ev('scrollPane(1e5)');
    await sleep(200);
    const haut = () => app.ev('eye?.el.dataset.i'), avant = await haut();
    assert.ok(avant > 0);
    await app.clic('[data-panel=albums]');
    await sleep(200);
    assert.equal(await app.ev(`document.querySelector('#albums').checkVisibility()`), false);
    await app.clic('[data-panel=albums]');
    await sleep(200);
    assert.deepEqual([await app.ev(`document.querySelector('#albums').checkVisibility()`), await haut()], [true, avant]);
    await app.send('Emulation.clearDeviceMetricsOverride');
    await sleep(200);
    await app.ev('scrollPane(0)');
    // grille carrée, et retour
    await app.clic('[data-mode=square]');
    await image('7-grille-carree');
    assert.equal(await app.ev(`new Set([...document.querySelectorAll('.tile')].map(t => t.offsetWidth + 'x' + t.offsetHeight)).size`), 1);
    await app.clic('[data-mode=photo]');
    await app.clic('[data-exp=no]');
    assert.equal(await app.ev('S.list.length'), 6);
    await app.clic('#shown [data-do=noFilters]');
    assert.equal(await app.ev('S.list.length'), 8);
    // au clavier : Entrée ouvre, les flèches vont d'une ligne à l'autre, Échap rend le focus au bouton
    await app.ev(`document.querySelector('${plus}').focus()`);
    await app.touche('Enter');
    await app.touche('ArrowDown');
    assert.ok((await app.ev('document.activeElement.textContent')).startsWith(tr('Chercher des numéros de photo')));
    await app.touche('Escape');
    assert.deepEqual([await ouvert(), await app.ev(`document.activeElement.matches('${plus}')`)], [false, true]);
    // sélection
    await app.ev('toggleSel(6)');
    await app.touche('a', { ctrl: true });
    assert.equal(await app.ev('S.sel.size'), 8);
    await app.touche('Escape');
    // photo ouverte : le menu du bouton et celui du clic droit sont le même
    await app.ev('openLb(6)');
    await app.clic('#lbMore');
    const lignes = await app.ev('ctx.innerText');
    await app.touche('Escape');
    assert.equal(await app.ev('!lb.hidden'), true, 'Échap ferme le menu, pas la photo');
    await app.ev(`document.querySelector('#stage').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 300, clientY: 300 }))`);
    assert.equal(await app.ev('ctx.innerText'), lignes);
    await choix(tr('Montrer les informations'));
    assert.equal(await app.ev('S.info'), true);
    await app.touche('i');
    await app.touche('?');
    assert.equal(await app.ev(`document.querySelector('#helpDlg').open`), true);
    await image('7-aide');
    await app.touche('p');
    await app.touche('Escape');
    assert.deepEqual(await app.ev(`[document.querySelector('#helpDlg').open, lb.hidden]`), [false, false]);
    await app.touche('Escape');
    // une rafale ajoute ses gestes en tête du menu
    await app.ev('openLb(3)');
    await app.clic('#lbMore');
    assert.ok((await app.ev(`ctx.innerText.replace(/\\s+/g, ' ')`)).startsWith(`${tr`Rafale, photo ${1} sur ${3}`} ${tr('Garder celle-ci, rejeter les autres')}`));
    await app.touche('Escape');
    await app.touche('Escape');
    assert.deepEqual(marques(), TRI);
  });
  await fait('Favoris : les nombres suivent le tri ; vide, plus rien d’inutile ; planche-contact sans photo', async () => {
    await app.ev(`location.hash = '#/favoris'`);
    await app.jusqu(`document.body.dataset.view==='favs' && document.querySelectorAll('.tile').length===2`);
    const nombre = () => app.ev(`document.querySelector('#favCount').textContent`);
    assert.match(await nombre(), /^2 photos/);
    await app.ev('mark({ fav: false }, [S.list[0]])');
    assert.match(await nombre(), /^1 photo,/);
    await app.ev('mark({ fav: false }, [S.list[1]])');
    await enregistre();
    await app.ev(`location.hash = '#/'`);
    await app.jusqu(`document.body.dataset.view==='home'`);
    await app.ev(`location.hash = '#/favoris'`);
    await app.jusqu(`!!document.querySelector('.noFavs')`);
    assert.deepEqual(await app.ev(`[document.querySelector('.noFavs a').checkVisibility(), document.querySelector('#lrFilter').inert]`), [true, true]);
    assert.equal(await nombre(), '');
    await image('8-aucun-favori');
    await app.touche('p', { ctrl: true });
    assert.ok((await app.ev(`document.querySelector('#toast:not([hidden])').textContent`)).startsWith(tr('Aucune photo à mettre sur la planche-contact.')));
    await annule();
    await annule();
    assert.deepEqual(marques(), TRI);
    await app.ouvre('plage');
    await onglet('raws');
  });
  await fait('copie du tri : enregistrée, reprise ; un mauvais fichier ne change rien ; une autre version passe', async () => {
    const copie = path.join(base, 'copie.json'), copies = () => fs.readdirSync(data, { recursive: true }).filter(f => f.includes('avant reprise'));
    const boite = fichier => app.ev(`window.vraiCall ??= call; call = (c, a) => c === 'pick_copy' ? Promise.resolve(${JSON.stringify(fichier)}) : vraiCall(c, a); 0`);
    const dit = attendu => app.jusqu(`document.querySelector('#setSaid').textContent.includes(${JSON.stringify(attendu)})`);
    await boite(copie);
    await app.clic('#setBtn');
    await app.clic('#setSave');
    await dit(tr`Copie enregistrée : ${'copie.json'}`);
    assert.deepEqual(JSON.parse(fs.readFileSync(copie, 'utf8')), app.etat());
    await app.ev(`mark({ flag: 2 }, S.shoot.raws)`);
    await enregistre();
    const avant = marques();
    for (const mauvais of ['', '{}', '{"photos":[1]}', 'une lettre']) {
      const fichier = path.join(base, 'mauvais.json');
      fs.writeFileSync(fichier, mauvais);
      await boite(fichier);
      await app.clic('#setBack');
      await dit(LANGUE === 'fr' ? 'Rien n\'a changé' : 'Nothing has changed');
      assert.equal(await app.ev(`document.querySelector('#backDlg').open`), false);
    }
    assert.deepEqual([marques(), copies()], [avant, []]);
    await image('9-copie-refusee');
    // une version plus récente a écrit des champs que celle-ci ne connaît pas
    const recente = { ...JSON.parse(fs.readFileSync(copie, 'utf8')), langue: 'en' };
    recente.photos['plage/A0001.ARW'].note = 4;
    fs.writeFileSync(copie, JSON.stringify(recente));
    await boite(copie);
    await app.clic('#setBack');
    await app.jusqu(`document.querySelector('#backDlg').open`);
    await image('9-reprendre');
    await app.touche('Escape');
    assert.deepEqual(marques(), avant, 'annuler ne reprend rien');
    await app.clic('#setBack');
    await app.jusqu(`document.querySelector('#backDlg').open`);
    await app.clic('#backDlg [value=ok]');
    await app.jusqu(`!document.querySelector('dialog[open]') && S.shoot?.raws[6].flag===0`);
    assert.deepEqual(marques(), TRI);
    assert.deepEqual([app.etat().langue, app.etat().photos['plage/A0001.ARW'].note, app.etat().root], ['en', 4, photos]);
    assert.equal(copies().length, 1);
    const garde = JSON.parse(fs.readFileSync(path.join(data, copies()[0]), 'utf8'));
    assert.equal(garde.photos['plage/A0008.ARW'].flag, 2, 'le tri remplacé est mis de côté');
    await annule();
    assert.deepEqual(marques(), TRI, 'Ctrl+Z ne vise plus les marques d’avant');
  });
  await fait('miniatures : place prise, vidées, refaites en les regardant', async () => {
    const cache = path.join(data, 'cache');
    await app.jusqu(`document.querySelector('#pill').hidden`);
    await app.clic('#setBtn');
    await app.jusqu(`!document.querySelector('#setClear').disabled`);
    await app.clic('#setClear');
    await app.jusqu(`document.querySelector('#setClear').disabled`);
    assert.deepEqual(fs.readdirSync(cache), []);
    await app.touche('Escape');
    await accueil();
    await app.ouvre('soirée');
    await app.jusqu(`[...document.querySelectorAll('.tile img')].every(i => i.naturalWidth)`);
    await app.ouvre('plage');
    await onglet('raws');
  });
  await fait('Ctrl+Z : tout rejeter puis annuler, deux gestes de suite, une rafale entière par le bouton', async () => {
    await app.touche('a', { ctrl: true });
    await app.touche('x');
    await enregistre();
    assert.equal(Object.values(marques()).filter(m => m[0] === '2').length, 8);
    await app.touche('f');
    await enregistre();
    await annule();
    await annule();
    assert.deepEqual(marques(), TRI);
    await app.touche('Escape');
    for (const i of [3, 4, 5]) await app.ev(`mark({ flag: 0 }, [S.list[${i}]])`);
    await app.ev('openLb(4)');
    await app.touche('g');
    await enregistre();
    assert.equal(marques()['plage/A0004.ARW'], '2');
    await image('annuler');
    await app.clic('#toast button');
    await enregistre();
    assert.equal(await app.ev('S.list[S.lb].name'), 'A0005', 'la photo du geste annulé est remontrée');
    assert.equal(marques()['plage/A0004.ARW'], undefined);
    await app.touche('Escape');
    for (let i = 0; i < 3; i++) await annule();
    assert.deepEqual(marques(), TRI);
  });
  await fait('page d’import : ni touche de tri ni Ctrl+Z ; au retour, Ctrl+Z annule encore', async () => {
    await app.ouvre('plage');
    await onglet('raws');
    await app.ev('openLb(6)');
    await app.touche('p');
    await enregistre();
    const avant = marques();
    assert.notDeepEqual(avant, TRI);
    await app.ev(`location.hash='#/importer'`);
    await app.jusqu(`document.body.dataset.view==='import' && document.querySelector('#impDays .empty')`);
    for (const k of ['x', 'f', 'u', 'g']) await app.touche(k);
    await annule();
    assert.equal(await app.ev('document.body.dataset.view'), 'import');
    assert.deepEqual(marques(), avant);
    // fenêtre fermée pendant un import : la question parle d'import ; pendant une copie, de copie
    const question = () => app.ev(`askClose(); { const d = document.querySelector('#closeDlg'), t = d.innerText; d.close(''); t }`);
    await app.ev(`document.querySelector('#impRun').showModal()`);
    const pendant = await question();
    assert.ok(pendant.startsWith(tr('Un import est en cours')));
    assert.doesNotMatch(pendant, /cop[iy]/);
    await app.ev(`document.querySelector('#impRun').close()`);
    assert.match(await question(), LANGUE === 'fr' ? /^Une copie est en cours[^]*déjà copiées/ : /^A copy is in progress[^]*already copied/);
    await app.ouvre('plage');
    await onglet('raws');
    await annule();
    assert.deepEqual(marques(), TRI);
  });
  await fait('Ctrl+Z ne touche pas à ce qu’une autre fenêtre a trié depuis', async () => {
    const autre = await demarre({ data, exe, port: PORT + 1, webview: 'webview2' });
    try {
      await app.ev(`mark({ flag: 1 }, S.list.slice(6, 8))`);
      await autre.ouvre('plage');
      await autre.ev(`mark({ flag: 2 }, [S.shoot.raws[7]])`);
      await annule();
      assert.deepEqual(marques(), { ...TRI, 'plage/A0008.ARW': '2' });
      assert.equal(await app.ev('S.list[7].flag'), 2, 'l’écran montre le tri de l’autre fenêtre');
      await autre.touche('z', { ctrl: true });
      await autre.jusqu('!saving && !gestures.length');
      assert.deepEqual(marques()['plage/A0008.ARW'], '1', 'chaque fenêtre rend l’état qu’elle a trouvé');
      await app.ev(`mark({ flag: 0 }, [S.list[7]])`);
    } finally {
      await autre.ferme();
    }
    assert.deepEqual(marques(), TRI);
  });
  await fait('touche tenue : un seul geste ; la flèche, elle, avance', async () => {
    await app.ev('openLb(6)');
    await app.touche('p', { shift: true, tenue: 800 });
    await enregistre();
    assert.deepEqual(marques(), { ...TRI, 'plage/A0007.ARW': '1' });
    await app.ev('step(-7)');
    await app.touche('ArrowRight', { tenue: 1000 });
    assert.equal(await app.ev('S.lb'), 7);
    await app.touche('Escape');
    await annule();
  });
  await fait('P vise la photo encadrée, puis la souris dès qu’elle bouge ; double-clic : la bonne photo', async () => {
    await app.clic('.tile[data-i="1"]');
    for (let i = 0; i < 5; i++) await app.touche('ArrowRight');
    await app.survole('#lb .stage'); // bougée sur la photo ouverte : au retour, c'est encore la photo encadrée qui compte
    await app.touche('Escape');
    await sleep(300);
    await app.touche('p');
    await app.survole('.tile[data-i="7"]');
    await app.touche('p');
    await enregistre();
    assert.deepEqual(marques(), { ...TRI, 'plage/A0007.ARW': '1', 'plage/A0008.ARW': '1' });
    await annule();
    await annule();
    await app.clic('.tile[data-i="2"]', { double: 110 });
    assert.deepEqual(await app.ev('[lb.hidden, S.list[S.lb].name, Z.z]'), [false, 'A0003', 1]);
    await app.touche('Escape');
    await enregistre();
    assert.deepEqual(marques(), TRI);
  });
  await fait('page lente, puis une autre demandée : la dernière demandée reste', async () => {
    await app.ev(`{ const c = call; call = async (n, a) => { const r = await c(n, a); if (n === 'get_shoot') { call = c; await new Promise(f => setTimeout(f, 700)); } return r; }; }
      location.hash = '#/s/' + encodeURIComponent('soirée')`);
    await sleep(150);
    await app.ev(`location.hash = '#/favoris'`);
    await sleep(1000);
    assert.equal(await app.ev('document.body.dataset.view'), 'favs');
    await app.ouvre('plage');
    await onglet('raws');
  });
  await fait('renommer, sans perdre l’onglet, le filtre ni la sélection', async () => {
    await app.ev(`document.querySelector('[data-filter=kept]').click(); toggleSel(1)`);
    await app.ev(`openEdit('title'); document.querySelector('#editDlg [name=title]').value='La mer'; document.querySelector('#editDlg [value=ok]').click()`);
    await app.jusqu(`S.shoot?.title==='La mer'`);
    assert.deepEqual(await app.ev(`[S.tab, S.filter, [...S.sel], document.querySelectorAll('.tile.sel').length]`), ['raws', 'kept', ['plage/A0004.ARW'], 1]);
    await app.ev('clearSel()');
  });
  await fait('autre dossier de photos : aucune marque ; retour : toutes', async () => {
    await accueil();
    assert.equal(await app.ev(`(async () => { const avant = seen; reading++; await refreshIfChanged(); reading--; return seen === avant; })()`), true, 'retour dans la fenêtre pendant une lecture : rien');
    await choisit(autres);
    await app.ev(`{ const c = call; call = async (n, a) => { if (n === 'set_root') { call = c; await new Promise(f => setTimeout(f, 700)); } return c(n, a); }; } document.querySelector('#folder').click()`);
    await app.jusqu(`!!document.querySelector('.welcome.reading') && !document.querySelector('.welcome .btn')`, 600);
    await app.jusqu(`S.home?.root===${JSON.stringify(autres)} && document.body.dataset.view==='home' && !document.querySelector('.reading')`);
    await app.ouvre('plage');
    assert.equal(await app.ev(`S.shoot.raws.some(p=>p.flag||p.fav) || S.shoot.title==='La mer'`), false);
    await accueil();
    await change(photos);
    assert.deepEqual(marques(), TRI);
    assert.equal(await app.ev(`S.home.shoots.find(s=>s.rel==='plage').title`), 'La mer');
  });
  await fait('dossier d’une seule collection : elle s’ouvre aussitôt ; RAW illisibles, format non lu', async () => {
    await choisit(seul);
    await app.ev(`document.querySelector('#folder').click()`);
    await app.jusqu(`document.body.dataset.view==='shoot' && S.shoot.rel===''`);
    assert.equal(await app.ev('S.shoot.title'), 'Baptême');
    await annule();
    assert.equal(await app.ev(`document.querySelector('#toast').textContent`), tr('Rien à annuler.'), 'les gestes de l’autre dossier photo sont oubliés');
    await onglet('raws');
    await app.jusqu(`document.querySelectorAll('.tile.unreadable').length===1 && document.querySelector('.tile img').naturalWidth>0`);
    await image('4-illisibles');
    await app.ev('openLb(0)');
    await app.jusqu(`S.alt && document.querySelector('#lbImg').naturalWidth>0`);
    await app.touche('p');
    await enregistre();
    assert.equal(marques()['IMG_1.CR3'], '1');
    await app.touche('u');
    await enregistre();
    await app.touche('Escape');
    await accueil();
    assert.match(await app.ev(`document.querySelector('.cover p').textContent`), LANGUE === 'fr' ? /1 fichier non lu \(HEIC\)/ : /1 file not read \(HEIC\)/);
    await change(photos);
    assert.deepEqual(marques(), TRI);
  });
  await fait('dossier renommé : une majuscule, puis un autre nom', async () => {
    await renomme('plage', 'Plage');
    await retour();
    assert.equal(await app.ev(`S.home.shoots.find(s=>s.rel==='Plage').title`), 'La mer');
    await app.ouvre('Plage');
    await renomme('Plage', 'vacances');
    await app.ev(`refreshIfChanged()`);
    await app.jusqu(`document.body.dataset.view==='home' && !document.querySelector('#toast').hidden`); // renvoyé à l'accueil, et le message dit pourquoi
    await retour();
    const suivi = Object.fromEntries(Object.entries(TRI).map(([cle, m]) => [cle.replace('plage', 'vacances'), m]));
    assert.deepEqual(marques(), suivi);
    assert.equal(await app.ev(`S.home.shoots.find(s=>s.rel==='vacances').title`), 'La mer', 'le titre suit aussi');
    await renomme('vacances', 'plage');
    await retour();
    assert.deepEqual(marques(), TRI);
  });
  await fait('photo renommée pendant qu’elle est ouverte : marque refusée, page à jour', async () => {
    await app.ouvre('plage');
    await onglet('raws');
    await app.ev('openLb(6)');
    await renomme('plage/A0007.ARW', 'plage/A0099.ARW');
    await app.touche('p');
    await app.jusqu(`!saving && S.shoot.raws.some(p=>p.name==='A0099')`);
    await sleep(100);
    assert.deepEqual(marques(), TRI);
    assert.equal(await app.ev(`!document.querySelector('#lb').hidden && S.list[S.lb].name`), 'A0008', 'la photo ouverte reste une photo présente');
    await image('2-marque-refusee');
    await app.touche('Escape');
    await renomme('plage/A0099.ARW', 'plage/A0007.ARW');
    await retour();
    assert.equal(await app.ev(`S.list.some(p=>p.name==='A0007')`), true, 'un simple renommage se voit au retour');
  });
  await fait('RAW renumérotés après un geste : Ctrl+Z ne touche pas la photo qui a pris le nom', async () => {
    const echange = async () => { for (const [de, vers] of [['7', 'x'], ['8', '7'], ['x', '8']]) await renomme(`plage/A000${de}.ARW`, `plage/A000${vers}.ARW`); await retour(); };
    for (const i of [6, 7]) await app.ev(`mark({ flag: 1 }, [S.list[${i}]])`);
    await enregistre();
    await echange();
    const deux = { ...TRI, 'plage/A0007.ARW': '1', 'plage/A0008.ARW': '1' };
    assert.deepEqual(marques(), deux);
    await annule();
    assert.deepEqual(marques(), deux);
    await echange();
    await app.ev(`mark({ flag: 0 }, S.list.slice(6))`);
    await enregistre();
    assert.deepEqual(marques(), TRI);
  });
  await fait('dossier renommé pendant qu’une photo est ouverte : marque refusée, retour à l’accueil, tri retrouvé', async () => {
    await onglet('raws');
    await app.ev('openLb(2)');
    await renomme('plage', 'vacances');
    await app.touche('x');
    await app.jusqu(`!saving && document.body.dataset.view==='home' && document.querySelector('#lb').hidden`);
    assert.equal(marques()['vacances/A0003.ARW'], '0F');
    await renomme('vacances', 'plage');
    await retour();
    assert.deepEqual(marques(), TRI);
  });
  await fait('copier : mêmes noms et même poids, rien d’écrasé, rien en double', async () => {
    fs.writeFileSync(path.join(sortie, 'planche-1-0.copie-en-cours'), 'reste d’une copie coupée');
    await choisit(sortie);
    for (const attendu of [[2, 0], [0, 2]]) for (const dossier of ['plage', 'soirée']) {
      await app.ouvre(dossier);
      if (dossier === 'plage') await onglet('raws');
      await app.ev(`toggleSel(0); toggleSel(1); window.bilan=null; { const c = call; call = async (n, a) => { const r = await c(n, a); if (n === 'copy_files') { bilan = r; call = c; } return r; }; }
        document.querySelector('#selCopy').click(); document.querySelector('#askChoices [value=raw]').click()`);
      await app.jusqu('!!window.bilan && !copying');
      assert.deepEqual(await app.ev('[bilan.copied, bilan.skipped, bilan.failed]'), [...attendu, 0]);
    }
    // la même copie depuis la photo ouverte, et au clic droit sur une seule vignette ; la photo reste ouverte
    await app.ouvre('plage');
    await onglet('raws');
    await app.ev('openLb(0)');
    for (const ouvrir of [`document.querySelector('#lbMore').click()`, `closeLb(); tileMenu({ x: 300, y: 300 }, document.querySelector('#grid .tile'))`]) {
      await app.ev(`window.bilan=null; { const c = call; call = async (n, a) => { const r = await c(n, a); if (n === 'copy_files') { bilan = r; call = c; } return r; }; } ${ouvrir}`);
      await app.ev(`[...ctx.querySelectorAll('button')].find(b => b.textContent === ${JSON.stringify(tr('Copier vers un dossier…'))}).click()`);
      const ouverte = await app.ev('!lb.hidden');
      await app.ev(`document.querySelector('#askChoices [value=raw]').click()`);
      await app.jusqu('!!window.bilan && !copying');
      assert.deepEqual(await app.ev('[bilan.copied, bilan.skipped, bilan.failed, !lb.hidden]'), [0, 1, 0, ouverte]);
    }
    // A0001 est gardée, sans note de Lightroom : une étoile à côté de sa copie, rien à côté de l'original
    assert.deepEqual(fs.readdirSync(sortie).sort(), ['A0001 (2).ARW', 'A0001.ARW', 'A0001.xmp', 'A0002 (2).ARW', 'A0002.ARW']);
    assert.match(fs.readFileSync(path.join(sortie, 'A0001.xmp'), 'utf8'), /xmp:Rating="1"/);
    assert.equal(fs.existsSync(path.join(photos, 'plage/A0001.xmp')), false);
    for (const n of [1, 2]) {
      assert.deepEqual(fs.readFileSync(path.join(sortie, `A000${n}.ARW`)), fs.readFileSync(path.join(photos, `plage/A000${n}.ARW`)));
      assert.deepEqual(fs.readFileSync(path.join(sortie, `A000${n} (2).ARW`)), fs.readFileSync(path.join(photos, `soirée/A000${n}.ARW`)));
    }
    await assert.rejects(app.ev(`invoke('copy_files', { rels: ['plage/A0001.ARW'], dest: ${JSON.stringify(path.join(photos, 'soirée'))}, camera: false }).catch(e => { throw new Error(e) })`));
  });
  await fait('étoiles encore en route quand la copie part : elle les emporte', async () => {
    await app.ouvre('soirée');
    await app.ev(`toggleSel(0); window.bilan = null; { const c = call; call = async (n, a) => { if (n === 'mark_photos') await new Promise(f => setTimeout(f, 700)); const r = await c(n, a); if (n === 'copy_files') { bilan = r; call = c; } return r; }; } 0`);
    await app.touche('5');
    await app.ev(`document.querySelector('#selCopy').click(); document.querySelector('#askChoices [value=raw]').click()`);
    await app.jusqu('!!window.bilan && !copying');
    assert.match(fs.readFileSync(path.join(sortie, 'A0001 (2).xmp'), 'utf8'), /xmp:Rating="5"/);
    await enregistre();
    await annule();
    for (const f of [path.join(sortie, 'A0001 (2).xmp'), path.join(photos, 'soirée/A0001.xmp')]) fs.rmSync(f);
    assert.deepEqual(marques(), TRI);
  });
  await fait('RAW renumérotés pendant une sélection : aucun autre n’est copié, ni coché à sa place', async () => {
    const echange = async () => { for (const [de, vers] of [['7', 'x'], ['8', '7'], ['x', '8']]) await renomme(`plage/A000${de}.ARW`, `plage/A000${vers}.ARW`); };
    await app.ouvre('plage');
    await onglet('raws');
    await app.ev('toggleSel(6)');
    await echange();
    const avant = fs.readdirSync(sortie);
    const r = await app.ev(`invoke('copy_files', { rels: ['plage/A0007.ARW'], dest: ${JSON.stringify(sortie)}, camera: false, ids: { 'plage/A0007.ARW': S.list[6].id } })`);
    assert.deepEqual([r.copied, r.failed, fs.readdirSync(sortie)], [0, 1, avant]);
    await app.ev(`window.bilan = null; { const c = call; call = async (n, a) => { const r = await c(n, a); if (n === 'copy_files') { bilan = r; call = c; } return r; }; }
      document.querySelector('#selCopy').click(); document.querySelector('#askChoices [value=raw]').click()`);
    await app.jusqu('!!window.bilan && !copying');
    assert.deepEqual(await app.ev('[bilan.copied, bilan.failed, S.sel.size]'), [0, 1, 1]);
    await app.ev('reshow()');
    await app.jusqu('!S.sel.size');
    await echange();
    await accueil();
    await retour();
    assert.deepEqual(marques(), TRI);
  });
  await fait('RAW et JPEG de l’appareil : une photo ; « Gardées », Copier, Entrée ; la sélection faite pendant la copie reste', async () => {
    const instant = new Date(Date.UTC(2026, 5, 1));
    for (const n of [1, 2]) for (const [nom, contenu] of [[`B000${n}.ARW`, raw(`2026:06:01 08:00:0${n}`, n)], [`B000${n}.JPG`, jpegAppareil(`2026:06:01 08:00:0${n}`)]]) {
      pose(photos, `duo/${nom}`, contenu);
      fs.utimesSync(path.join(photos, 'duo', nom), instant, instant);
    }
    await accueil();
    await app.ouvre('duo');
    assert.deepEqual(await app.ev('[S.tab, S.shoot.raws.length, S.shoot.exports.length, exported(S.list[0])]'), ['raws', 2, 0, false]);
    await app.ev('mark({ flag: 1 }, [S.list[0]])');
    await enregistre();
    await app.ev(`document.querySelector('[data-filter=kept]').click(); document.querySelector('#copyKept').click()`);
    assert.equal(await app.ev('document.activeElement.value'), 'raw', 'le dernier choix est proposé');
    await image('5-copier');
    await app.ev(`document.querySelector('#askChoices [value=send]').focus()`);
    await app.ev(`{ const c = call; window.bilan = null; call = async (n, a) => { const r = await c(n, a); if (n !== 'copy_files') return r; call = c;
      document.querySelector('[data-filter=all]').click(); toggleSel(1); toast('un message', 0); await new Promise(f => setTimeout(f, 900)); window.message = document.querySelector('#toast').textContent; return (bilan = r); }; }`);
    await app.touche('Enter');
    await app.jusqu('!!window.bilan && !copying');
    assert.deepEqual(await app.ev('[bilan.copied, bilan.failed, [...S.sel], message, localStorage.copyKind]'), [1, 0, ['duo/B0002.ARW'], 'un message', 'send']);
    assert.deepEqual(fs.readFileSync(path.join(sortie, 'B0001.JPG')), fs.readFileSync(path.join(photos, 'duo/B0001.JPG')));
    await app.ev(`mark({ flag: 0 }, [S.shoot.raws[0]])`);
    await enregistre();
    fs.rmSync(path.join(photos, 'duo'), { recursive: true });
    await accueil();
    await retour();
    assert.deepEqual(marques(), TRI);
  });
  await fait('disque débranché : Favoris mène à l’accueil, qui nomme le dossier ; rebranché, tout revient', async () => {
    for (let essai = 1; ; essai++) try { fs.renameSync(photos, `${photos} débranchées`); break; } catch (e) { if (essai === 50) throw e; await sleep(100); }
    await app.ev(`location.hash = '#/favoris'`);
    await app.jusqu(`document.body.dataset.view==='home' && S.home.missing===${JSON.stringify(photos)} && !!document.querySelector('[data-do=retry]')`);
    fs.renameSync(`${photos} débranchées`, photos);
    await app.clic('[data-do=retry]');
    await app.jusqu(`document.querySelectorAll('.cover').length===2`);
    assert.deepEqual(marques(), TRI);
  });
  await fait('temps restant : la vitesse des dernières secondes, rien sans recul', async () => {
    assert.deepEqual(await app.ev(`(() => { pace.length = 0; const t = [[0, 0], [100, 3], [200, 10], [500, 13], [600, 60], [700, 80], [6900, 85], [0, 86]].map(([n, s]) => timeLeft(n, 7000, s * 1000)); pace.length = 0; return t; })()`),
      ['', '', '6 min', '3 min', '', '21 min', '1 min', ''].map(t => t && tr`, encore ${t}`));
  });
  assert.deepEqual(app.erreurs, []);
  await app.ferme();
  await fait('fichier du tri disparu : repris de la copie du lancement', async () => {
    app = await demarre({ data, exe });
    await app.ferme();
    fs.rmSync(path.join(data, 'state.json'));
    app = await demarre({ data, exe });
    assert.deepEqual(marques(), TRI);
    await image('3-tri-repris');
    await app.ferme();
  });
  await fait('photos en ligne seulement (OneDrive) : annoncées, pas ouvertes d’avance, montrées quand on y va', async () => {
    // « hors connexion » est le seul de ces attributs que Windows laisse poser à la main
    for (const n of [1, 2]) execFileSync('attrib', ['+O', path.join(photos, `soirée/A000${n}.ARW`)]);
    fs.rmSync(path.join(data, 'cache'), { recursive: true });
    app = await demarre({ data, exe });
    assert.match(await app.ev(`document.querySelector('[data-rel="soirée"] p').textContent`), LANGUE === 'fr' ? /2 en ligne seulement/ : /2 online only/);
    await app.jusqu(`invoke('progress').then(([fait, total]) => total === 10 && fait === 10)`);
    await image('5-en-ligne');
    await app.ouvre('soirée');
    assert.deepEqual(await app.ev('S.list.map(p => p.date)'), [null, null], 'leurs en-têtes ne sont pas lus');
    await app.jusqu(`[...document.querySelectorAll('.tile img')].every(i => i.naturalWidth)`);
    await app.ferme();
  });
  await fait('miniatures impossibles à enregistrer : dit une fois, photos montrées ; fenêtre plus grande que l’écran', async () => {
    fs.rmSync(path.join(data, 'cache'), { recursive: true });
    fs.writeFileSync(path.join(data, 'cache'), 'un fichier à la place du dossier');
    const taille = { width: 9000, height: 6000, x: 0, y: 0, prev_x: 0, prev_y: 0, maximized: false, visible: true, decorated: true, fullscreen: false };
    fs.writeFileSync(path.join(data, 'window-state.json'), JSON.stringify({ main: taille }));
    app = await demarre({ data, exe });
    assert.equal(await app.ev('innerWidth <= screen.availWidth && innerHeight <= screen.availHeight'), true);
    await app.jusqu(`/${LANGUE === 'fr' ? 'Les miniatures ne s\'enregistrent pas' : 'Thumbnails can’t be saved'}/.test(document.querySelector('#toast:not([hidden])')?.textContent)`);
    await app.jusqu(`document.querySelector('#pill').hidden`);
    await image('6-cache-refuse');
    await app.clic('#toast button');
    await app.ouvre('plage');
    await onglet('raws');
    await app.jusqu(`[...document.querySelectorAll('.tile img')].every(i => i.naturalWidth)`);
    await sleep(3500); // l'interface redemande où en est la préparation toutes les 3 secondes
    assert.equal(await app.ev(`document.querySelector('#toast').hidden`), true, 'le message ne revient pas');
  });
}

try {
  await scenario();
  console.log('Tout est bon.');
} catch (e) {
  console.error('ÉCHEC', e);
  process.exitCode = 1;
} finally {
  await app?.ferme().catch(() => {});
  fs.rmSync(base, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
}
