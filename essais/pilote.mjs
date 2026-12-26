// Lance le vrai planche.exe avec ses propres données et le conduit par le protocole de débogage de WebView2.
// Node seul, rien à installer. Ne sert qu'aux essais : la compilation n'en dépend pas.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

export const EXE = path.join(import.meta.dirname, '..', 'target', 'release', 'planche.exe');
/** Deux essais en même temps sur ce PC : un PLANCHE_PORT différent pour l'un des deux, sinon l'un piloterait la fenêtre de l'autre. */
export const PORT = +process.env.PLANCHE_PORT || 9700;
/** La langue de Windows, pour WebView2 : au premier lancement, Planche s'y conforme. */
export const LANGUE = process.env.LANGUE || 'fr';
export const sleep = ms => new Promise(r => setTimeout(r, ms));
const VK = { ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40, Escape: 27, Enter: 13, Tab: 9, ' ': 32, F5: 116 };

/** `data` : dossier des données de l'essai (jamais celui de l'utilisateur). `root` : dossier photo, au premier lancement.
 *  Deux fenêtres sur les mêmes données : un autre `port` et un autre `webview` pour la seconde. */
export async function lance({ data, root, exe = EXE, port = PORT, webview = 'webview' }) {
  fs.mkdirSync(data, { recursive: true });
  const etat = path.join(data, 'state.json');
  if (root && !fs.existsSync(etat)) fs.writeFileSync(etat, JSON.stringify({ root, photos: {}, shoots: {} }));
  // sinon, on conduirait la Planche d'un autre essai
  if (await fetch(`http://127.0.0.1:${port}/json`).then(() => true, () => false)) throw new Error(`port ${port} déjà pris par un autre essai`);
  const proc = spawn(exe, [], { stdio: 'ignore', env: { ...process.env, GALERIE_DATA: data, WEBVIEW2_USER_DATA_FOLDER: path.join(data, webview),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--lang=${LANGUE} --remote-debugging-port=${port} --remote-allow-origins=* --disable-features=CalculateNativeWinOcclusion --disable-backgrounding-occluded-windows --disable-renderer-backgrounding` } });
  const fini = new Promise(r => proc.once('exit', r));
  let page;
  for (let i = 0; i < 150 && !page; i++) {
    await sleep(100);
    page = await fetch(`http://127.0.0.1:${port}/json`).then(r => r.json()).then(l => l.find(p => p.type === 'page')).catch(() => null);
  }
  if (!page) { proc.kill(); throw new Error(`WebView2 injoignable sur le port ${port}`); }
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
  let id = 0;
  const attente = new Map(), erreurs = [];
  ws.onmessage = m => {
    const d = JSON.parse(m.data);
    if (d.id) { const p = attente.get(d.id); attente.delete(d.id); d.error ? p.j(new Error(d.error.message)) : p.r(d.result); }
    else if (d.method === 'Runtime.exceptionThrown') erreurs.push(d.params.exceptionDetails.exception?.description || d.params.exceptionDetails.text);
  };
  const send = (method, params = {}) => new Promise((r, j) => { attente.set(++id, { r, j }); ws.send(JSON.stringify({ id, method, params })); });
  await send('Runtime.enable');
  await send('Page.enable');
  const ev = async expression => {
    const r = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true, userGesture: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
    return r.result.value;
  };
  const jusqu = async (expr, ms = 15000) => {
    for (const fin = Date.now() + ms; Date.now() < fin; await sleep(50)) if (await ev(expr).catch(() => false)) return true;
    throw new Error(`jamais vrai : ${expr}`);
  };
  // `tenue` : durée de l'appui en ms, avec les répétitions de Windows (la première après 500 ms, puis 30 par seconde)
  const touche = async (k, { shift, ctrl, tenue = 0 } = {}) => {
    const seule = k.length === 1, p = { key: shift && seule ? k.toUpperCase() : k, code: !seule ? k : k === ' ' ? 'Space' : /\d/.test(k) ? 'Digit' + k : 'Key' + k.toUpperCase(),
      windowsVirtualKeyCode: VK[k] ?? k.toUpperCase().charCodeAt(0), modifiers: (shift ? 8 : 0) | (ctrl ? 2 : 0) };
    const bas = { type: 'keyDown', ...p, ...(ctrl ? {} : seule ? { text: p.key } : k === 'Enter' ? { text: '\r' } : {}) };
    await send('Input.dispatchKeyEvent', bas);
    if (tenue) await sleep(500);
    for (const fin = Date.now() + tenue - 500; Date.now() < fin; await sleep(30)) await send('Input.dispatchKeyEvent', { ...bas, autoRepeat: true });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', ...p });
    await sleep(60);
  };
  // la vraie souris de la page : `cible` est un sélecteur (son milieu) ou un point {x, y}
  const souris = (type, p, plus = {}) => send('Input.dispatchMouseEvent', { type, x: p.x, y: p.y, ...plus });
  const point = cible => typeof cible !== 'string' ? cible : ev(`(()=>{const r=document.querySelector(${JSON.stringify(cible)}).getBoundingClientRect();return{x:r.left+r.width/2,y:r.top+r.height/2}})()`);
  const survole = async cible => { await souris('mouseMoved', await point(cible)); await sleep(60); };
  /** `double` : délai en ms entre les deux clics d'un double-clic. */
  const clic = async (cible, { shift, double } = {}) => {
    const p = await point(cible);
    await souris('mouseMoved', p);
    for (let clickCount = 1; clickCount <= (double ? 2 : 1); clickCount++) {
      if (clickCount > 1) await sleep(double);
      for (const type of ['mousePressed', 'mouseReleased']) await souris(type, p, { button: 'left', clickCount, modifiers: shift ? 8 : 0 });
    }
    await sleep(80);
  };
  const molette = async (p, deltaY) => { await souris('mouseWheel', p, { deltaX: 0, deltaY }); await sleep(500); };
  const ouvre = async rel => {
    await ev(`location.hash='#/s/'+encodeURIComponent(${JSON.stringify(rel)})`);
    await jusqu(`S.shoot?.rel===${JSON.stringify(rel)} && document.body.dataset.view==='shoot' && !view.inert`);
  };
  const capture = async fichier => {
    await sleep(500);
    fs.writeFileSync(fichier, Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64'));
  };
  /** L'arbre d'accessibilité, comme Windows le reçoit : [{ role, nom, etats: { pressed, selected, focused… } }], sans ce qui est ignoré. */
  const arbre = async () => (await send('Accessibility.getFullAXTree')).nodes.filter(n => !n.ignored).map(n => ({
    role: n.role?.value, nom: n.name?.value ?? '', etats: Object.fromEntries((n.properties ?? []).map(p => [p.name, p.value.value])) }));
  const etatDisque = () => JSON.parse(fs.readFileSync(etat, 'utf8'));
  const ferme = async () => { ws.close(); proc.kill(); await fini; await sleep(600); };
  // première image comprise : avant elle, WebView2 jette les touches et les clics
  await jusqu(`typeof S!=='undefined' && !!S.home && document.body.dataset.view==='home' && performance.getEntriesByType('paint').length>0`);
  return { proc, fini, data, send, ev, jusqu, touche, survole, clic, molette, ouvre, capture, arbre, etat: etatDisque, ferme, erreurs };
}
