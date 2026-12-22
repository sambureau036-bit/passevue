//! Nouvelle collection depuis une carte mémoire : trouver la carte, montrer ses photos, copier celles qui sont cochées.
//! La carte n'est que lue. Dans le dossier photo, cette partie ajoute des fichiers ; elle n'en remplace ni n'en efface aucun.
//! L'interface ne donne aucun chemin de photo : elle désigne les photos par leur rang dans la dernière lecture (`Source`).

use crate::scan::{self, FileEntry, RAW_EXT};
use crate::{raw, store, thumbs};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

// ---------- trouver la carte

#[link(name = "kernel32")]
extern "system" {
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn SetThreadErrorMode(mode: u32, old: *mut u32) -> i32;
    fn GetVolumeInformationW(
        root: *const u16, name: *mut u16, len: u32, serial: *mut u32, max: *mut u32, flags: *mut u32, fs: *mut u16, fs_len: u32,
    ) -> i32;
    fn GetDiskFreeSpaceExW(dir: *const u16, free: *mut u64, total: *mut u64, total_free: *mut u64) -> i32;
}

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Drive {
    path: String,
    /// « SONY (F:) »
    name: String,
    /// Un dossier `DCIM` : la carte d'un appareil, ouverte d'office. Sans lui (clé USB), le lecteur est seulement proposé.
    dcim: bool,
}

/// Les cartes branchées : lecteurs amovibles, et disques qui ont un dossier `DCIM` (certains lecteurs se disent fixes).
#[tauri::command(async)]
pub fn import_cards() -> Vec<Drive> {
    const FAIL_CRITICAL_ERRORS: u32 = 1; // un lecteur de cartes vide ferait sinon surgir « Insérez un disque »
    // SAFETY : un drapeau, et un pointeur nul que la fonction accepte
    unsafe { SetThreadErrorMode(FAIL_CRITICAL_ERRORS, std::ptr::null_mut()) };
    let letters = unsafe { GetLogicalDrives() };
    // GALERIE_CARTE : la seule lettre à regarder, pour essayer sur une fausse carte sans toucher à la vraie
    let only = std::env::var("GALERIE_CARTE").ok();
    ('A'..='Z')
        .enumerate()
        .filter(|(i, letter)| letters & (1 << i) != 0 && only.as_ref().is_none_or(|o| *o == letter.to_string()))
        .filter_map(|(_, letter)| drive(letter))
        .collect()
}

fn drive(letter: char) -> Option<Drive> {
    const REMOVABLE: u32 = 2;
    const FIXED: u32 = 3;
    let path = format!("{letter}:\\");
    // SAFETY : chaîne terminée par zéro, vivante pendant l'appel
    let kind = unsafe { GetDriveTypeW(store::wide(Path::new(&path)).as_ptr()) };
    // les lecteurs réseau sont laissés de côté : un serveur éteint bloquerait la recherche
    let dcim = matches!(kind, REMOVABLE | FIXED) && Path::new(&path).join("DCIM").is_dir();
    let usable = dcim || kind == REMOVABLE && std::fs::read_dir(&path).is_ok();
    let label = || volume_name(&path).unwrap_or_else(|| if dcim { "Carte" } else { "Lecteur" }.into());
    usable.then(|| Drive { name: format!("{} ({letter}:)", label()), path: path.clone(), dcim })
}

fn volume_name(root: &str) -> Option<String> {
    use std::ptr::null_mut;
    let mut name = [0u16; 261];
    // SAFETY : tampon de la taille annoncée, pointeurs nuls acceptés pour ce qui n'est pas demandé
    let ok = unsafe {
        let root = store::wide(Path::new(root));
        GetVolumeInformationW(root.as_ptr(), name.as_mut_ptr(), name.len() as u32, null_mut(), null_mut(), null_mut(), null_mut(), 0)
    };
    let end = name.iter().position(|&c| c == 0)?;
    (ok != 0 && end > 0).then(|| String::from_utf16_lossy(&name[..end]))
}

/// Place utilisable sur le disque de `dir`, moins une marge : un disque rempli jusqu'au bout empêcherait d'enregistrer le tri.
fn free_space(dir: &Path) -> Option<u64> {
    const MARGIN: u64 = 200_000_000;
    let mut free = 0;
    // SAFETY : chaîne terminée par zéro et entier vivants pendant l'appel, pointeurs nuls acceptés
    let ok = unsafe { GetDiskFreeSpaceExW(store::wide(dir).as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(free.saturating_sub(MARGIN))
}

// ---------- lire la carte

#[derive(Debug, Clone)]
struct CardFile {
    /// relatif à la carte, séparateur `/`
    rel: String,
    /// ce qui suit le nom de la photo : `.ARW`, `.xmp`, ou `.ARW.xmp`
    ext: String,
    size: u64,
    modified: Option<SystemTime>,
}

/// Une photo (ou une vidéo) de la carte, avec tous ses fichiers de même nom. Le premier est celui qu'on montre et qui
/// décide si la photo est déjà là : le RAW, sinon l'image, sinon la vidéo.
#[derive(Debug, Clone)]
struct Item {
    name: String,
    files: Vec<CardFile>,
    /// Image à montrer, relative à la carte ; pour une vidéo, la vignette que l'appareil range à part.
    thumb: Option<String>,
    /// Où cette photo est déjà, dans le dossier photo.
    known: Vec<String>,
}

struct Source {
    /// Change à chaque lecture : l'interface ne peut pas désigner une photo d'une lecture périmée.
    id: u64,
    root: PathBuf,
    items: Vec<Item>,
    /// Le dossier photo au moment de la lecture.
    library: Vec<FileEntry>,
}

static SOURCE: Mutex<Option<Arc<Source>>> = Mutex::new(None);

fn source(id: u64) -> Result<Arc<Source>, String> {
    SOURCE.lock().unwrap().clone().filter(|s| s.id == id).ok_or_else(|| "La carte a été relue entre-temps : recommencez.".into())
}

#[derive(Serialize)]
struct Shown {
    /// Fichier montré, relatif à la carte : reconnaît la même photo d'une lecture à l'autre.
    rel: String,
    name: String,
    /// « RAW + JPG »
    kinds: String,
    /// Poids de tous ses fichiers.
    size: u64,
    /// Prise de vue (`2026:11:13 22:05:10`) ; sans elle, l'interface se rabat sur `mtime`.
    date: Option<String>,
    mtime: u64,
    w: u32,
    h: u32,
    video: bool,
    thumb: bool,
    /// Dossier où la photo est déjà.
    known: Option<String>,
}

#[derive(Serialize)]
pub struct Opened {
    id: u64,
    path: String,
    name: String,
    items: Vec<Shown>,
    /// Photos d'un format que Planche ne lit pas.
    unreadable: usize,
    /// Dossiers de la carte qui n'ont pas pu être lus.
    unread: Vec<String>,
}

/// Lecture en cours : photos lues, photos à lire.
static READ: AtomicUsize = AtomicUsize::new(0);
static TO_READ: AtomicUsize = AtomicUsize::new(0);

/// Lit une carte de `import_cards` (`path`), ou un dossier choisi dans la boîte de Windows (`null`). `None` : boîte refermée.
#[tauri::command(async)]
pub fn import_open(path: Option<String>, title: String) -> Result<Option<Opened>, String> {
    let library = crate::root()?;
    let dir = match path {
        None => match rfd::FileDialog::new().set_title(title).pick_folder() {
            Some(dir) => dir,
            None => return Ok(None),
        },
        Some(p) => {
            // seulement ce que Planche a trouvé elle-même, ou ce qui a déjà été choisi dans la boîte de Windows
            let again = SOURCE.lock().unwrap().as_ref().is_some_and(|s| s.root == Path::new(&p));
            if !again && !import_cards().iter().any(|c| c.path == p) {
                return Err("Cette carte n'est plus branchée.".into());
            }
            PathBuf::from(p)
        }
    };
    let (source, opened) = read_source(&dir, &library)?;
    *SOURCE.lock().unwrap() = Some(Arc::new(source));
    Ok(Some(opened))
}

fn ext_of(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default()
}

/// 0 RAW, 1 image, 2 vidéo, 3 autre.
fn rank(name: &str) -> u8 {
    match scan::kind(name) {
        Some((_, _, true)) => 0,
        Some(_) => 1,
        None if scan::is_video(name) => 2,
        None => 3,
    }
}

/// `A7V1.ARW` → (`A7V1`, `.ARW`). Les réglages écrits sous `A7V1.ARW.xmp` vont aussi avec `A7V1`.
fn split(name: &str) -> (&str, &str) {
    let Some(at) = name.rfind('.') else { return (name, "") };
    let inner = &name[..at];
    let at = if ext_of(name) == "xmp" && rank(inner) < 3 { inner.rfind('.').unwrap_or(at) } else { at };
    name.split_at(at)
}

fn file_name(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

/// Le nom d'avant un éventuel numéro : une photo importée sous `A7V1 (2).ARW`, parce qu'une autre s'appelait déjà
/// `A7V1.ARW`, reste reconnue.
fn first_name(name: &str) -> String {
    let (stem, ext) = split(name);
    let before = stem.strip_suffix(')').and_then(|s| s.rsplit_once(" (")).filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    format!("{}{ext}", before.map_or(stem, |(s, _)| s)).to_lowercase()
}

/// Tous les fichiers de la carte, et les dossiers qui n'ont pas pu être lus.
fn walk(root: &Path) -> Result<(Vec<CardFile>, Vec<String>), String> {
    // shortcut: au-delà, la page deviendrait trop lourde ; à relever si de vraies cartes en ont davantage
    const MOST: usize = 60_000;
    let (mut out, mut unread, mut stack) = (Vec::new(), Vec::new(), vec![(root.to_path_buf(), String::new())]);
    while let Some((dir, prefix)) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if prefix.is_empty() => return Err(format!("{} n'est pas lisible : {e}", root.display())),
            Err(_) => {
                unread.push(prefix);
                continue;
            }
        };
        for e in entries {
            let Ok((e, md)) = e.and_then(|e| e.metadata().map(|md| (e, md))) else {
                unread.push(prefix.clone());
                break;
            };
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with(['.', '$']) {
                continue; // corbeilles, fichiers cachés de macOS
            }
            let rel = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            if md.is_dir() {
                // Sony : vignettes des vidéos et doublons allégés, qui ne sont pas des prises de vue
                let doubles = prefix.to_uppercase().ends_with("M4ROOT") && matches!(name.to_uppercase().as_str(), "THMBNL" | "SUB");
                if !doubles && name != "System Volume Information" {
                    stack.push((e.path(), rel));
                }
            } else if md.is_file() {
                // (un lien n'est pas un fichier : rien n'est lu hors de la carte)
                out.push(CardFile { rel, ext: split(&name).1.into(), size: md.len(), modified: md.modified().ok() });
            }
        }
        if out.len() > MOST {
            return Err("Ce dossier contient trop de fichiers : choisissez un dossier plus précis.".into());
        }
    }
    Ok((out, unread))
}

fn seconds_of(t: Option<SystemTime>) -> u64 {
    t.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

/// Dimensions à l'affichage et heure de prise de vue, sans décoder l'image ; `None` si elle est illisible.
fn look(path: &Path) -> Option<((u32, u32), Option<String>)> {
    let ext = ext_of(&path.to_string_lossy());
    let ((w, h), date) = match ext.as_str() {
        e if RAW_EXT.contains(&e) => raw::raw_meta(path).map(|(dims, date, _)| (dims, date)),
        "jpg" | "jpeg" => raw::jpeg_meta(path),
        _ => thumbs::image_dims(path).map(|dims| (dims, None)),
    }?;
    Some(((w.max(1), h.max(1)), clock(date)))
}

/// Une horloge jamais réglée écrit « 0000:00:00 ».
fn clock(date: Option<String>) -> Option<String> {
    date.filter(|d| crate::seconds(d).is_some_and(|s| s > 0))
}

fn read_source(card: &Path, library: &Path) -> Result<(Source, Opened), String> {
    READ.store(0, SeqCst);
    TO_READ.store(0, SeqCst);
    let (files, unread) = walk(card)?;
    let library_files = scan::walk(library).0;

    let mut groups: HashMap<(String, String), Vec<CardFile>> = HashMap::new();
    for f in files {
        let (dir, name) = f.rel.rsplit_once('/').unwrap_or(("", &f.rel));
        groups.entry((dir.to_string(), split(name).0.to_lowercase())).or_default().push(f);
    }
    let mut unreadable = 0;
    let mut items: Vec<Item> = groups
        .into_values()
        .filter_map(|mut files| {
            files.sort_by_key(|f| (rank(&f.rel), f.rel.to_lowercase()));
            let main = &files[0].rel;
            if rank(main) == 3 {
                unreadable += files.iter().any(|f| scan::unread_ext(&f.rel).is_some()) as usize;
                return None;
            }
            Some(Item { name: split(file_name(main)).0.to_string(), files, thumb: None, known: Vec::new() })
        })
        .collect();
    items.sort_by(|a, b| a.files[0].rel.cmp(&b.files[0].rel));
    TO_READ.store(items.len(), SeqCst);

    // déjà importée : un fichier de même nom et de même poids, n'importe où dans le dossier photo
    let mut there: HashMap<(String, u64), Vec<&FileEntry>> = HashMap::new();
    for f in &library_files {
        there.entry((first_name(file_name(&f.rel)), f.size)).or_default().push(f);
    }
    let looks: Vec<_> = items
        .par_iter_mut()
        .map(|item| {
            let main = &item.files[0];
            let video = rank(&main.rel) == 2;
            let (dims, date);
            if video {
                (dims, date) = ((16, 9), None);
                item.thumb = clip_thumb(card, &main.rel);
            } else {
                // un RAW dont l'aperçu ne se lit pas montre son JPEG ; sans JPEG, sa case le dit, et il se copie comme les autres
                let images = item.files.iter().filter(|f| rank(&f.rel) < 2);
                let seen = images.map(|f| &f.rel).find_map(|rel| Some((rel, look(&card.join(rel))?)));
                let (rel, read) = seen.unwrap_or_else(|| (&main.rel, ((3, 2), raw::read_raw(&card.join(&main.rel)).and_then(|i| clock(i.date)))));
                (dims, date) = read;
                item.thumb = Some(rel.clone());
            }
            // des RAW non compressés ont tous le même poids : quand les deux heures de prise de vue se lisent, elles tranchent
            // (pas pour une photo qui n'est qu'en ligne : la lire la téléchargerait)
            let same_shot = |f: &&&FileEntry| date.is_none() || f.online || look(&library.join(&f.rel)).and_then(|(_, d)| d).is_none_or(|d| Some(d) == date);
            let twins = there.get(&(first_name(file_name(&main.rel)), main.size)).map_or(&[][..], |v| v);
            item.known = twins.iter().filter(same_shot).map(|f| f.rel.clone()).collect();
            READ.fetch_add(1, SeqCst);
            (dims, date)
        })
        .collect();

    let shown = items
        .iter()
        .zip(looks)
        .map(|(item, ((w, h), date))| {
            let main = &item.files[0];
            let mut kinds: Vec<String> = Vec::new();
            for f in &item.files {
                let kind = if rank(&f.rel) == 0 { "RAW".to_string() } else { ext_of(&f.rel).to_uppercase() };
                if !kinds.contains(&kind) {
                    kinds.push(kind);
                }
            }
            Shown {
                rel: main.rel.clone(),
                name: item.name.clone(),
                kinds: kinds.join(" + "),
                size: item.files.iter().map(|f| f.size).sum(),
                date,
                mtime: seconds_of(main.modified),
                w,
                h,
                video: rank(&main.rel) == 2,
                thumb: item.thumb.is_some(),
                known: item.known.first().map(|rel| rel.rsplit_once('/').map_or("", |(dir, _)| dir).to_string()),
            }
        })
        .collect();
    let id = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let letter = card.to_string_lossy().chars().next().filter(|_| card.parent().is_none());
    let name = letter.and_then(drive).map_or_else(|| scan::chosen_name(card).into_owned(), |d| d.name);
    let opened = Opened { id, path: card.display().to_string(), name, items: shown, unreadable, unread };
    Ok((Source { id, root: card.to_path_buf(), items, library: library_files }, opened))
}

/// Sony range à part une image de chaque vidéo : `CLIP/C0001.MP4` → `THMBNL/C0001T01.JPG`.
fn clip_thumb(card: &Path, rel: &str) -> Option<String> {
    let (dir, name) = rel.rsplit_once('/')?;
    let thumb = format!("{}/THMBNL/{}T01.JPG", dir.rsplit_once('/')?.0, split(name).0);
    card.join(&thumb).is_file().then_some(thumb)
}

/// La vignette demandée sous `/c/<lecture>/<rang>` : faite à la demande et rangée dans le cache de Planche, jamais sur la carte.
/// Le ménage de fond (`thumbs::sweep`) la retire comme toute image dont la photo n'est pas dans le dossier photo.
pub fn thumb(path: &str) -> Option<(&'static str, Vec<u8>)> {
    let (id, i) = path.split_once('/')?;
    let source = source(id.parse().ok()?).ok()?;
    let rel = source.items.get(i.parse::<usize>().ok()?)?.thumb.as_ref()?;
    thumbs::respond(&source.root, &crate::app().data.join("cache"), 't', rel)
}

// ---------- le nom de la collection

/// Le nom de dossier tiré de ce qui a été tapé, ou ce qui ne va pas (texte vide : rien de tapé). Windows efface lui-même
/// les espaces et les points de la fin : ils sont retirés ici, et l'écran montre le nom obtenu.
fn folder_name(typed: &str) -> Result<String, String> {
    let name = typed.trim().trim_end_matches(['.', ' ']);
    if typed.trim().is_empty() {
        return Err(String::new());
    }
    if name.is_empty() || name.starts_with(['.', '$', '@']) {
        return Err("Le nom doit commencer par une lettre ou un chiffre.".into());
    }
    if let Some(c) = name.chars().find(|c| r#"<>:"/\|?*"#.contains(*c) || c.is_control()) {
        return Err(format!("Windows n'accepte pas {} dans un nom de dossier.", if c.is_control() { "ce caractère invisible".into() } else { format!("« {c} »") }));
    }
    let base = name.split('.').next().unwrap_or(name).trim_end().to_uppercase();
    let numbered = |p: &str| base.strip_prefix(p).is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n));
    if ["CON", "PRN", "AUX", "NUL"].contains(&base.as_str()) || numbered("COM") || numbered("LPT") {
        return Err(format!("« {name} » est un nom réservé par Windows : choisissez-en un autre."));
    }
    Ok(name.into())
}

/// Où vont les photos.
#[derive(Debug, PartialEq)]
struct Target {
    dir: PathBuf,
    rel: String,
    name: String,
    exists: bool,
}

/// `place` : dossier où ranger la collection, relatif au dossier photo (vide : à la racine).
fn target(root: &Path, library: &[FileEntry], place: &str, typed: &str) -> Result<Target, String> {
    let mut name = folder_name(typed)?;
    let parent = if place.is_empty() { root.to_path_buf() } else { root.join(place) };
    let inside = |dir: &Path| matches!((dir.canonicalize(), root.canonicalize()), (Ok(d), Ok(r)) if d.starts_with(&r));
    if !place.is_empty() && !thumbs::valid_rel(place) || !parent.is_dir() || !inside(&parent) {
        return Err("Le dossier où ranger la collection n'existe plus.".into());
    }
    let dir = parent.join(&name);
    let exists = dir.symlink_metadata().is_ok();
    if exists {
        if !dir.is_dir() {
            return Err(format!("Un fichier s'appelle déjà « {name} » à cet endroit."));
        }
        // un lien mènerait ailleurs que là où l'écran le dit ; et le nom est repris tel qu'écrit sur le disque (majuscules)
        let (Ok(real), Ok(real_parent)) = (dir.canonicalize(), parent.canonicalize()) else {
            return Err(format!("« {name} » n'est pas lisible."));
        };
        if real.parent() != Some(&real_parent) {
            return Err(format!("« {name} » est un lien vers un autre dossier : choisissez un autre nom."));
        }
        name = real.file_name().map_or(name, |n| n.to_string_lossy().into_owned());
    }
    let dir = parent.join(&name);
    // au-delà de 260 caractères, beaucoup de logiciels n'ouvrent plus un fichier ; 40 pour le nom d'une photo
    if dir.join(format!("export {name}")).to_string_lossy().encode_utf16().count() + 40 > 259 {
        return Err("Ce nom est trop long pour Windows : raccourcissez-le.".into());
    }
    let rel = if place.is_empty() { name.clone() } else { format!("{place}/{name}") };
    if mixes(root, library, &rel) {
        return Err(format!("« {name} » se mélangerait à d'autres collections : choisissez un autre nom ou un autre endroit."));
    }
    Ok(Target { dir, rel, name, exists })
}

/// Des photos posées dans `rel` se fondraient-elles dans une autre collection (`raw` ou `export` rangent celle du dessus), ou en
/// absorberaient-elles une ? On le demande à la règle elle-même, avec un RAW imaginaire.
fn mixes(root: &Path, library: &[FileEntry], rel: &str) -> bool {
    let rels = |files: &[FileEntry]| scan::build_shoots(root, files).into_iter().map(|s| s.rel).collect::<HashSet<_>>();
    let one = FileEntry { rel: format!("{rel}/\u{1}.{}", RAW_EXT[0]), size: 1, mtime: 0, online: false }; // un nom que Windows refuse : aucun vrai fichier ne le porte
    let after = rels(&library.iter().cloned().chain([one]).collect::<Vec<_>>());
    !after.contains(rel) || !rels(library).is_subset(&after)
}

#[derive(Serialize)]
pub struct Check {
    /// Dossier obtenu, tel qu'il sera sur le disque.
    path: String,
    name: String,
    /// La collection existe déjà : les photos s'y ajouteraient.
    exists: bool,
    free: Option<u64>,
}

/// À chaque lettre du nom : où iront les photos, ou ce qui empêche.
#[tauri::command(async)]
pub fn import_check(id: u64, place: String, name: String) -> Result<Check, String> {
    let root = crate::root()?;
    let t = target(&root, &source(id)?.library, &place, &name)?;
    Ok(Check { path: t.dir.display().to_string().replace('/', "\\"), name: t.name, exists: t.exists, free: free_space(&root) })
}

// ---------- copier

#[derive(Debug, PartialEq)]
struct FileCopy {
    src: PathBuf,
    ext: String,
    size: u64,
}

/// Une photo à copier, et le nom qu'elle prend.
#[derive(Debug, PartialEq)]
struct Todo {
    item: usize,
    stem: String,
    copies: Vec<FileCopy>,
}

#[derive(Debug, Default)]
struct Plan {
    todo: Vec<Todo>,
    /// Photos déjà entières dans la collection.
    already: Vec<usize>,
    /// Fichiers laissés sur la carte : à côté de la même photo, un autre fichier porte leur nom (réglages repris dans Lightroom).
    kept: Vec<String>,
}

/// Le même fichier que sur la carte ?
fn same_as(source: &Source, f: &CardFile, path: &Path, size: u64, modified: Option<SystemTime>) -> bool {
    // même poids et même date (à 2 s près, la précision d'une carte) : le début suffit, un RAW y range l'heure, le
    // boîtier et ses aperçus. Reprendre un gros import ne relit donc pas tout ce qui est arrivé et déjà vérifié.
    let dated = modified.is_some() && seconds_of(modified).abs_diff(seconds_of(f.modified)) <= 2;
    let limit = if dated { 1 << 16 } else { u64::MAX };
    size == f.size && store::same_files(&source.root.join(&f.rel), path, limit, &crate::STOP_COPY).unwrap_or(false)
}

/// Décide de chaque nom avant la première copie. Une photo garde le sien, sauf si une AUTRE photo le porte déjà : elle devient
/// `nom (2)` avec tous ses fichiers, pour que le RAW et le JPEG d'une même photo restent ensemble.
fn plan(root: &Path, source: &Source, picked: &[usize], t: &Target) -> Plan {
    let chosen = scan::chosen_name(root);
    let mut there: HashMap<String, (u64, Option<SystemTime>)> = HashMap::new();
    let mut stems: HashSet<String> = HashSet::new();
    for e in std::fs::read_dir(&t.dir).into_iter().flatten().flatten() {
        let Ok(md) = e.metadata() else { continue };
        let name = e.file_name().to_string_lossy().to_lowercase();
        stems.insert(split(&name).0.to_string());
        there.insert(name, (md.len(), md.modified().ok()));
    }
    let same = |f: &CardFile, name: &str| {
        there.get(name).is_some_and(|&(size, modified)| same_as(source, f, &t.dir.join(name), size, modified))
    };
    // « déjà importée » date de la lecture de la carte, et ne compare que nom, poids et heure : à vérifier avant de ne pas copier
    let still = |f: &CardFile, rel: &str| {
        let path = root.join(rel);
        // (une photo qui n'est qu'en ligne : la lire la téléchargerait)
        path.metadata().is_ok_and(|md| md.is_file() && (scan::online_only(md.file_attributes()) || same_as(source, f, &path, md.len(), md.modified().ok())))
    };
    let mut plan = Plan::default();
    let mut taken: HashSet<String> = HashSet::new();
    let mut seen = HashSet::new();
    for &i in picked.iter().filter(|i| seen.insert(**i)) {
        let Some(item) = source.items.get(i) else { continue };
        // déjà rangée dans un sous-dossier de la même collection (`raw`)
        if item.known.iter().any(|k| k.rsplit_once('/').is_some_and(|(dir, _)| dir != t.rel && scan::home_of(dir, &chosen) == t.rel) && still(&item.files[0], k)) {
            plan.already.push(i);
            continue;
        }
        let named = |stem: &str, f: &CardFile| format!("{stem}{}", f.ext).to_lowercase();
        let main = &item.files[0];
        let stem = (1..)
            .map(|n| if n == 1 { item.name.clone() } else { format!("{} ({n})", item.name) })
            .find(|stem| {
                let low = stem.to_lowercase();
                // le fichier montré tranche ; s'il n'y est pas encore (import coupé), un autre fichier de la photo la fait reconnaître
                let ours = |f: &CardFile| same(f, &named(stem, f));
                !taken.contains(&low)
                    && (!stems.contains(&low) || ours(main) || !there.contains_key(&named(stem, main)) && item.files.iter().any(ours))
            })
            .expect("il reste toujours un nom");
        taken.insert(stem.to_lowercase());
        let mut copies = Vec::new();
        for f in &item.files {
            let name = named(&stem, f);
            if !there.contains_key(&name) {
                copies.push(FileCopy { src: source.root.join(&f.rel), ext: f.ext.clone(), size: f.size });
            } else if !same(f, &name) {
                plan.kept.push(format!("{stem}{}", f.ext));
            }
        }
        if copies.is_empty() {
            plan.already.push(i);
        } else {
            plan.todo.push(Todo { item: i, stem, copies });
        }
    }
    plan
}

/// Import en cours : photos copiées, photos à copier ; octets des fichiers passés, du fichier en cours, à copier en tout.
static PHOTOS: AtomicUsize = AtomicUsize::new(0);
static TO_COPY: AtomicUsize = AtomicUsize::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static IN_FILE: AtomicU64 = AtomicU64::new(0);
static ALL_BYTES: AtomicU64 = AtomicU64::new(0);

#[derive(Serialize)]
pub struct Progress {
    read: usize,
    to_read: usize,
    photos: usize,
    to_copy: usize,
    bytes: u64,
    all_bytes: u64,
}

#[tauri::command]
pub fn import_progress() -> Progress {
    Progress {
        read: READ.load(SeqCst),
        to_read: TO_READ.load(SeqCst),
        photos: PHOTOS.load(SeqCst),
        to_copy: TO_COPY.load(SeqCst),
        bytes: BYTES.load(SeqCst) + IN_FILE.load(SeqCst),
        all_bytes: ALL_BYTES.load(SeqCst),
    }
}

/// Arrête l'import au milieu du fichier en cours, dont rien ne reste ; les photos déjà copiées restent.
#[tauri::command]
pub fn import_stop() {
    crate::STOP_COPY.store(1, SeqCst);
}

#[derive(Serialize, Default, Debug)]
pub struct Imported {
    rel: String,
    name: String,
    /// Rangs des photos entières dans la collection : celles qui viennent d'arriver et celles qui y étaient.
    done: Vec<usize>,
    copied: usize,
    already: usize,
    /// « nom sur la carte → nom dans la collection »
    renamed: Vec<String>,
    kept: Vec<String>,
    /// « nom du fichier : raison »
    failures: Vec<String>,
    /// Ce qui a arrêté l'import avant la fin (carte retirée, disque plein) ; vide quand c'est l'utilisateur.
    halted: Option<&'static str>,
}

/// `add` : l'écran a annoncé que la collection existe et que les photos s'y ajoutent.
#[tauri::command(async)]
pub fn import_run(id: u64, items: Vec<usize>, place: String, name: String, add: bool) -> Result<Imported, String> {
    let (root, source) = (crate::root()?, source(id)?);
    let _copying = crate::start_copy()?;
    let done = run(&root, &source, &items, &place, &name, add, free_space(&root), &|arriving| crate::forget_the_departed(&root, arriving));
    *crate::READ.lock().unwrap() = None; // la dernière lecture du dossier photo ne connaît pas ce qui vient d'arriver
    done
}

fn volume(n: u64) -> String {
    if n >= 1_000_000_000 { format!("{:.1} Go", n as f64 / 1e9).replace('.', ",") } else { format!("{} Mo", n.div_ceil(1_000_000)) }
}

/// `arriving` reçoit la clé et l'empreinte des photos qui vont arriver, avant la première copie : une relecture du dossier au
/// milieu de l'import les verrait sinon à la place d'une ancienne photo du même nom, avec ses marques.
fn run(root: &Path, source: &Source, picked: &[usize], place: &str, name: &str, add: bool, free: Option<u64>, arriving: &dyn Fn(&[(String, String)])) -> Result<Imported, String> {
    for counter in [&PHOTOS, &TO_COPY] {
        counter.store(0, SeqCst);
    }
    for counter in [&BYTES, &IN_FILE, &ALL_BYTES] {
        counter.store(0, SeqCst);
    }
    let t = target(root, &source.library, place, name)?;
    if t.exists != add {
        return Err(if add { format!("« {} » n'existe plus.", t.name) } else { format!("« {} » existe déjà.", t.name) });
    }
    if source.root.read_dir().is_err() {
        return Err("La carte n'est plus branchée : remettez-la, puis recommencez.".into());
    }
    // une autre carte du même appareil a les mêmes dossiers et les mêmes numéros : ses photos passeraient pour celles qui ont été
    // choisies, et la première carte serait effacée pour rien. (Un fichier absent, lui, échouera à sa copie, sous son nom.)
    let changed = |f: &CardFile| {
        let now = source.root.join(&f.rel).metadata();
        now.is_ok_and(|md| md.len() != f.size || seconds_of(md.modified().ok()).abs_diff(seconds_of(f.modified)) > 2)
    };
    if picked.iter().filter_map(|&i| source.items.get(i)).any(|item| changed(&item.files[0])) {
        return Err("Ce n'est plus la carte qui a été lue, ou ses photos ont changé. Rien n'a été copié : choisissez-la de nouveau en haut de la page.".into());
    }
    let plan = plan(root, source, picked, &t);
    let bytes: u64 = plan.todo.iter().flat_map(|p| &p.copies).map(|c| c.size).sum();
    TO_COPY.store(plan.todo.len(), SeqCst);
    ALL_BYTES.store(bytes, SeqCst);
    if let Some(free) = free.filter(|free| bytes > *free) {
        return Err(format!("Pas assez de place : il faut {}, il reste {}. Rien n'a été copié.", volume(bytes), volume(free)));
    }
    let mut out = Imported { rel: t.rel.clone(), name: t.name.clone(), already: plan.already.len(), done: plan.already, kept: plan.kept, ..Default::default() };
    if plan.todo.is_empty() || crate::STOP_COPY.load(SeqCst) != 0 {
        return Ok(out);
    }
    let mut news = Vec::new();
    for p in &plan.todo {
        for f in source.items[p.item].files.iter().filter(|f| p.copies.iter().any(|c| c.ext == f.ext)) {
            let rel = format!("{}/{}{}", t.rel, p.stem, f.ext);
            let key = match rank(&f.rel) {
                0 => rel.clone(),
                1 => format!("{}|{}", t.rel, p.stem.to_lowercase()),
                _ => continue,
            };
            news.push((key, scan::fingerprint(&FileEntry { rel, size: f.size, mtime: seconds_of(f.modified), online: false })));
        }
    }
    arriving(&news);
    let export = t.dir.join(format!("export {}", t.name));
    if t.exists {
        store::clean_partials(&t.dir);
    } else {
        std::fs::create_dir(&t.dir).and_then(|()| std::fs::create_dir(&export)).map_err(|e| {
            let _ = std::fs::remove_dir(&t.dir);
            format!("Le dossier « {} » n'a pas pu être créé : {e}", t.name)
        })?;
    }
    let mut before = 0; // octets des fichiers déjà passés
    'photos: for p in &plan.todo {
        let mut whole = true;
        for c in &p.copies {
            let copied = store::copy_checked(&c.src, &p.stem, &c.ext, &t.dir, &crate::STOP_COPY, &IN_FILE);
            before += c.size;
            IN_FILE.store(0, SeqCst);
            BYTES.store(before, SeqCst);
            let Err(e) = copied else { continue };
            whole = false;
            if crate::STOP_COPY.load(SeqCst) != 0 {
                break 'photos;
            }
            out.halted = if source.root.read_dir().is_err() {
                Some("La carte a été retirée")
            } else if e.kind() == std::io::ErrorKind::StorageFull {
                Some("Le disque est plein")
            } else if !t.dir.is_dir() {
                Some("Le dossier de la collection n'est plus joignable")
            } else {
                None
            };
            if out.halted.is_some() {
                break 'photos;
            }
            out.failures.push(format!("{}{} : {e}", p.stem, c.ext));
        }
        if whole {
            out.done.push(p.item);
            out.copied += 1;
            PHOTOS.fetch_add(1, SeqCst);
            let name = &source.items[p.item].name;
            if p.stem != *name {
                out.renamed.push(format!("{name} → {}", p.stem));
            }
        }
    }
    // rien n'est arrivé : les dossiers créés pour rien repartent (`remove_dir` refuse un dossier qui contient quelque chose)
    if !t.exists && t.dir.read_dir().is_ok_and(|mut d| d.all(|e| e.is_ok_and(|e| e.path() == export))) {
        let _ = std::fs::remove_dir(&export).and_then(|()| std::fs::remove_dir(&t.dir));
    }
    Ok(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::tests::fake_arw;
    use std::fs;
    use std::time::Duration;

    struct Dirs {
        base: PathBuf,
        card: PathBuf,
        root: PathBuf,
    }
    impl Drop for Dirs {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.base);
        }
    }
    impl Dirs {
        fn new(name: &str) -> Dirs {
            let base = std::env::temp_dir().canonicalize().unwrap().join(format!("planche-import-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&base);
            let (card, root) = (base.join("carte"), base.join("photos"));
            fs::create_dir_all(&card).unwrap();
            fs::create_dir_all(&root).unwrap();
            Dirs { base, card, root }
        }
        fn put(dir: &Path, rel: &str, bytes: &[u8]) {
            let path = dir.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        fn read(&self) -> (Source, Opened) {
            read_source(&self.card, &self.root).unwrap()
        }
        fn import(&self, source: &Source, picked: &[usize], place: &str, name: &str, add: bool) -> Result<Imported, String> {
            run(&self.root, source, picked, place, name, add, None, &|_| ())
        }
        /// Fichiers d'une collection, triés, sans les dossiers.
        fn files(&self, rel: &str) -> Vec<String> {
            let mut v: Vec<String> = fs::read_dir(self.root.join(rel))
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.path().is_file())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        }
    }

    /// Un seul test à la fois se sert des compteurs et de l'arrêt, communs à tout le programme.
    static ONE: Mutex<()> = Mutex::new(());

    fn small_jpeg() -> Vec<u8> {
        let mut jpeg = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(16, 8).write_to(&mut jpeg, image::ImageFormat::Jpeg).unwrap();
        jpeg.into_inner()
    }

    fn all(s: &Source) -> Vec<usize> {
        (0..s.items.len()).collect()
    }

    #[test]
    fn a_card_is_read_as_photos_with_all_their_files() {
        let d = Dirs::new("lire");
        for (rel, bytes) in [
            ("DCIM/100MSDCF/A1.ARW", fake_arw("2026:11:13 10:00:00", 1)),
            ("DCIM/100MSDCF/A1.JPG", b"jpg".to_vec()),
            ("DCIM/100MSDCF/a1.xmp", b"xmp".to_vec()),
            ("DCIM/100MSDCF/A1.ARW.xmp", b"xmp".to_vec()),
            ("DCIM/101MSDCF/A1.ARW", fake_arw("2026:11:14 10:00:00", 8)),
            ("DCIM/101MSDCF/seul.xmp", b"xmp".to_vec()),
            ("DCIM/100CANON/IMG_1.HEIC", b"heic".to_vec()),
            ("DCIM/100CANON/IMG_2.CR3", b"illisible".to_vec()),
            ("DCIM/100CANON/IMG_3.NEF", b"illisible".to_vec()),
            ("DCIM/100CANON/IMG_3.JPG", small_jpeg()),
            ("DCIM/100MSDCF/._A1.ARW", b"macOS".to_vec()),
            ("$RECYCLE.BIN/B.ARW", b"x".to_vec()),
            ("PRIVATE/M4ROOT/CLIP/C0001.MP4", b"mp4".to_vec()),
            ("PRIVATE/M4ROOT/CLIP/C0001M01.XML", b"xml".to_vec()),
            ("PRIVATE/M4ROOT/SUB/C0001S03.MP4", b"petit".to_vec()),
            ("PRIVATE/M4ROOT/THMBNL/C0001T01.JPG", b"vignette".to_vec()),
        ] {
            Dirs::put(&d.card, rel, &bytes);
        }
        let (source, opened) = d.read();
        let seen: Vec<_> = opened.items.iter().map(|i| (i.rel.as_str(), i.kinds.as_str(), i.date.as_deref())).collect();
        assert_eq!(
            seen,
            [
                ("DCIM/100CANON/IMG_2.CR3", "RAW", None),
                ("DCIM/100CANON/IMG_3.NEF", "RAW + JPG", None),
                ("DCIM/100MSDCF/A1.ARW", "RAW + JPG + XMP", Some("2026:11:13 10:00:00")),
                ("DCIM/101MSDCF/A1.ARW", "RAW", Some("2026:11:14 10:00:00")),
                ("PRIVATE/M4ROOT/CLIP/C0001.MP4", "MP4", None),
            ]
        );
        assert_eq!(source.items[1].thumb.as_deref(), Some("DCIM/100CANON/IMG_3.JPG"), "l'aperçu du RAW ne se lit pas : son JPEG le montre");
        assert_eq!(source.items[2].files.len(), 4);
        assert_eq!(source.items[4].thumb.as_deref(), Some("PRIVATE/M4ROOT/THMBNL/C0001T01.JPG"));
        assert_eq!(opened.unreadable, 1, "la photo HEIC est annoncée");
        assert!(opened.unread.is_empty());

        // un lien vers une photo ou vers un dossier n'est pas suivi (Windows peut refuser d'en créer un)
        let _ = std::os::windows::fs::symlink_file(d.card.join("DCIM/100MSDCF/A1.ARW"), d.card.join("DCIM/lien.ARW"));
        Dirs::put(&d.base, "dehors/X.ARW", b"x");
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/j"]).args([d.card.join("lien"), d.base.join("dehors")]).output();
        assert!(made.unwrap().status.success());
        assert_eq!(d.read().0.items.len(), 5);
    }

    #[test]
    fn photos_already_in_the_library_are_recognized_wherever_they_are() {
        let d = Dirs::new("connues");
        let (a, b) = (fake_arw("2026:11:13 10:00:00", 1), fake_arw("2026:11:14 10:00:00", 1));
        assert_eq!(a.len(), b.len());
        for (name, bytes) in [("A.ARW", &a), ("B.ARW", &b), ("C.ARW", &a)] {
            Dirs::put(&d.card, &format!("DCIM/100MSDCF/{name}"), bytes);
        }
        Dirs::put(&d.root, "sport/handball/raw/a.arw", &a);
        Dirs::put(&d.root, "vieux/B.ARW", &a); // même nom, même poids, autre prise de vue : une autre photo
        Dirs::put(&d.root, "vieux/C.ARW", &[&a[..], b"."].concat()); // autre poids
        let known: Vec<_> = d.read().1.items.into_iter().map(|i| i.known).collect();
        assert_eq!(known, [Some("sport/handball/raw".to_string()), None, None]);
    }

    #[test]
    fn folder_names_follow_windows_rules() {
        for (typed, name) in [("  Mariage Léa & Tom  ", "Mariage Léa & Tom"), ("Noël...", "Noël"), ("13.11.2026", "13.11.2026"), ("Console", "Console"), ("COM10", "COM10")] {
            assert_eq!(folder_name(typed).as_deref(), Ok(name));
        }
        for typed in ["", "   ", "...", "a/b", "a\\b", "..\\x", "a:b", "quoi ?", "a\tb", "con", "NUL.txt", "Lpt1", "COM¹", ".cache", "$x"] {
            assert!(folder_name(typed).is_err(), "{typed:?}");
        }
    }

    #[test]
    fn a_collection_never_leaves_the_photo_folder_nor_swallows_another() {
        let d = Dirs::new("place");
        Dirs::put(&d.root, "shootings/sport/handball/A.ARW", b"x");
        Dirs::put(&d.root, "Mariage/B.ARW", b"x");
        Dirs::put(&d.root, "fichier", b"x");
        fs::create_dir_all(d.base.join("dehors")).unwrap();
        let files = scan::walk(&d.root).0;
        let at = |place: &str, name: &str| target(&d.root, &files, place, name);
        let t = at("shootings/sport", "basket").unwrap();
        assert_eq!((t.rel.as_str(), t.exists), ("shootings/sport/basket", false));
        let t = at("", "MARIAGE").unwrap();
        assert_eq!((t.rel.as_str(), t.exists), ("Mariage", true), "le nom est celui du disque");
        for (place, name) in [("..", "x"), ("../dehors", "x"), ("shootings\\sport", "x"), ("absent", "x"), ("C:/", "x"), ("", "fichier")] {
            assert!(at(place, name).is_err(), "{place} {name}");
        }
        // un dossier qui range des collections peut en devenir une ; un dossier de rangement, non
        assert!(at("", "shootings").unwrap().exists && !at("Mariage", "soirée").unwrap().exists);
        for (place, name) in [("Mariage", "raw"), ("Mariage", "export Mariage"), ("", "100CANON")] {
            assert!(at(place, name).is_err(), "{place} {name}");
        }
        assert!(at("", &"x".repeat(200)).is_err());
    }

    #[test]
    fn an_import_copies_everything_beside_an_empty_export_folder_and_leaves_the_card_alone() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = Dirs::new("copier");
        let a = fake_arw("2026:11:13 10:00:00", 1);
        Dirs::put(&d.card, "DCIM/100MSDCF/A.ARW", &a);
        Dirs::put(&d.card, "DCIM/100MSDCF/A.JPG", b"jpg");
        Dirs::put(&d.card, "DCIM/100MSDCF/A.xmp", b"xmp");
        Dirs::put(&d.card, "DCIM/100MSDCF/B.ARW", &a);
        fs::create_dir(d.root.join("sport")).unwrap();
        let old = SystemTime::now() - Duration::from_secs(90_000);
        fs::File::options().write(true).open(d.card.join("DCIM/100MSDCF/A.ARW")).unwrap().set_modified(old).unwrap();
        let (source, _) = d.read();
        let done = d.import(&source, &[0], "sport", "Match. ", false).unwrap();
        assert_eq!((done.rel.as_str(), done.copied, done.done.as_slice()), ("sport/Match", 1, &[0][..]));
        assert_eq!(d.files("sport/Match"), ["A.ARW", "A.JPG", "A.xmp"]);
        assert_eq!(fs::read(d.root.join("sport/Match/A.ARW")).unwrap(), a);
        let modified = fs::metadata(d.root.join("sport/Match/A.ARW")).unwrap().modified().unwrap();
        assert!(old.duration_since(modified).unwrap_or_default() < Duration::from_secs(1), "la date de la photo est gardée");
        assert!(d.root.join("sport/Match/export Match").is_dir());
        assert_eq!(fs::read_dir(d.card.join("DCIM/100MSDCF")).unwrap().count(), 4);

        // le dossier d'export est ignoré tant qu'il est vide ; ce qu'on y exporte rejoint les RAW
        let shoots = || scan::build_shoots(&d.root, &scan::walk(&d.root).0);
        assert_eq!(shoots().iter().map(|s| s.rel.clone()).collect::<Vec<_>>(), ["sport/Match"]);
        Dirs::put(&d.root, "sport/Match/export Match/A.png", b"png");
        let s = shoots();
        assert_eq!((s.len(), s[0].raws[0].files["png"].as_str()), (1, "sport/Match/export Match/A.png"));

        // la collection existe : l'écran doit l'avoir dit
        assert!(d.import(&source, &[1], "sport", "match", false).is_err());
        let done = d.import(&source, &[0, 1], "sport", "match", true).unwrap();
        assert_eq!((done.copied, done.already, done.done.len()), (1, 1, 2));
        assert_eq!(d.files("sport/Match"), ["A.ARW", "A.JPG", "A.xmp", "B.ARW"]);
    }

    #[test]
    fn jpegs_alone_make_a_collection_and_their_exports_join_it() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = Dirs::new("jpeg");
        Dirs::put(&d.card, "DCIM/100CANON/IMG_1.JPG", &small_jpeg());
        Dirs::put(&d.card, "DCIM/100CANON/IMG_2.CR3", b"illisible");
        let (source, _) = d.read();
        d.import(&source, &[0], "", "Corse", false).unwrap();
        Dirs::put(&d.root, "Corse/export Corse/IMG_1.png", b"png");
        Dirs::put(&d.root, "Corse/export Corse/affiche.png", b"png");
        let s = scan::build_shoots(&d.root, &scan::walk(&d.root).0);
        assert_eq!((s.len(), s[0].rel.as_str(), s[0].exports.len()), (1, "Corse", 2));
        assert_eq!(s[0].exports.iter().find(|p| p.name.eq_ignore_ascii_case("IMG_1")).unwrap().files.len(), 2, "le même nom : une photo, deux formats");
        // un RAW dont rien ne se lit se copie comme les autres
        d.import(&source, &[1], "", "Corse", true).unwrap();
        assert_eq!(fs::read(d.root.join("Corse/IMG_2.CR3")).unwrap(), b"illisible");
    }

    #[test]
    fn raws_and_their_jpegs_make_one_photo_per_shot() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = Dirs::new("duos");
        for n in 0..3 {
            let shot = format!("2026:11:13 10:00:0{n}");
            Dirs::put(&d.card, &format!("DCIM/100MSDCF/A{n}.ARW"), &fake_arw(&shot, 1));
            Dirs::put(&d.card, &format!("DCIM/100MSDCF/A{n}.JPG"), &crate::raw::tests::camera_jpeg(&shot, &shot, None));
        }
        let (source, _) = d.read();
        d.import(&source, &all(&source), "", "Corse", false).unwrap();
        assert_eq!(d.files("Corse").len(), 6);
        let s = scan::build_shoots(&d.root, &scan::walk(&d.root).0);
        assert_eq!((s.len(), s[0].raws.len(), s[0].exports.len()), (1, 3, 0));
    }

    #[test]
    fn a_photo_of_a_collection_below_is_not_already_there() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = Dirs::new("dessous");
        let a = fake_arw("2026:11:13 10:00:00", 1);
        Dirs::put(&d.card, "DCIM/100MSDCF/A.ARW", &a);
        Dirs::put(&d.root, "sport/handball/A.ARW", &a);
        Dirs::put(&d.root, "Mariage/raw/A.ARW", &a);
        let (source, _) = d.read();
        assert_eq!(d.import(&source, &[0], "", "sport", true).unwrap().copied, 1);
        assert_eq!(d.import(&source, &[0], "", "Mariage", true).unwrap().already, 1);
    }

    /// Pour le test des commandes (main.rs) : la carte lue, comme par `import_open`, sans la boîte de Windows.
    pub fn open(card: &Path, library: &Path) -> u64 {
        let source = read_source(card, library).unwrap().0;
        let id = source.id;
        *SOURCE.lock().unwrap() = Some(Arc::new(source));
        id
    }

    #[test]
    fn two_photos_of_the_same_name_both_arrive_each_with_its_own_files() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = Dirs::new("homonymes");
        let (one, two) = (fake_arw("2026:11:13 10:00:00", 1), fake_arw("2026:11:14 10:00:00", 1));
        Dirs::put(&d.card, "DCIM/100MSDCF/A.ARW", &one);
        Dirs::put(&d.card, "DCIM/101MSDCF/A.ARW", &two);
        Dirs::put(&d.card, "DCIM/101MSDCF/A.JPG", b"jpg de la seconde");
        let (source, _) = d.read();
        let done = d.import(&source, &all(&source), "", "x", false).unwrap();
        assert_eq!(done.renamed, ["A → A (2)"]);
        assert_eq!(d.files("x"), ["A (2).ARW", "A (2).JPG", "A.ARW"]);
        assert_eq!(fs::read(d.root.join("x/A.ARW")).unwrap(), one);
        assert_eq!(fs::read(d.root.join("x/A (2).ARW")).unwrap(), two);

        let known = d.read().1.items.into_iter().map(|i| i.known.is_some()).collect::<Vec<_>>();
        assert_eq!(known, [true, true], "la seconde est reconnue sous son nom numéroté");

        // recommencer n'ajoute rien, dans un ordre ou dans l'autre
        for picked in [vec![0, 1], vec![1, 0], vec![1]] {
            let again = d.import(&source, &picked, "", "x", true).unwrap();
            assert_eq!((again.copied, again.already), (0, picked.len()));
        }
        assert_eq!(d.files("x").len(), 3);
    }

    #[test]
    fn existing_files_are_never_replaced() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = Dirs::new("garder");
        let a = fake_arw("2026:11:13 10:00:00", 1);
        Dirs::put(&d.card, "DCIM/100MSDCF/A.ARW", &a);
        Dirs::put(&d.card, "DCIM/100MSDCF/A.xmp", b"sur la carte");
        Dirs::put(&d.card, "DCIM/100MSDCF/B.ARW", &a);
        Dirs::put(&d.root, "x/A.ARW", &a);
        Dirs::put(&d.root, "x/A.xmp", b"retouches faites depuis dans Lightroom");
        Dirs::put(&d.root, "x/b.jpg", b"une autre photo, sans RAW");
        let (source, _) = d.read();
        let done = d.import(&source, &all(&source), "", "x", true).unwrap();
        assert_eq!((done.already, done.kept, done.renamed), (1, vec!["A.xmp".to_string()], vec!["B → B (2)".to_string()]));
        assert_eq!(fs::read(d.root.join("x/A.xmp")).unwrap(), b"retouches faites depuis dans Lightroom");
        assert_eq!(d.files("x"), ["A.ARW", "A.xmp", "B (2).ARW", "b.jpg"]);
    }

    #[test]
    fn an_interrupted_import_resumes_without_doubles() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = Dirs::new("reprendre");
        for n in 0..4 {
            Dirs::put(&d.card, &format!("DCIM/100MSDCF/A{n}.ARW"), &fake_arw(&format!("2026:11:13 10:00:0{n}"), 1));
            Dirs::put(&d.card, &format!("DCIM/100MSDCF/A{n}.JPG"), format!("jpg {n}").as_bytes());
        }
        let (source, _) = d.read();
        d.import(&source, &[0, 1], "", "x", false).unwrap();
        // coupé au milieu : la photo 1 n'a que son JPEG, et un début de copie traîne
        fs::remove_file(d.root.join("x/A1.ARW")).unwrap();
        Dirs::put(&d.root, "x/planche-1-1.copie-en-cours", b"debut");
        let done = d.import(&source, &all(&source), "", "x", true).unwrap();
        assert_eq!((done.copied, done.already, done.done.len()), (3, 1, 4));
        assert!(done.renamed.is_empty());
        assert_eq!(d.files("x").len(), 8);
    }

    #[test]
    fn nothing_is_created_when_nothing_can_be_copied() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = Dirs::new("rien");
        Dirs::put(&d.card, "DCIM/100MSDCF/A.ARW", &fake_arw("2026:11:13 10:00:00", 1));
        let (source, _) = d.read();
        let none = || fs::read_dir(&d.root).unwrap().count() == 0;
        // place insuffisante
        let e = run(&d.root, &source, &[0], "", "x", false, Some(100), &|_| ()).unwrap_err();
        assert!(e.starts_with("Pas assez de place"), "{e}");
        assert!(none());
        // la photo a disparu de la carte
        fs::remove_file(d.card.join("DCIM/100MSDCF/A.ARW")).unwrap();
        let done = d.import(&source, &[0], "", "x", false).unwrap();
        assert_eq!((done.copied, done.failures.len(), done.halted), (0, 1, None));
        assert!(none());
        // la carte entière
        fs::remove_dir_all(&d.card).unwrap();
        assert!(d.import(&source, &[0], "", "x", false).is_err());
        assert!(none());
    }

    /// « Déjà importée » date de la lecture de la carte : au moment de copier, seul ce qui est sur le disque compte.
    #[test]
    fn a_photo_said_to_be_there_is_copied_when_it_is_not() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = Dirs::new("deja");
        let a = fake_arw("0000:00:00 00:00:00", 1); // horloge jamais réglée : l'heure ne tranche pas
        let mut other = a.clone();
        *other.last_mut().unwrap() ^= 1; // un RAW non compressé a toujours le même poids
        for name in ["A", "B", "C"] {
            Dirs::put(&d.card, &format!("DCIM/100MSDCF/{name}.ARW"), &a);
        }
        Dirs::put(&d.root, "Mariage/raw/A.ARW", &a);
        Dirs::put(&d.root, "Mariage/raw/B.ARW", &other);
        Dirs::put(&d.root, "Mariage/raw/C.ARW", &a);
        let (source, _) = d.read();
        fs::remove_file(d.root.join("Mariage/raw/A.ARW")).unwrap(); // effacée depuis la lecture
        let done = d.import(&source, &all(&source), "", "Mariage", true).unwrap();
        assert_eq!((done.copied, done.already), (2, 1));
        assert_eq!(d.files("Mariage"), ["A.ARW", "B.ARW"]);
    }

    /// Deux cartes du même appareil ont les mêmes dossiers et les mêmes numéros.
    #[test]
    fn another_card_in_the_same_reader_is_not_taken_for_the_first() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = Dirs::new("echange");
        Dirs::put(&d.card, "DCIM/100MSDCF/A.ARW", &fake_arw("2026:11:13 10:00:00", 1));
        let (source, _) = d.read();
        Dirs::put(&d.card, "DCIM/100MSDCF/A.ARW", &[fake_arw("2026:11:14 10:00:00", 1), vec![0]].concat());
        assert!(d.import(&source, &[0], "", "x", false).is_err());
        assert_eq!(fs::read_dir(&d.root).unwrap().count(), 0);
    }
}
