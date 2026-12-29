//! Nouvelle collection depuis une carte mémoire : trouver la carte, montrer ses photos, copier celles qui sont cochées.
//! La carte n'est que lue. Dans le dossier photo, cette partie ajoute des fichiers ; elle n'en remplace ni n'en efface aucun.
//! L'interface ne donne aucun chemin de photo : elle désigne les photos par leur rang dans la dernière lecture (`Source`).

use crate::scan::{self, FileEntry, RAW_EXT};
use crate::{raw, store, thumbs};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::Write;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::{AtomicI32, AtomicU64, AtomicUsize, Ordering::SeqCst};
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

const REMOVABLE: u32 = 2;
const FIXED: u32 = 3;

fn kind_of(letter: char) -> u32 {
    // SAFETY : chaîne terminée par zéro, vivante pendant l'appel
    unsafe { GetDriveTypeW(store::wide(Path::new(&format!("{letter}:\\"))).as_ptr()) }
}

fn drive(letter: char) -> Option<Drive> {
    let path = format!("{letter}:\\");
    let kind = kind_of(letter);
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

/// Voir `camera_place` ; un disque fixe n'est pas une carte, même avec un dossier `DCIM`.
pub fn on_card(dir: &Path) -> bool {
    camera_place(dir).is_some_and(|letter| kind_of(letter) == REMOVABLE && Path::new(&format!("{letter}:\\DCIM")).is_dir())
}

/// La lettre du lecteur dont `dir` est la racine, ou le dossier `DCIM` : ce que l'explorateur montre d'une carte d'appareil photo.
fn camera_place(dir: &Path) -> Option<char> {
    let letter = letter_of(dir)?;
    let first = dir.components().find_map(|part| if let Component::Normal(name) = part { Some(name) } else { None });
    first.is_none_or(|name| name.eq_ignore_ascii_case("DCIM")).then_some(letter)
}

/// La carte où se trouve aussi le dossier de photos : tout y paraîtrait « déjà importé », et elle serait effacée.
fn shared_card(library: &Path, dir: &Path) -> Option<char> {
    // un lecteur de cartes peut se dire fixe : il reste que le dossier de photos y tient la place de celui de l'appareil
    let as_camera = || camera_place(library).is_some() && camera_place(dir).is_some();
    letter_of(library).filter(|l| letter_of(dir) == Some(*l) && (kind_of(*l) == REMOVABLE || as_camera()))
}

fn letter_of(dir: &Path) -> Option<char> {
    let Component::Prefix(drive) = dir.components().next()? else { return None };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = drive.kind() else { return None };
    Some(letter.to_ascii_uppercase() as char)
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
    /// Déjà là, mais sans ces fichiers-là (leurs rangs dans `files`).
    missing: Vec<usize>,
}

impl Item {
    /// Poids de tous ses fichiers.
    fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

struct Source {
    /// Change à chaque lecture : l'interface ne peut pas désigner une photo d'une lecture périmée.
    id: u64,
    root: PathBuf,
    /// Le nom de la carte ; `None` pour un dossier choisi dans la boîte de Windows.
    card: Option<String>,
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
    /// Ses fichiers qui n'y sont pas, par sorte (`JPG`).
    missing: Vec<String>,
}

#[derive(Serialize)]
pub struct Opened {
    id: u64,
    path: String,
    name: String,
    items: Vec<Shown>,
    /// Ce que l'import ne sait pas copier, par sorte (`HIF`, `WAV`, `CRM`) : à dire avant que la carte soit effacée.
    left: BTreeMap<String, usize>,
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
            // seulement ce que Planche a trouvé elle-même, ou ce qui a déjà été choisi dans la boîte de Windows, même avant une coupure
            let again = SOURCE.lock().unwrap().as_ref().is_some_and(|s| s.root == Path::new(&p));
            let cut = || Path::new(&p).is_dir() && matches!(noted(&crate::app().data), Ok(Some(n)) if n.path == p);
            if !again && !cut() && !import_cards().iter().any(|c| c.path == p) {
                return Err("Cette carte n'est plus branchée.".into());
            }
            PathBuf::from(p)
        }
    };
    if let Some(letter) = shared_card(&library, &dir) {
        return Err(format!("Votre dossier de photos est sur cette même carte ({letter}:) : y importer ne mettrait rien à l'abri. Choisissez-en un sur votre PC dans les Réglages."));
    }
    let (source, opened) = read_source(&dir, &library)?;
    *SOURCE.lock().unwrap() = Some(Arc::new(source));
    Ok(Some(opened))
}

fn ext_of(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default()
}

/// Ce que les appareils et Windows écrivent pour eux-mêmes : rien de photographié ni d'enregistré.
const SERVICE: &[&str] = &[
    "bnp", "inp", "int", "bin", "ind", "xml", "bdm", "cpi", "mpl", "tid", "tdt", // Sony, AVCHD
    "ctg", "dsc", "dat", "mrk", // Canon, Nikon, ordres d'impression
    "thm", "lrv", "lrf", // vignettes et doublons allégés des caméras
    "log", "txt", "url", "ini", "db", "",
];

/// La sorte d'un fichier à ne pas oublier sur la carte : tout, sauf les fichiers de service et les réglages.
fn worth(rel: &str) -> Option<String> {
    let ext = ext_of(rel);
    (ext != "xmp" && !SERVICE.contains(&ext.as_str())).then(|| sort_of(rel))
}

/// « RAW », sinon l'extension en majuscules.
fn sort_of(rel: &str) -> String {
    if rank(rel) == 0 { "RAW".into() } else { ext_of(rel).to_uppercase() }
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
    let mut there: HashMap<(String, u64), Vec<&FileEntry>> = HashMap::new();
    for f in &library_files {
        there.entry((first_name(file_name(&f.rel)), f.size)).or_default().push(f);
    }
    let twins = |f: &CardFile| there.get(&(first_name(file_name(&f.rel)), f.size)).map_or(&[][..], |v| v);
    let go = AtomicI32::new(0);
    let same_start = |f: &CardFile, copy: &FileEntry| store::same_start(&card.join(&f.rel), &library.join(&copy.rel), &go).unwrap_or(false);
    let same_end = |f: &CardFile, copy: &FileEntry| store::same_end(&card.join(&f.rel), &library.join(&copy.rel), &go).unwrap_or(false);
    // (une photo qui n'est qu'en ligne n'est pas comparée : la lire la téléchargerait)
    let copied = |f: &CardFile| twins(f).iter().any(|copy| copy.online || same_start(f, copy) && same_end(f, copy));

    let mut groups: HashMap<(String, String), Vec<CardFile>> = HashMap::new();
    for f in files {
        let (dir, name) = f.rel.rsplit_once('/').unwrap_or(("", &f.rel));
        groups.entry((dir.to_string(), split(name).0.to_lowercase())).or_default().push(f);
    }
    let mut left = BTreeMap::new();
    let mut items: Vec<Item> = groups
        .into_values()
        .filter_map(|mut files| {
            files.sort_by_key(|f| (rank(&f.rel), f.rel.to_lowercase()));
            let main = &files[0].rel;
            if rank(main) == 3 {
                for kind in files.iter().filter_map(|f| worth(&f.rel).filter(|_| !copied(f))) {
                    *left.entry(kind).or_insert(0) += 1;
                }
                return None;
            }
            Some(Item { name: split(file_name(main)).0.to_string(), files, thumb: None, known: Vec::new(), missing: Vec::new() })
        })
        .collect();
    items.sort_by(|a, b| a.files[0].rel.cmp(&b.files[0].rel));
    TO_READ.store(items.len(), SeqCst);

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
            // déjà importée : un fichier de même nom et de même poids, n'importe où dans le dossier photo. Des RAW non compressés ont tous
            // le même poids : quand les deux heures de prise de vue se lisent, elles tranchent, sinon le début du fichier. Et la fin,
            // pour une copie abîmée.
            let same_shot = |copy: &&&FileEntry| {
                let same_date = || Some(look(&library.join(&copy.rel))?.1? == *date.as_ref()?);
                copy.online || same_date().unwrap_or_else(|| same_start(main, copy)) && same_end(main, copy)
            };
            item.known = twins(main).iter().filter(same_shot).map(|f| f.rel.clone()).collect();
            // ses autres fichiers (JPEG, HEIF, note vocale) : rangés ailleurs, ou à côté sous le même nom, même retouchés
            let beside = |f: &CardFile| {
                let near = |known: &String| library.join(format!("{}{}", &known[..known.len() - split(file_name(known)).1.len()], f.ext));
                item.known.iter().any(|known| near(known).is_file())
            };
            let absent = |f: &CardFile| worth(&f.rel).is_some() && !beside(f) && !copied(f);
            item.missing = (1..item.files.len()).filter(|&n| !item.known.is_empty() && absent(&item.files[n])).collect();
            READ.fetch_add(1, SeqCst);
            (dims, date)
        })
        .collect();

    let shown = items
        .iter()
        .zip(looks)
        .map(|(item, ((w, h), date))| {
            let main = &item.files[0];
            let sorts = |files: &mut dyn Iterator<Item = &CardFile>| {
                let mut kinds: Vec<String> = Vec::new();
                files.map(|f| sort_of(&f.rel)).for_each(|kind| if !kinds.contains(&kind) { kinds.push(kind) });
                kinds
            };
            Shown {
                rel: main.rel.clone(),
                name: item.name.clone(),
                kinds: sorts(&mut item.files.iter()).join(" + "),
                size: item.size(),
                date,
                mtime: seconds_of(main.modified),
                w,
                h,
                video: rank(&main.rel) == 2,
                thumb: item.thumb.is_some(),
                known: item.known.first().map(|rel| rel.rsplit_once('/').map_or("", |(dir, _)| dir).to_string()),
                missing: sorts(&mut item.missing.iter().map(|&n| &item.files[n])),
            }
        })
        .collect();
    let id = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let letter = card.to_string_lossy().chars().next().filter(|_| card.parent().is_none());
    let drive = letter.and_then(drive).map(|d| d.name);
    let name = drive.clone().unwrap_or_else(|| scan::chosen_name(card).into_owned());
    let opened = Opened { id, path: card.display().to_string(), name, items: shown, left, unread };
    Ok((Source { id, root: card.to_path_buf(), card: drive, items, library: library_files }, opened))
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
    // même poids et même date (à 2 s près, la précision d'une carte) : le début et la fin suffisent. Reprendre un gros import ne
    // relit donc pas tout ce qui est arrivé et déjà vérifié.
    let dated = modified.is_some() && seconds_of(modified).abs_diff(seconds_of(f.modified)) <= 2;
    let (on_card, stop) = (source.root.join(&f.rel), &crate::STOP_COPY);
    let same = || if dated { Ok(store::same_start(&on_card, path, stop)? && store::same_end(&on_card, path, stop)?) } else { store::same_files(&on_card, path, stop) };
    size == f.size && same().unwrap_or(false)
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
        // déjà rangée dans un sous-dossier de la même collection (`raw`) : seuls les fichiers qui lui manquent sont à copier
        let below = |k: &&String| k.rsplit_once('/').is_some_and(|(dir, _)| dir != t.rel && scan::home_of(dir, &chosen) == t.rel);
        let put_away = item.known.iter().filter(below).find(|k| still(&item.files[0], k));
        let named = |stem: &str, f: &CardFile| format!("{stem}{}", f.ext).to_lowercase();
        let main = &item.files[0];
        let stem = match put_away {
            Some(rel) => split(file_name(rel)).0.to_string(),
            None => (1..)
                .map(|n| if n == 1 { item.name.clone() } else { format!("{} ({n})", item.name) })
                .find(|stem| {
                    let low = stem.to_lowercase();
                    // le fichier montré tranche ; s'il n'y est pas encore (import coupé), un autre fichier de la photo la fait reconnaître
                    let ours = |f: &CardFile| same(f, &named(stem, f));
                    !taken.contains(&low)
                        && (!stems.contains(&low) || ours(main) || !there.contains_key(&named(stem, main)) && item.files.iter().any(ours))
                })
                .expect("il reste toujours un nom"),
        };
        taken.insert(stem.to_lowercase());
        let mut copies = Vec::new();
        // le fichier montré en dernier : tant qu'il n'est pas arrivé, une photo coupée en deux n'est pas « déjà importée »
        for (n, f) in item.files.iter().enumerate().rev() {
            if put_away.is_some() && !item.missing.contains(&n) {
                continue;
            }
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
    /// Fichiers arrivés, même d'une photo restée incomplète.
    files: usize,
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
    let done = run(&crate::app().data, &root, &source, &items, &place, &name, add, free_space(&root), &|arriving| crate::forget_the_departed(&root, arriving));
    *crate::READ.lock().unwrap() = None; // la dernière lecture du dossier photo ne connaît pas ce qui vient d'arriver
    done
}

fn volume(n: u64) -> String {
    if n >= 1_000_000_000 { format!("{:.1} Go", n as f64 / 1e9).replace('.', ",") } else { format!("{} Mo", n.div_ceil(1_000_000)) }
}

/// `arriving` reçoit la clé et l'empreinte des photos qui vont arriver, avant la première copie : une relecture du dossier au
/// milieu de l'import les verrait sinon à la place d'une ancienne photo du même nom, avec ses marques.
fn run(data: &Path, root: &Path, source: &Source, picked: &[usize], place: &str, name: &str, add: bool, free: Option<u64>, arriving: &dyn Fn(&[(String, String)])) -> Result<Imported, String> {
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
    let key = |item: &Item| format!("{}|{}|{}", item.files[0].rel, item.size(), seconds_of(item.files[0].modified));
    let expected = |p: &Todo| (key(&source.items[p.item]), p.copies.iter().map(|c| (format!("{}{}", p.stem, c.ext), c.size)).collect());
    let photos = plan.todo.iter().map(expected).collect();
    let _noted = jot(data, &Note { root: root.into(), rel: t.rel.clone(), path: source.root.display().to_string(), card: source.card.clone(), photos });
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
            let Err(e) = copied else {
                out.files += 1;
                continue;
            };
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

// ---------- un import coupé

const NOTE: &str = "import.json";

/// Noté à côté du tri pendant la copie, effacé à la fin. Encore là au lancement suivant : l'import a été coupé (panne de courant,
/// programme arrêté), et la collection entamée a pourtant l'air entière.
#[derive(Serialize, Deserialize)]
struct Note {
    root: PathBuf,
    /// La collection.
    rel: String,
    /// D'où viennent les photos, et le nom de la carte (`Source::card`).
    path: String,
    card: Option<String>,
    /// Chaque photo à copier, comme l'interface la reconnaît (`impKey`), avec ses fichiers à l'arrivée.
    photos: Vec<(String, Vec<(String, u64)>)>,
}

/// Le fichier de l'import en cours, ouvert sans partage : une autre fenêtre ne le lit pas, elle croirait l'import coupé.
struct Noted {
    file: Option<File>,
    path: PathBuf,
}
impl Drop for Noted {
    fn drop(&mut self) {
        self.file = None; // Windows n'efface pas un fichier ouvert
        if !std::thread::panicking() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// `None` : rien n'a pu être noté (disque plein, import dans une autre fenêtre). L'import se fait quand même.
fn jot(data: &Path, note: &Note) -> Option<Noted> {
    let path = data.join(NOTE);
    let mut file = File::options().write(true).create(true).truncate(true).share_mode(0).open(&path).ok()?;
    let written = serde_json::to_vec(note).map_err(std::io::Error::from).and_then(|bytes| file.write_all(&bytes).and_then(|()| file.sync_all()));
    let noted = Noted { file: Some(file), path };
    written.ok().map(|()| noted)
}

/// `Err` : rien de noté, ou l'import se fait dans une autre fenêtre. `Ok(None)` : illisible, la panne l'a coupé lui aussi.
fn noted(data: &Path) -> std::io::Result<Option<Note>> {
    std::fs::read(data.join(NOTE)).map(|bytes| serde_json::from_slice(&bytes).ok())
}

/// Ce qui manque à un import coupé.
#[derive(Serialize)]
pub struct Cut {
    rel: String,
    path: String,
    card: Option<String>,
    /// Photos à copier en tout, et celles qui n'y sont pas.
    all: usize,
    missing: Vec<String>,
}

fn cut(data: &Path, root: &Path) -> Option<Cut> {
    let note = noted(data).ok()?;
    if note.as_ref().is_some_and(|n| n.root != root) {
        return None; // un autre dossier photo est ouvert : la question attendra le retour du premier
    }
    let cut = note.and_then(|n| {
        let dir = root.join(&n.rel);
        // un fichier ne prend son nom qu'une fois entier et relu (`store::copy_checked`)
        let here = |(name, size): &(String, u64)| dir.join(name).metadata().is_ok_and(|md| md.len() == *size);
        let missing: Vec<String> = n.photos.iter().filter(|(_, files)| !files.iter().all(here)).map(|(key, _)| key.clone()).collect();
        store::clean_partials(&dir);
        (dir.is_dir() && !missing.is_empty()).then_some(Cut { rel: n.rel, path: n.path, card: n.card, all: n.photos.len(), missing })
    });
    if cut.is_none() {
        let _ = std::fs::remove_file(data.join(NOTE)); // tout est arrivé, ou la collection a été effacée : plus rien à reprendre
    }
    cut
}

/// Au lancement : l'import que rien n'a terminé.
#[tauri::command(async)]
pub fn import_cut() -> Option<Cut> {
    cut(&crate::app().data, &crate::root().ok()?)
}

/// « Ne pas reprendre ».
#[tauri::command(async)]
pub fn import_forget() {
    let _ = std::fs::remove_file(crate::app().data.join(NOTE));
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
            run(&self.base, &self.root, source, picked, place, name, add, None, &|_| ())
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
        assert_eq!(opened.left, BTreeMap::from([("HEIC".to_string(), 1)]), "la photo HEIC est annoncée");
        assert!(opened.unread.is_empty());

        // un lien vers une photo ou vers un dossier n'est pas suivi (Windows peut refuser d'en créer un)
        let _ = std::os::windows::fs::symlink_file(d.card.join("DCIM/100MSDCF/A1.ARW"), d.card.join("DCIM/lien.ARW"));
        Dirs::put(&d.base, "dehors/X.ARW", b"x");
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/j"]).args([d.card.join("lien"), d.base.join("dehors")]).output();
        assert!(made.unwrap().status.success());
        assert_eq!(d.read().0.items.len(), 5);
    }

    /// Une carte prise pour le dossier photo : tout y paraît « déjà importé », et elle est effacée.
    #[test]
    fn the_place_of_a_camera_card_is_its_root_or_its_dcim() {
        let place = |dir: &str| camera_place(Path::new(dir));
        for dir in [r"K:\", r"K:\DCIM", r"k:\dcim\100MSDCF", r"\\?\K:\DCIM", "K:/DCIM/"] {
            assert_eq!(place(dir), Some('K'), "{dir}");
        }
        for dir in [r"K:\Photos", r"K:\Photos\DCIM", r"\\nas\carte\DCIM", "DCIM"] {
            assert_eq!(place(dir), None, "{dir}");
        }
        assert!(!on_card(Path::new(r"C:\")), "un disque fixe");
    }

    /// Certains lecteurs de cartes se disent fixes : la place du dossier de photos, celle qu'un appareil donne aux siennes, le trahit.
    #[test]
    fn a_photo_folder_in_the_place_of_a_card_is_never_imported_from_itself() {
        let shared = |library: &str, dir: &str| shared_card(Path::new(library), Path::new(dir));
        assert_eq!(kind_of('C'), FIXED);
        for (library, dir) in [(r"C:\", r"C:\"), (r"C:\DCIM", r"C:\"), (r"c:\dcim\100MSDCF", r"C:\"), (r"C:\", r"C:\DCIM")] {
            assert_eq!(shared(library, dir), Some('C'), "{library}, lu depuis {dir}");
        }
        // un disque du PC où l'on a posé la copie d'une carte
        for (library, dir) in [(r"C:\Photos", r"C:\"), (r"C:\Photos", r"C:\DCIM"), (r"C:\", r"C:\À importer"), (r"D:\", r"C:\")] {
            assert_eq!(shared(library, dir), None, "{library}, lu depuis {dir}");
        }
    }

    /// Ce que l'import laisse sur la carte se dit : sinon elle est effacée avec.
    #[test]
    fn what_stays_on_the_card_is_counted_by_kind() {
        let d = Dirs::new("laisses");
        for rel in [
            "DCIM/100MSDCF/A1.ARW", "DCIM/100MSDCF/A1.WAV", // la note vocale part avec sa photo
            "DCIM/100MSDCF/A2.HIF", "DCIM/100MSDCF/A3.HIF", "DCIM/100MSDCF/A4.WAV", "DCIM/100CANON/B1.CRM",
            // fichiers de service des appareils
            "AVF_INFO/AVIN0001.BNP", "AVF_INFO/AVIN0001.INP", "AVF_INFO/AVIN0001.INT", "AVF_INFO/PRV00001.BIN", "PRIVATE/SONY/SONYCARD.IND",
            "PRIVATE/M4ROOT/MEDIAPRO.XML", "PRIVATE/M4ROOT/CLIP/C0001.MP4", "PRIVATE/M4ROOT/CLIP/C0001M01.XML", "PRIVATE/M4ROOT/STATUS.BIN",
            "PRIVATE/AVCHD/BDMV/INDEX.BDM", "PRIVATE/AVCHD/BDMV/CLIPINF/00000.CPI", "PRIVATE/AVCHD/BDMV/PLAYLIST/00000.MPL",
            "PRIVATE/AVCHD/AVCHDTN/THUMB.TID", "PRIVATE/AVCHD/AVCHDTN/THUMB.TDT", "CANONMSC/M0100.CTG", "NIKON001.DSC", "DCIM/100NIKON/NC_FLLST.DAT",
            "MISC/AUTPRINT.MRK", "DCIM/100GOPRO/GX010001.THM", "DCIM/100GOPRO/GL010001.LRV", "DCIM/DJI_001/DJI_0001.LRF", "Thumbs.db", "sans_extension",
        ] {
            Dirs::put(&d.card, rel, b"x");
        }
        let left = |d: &Dirs| d.read().1.left.into_iter().collect::<Vec<_>>();
        let of = |kinds: &[(&str, usize)]| kinds.iter().map(|(k, n)| (k.to_string(), *n)).collect::<Vec<_>>();
        assert_eq!(left(&d), of(&[("CRM", 1), ("HIF", 2), ("WAV", 1)]));
        // rangé à la main dans le dossier photo, un HIF n'est plus à signaler
        Dirs::put(&d.root, "Match/A2.HIF", b"x");
        assert_eq!(left(&d), of(&[("CRM", 1), ("HIF", 1), ("WAV", 1)]));
    }

    /// Le RAW est là, mais pas son JPEG : « déjà importée » tout court ferait croire que toute la photo y est.
    #[test]
    fn a_photo_already_there_says_which_of_its_files_is_not() {
        let d = Dirs::new("incomplete");
        let raw = |n: usize| fake_arw(&format!("2026:11:13 10:00:0{n}"), 1);
        let jpeg = |n: usize| format!("jpeg de l'appareil {n}").into_bytes();
        for n in 1..=5 {
            Dirs::put(&d.card, &format!("DCIM/100MSDCF/A{n}.ARW"), &raw(n));
            Dirs::put(&d.card, &format!("DCIM/100MSDCF/A{n}.JPG"), &jpeg(n));
            Dirs::put(&d.card, &format!("DCIM/100MSDCF/A{n}.WAV"), b"son");
            Dirs::put(&d.card, &format!("DCIM/100MSDCF/A{n}.xmp"), b"xmp"); // un réglage repris depuis dans Lightroom : jamais réclamé
        }
        for (rel, bytes) in [
            ("Match/A1.ARW", raw(1)), ("Match/A1.JPG", jpeg(1)), ("Match/A1.WAV", b"son".to_vec()), // tout y est
            ("Match/A2.ARW", raw(2)), // le RAW seul
            ("Match/raw/A3 (2).ARW", raw(3)), ("Match/raw/A3 (2).WAV", b"son".to_vec()), ("Ailleurs/A3.JPG", jpeg(3)), // dispersés
            ("Match/A4.ARW", raw(4)), ("Match/A4.JPG", b"retouche, sous le meme nom".to_vec()), ("Match/A4.WAV", b"son".to_vec()),
        ] {
            Dirs::put(&d.root, rel, &bytes);
        }
        let seen: Vec<_> = d.read().1.items.into_iter().map(|i| (i.known.is_some(), i.missing.join(" "))).collect();
        let of = |known: bool, missing: &str| (known, missing.to_string());
        assert_eq!(seen, [of(true, ""), of(true, "JPG WAV"), of(true, ""), of(true, ""), of(false, "")]);
    }

    /// La photo dont il manque un fichier, cochée et importée dans la collection de son RAW : lui seul arrive.
    #[test]
    fn a_missing_jpeg_joins_its_raw_without_a_second_raw() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = Dirs::new("jpeg-oublie");
        for (n, name) in ["A", "B", "C"].into_iter().enumerate() {
            Dirs::put(&d.card, &format!("DCIM/100MSDCF/{name}.ARW"), &fake_arw(&format!("2026:11:13 10:00:0{n}"), 1));
            Dirs::put(&d.card, &format!("DCIM/100MSDCF/{name}.JPG"), format!("jpeg {n}").as_bytes());
        }
        for (name, there) in [("A", "raw/A (2)"), ("B", "B"), ("C", "raw/C")] {
            fs::create_dir_all(d.root.join("Mariage/raw")).unwrap();
            fs::copy(d.card.join(format!("DCIM/100MSDCF/{name}.ARW")), d.root.join(format!("Mariage/{there}.ARW"))).unwrap();
        }
        Dirs::put(&d.root, "Mariage/C.JPG", b"une autre photo, plus lourde"); // le nom est pris : elle reste, et c'est dit
        let (source, _) = d.read();
        let done = d.import(&source, &all(&source), "", "Mariage", true).unwrap();
        assert_eq!(d.files("Mariage"), ["A (2).JPG", "B.ARW", "B.JPG", "C.JPG"]);
        assert_eq!(d.files("Mariage/raw"), ["A (2).ARW", "C.ARW"]);
        assert_eq!((done.copied, done.already, done.kept), (2, 1, vec!["C.JPG".to_string()]));
    }

    /// Arrêté ou coupé entre les fichiers d'une photo : c'est son RAW qui la fait dire « déjà importée », il arrive en dernier.
    #[test]
    fn the_raw_of_a_photo_arrives_last() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = Dirs::new("dernier");
        for ext in ["ARW", "JPG", "WAV", "xmp"] {
            Dirs::put(&d.card, &format!("DCIM/100MSDCF/A.{ext}"), &fake_arw("2026:11:13 10:00:00", 1));
        }
        let (source, _) = d.read();
        let t = target(&d.root, &source.library, "", "x").unwrap();
        let copies: Vec<_> = plan(&d.root, &source, &[0], &t).todo[0].copies.iter().map(|c| c.ext.clone()).collect();
        assert_eq!((copies.len(), copies[3].as_str()), (4, ".ARW"));
    }

    /// Panne de courant, programme arrêté net : la collection entamée a l'air entière, et la carte serait effacée. L'import coupé se
    /// dit donc au lancement suivant, avec ce qui manque.
    #[test]
    fn an_import_cut_short_is_told_at_the_next_launch() {
        use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = Dirs::new("coupe");
        for name in ["A.ARW", "B.ARW", "B.JPG", "C.ARW"] {
            Dirs::put(&d.card, &format!("DCIM/100MSDCF/{name}"), name.as_bytes());
        }
        let (source, opened) = d.read();
        let next_launch = || cut(&d.base, &d.root);
        d.import(&source, &[0], "", "Match", false).unwrap();
        assert!(next_launch().is_none(), "un import fini ne laisse rien");

        let die = |_: &[(String, String)]| {
            assert!(next_launch().is_none(), "ouverte pendant l'import, une autre fenêtre ne le croit pas coupé");
            resume_unwind(Box::new("coupé"))
        };
        let interrupted = || catch_unwind(AssertUnwindSafe(|| run(&d.base, &d.root, &source, &[0, 1, 2], "", "Match", true, None, &die)));
        assert!(interrupted().is_err());
        Dirs::put(&d.root, "Match/B.ARW", b"B.ARW"); // arrivé avant la coupure, pas son JPEG
        Dirs::put(&d.root, "Match/planche-1-0.copie-en-cours", b"la moitie d'un RAW");
        let left = next_launch().expect("deux photos manquent");
        let key = |i: &Shown| format!("{}|{}|{}", i.rel, i.size, i.mtime);
        assert_eq!((left.rel.as_str(), left.all, left.missing), ("Match", 2, vec![key(&opened.items[1]), key(&opened.items[2])]));
        assert_eq!((left.path, left.card), (opened.path, None), "un dossier, pas une carte");
        assert_eq!(d.files("Match"), ["A.ARW", "B.ARW"], "le fichier coupé ne reste pas dans la collection");

        assert!(cut(&d.base, &d.card).is_none(), "un autre dossier photo est ouvert");
        assert!(next_launch().is_some(), "revenu au premier, la question se repose tant qu'elle n'a pas de réponse");
        d.import(&source, &[1, 2], "", "Match", true).unwrap();
        assert!(next_launch().is_none(), "repris et terminé");

        // plus rien à reprendre : tout est arrivé, la collection a été effacée, ou le journal est illisible
        fs::remove_file(d.root.join("Match/C.ARW")).unwrap();
        assert!(interrupted().is_err());
        Dirs::put(&d.root, "Match/C.ARW", b"C.ARW");
        assert!(next_launch().is_none());
        fs::remove_file(d.root.join("Match/C.ARW")).unwrap();
        assert!(next_launch().is_none(), "la réponse est retenue");
        assert!(interrupted().is_err());
        fs::remove_dir_all(d.root.join("Match")).unwrap();
        assert!(next_launch().is_none());
        fs::write(d.base.join("import.json"), "{").unwrap();
        assert!(next_launch().is_none());
        assert!(!d.base.join("import.json").exists());
    }

    /// Une copie faite ailleurs et coupée par une panne garde parfois son poids entier, avec des zéros à la place du reste.
    #[test]
    fn a_damaged_copy_of_the_right_weight_is_not_taken_for_the_photo() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = Dirs::new("abimee");
        let long = |head: Vec<u8>| [head, (0..300_000u32).map(|n| (n % 251) as u8 + 1).collect()].concat();
        let zeroed = |mut bytes: Vec<u8>, from: usize, to: usize| {
            bytes[from..to].fill(0);
            bytes
        };
        let raw = long(fake_arw("2026:11:13 10:00:00", 1));
        let clip = long(b"video, sans heure de prise de vue".to_vec());
        let (end, half) = (raw.len(), raw.len() / 2);
        for (name, bytes, copy) in [
            ("BON.ARW", &raw, raw.clone()),
            ("FIN.ARW", &raw, zeroed(raw.clone(), half, end)),
            ("DEBUT.ARW", &raw, zeroed(raw.clone(), 0, half)),
            ("CLIP_BON.MP4", &clip, clip.clone()),
            ("CLIP_DEBUT.MP4", &clip, zeroed(clip.clone(), 0, half)),
            ("CLIP_FIN.MP4", &clip, zeroed(clip.clone(), half, clip.len())),
        ] {
            Dirs::put(&d.card, &format!("DCIM/100MSDCF/{name}"), bytes);
            Dirs::put(&d.root, &format!("Match/{name}"), &copy);
            // même date que sur la carte : le cas où la copie n'est relue qu'à moitié
            let date = fs::metadata(d.card.join(format!("DCIM/100MSDCF/{name}"))).unwrap().modified().unwrap();
            fs::File::options().write(true).open(d.root.join(format!("Match/{name}"))).unwrap().set_modified(date).unwrap();
        }
        let (source, opened) = d.read();
        let known: Vec<_> = opened.items.iter().filter(|i| i.known.is_some()).map(|i| i.rel.rsplit('/').next().unwrap()).collect();
        assert_eq!(known, ["BON.ARW", "CLIP_BON.MP4"]);
        // importées au même endroit : une copie entière arrive à côté de l'abîmée, qui reste
        let done = d.import(&source, &all(&source), "", "Match", true).unwrap();
        assert_eq!((done.copied, done.already), (4, 2));
        assert_eq!(fs::read(d.root.join("Match/FIN (2).ARW")).unwrap(), raw);
        assert_eq!(fs::read(d.root.join("Match/CLIP_DEBUT (2).MP4")).unwrap(), clip);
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
        let e = run(&d.base, &d.root, &source, &[0], "", "x", false, Some(100), &|_| ()).unwrap_err();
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

    /// Le RAW ne se lit plus, son JPEG est arrivé : « rien n'a été copié, aucun dossier n'a été créé » serait faux.
    #[test]
    fn a_photo_copied_by_half_is_not_nothing() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = Dirs::new("moitie");
        Dirs::put(&d.card, "DCIM/100MSDCF/A.ARW", &fake_arw("2026:11:13 10:00:00", 1));
        Dirs::put(&d.card, "DCIM/100MSDCF/A.JPG", b"jpeg");
        let (source, _) = d.read();
        fs::remove_file(d.card.join("DCIM/100MSDCF/A.ARW")).unwrap();
        let done = d.import(&source, &[0], "", "x", false).unwrap();
        assert_eq!((done.done.len(), done.copied, done.failures.len(), done.files), (0, 0, 1, 1));
        assert_eq!(d.files("x"), ["A.JPG"]);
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
