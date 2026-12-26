//! LightCraft, le logiciel photo libre d'ArtCraft. Contrairement à Lightroom, il a une photothèque : il ne lit les étoiles d'un `.xmp`
//! qu'en voyant la photo pour la première fois. Celles changées ensuite dans Planche lui sont données ici, par l'outil qu'il installe
//! à côté de lui.

use crate::lightroom::registry;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Le nom de son programme, tel que Windows le montre quand il tourne.
pub const EXE: &str = "lightcraft.exe";
/// Les étoiles qu'il a reçues de Planche, pour ne pas toucher à celles données chez lui (voir `plan`).
const SENT: &str = "lightcraft.json";
/// Une commande de Windows tient en 32 767 caractères, le chemin du programme compris.
const ROOM: usize = 30_000;

/// Une photo à montrer : son chemin, et ses étoiles : celles du `.xmp` de son RAW, s'il y en a un ; sans RAW, celles du tri.
pub type Shown = (PathBuf, Option<u8>);

#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Opened {
    /// Il tournait déjà : rien n'a été fait. Sa photothèque est alors verrouillée, et le relancer n'ouvre qu'un message d'erreur.
    pub running: bool,
    /// Photos déjà dans sa photothèque dont les étoiles viennent d'être mises à jour.
    pub rated: usize,
    /// Photos qui ont reçu d'autres étoiles dans LightCraft : elles y restent.
    pub kept: usize,
    /// Photos qu'il n'a pas ajoutées : il a déjà le même fichier, à un autre endroit.
    pub elsewhere: usize,
    /// Sa photothèque n'a pas pu être mise à jour ; il s'ouvre quand même.
    pub failed: bool,
}

/// Le programme, là où son installateur le déclare : pour ce compte, sinon pour tout le PC.
pub fn installed() -> Option<PathBuf> {
    const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
    const HKEY_LOCAL_MACHINE: isize = 0x8000_0002_u32 as i32 as isize;
    let declared = |hive| registry(hive, &format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{EXE}"));
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().filter_map(declared).map(|p| PathBuf::from(p.trim_matches('"'))).find(|p| p.is_file())
}

/// La photothèque qu'il ouvrira : la dernière ouverte, sinon celle d'office, dans `pictures`, qu'il crée à sa première ouverture.
/// `None` : la dernière ouverte n'est plus là. Il le dira lui-même ; en créer une autre à sa place cacherait la vraie.
/// shortcut: réglé sur « Ask me », il peut en ouvrir une autre ; c'est la dernière ouverte qui reçoit les étoiles
fn library(pictures: Option<PathBuf>) -> Option<PathBuf> {
    const NAME: &str = "LightCraft Library";
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let exists = |dir: &PathBuf| dir.join("catalog.snap").is_file() || dir.join("catalog.log").is_file();
    if let Some(chosen) = var("LIGHTCRAFT_LIBRARY") {
        return Some(chosen);
    }
    let last = || {
        let settings = var("LIGHTCRAFT_CONFIG_DIR").or_else(|| Some(var("APPDATA")?.join("LightCraft")))?;
        let ui: Value = serde_json::from_slice(&std::fs::read(settings.join("ui.json")).ok()?).ok()?;
        ui["settings"]["libraryPath"].as_str().filter(|p| !p.is_empty()).map(PathBuf::from)
    };
    if let Some(last) = last() {
        return Some(last).filter(exists);
    }
    // le dossier Images peut être ailleurs (OneDrive), mais une photothèque déjà dans Pictures y reste, comme chez lui
    let home = || Some(var("USERPROFILE")?.join("Pictures").join(NAME));
    home().filter(exists).or_else(|| Some(pictures?.join(NAME))).or_else(home)
}

/// Un chemin tel que Windows l'écrit, et sa forme à comparer : ni les barres ni la casse n'y comptent.
fn written(path: &Path) -> String {
    path.display().to_string().replace('/', "\\")
}
fn key(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

/// Les étoiles à donner à des photos de la photothèque (étoiles → photos), et combien gardent les leurs. `known` : ses photos, avec
/// leurs étoiles. `sent` : les dernières que LightCraft a eues d'ici. Tant qu'il a encore celles-là (ou aucune), il reçoit les
/// nouvelles ; s'il en a d'autres, elles ont été données chez lui, et y restent. Un nombre négatif de `sent` : des étoiles qu'il a
/// lues dans le fichier lui-même. Elles laissent la place à celles d'ici, mais une photo sans étoile ici ne les enlève pas.
fn plan(photos: &[Shown], known: &HashMap<String, (u64, u8)>, sent: &mut BTreeMap<String, i8>) -> (BTreeMap<u8, Vec<u64>>, usize) {
    let (mut rate, mut kept) = (BTreeMap::<u8, Vec<u64>>::new(), 0);
    for (path, stars) in photos {
        let key = key(&written(path));
        let (Some((id, theirs)), Some(stars)) = (known.get(&key), stars) else { continue };
        if theirs != stars {
            let last = sent.get(&key).copied().unwrap_or(0);
            if *stars == 0 && last < 0 {
                continue;
            }
            if *theirs != last.unsigned_abs() {
                kept += (*stars > 0) as usize; // sans étoile ici non plus que la dernière fois, il n'y avait rien à lui donner
                continue;
            }
            rate.entry(*stars).or_default().push(*id);
        }
        sent.insert(key, *stars as i8);
    }
    (rate, kept)
}

/// Lance des commandes de LightCraft sur sa photothèque, sans fenêtre, et rend leurs résultats. Elle est enregistrée au retour.
/// `None` : une commande a échoué, ou la photothèque ne s'est pas ouverte.
fn run(tool: &Path, library: &Path, commands: &[(&str, Value)]) -> Option<Vec<Value>> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut child = Command::new(tool)
        .args(["run", "--library"])
        .arg(library)
        .args(["--script", "-"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let script: String = commands.iter().map(|(command, params)| format!("{}\n", json!({ "command": command, "params": params }))).collect();
    // il lit tout avant de répondre
    let _ = child.stdin.take().map(|mut input| input.write_all(script.as_bytes()));
    let out = child.wait_with_output().ok().filter(|out| out.status.success())?;
    let lines = String::from_utf8_lossy(&out.stdout);
    let results: Vec<Value> = lines.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).map(|mut v| v["result"].take()).collect();
    (results.len() == commands.len()).then_some(results)
}

/// Les photos d'une réponse de `catalog.query` : chemin → numéro et étoiles.
fn listed(answer: &Value) -> Option<HashMap<String, (u64, u8)>> {
    let photo = |p: &Value| Some((key(p["path"].as_str()?), (p["id"].as_u64()?, p["rating"].as_u64()? as u8)));
    Some(answer["photos"].as_array()?.iter().filter_map(photo).collect())
}

/// Les photos que `library.import` n'a pas ajoutées parce que la photothèque a le même fichier à un autre endroit, corbeille exceptée.
fn refused(answer: &Value) -> Vec<String> {
    let same = |d: &&Value| d["reason"] == "content" && d["existingDeleted"] != true;
    answer["duplicates"].as_array().into_iter().flatten().filter(same).filter_map(|d| Some(key(d["path"].as_str()?))).collect()
}

/// Les photos que `library.findMissing` a retrouvées : ancien chemin, nouveau chemin.
fn moved(answer: &Value) -> Vec<(String, String)> {
    answer["found"].as_array().into_iter().flatten().filter_map(|f| Some((key(f["from"].as_str()?), key(f["to"].as_str()?)))).collect()
}

/// Ajoute à la photothèque les photos qu'elle n'a pas, met les étoiles à jour, et y choisit ce dossier pour qu'il s'affiche à
/// l'ouverture.
fn update(tool: &Path, library: &Path, dir: &Path, photos: &[Shown], sent: &mut BTreeMap<String, i8>) -> Option<Opened> {
    let folder = written(dir);
    // une copie virtuelle a ses propres étoiles
    let query = || ("catalog.query", json!({ "filter": { "libraryFolder": folder, "virtualCopy": false }, "limit": 1_000_000 }));
    // celles qu'il a vues, même seulement parcourues dans « Local »
    let seen = ("catalog.query", json!({ "filter": { "folder": folder, "subfolders": true, "virtualCopy": false }, "limit": 1_000_000 }));
    let answers = run(tool, library, &[query(), seen])?;
    let (mut known, seen) = (listed(&answers[0])?, listed(&answers[1])?);
    let new: Vec<_> = photos.iter().map(|(path, _)| written(path)).filter(|p| !known.contains_key(&key(p))).collect();
    let mut elsewhere = 0;
    if !new.is_empty() {
        // Les étoiles se comparent après l'ajout : d'une photo déjà parcourue, il garde les anciennes sans relire le .xmp.
        // skip : celles que l'utilisateur a enlevées de la photothèque n'y reviennent pas.
        let answers = run(tool, library, &[("library.import", json!({ "paths": new, "onDeleted": "skip" })), query()])?;
        known = listed(&answers[1])?;
        let same = refused(&answers[0]);
        if !same.is_empty() {
            // il les a sous un autre chemin : si elles n'y sont plus, la collection a changé de place, et il les suit
            let answers = run(tool, library, &[("library.findMissing", json!({ "folder": folder })), query()])?;
            for (from, to) in moved(&answers[0]) {
                sent.remove(&from).map(|stars| sent.insert(to, stars));
            }
            known = listed(&answers[1])?;
            elsewhere = same.iter().filter(|p| !known.contains_key(*p)).count();
        }
        // d'une photo qu'il voit pour la première fois, ses étoiles viennent du fichier ; d'une photo déplacée, on ne sait pas
        for path in new.iter().map(|p| key(p)).filter(|p| !seen.contains_key(p) && !same.contains(p)) {
            if let (Some((_, stars @ 1..)), None) = (known.get(&path), sent.get(&path)) {
                sent.insert(path, -(*stars as i8));
            }
        }
    }
    let (rate, kept) = plan(photos, &known, sent);
    if !known.is_empty() {
        let mut commands: Vec<_> = rate.iter().map(|(stars, ids)| ("photo.rate", json!({ "rating": stars, "ids": ids }))).collect();
        commands.push(("library.source", json!({ "kind": "libraryFolder", "path": folder })));
        run(tool, library, &commands)?;
    }
    Some(Opened { rated: rate.values().map(Vec::len).sum(), kept, elsewhere, ..Default::default() })
}

/// Les photos que LightCraft ajoutera lui-même, nommées depuis le dossier de la collection : 400 chemins entiers ne tiendraient pas
/// dans une commande. Au-delà de 2 000 photos environ, leurs dossiers, avec tout ce qu'ils contiennent.
fn arguments(dir: &Path, new: &[PathBuf]) -> Vec<String> {
    let from_here = |p: &Path| format!(".\\{}", written(p.strip_prefix(dir).unwrap_or(p)));
    let files: Vec<String> = new.iter().map(|p| from_here(p)).collect();
    if files.iter().map(|f| f.encode_utf16().count() + 3).sum::<usize>() <= ROOM {
        return files;
    }
    new.iter().filter_map(|p| p.parent()).map(from_here).collect::<BTreeSet<_>>().into_iter().collect()
}

/// Ouvre ces photos dans LightCraft. `dir` : le dossier de leur collection ; `data` : celui de Planche ; `pictures` : Images.
pub fn open(data: &Path, pictures: Option<PathBuf>, dir: &Path, photos: &[Shown]) -> Result<Opened, String> {
    let exe = installed().ok_or("LightCraft n'est pas installé sur ce PC.")?;
    if crate::running(EXE) {
        return Ok(Opened { running: true, ..Default::default() });
    }
    let mut sent: BTreeMap<String, i8> = std::fs::read(data.join(SENT)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let before = sent.clone();
    let tool = exe.with_file_name("lightcraft-cli.exe");
    let mut command = Command::new(&exe);
    let updated = library(pictures).and_then(|library| update(&tool, &library, dir, photos, &mut sent));
    if updated.is_none() {
        // il ajoute lui-même celles qu'il n'a pas
        sent.clone_from(&before);
        let all: Vec<_> = photos.iter().map(|(path, _)| path.clone()).collect();
        command.current_dir(dir).args(arguments(dir, &all));
    }
    command.spawn().map_err(|e| format!("LightCraft ne s'est pas ouvert. ({e})"))?;
    if sent != before {
        // perdu, il ferait seulement garder à LightCraft des étoiles qu'il aurait pu recevoir
        let _ = serde_json::to_vec(&sent).map(|json| std::fs::write(data.join(SENT), json));
    }
    Ok(updated.unwrap_or(Opened { failed: true, ..Default::default() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_stars_that_came_from_here_are_replaced() {
        let known: HashMap<_, _> = [("neuve", 0), ("changee", 3), ("chez-lui", 5), ("egale", 2), ("enlevee", 4), ("effacee", 0), ("sans-xmp", 4), ("a-lui", 1), ("du-fichier", 5), ("du-fichier-0", 5)]
            .iter()
            .enumerate()
            .map(|(id, (name, stars))| (format!(r"c:\photos\été\{name}.arw"), (id as u64, *stars)))
            .collect();
        let photos: Vec<Shown> = [
            ("neuve", Some(4)),    // jamais notée là-bas
            ("changee", Some(4)),  // il a encore les 3 étoiles d'avant
            ("chez-lui", Some(4)), // 5 données là-bas après les 3 d'ici
            ("egale", Some(2)),
            ("enlevee", Some(0)), // étoiles enlevées ici
            ("effacee", Some(3)), // enlevées là-bas
            ("sans-xmp", None),
            ("a-lui", Some(0)), // notée seulement là-bas
            ("du-fichier", Some(3)),  // 5 lues dans le JPEG
            ("du-fichier-0", Some(0)), // pareil, jamais notée ici
            ("absente", Some(5)), // enlevée de la photothèque, ou illisible
        ]
        .map(|(name, stars)| (PathBuf::from(format!("C:/Photos/Été/{name}.ARW")), stars))
        .into();
        let mut sent: BTreeMap<_, _> = [("changee", 3), ("chez-lui", 3), ("enlevee", 4), ("effacee", 3), ("du-fichier", -5), ("du-fichier-0", -5)].map(|(n, s)| (format!(r"c:\photos\été\{n}.arw"), s)).into();
        assert_eq!(plan(&photos, &known, &mut sent), (BTreeMap::from([(0, vec![4]), (3, vec![8]), (4, vec![0, 1])]), 2), "gardées : chez-lui et effacee");
        let of = |name: &str| sent.get(&format!(r"c:\photos\été\{name}.arw")).copied();
        assert_eq!(["neuve", "changee", "chez-lui", "egale", "enlevee", "absente", "a-lui", "du-fichier", "du-fichier-0"].map(of), [Some(4), Some(4), Some(3), Some(2), Some(0), None, None, Some(3), Some(-5)]);
    }

    #[test]
    fn photos_are_named_from_the_folder_and_folders_replace_too_many() {
        let dir = Path::new("C:/Photos/Été");
        assert_eq!(arguments(dir, &[dir.join("A.ARW"), dir.join("raw/-B.ARW")]), [r".\A.ARW", r".\raw\-B.ARW"]);
        let many: Vec<_> = (0..3000).map(|n| dir.join(format!("raw/A7V{n:05}.ARW"))).chain([dir.join("A.ARW")]).collect();
        assert_eq!(arguments(dir, &many), [r".\", r".\raw"]);
    }

    #[test]
    fn an_answer_is_read_by_path() {
        let answer = json!({ "total": 2, "photos": [{ "id": 7, "path": "C:\\Photos\\É.ARW", "rating": 3 }, { "id": 1, "path": null, "rating": 0 }] });
        assert_eq!(listed(&answer), Some(HashMap::from([(r"c:\photos\é.arw".to_string(), (7, 3))])));
        assert_eq!(listed(&Value::Null), None);
        let import = json!({ "duplicates": [
            { "path": "C:\\É\\A.ARW", "existing": 1, "reason": "content" },
            { "path": "C:\\É\\B.ARW", "existing": 2, "reason": "content", "existingDeleted": true },
            { "path": "C:\\É\\C.ARW", "existing": 3, "reason": "path" },
        ] });
        assert_eq!(refused(&import), [r"c:\é\a.arw"]);
        let found = json!({ "found": [{ "id": 1, "from": "D:/Avant/A.ARW", "to": "C:\\É\\A.ARW", "by": "name" }], "missing": 0 });
        assert_eq!(moved(&found), [(r"d:\avant\a.arw".to_string(), r"c:\é\a.arw".to_string())]);
        assert_eq!((refused(&Value::Null).len(), moved(&Value::Null).len()), (0, 0));
    }
}
