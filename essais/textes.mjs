// Tout texte affiché a sa traduction dans ui/langue.js, et rien n'y reste d'une phrase disparue. Sans lancer Planche :
//   node essais/textes.mjs
// Relit index.html, les scripts de ui/ et les messages de src/. Le scénario le lance aussi ; LANGUE=en y vérifie l'écran lui-même.
import fs from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';

const racine = path.join(import.meta.dirname, '..');
const lit = f => fs.readFileSync(path.join(racine, f), 'utf8').replace(/\r\n/g, '\n');

/** ui/langue.js, hors de la page. */
export const charge = (lang, language = lang) => new Function('localStorage', 'navigator', 'document', 'Node',
  `${lit('ui/langue.js')}\nreturn { EN, EN_RUST, lang, tr, fromRust, nb };`)(
  typeof lang === 'string' ? { lang } : lang, { language }, { documentElement: {}, querySelectorAll: () => [] }, { TEXT_NODE: 3 });

/** Les textes d'un script : [{ cle: 'phrase {0}', tr }]. Gabarits compris, l'un dans l'autre. */
function litteraux(s) {
  const out = [];
  let i = 0;
  const code = stop => {
    let avant = '';
    while (i < s.length && !(stop && s[i] === '}')) {
      const c = s[i];
      if (s.startsWith('//', i)) i = (s.indexOf('\n', i) + 1 || s.length + 1) - 1;
      else if (s.startsWith('/*', i)) i = s.indexOf('*/', i) + 2;
      else if (c === "'" || c === '"') {
        const [tout, texte] = (c === "'" ? /^'((?:\\.|[^'\\])*)'/ : /^"((?:\\.|[^"\\])*)"/).exec(s.slice(i, i + 5000));
        out.push({ cle: texte.replace(/\\n/g, '\n').replace(/\\(.)/g, '$1'), tr: /\btr\($/.test(avant) });
        i += tout.length;
        avant = 'x';
      } else if (c === '`') {
        const mien = { cle: '', tr: /\btr$/.test(avant) };
        out.push(mien);
        let n = 0;
        for (i++; s[i] !== '`';) {
          if (s.startsWith('${', i)) {
            i += 2;
            code(true);
            i++;
            mien.cle += `{${n++}}`;
          } else mien.cle += s[i] === '\\' ? (i++, s[i++]) : s[i++];
        }
        i++;
        avant = 'x';
      } else if (c === '{') {
        i++;
        code(true);
        i++;
        avant = '}';
      } else if (c === '/' && /(^|[(,=:[!&|?{};>+]|return)\s*$/.test(avant)) {
        const [tout] = /^\/(?:\\.|\[(?:\\.|[^\]\\])*\]|[^/\\[])+\/\w*/.exec(s.slice(i, i + 5000));
        i += tout.length;
        avant = 'x';
      } else {
        avant = (avant + c).slice(-40);
        i++;
      }
    }
  };
  code(false);
  return out;
}

/** Ce qu'un bout de HTML montre ou fait lire : textes et attributs. */
const montre = html => [...html.replace(/<!--[^]*?-->|<(script|style)[^]*?<\/\1>/g, '').matchAll(/(?:title|placeholder|aria-label)="([^"]*)"|>([^<>]+)(?=<|$)|^([^<>]+)(?=<|$)/g)]
  .map(m => (m[1] ?? m[2] ?? m[3]).trim());

// noms propres, touches écrites pareil dans les deux langues, choix de la langue
const PAREIL = new Set(['Passevue', 'Collections', 'Photos', 'Pages', 'Actions', 'Français', 'English', 'Ctrl', 'Tab', 'Lightroom', 'Classic', 'LightCraft', 'RAW', 'JPEG', 'HEIC', 'PNG', 'ISO', 'mm', 's', 'min', 'h', 'F5', 'F6', 'F11']);
// ce qui n'arrive jamais à l'écran, et les mois des titres (voir dated, app.js)
const MUETS = /^(copier des fichiers dans le presse-papiers : Windows seulement|aucune liste de photos|photos|février|août|décembre|System Volume Information|Pictures|photo\.rate|Photoshop|Rating|Description|Escape|Enter|Digit)$/;
const mots = t => t.replace(/\{\d\}|&\w+;/g, ' ').match(/[\p{L}\d]+/gu)?.filter(m => m.length > 1 && /\p{L}/u.test(m) && !PAREIL.has(m)) ?? [];
const FRANCAIS = /[àâçéèêëîïôùûœÀÉÈ«»’…]|\b(le|la|les|des|du|une?|et|sur|dans|pas|est|photo|photos|Rien|Tout)\b|^[A-ZÀ-Ü][a-zà-ÿ]{2,}( |$)/; // ou un mot qui commence comme un titre

const { EN, EN_RUST } = charge('en');
const manque = [], vu = new Set();
const cherche = (ou, texte, dico = EN) => {
  vu.add(texte);
  if (mots(texte).length && !(texte in dico)) manque.push(`${ou} : ${texte}`);
};

for (const t of montre(lit('ui/index.html').replace(/^[^]*<body/, '<body'))) cherche('index.html', t);

for (const f of fs.readdirSync(path.join(racine, 'ui')).filter(f => f.endsWith('.js') && f !== 'langue.js')) {
  const s = lit('ui/' + f);
  for (const { cle, tr } of litteraux(s)) {
    if (tr) cherche(f, cle);
    else if (/<\w|">/.test(cle)) montre(cle).filter(t => mots(t).length).forEach(t => cherche(f, t));
    // un texte nu : traduit plus loin (toast, menus, onglets), il doit être dans la liste
    else if (cle in EN) vu.add(cle);
    else if (mots(cle).length && FRANCAIS.test(cle) && !MUETS.test(cle) && !(`${cle}|${cle}s` in EN)) manque.push(`${f} : ${cle}`);
  }
  for (const [, mot] of s.matchAll(/\bcount\((?:[^()]|\([^()]*\))*?, '([^']+)'\)/g)) cherche(f, `${mot}|${mot}s`);
}

for (const f of fs.readdirSync(path.join(racine, 'src'))) {
  const s = lit('src/' + f).replace(/#\[cfg\(test\)\]\n(pub )?mod [^]*$/, '').replace(/^\s*\/\/.*$/gm, '').replace(/ \/\/ .*$/gm, '').replace(/'"'|r#".*?"#|\.expect\(".*?"\)|fn webview2_usable[^]*?\n\}/g, '');
  for (const [, brut] of s.matchAll(/"((?:\\[^]|[^"\\])*)"/g)) {
    let n = 0;
    const cle = brut.replace(/\\\n\s*/g, '').replace(/\\n/g, '\n').replace(/\\(.)/g, '$1').replace(/\{[^{}]*\}/g, () => `{${n++}}`);
    if (cle in EN_RUST) vu.add(cle);
    else if (mots(cle).length && FRANCAIS.test(cle) && !MUETS.test(cle)) manque.push(`${f} : ${cle}`);
  }
}

const reste = [...Object.keys(EN), ...Object.keys(EN_RUST)].filter(cle => !vu.has(cle));
assert.deepEqual({ manque, reste }, { manque: [], reste: [] }, 'ui/langue.js : traductions manquantes, ou phrases disparues du code');

// une valeur que le français n'a pas s'afficherait « undefined »
for (const [fr, en] of [...Object.entries(EN), ...Object.entries(EN_RUST)]) {
  if (typeof en === 'string') for (const [v] of en.matchAll(/\{\d\}/g)) assert.ok(fr.includes(v), `${v} en trop : ${en}`);
}

const fr = charge('fr'), en = charge('en');
assert.equal(fr.tr`Copie de ${'3 photos'} en cours…`, 'Copie de 3 photos en cours…');
assert.equal(en.tr`Copie de ${'3 photos'} en cours…`, 'Copying 3 photos…');
assert.equal(en.tr('Annuler') + en.tr('Annuler', 'message'), 'CancelUndo');
assert.equal(en.tr`Une phrase oubliée, ${3}`, 'Une phrase oubliée, 3'); // jamais vide
assert.equal(en.fromRust('A7V09349.ARW : un autre fichier porte déjà ce nom'), 'A7V09349.ARW: another file already has this name');
assert.equal(en.fromRust('Pas assez de place : il faut 12,3 Go, il reste 5 Mo. Rien n\'a été copié.'), 'Not enough space: 12.3 GB needed, 5 MB left. Nothing was copied.');
assert.equal(en.fromRust('Carte (E:)') + en.fromRust('EOS (E:)'), 'Card (E:)EOS (E:)');
assert.equal(en.fromRust('Accès refusé. (os error 5)'), 'Accès refusé. (os error 5)');
assert.equal(fr.fromRust('Dossier introuvable'), 'Dossier introuvable');
// au premier lancement, la langue de Windows ; qui se sert déjà de Planche garde le français
assert.deepEqual([[{}, 'fr-CA'], [{}, 'en-GB'], [{}, 'de'], [{ theme: '' }, 'en-US'], [{ theme: '', lang: 'en' }, 'fr-FR']].map(([garde, windows]) => charge(garde, windows).lang), ['fr', 'en', 'en', 'fr', 'en']);
console.log(`Textes : ${vu.size} vus, tous traduits.`);
