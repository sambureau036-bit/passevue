// Fabrique l'installateur à envoyer (un seul fichier) : node installateur/construire.mjs
// Demande tauri-cli (cargo install tauri-cli --locked). La première fois, il télécharge NSIS, l'outil qui fabrique l'installateur.
//
// Variante d'essai : node installateur/construire.mjs --essai 0.2.1
// Autre nom, autre identifiant, donc autres données et autre dossier : elle s'installe et se désinstalle sans toucher à la vraie.
// Un nom à la fin (--essai 0.2.0 Planche) : la variante d'avant le changement de nom, pour essayer son remplacement.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const racine = path.join(import.meta.dirname, '..'), compte = os.homedir();
const essai = process.argv[2] === '--essai' && { version: process.argv[3], productName: `${process.argv[4] ?? 'Passevue'} Essai`, identifier: 'fr.planche.essai-installateur' };
if (process.argv[2] && !essai?.version) throw new Error('usage : node installateur/construire.mjs [--essai <version> [Planche]]');
const cible = path.join(racine, 'target', essai ? 'essai' : 'envoi');

// chaque texte de l'installateur existe dans les deux langues : NSIS laisserait un blanc sans rien dire
const nsh = f => fs.readFileSync(path.join(import.meta.dirname, f), 'utf8');
const textes = (f, langue) => [...nsh(f).matchAll(/^LangString (\w+) \$\{(\w+)\} ".+"\r?$/gm)].map(([, nom, l]) => (assert.equal(l, langue, nom), nom));
const francais = textes('francais.nsh', 'LANG_FRENCH');
assert.deepEqual(textes('anglais.nsh', 'LANG_ENGLISH'), francais, 'anglais.nsh et francais.nsh n\'ont pas les mêmes textes');
for (const [, nom] of nsh('regles.nsh').matchAll(/\$\((\w+)\)/g)) assert.ok(francais.includes(nom), `regles.nsh : texte ${nom} absent`);

const cargo = spawnSync('cargo', ['tauri', 'build', ...(essai ? ['--config', JSON.stringify(essai)] : []), '--', '--locked'], {
  cwd: racine,
  stdio: 'inherit',
  // sans cela, Rust inscrit C:\Users\<compte>\.cargo\… des centaines de fois dans l'exe
  env: { ...process.env, CARGO_TARGET_DIR: cible, CARGO_ENCODED_RUSTFLAGS: `--remap-path-prefix=${compte}=~` },
});
if (cargo.status !== 0) throw new Error('la fabrication a échoué', { cause: cargo.error });

const exe = fs.readFileSync(path.join(cible, 'release', 'planche.exe'));
for (const chemin of [compte, compte.replaceAll('\\', '/')]) for (const codage of ['utf8', 'utf16le'])
  if (exe.includes(Buffer.from(chemin, codage))) throw new Error(`l'exe contient ${chemin} : à ne pas envoyer`);

const { version, productName } = { ...JSON.parse(fs.readFileSync(path.join(racine, 'tauri.conf.json'), 'utf8')), ...essai };
console.log('\n' + path.join(cible, 'release', 'bundle', 'nsis', `${productName}_${version}_x64-setup.exe`));
