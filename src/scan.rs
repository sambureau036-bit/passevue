//! Lit le dossier photo et le découpe en shootings. Ne fait que lire.

use crate::raw;
use rayon::prelude::*;
use serde::Serialize;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const RAW_EXT: &[&str] = &["arw", "cr2", "cr3", "dng", "nef", "orf", "pef", "raf", "rw2"];
/// Photos que Planche ne sait pas lire : comptées et signalées, pour qu'un dossier n'ait pas l'air vide ou incomplet sans raison.
const UNREAD_EXT: &[&str] = &[
    "heic", "heif", "hif", "nrw", "srw", "3fr", "iiq", "crw", "mrw", "x3f", "erf", "kdc", "dcr", "mef", "mos", "rwl", "sr2", "srf", "gpr",
];
pub const IMG_EXT: &[&str] = &["jpg", "jpeg", "png", "tif", "tiff", "webp"];
/// Vidéos : listées dans leur shooting et ouvertes dans le lecteur de Windows, jamais lues par Planche.
pub const VIDEO_EXT: &[&str] = &["mp4", "mov", "mts"];

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub rel: String, // relatif au dossier photo, séparateur '/'
    pub size: u64,
    pub mtime: u64,
    /// Voir `online_only`.
    pub online: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Photo {
    pub key: String,
    pub name: String,
    pub src: String,
    pub full: String,
    /// Ses fichiers, par format. `boitier` : le JPEG que l'appareil a écrit avec ce RAW (voir `camera_jpegs`), et non un export.
    pub files: BTreeMap<String, String>,
    /// Date de modification la plus récente des fichiers affichés : un ré-export sous le même nom change d'adresse
    /// d'image dans l'interface, qui ne réutilise donc pas l'ancienne.
    pub version: u64,
    /// Empreinte du fichier affiché (nom, poids, date) : contrairement à la clé, elle survit au renommage ou au
    /// déplacement du dossier, et permet d'y retrouver le tri (voir `store::reattach`). L'interface la rend avec chaque marque.
    pub id: String,
    /// Clé et empreinte du JPEG `boitier` quand il était une photo à part : ses marques passent au RAW (voir `store::join`).
    #[serde(skip)]
    pub twin: Option<(String, String)>,
    /// Le fichier affiché n'est qu'en ligne : seul l'affichage, ou une demande, a le droit de l'ouvrir.
    #[serde(skip)]
    pub online: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Video {
    pub rel: String,
    pub name: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Shoot {
    pub rel: String,
    pub title: String,
    pub category: String,
    /// Date écrite dans le nom du dossier (`2026:10:18 12:00:00`) : elle prime sur celle des fichiers.
    pub date: Option<String>,
    pub mtime: u64,
    /// Fichier le plus récent du shooting : avec le nombre de photos, l'interface voit qu'un export est arrivé.
    pub newest: u64,
    pub exports: Vec<Photo>,
    pub raws: Vec<Photo>,
    /// Vidéos du dossier et de ses sous-dossiers, par nom.
    pub videos: Vec<Video>,
    /// Photos d'un format que Planche ne lit pas : extension en majuscules → nombre.
    pub unread: BTreeMap<String, usize>,
}

/// Dossiers de Windows et de ses programmes, à la racine d'un disque : des milliers d'icônes, aucune photo.
fn system_folder(name: &str) -> bool {
    ["windows", "program files", "program files (x86)", "programdata"].contains(&name.to_lowercase().as_str())
}

/// Un dossier que personne n'a rempli de photos : caché (`.nom`, attributs de Windows), corbeille (`$RECYCLE.BIN`), vignettes
/// d'un NAS (`@eaDir`), aperçus de Lightroom, miniatures de Planche.
fn not_for_photos(name: &str, md: &std::fs::Metadata) -> bool {
    const HIDDEN_OR_SYSTEM: u32 = 2 | 4;
    name.starts_with(['.', '$', '@'])
        || name.to_lowercase().ends_with(".lrdata")
        || name == "fr.planche.galerie"
        || md.file_attributes() & HIDDEN_OR_SYSTEM != 0
}

/// Les photos et les vidéos, et les dossiers qui n'ont pas pu être lus jusqu'au bout cette fois-ci (`""` : la racine) :
/// ce qui manque sous l'un d'eux n'est pas forcément parti.
pub fn walk(root: &Path) -> (Vec<FileEntry>, Vec<String>) {
    let (mut out, mut unread) = (Vec::new(), Vec::new());
    let whole_disk = root.parent().is_none();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            unread.push(prefix);
            continue;
        };
        for e in entries {
            let Ok(e) = e else {
                unread.push(prefix);
                break;
            };
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(md) = e.metadata() else { continue }; // ne suit pas les liens : pas de boucle
            let rel = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            if md.is_dir() {
                if !not_for_photos(&name, &md) && !(whole_disk && prefix.is_empty() && system_folder(&name)) {
                    stack.push((e.path(), rel));
                }
            // « ._nom » : fichier d'accompagnement écrit par macOS, du même nom que la photo
            } else if !md.is_symlink() && !name.starts_with("._") && (kind(&name).is_some() || is_video(&name) || unread_ext(&name).is_some()) {
                out.push(file_entry(rel, &md));
            }
        }
    }
    (out, unread)
}

/// Fichier de OneDrive (ou d'un service du même genre) qui n'est pas sur ce disque : l'ouvrir le télécharge.
/// Attributs `OFFLINE`, `RECALL_ON_OPEN` et `RECALL_ON_DATA_ACCESS` de Windows, donnés avec la liste du dossier.
pub fn online_only(attributes: u32) -> bool {
    attributes & (0x1000 | 0x4_0000 | 0x40_0000) != 0
}

fn file_entry(rel: String, md: &std::fs::Metadata) -> FileEntry {
    let mtime = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    FileEntry { rel, size: md.len(), mtime: mtime.map_or(0, |d| d.as_secs()), online: online_only(md.file_attributes()) }
}

/// La place d'une photo triée a bien été lue (`unread` : voir `walk`) : si elle n'y est plus, elle en est partie.
/// Clé d'un RAW = son chemin ; clé d'une photo finie = « dossier du shooting|nom », sous-dossiers compris (dossier vide : celui
/// qui a été choisi).
pub fn was_read(key: &str, unread: &[String]) -> bool {
    let (dir, finished) = match key.split_once('|') {
        Some((shoot, _)) => (shoot, true),
        None => (key.rsplit_once('/').map_or("", |(dir, _)| dir), false),
    };
    !unread.iter().any(|u| u.is_empty() || under(dir, u) || finished && (dir.is_empty() || under(u, dir)))
}

/// La photo lue tout à l'heure est toujours à sa place. Un RAW doit être le même fichier (une série renumérotée donne à
/// une photo le nom d'une autre) ; une photo finie a pu être ré-exportée entre-temps, c'est encore elle.
pub fn still_there(root: &Path, p: &Photo) -> bool {
    let raw = p.key == p.src; // la clé d'un RAW est son chemin
    if raw { same_file(root, &p.src, &p.id) } else { root.join(&p.src).is_file() }
}

/// Le fichier `rel` porte toujours l'empreinte `id`.
pub fn same_file(root: &Path, rel: &str, id: &str) -> bool {
    std::fs::metadata(root.join(rel)).is_ok_and(|md| md.is_file() && fingerprint(&file_entry(rel.into(), &md)) == id)
}

pub fn is_video(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ext)| VIDEO_EXT.contains(&ext.to_lowercase().as_str()))
}

/// Extension, en majuscules, d'une photo que Planche ne lit pas.
pub fn unread_ext(name: &str) -> Option<String> {
    let (_, ext) = name.rsplit_once('.')?;
    UNREAD_EXT.contains(&ext.to_lowercase().as_str()).then(|| ext.to_uppercase())
}

/// Photos non lues qui ne sont dans aucun shooting.
pub fn unread_elsewhere(files: &[FileEntry], shoots: &[Shoot]) -> BTreeMap<String, usize> {
    let mut left = BTreeMap::new();
    for ext in files.iter().filter_map(|e| unread_ext(&e.rel)) {
        *left.entry(ext).or_insert(0) += 1;
    }
    for (ext, n) in shoots.iter().flat_map(|s| &s.unread) {
        *left.entry(ext.clone()).or_insert(*n) -= n;
    }
    left.retain(|_, n| *n > 0);
    left
}

/// (nom sans extension, extension normalisée, est-ce un RAW) ; `None` si ce n'est pas une photo.
pub fn kind(name: &str) -> Option<(&str, &'static str, bool)> {
    let (stem, ext) = name.rsplit_once('.')?;
    let ext = ext.to_lowercase();
    if let Some(e) = RAW_EXT.iter().find(|e| **e == ext) {
        return Some((stem, e, true));
    }
    let e = IMG_EXT.iter().find(|e| **e == ext)?;
    Some((stem, match *e { "jpeg" => "jpg", "tiff" => "tif", e => e }, false))
}

struct F<'a> {
    e: &'a FileEntry,
    dir: &'a str,
    stem: &'a str,
    low: String,
    ext: &'static str,
    raw: bool,
}

/// Nom (sans le dossier), poids et date : ce qui ne change pas quand on renomme ou déplace le dossier.
pub fn fingerprint(e: &FileEntry) -> String {
    let name = e.rel.rsplit('/').next().unwrap_or(&e.rel);
    format!("{}|{}|{}", name.to_lowercase(), e.size, e.mtime)
}

fn under(dir: &str, shoot: &str) -> bool {
    dir.strip_prefix(shoot).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Dossier d'une carte mémoire : trois chiffres, puis cinq caractères dont le premier n'est pas un chiffre (100CANON, 101MSDCF,
/// 100_FUJI, mais pas la date 20261113).
fn card_folder(name: &str) -> bool {
    let b = name.as_bytes();
    let word = |c: &u8| c.is_ascii_alphanumeric() || *c == b'_';
    b.len() == 8 && b[..3].iter().all(u8::is_ascii_digit) && !b[3].is_ascii_digit() && b[3..].iter().all(word)
}

/// Dossier de rangement (`raw`, `export`, `JPG`, `DCIM`…) : il range un shooting, il n'en est pas un. `export <nom>` aussi, dans
/// le dossier `<nom>` (`inside`) : c'est ainsi que l'import le crée.
fn storage(name: &str, inside: &str) -> bool {
    const NAMES: [&str; 15] =
        ["raw", "raws", "jpg", "jpeg", "jpegs", "png", "tif", "tiff", "export", "exports", "hd", "web", "dcim", "capture", "output"];
    let low = name.to_lowercase();
    RAW_EXT.contains(&low.as_str())
        || NAMES.contains(&low.as_str())
        || card_folder(name)
        || low.strip_prefix("export ").is_some_and(|of| of == inside.to_lowercase())
}

/// Le shooting auquel appartient un dossier : lui-même, sans les dossiers de rangement qui le terminent. Vide : le dossier choisi,
/// qui s'appelle `chosen`.
pub fn home_of<'a>(mut dir: &'a str, chosen: &str) -> &'a str {
    while !dir.is_empty() {
        let (before, last) = dir.rsplit_once('/').unwrap_or(("", dir));
        let inside = if before.is_empty() { chosen } else { last_of(before) };
        if !storage(last, inside) {
            break;
        }
        dir = before;
    }
    dir
}

/// Nom du dossier photo, que demande `home_of`.
pub fn chosen_name(root: &Path) -> Cow<'_, str> {
    root.file_name().map_or(root.to_string_lossy(), |n| n.to_string_lossy())
}

fn last_of(dir: &str) -> &str {
    dir.rsplit('/').next().unwrap_or(dir)
}

/// Indice du RAW dont le nom est le plus long début de `low` (`dsc010-2` appartient à `dsc010`, pas à `dsc01`) ; à égalité, celui
/// du même dossier.
fn raw_for(raws: &[&F], low: &str, dir: &str) -> Option<usize> {
    (0..raws.len()).filter(|&i| low.starts_with(&raws[i].low)).max_by_key(|&i| (raws[i].low.len(), raws[i].dir == dir))
}

/// Paires déjà comparées, par fichiers, poids et dates : le dossier photo est relu à chaque navigation.
type Pair = [(PathBuf, u64, u64); 2];
static COMPARED: Mutex<BTreeMap<Pair, bool>> = Mutex::new(BTreeMap::new());

/// Chaque JPEG que l'appareil a écrit en même temps qu'un RAW, et ce RAW : même dossier, même nom, et la même prise de vue sans
/// retouche (voir `raw::same_shot`). Seuls ces couples-là sont ouverts. Dans le doute (deux RAW ou deux JPEG de ce nom, fichier
/// illisible), rien : le JPEG reste une photo finie.
fn camera_jpegs<'a>(root: &Path, fs: &[F<'a>]) -> HashMap<&'a str, &'a str> {
    let mut named: HashMap<(&str, String), [Vec<&'a FileEntry>; 2]> = HashMap::new();
    for f in fs.iter().filter(|f| f.raw || f.ext == "jpg") {
        named.entry((f.dir, f.stem.to_lowercase())).or_default()[usize::from(!f.raw)].push(f.e);
    }
    let only = |v: &[&'a FileEntry]| if let [one] = v { Some(*one) } else { None };
    let couples: Vec<[&FileEntry; 2]> = named.values().filter_map(|[raws, jpegs]| Some([only(raws)?, only(jpegs)?])).collect();
    let same = |couple: &[&FileEntry; 2]| {
        let [raw, jpeg] = couple;
        // écrits l'un après l'autre ; un JPEG repris plus tard à la même place a une date bien plus récente que son RAW
        // en ligne seulement (OneDrive) : les comparer les téléchargerait
        if raw.mtime.abs_diff(jpeg.mtime) > 60 || raw.online || jpeg.online {
            return false;
        }
        let key = couple.map(|e| (root.join(&e.rel), e.size, e.mtime));
        if let Some(known) = COMPARED.lock().unwrap().get(&key) {
            return *known;
        }
        let same = raw::same_shot(&key[0].0, &key[1].0);
        if let Some(same) = same {
            COMPARED.lock().unwrap().insert(key, same);
        }
        same.unwrap_or(false)
    };
    couples.into_par_iter().filter(same).map(|[raw, jpeg]| (jpeg.rel.as_str(), raw.rel.as_str())).collect()
}

/// Découpe en shootings les fichiers trouvés par `walk` dans `root`. Le nom suffit, sauf pour réunir un RAW et le JPEG de
/// l'appareil (voir `camera_jpegs`).
pub fn build_shoots(root: &Path, files: &[FileEntry]) -> Vec<Shoot> {
    let chosen = chosen_name(root);
    let fs: Vec<F> = files
        .iter()
        .filter_map(|e| {
            let (dir, name) = e.rel.rsplit_once('/').unwrap_or(("", &e.rel));
            let (stem, ext, raw) = kind(name)?;
            let mut low = stem.to_lowercase();
            // téléphone Pixel : « PXL_1.RAW-01.COVER.jpg » et « PXL_1.RAW-02.ORIGINAL.dng » sont la même photo
            if let Some(at) = low.find(".raw-0") {
                low.truncate(at);
            }
            Some(F { e, dir, stem, low, ext, raw })
        })
        .collect();
    let twins = camera_jpegs(root, &fs);

    // Un shooting = un dossier qui contient des photos, ses dossiers de rangement compris.
    let (mut raws_of, mut imgs_in): (BTreeMap<&str, Vec<&F>>, BTreeMap<&str, Vec<&F>>) = Default::default();
    for f in &fs {
        if f.raw { &mut raws_of } else { &mut imgs_in }.entry(home_of(f.dir, &chosen)).or_default().push(f);
    }
    // Un dossier d'images sans RAW revient au shooting du dessus si la moitié au moins de ses noms viennent des RAW de celui-ci
    // (ses retouches) ; sinon, autre appareil ou autre sortie, c'est un shooting à part.
    let mut imgs_of: BTreeMap<&str, Vec<&F>> = BTreeMap::new();
    for (home, imgs) in imgs_in {
        let above = raws_of.iter().filter(|(r, _)| r.is_empty() || under(home, r)).max_by_key(|(r, _)| r.len());
        let related = |raws: &[&F]| imgs.iter().filter(|f| raw_for(raws, &f.low, f.dir).is_some()).count() * 2 >= imgs.len();
        let shoot = above.filter(|(r, raws)| **r == home || related(raws)).map_or(home, |(r, _)| *r);
        imgs_of.entry(shoot).or_default().extend(imgs);
    }

    let rels: BTreeSet<&str> = raws_of.keys().chain(imgs_of.keys()).copied().collect();
    let mut shoots: Vec<Shoot> = rels
        .into_iter()
        .map(|rel| {
            let mut raws = raws_of.remove(rel).unwrap_or_default();
            raws.sort_by(|a, b| a.e.rel.cmp(&b.e.rel));
            make(rel, &chosen, &raws, &imgs_of.remove(rel).unwrap_or_default(), &twins)
        })
        .collect();
    // Un shooting de premier niveau qui contient d'autres shootings (spotting et spotting/lemans) se range avec eux :
    // sans cela, la catégorie « spotting » ne montrerait que le sous-dossier.
    let parents: BTreeSet<String> = shoots.iter().filter_map(|s| Some(home_of(s.rel.rsplit_once('/')?.0, &chosen).to_string())).collect();
    for s in shoots.iter_mut().filter(|s| s.category.is_empty() && parents.contains(&s.rel)) {
        s.category = s.rel.clone();
    }
    // chaque vidéo, ou photo non lue, va au shooting le plus proche qui la contient ; hors de tout shooting, la vidéo n'est pas
    // montrée (photo non lue : voir `unread_elsewhere`)
    for e in files {
        let (dir, name) = e.rel.rsplit_once('/').unwrap_or(("", &e.rel));
        let unread = unread_ext(name);
        if unread.is_none() && !is_video(name) {
            continue;
        }
        let dir = home_of(dir, &chosen);
        let Some(s) = shoots.iter_mut().filter(|s| under(dir, &s.rel)).max_by_key(|s| s.rel.len()) else { continue };
        match unread {
            Some(ext) => *s.unread.entry(ext).or_insert(0) += 1,
            None => s.videos.push(Video { rel: e.rel.clone(), name: name.into(), size: e.size }),
        }
    }
    for s in &mut shoots {
        s.videos.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    }
    shoots.sort_by(|a, b| a.rel.cmp(&b.rel));
    shoots
}

/// `raws` : par chemin ; `twins` : voir `camera_jpegs`.
fn make(rel: &str, chosen: &str, raws: &[&F], imgs: &[&F], twins: &HashMap<&str, &str>) -> Shoot {
    let one = |rel: &str| BTreeMap::from([("raw".to_string(), rel.to_string())]);
    let mut raw_photos: Vec<Photo> = raws
        .iter()
        .map(|f| Photo {
            key: f.e.rel.clone(),
            name: f.stem.into(),
            src: f.e.rel.clone(),
            full: f.e.rel.clone(),
            files: one(&f.e.rel),
            version: f.e.mtime,
            id: fingerprint(f.e),
            twin: None,
            online: f.e.online,
        })
        .collect();

    // Les exports de même nom sont une seule photo ; à format égal on garde le plus lourd.
    // shortcut: les variantes plus légères du même format (recadrage Insta...) ne sont pas proposées, à ajouter si besoin
    let mut same_name: BTreeMap<&str, Vec<&F>> = BTreeMap::new();
    for f in imgs {
        same_name.entry(&f.low).or_default().push(f);
    }
    // L'appareil repart parfois de IMG_0001 dans un second dossier de la carte : deux photos, et non deux formats d'une seule.
    let mut groups: BTreeMap<String, Vec<&F>> = BTreeMap::new();
    for (low, group) in same_name {
        let card = |f: &F| Some(last_of(f.dir)).filter(|d| card_folder(d)).map(str::to_lowercase);
        let several = group.iter().filter_map(|f| card(f)).collect::<BTreeSet<_>>().len() > 1;
        for f in group {
            let name = card(f).filter(|_| several).map_or(low.to_string(), |c| format!("{c}/{low}"));
            let raw = twins.get(f.e.rel.as_str()).and_then(|raw| raws.binary_search_by(|r| r.e.rel.as_str().cmp(raw)).ok());
            if let Some(p) = raw.map(|i| &mut raw_photos[i]) {
                p.files.insert("boitier".into(), f.e.rel.clone());
                p.version = p.version.max(f.e.mtime);
                p.twin = Some((format!("{rel}|{name}"), fingerprint(f.e)));
                continue;
            }
            groups.entry(name).or_default().push(f);
        }
    }
    let mut exports = Vec::new();
    for (name, group) in groups {
        let mut best: BTreeMap<&str, &F> = BTreeMap::new();
        for f in group {
            if best.get(f.ext).is_none_or(|b| f.e.size > b.e.size) {
                best.insert(f.ext, f);
            }
        }
        let src = ["jpg", "webp", "png", "tif"].iter().find_map(|x| best.get(x)).expect("groupe non vide");
        let full = best.values().max_by_key(|f| f.e.size).expect("groupe non vide");
        let mut files: BTreeMap<String, String> = best.iter().map(|(k, f)| (k.to_string(), f.e.rel.clone())).collect();
        if let Some(i) = raw_for(raws, &src.low, src.dir) {
            for (k, v) in &files {
                raw_photos[i].files.entry(k.clone()).or_insert_with(|| v.clone());
            }
            files.insert("raw".into(), raw_photos[i].src.clone());
        }
        exports.push(Photo {
            key: format!("{rel}|{name}"),
            name: src.stem.into(),
            src: src.e.rel.clone(),
            full: full.e.rel.clone(),
            files,
            version: best.values().map(|f| f.e.mtime).max().unwrap_or(0),
            id: fingerprint(src.e),
            twin: None,
            online: src.e.online,
        });
    }

    let oldest = |v: &[&F]| v.iter().map(|f| f.e.mtime).min();
    let (before, last) = rel.rsplit_once('/').unwrap_or(("", if rel.is_empty() { chosen } else { rel }));
    let mut parent = last_of(home_of(before, chosen));
    let mut date = folder_date(last);
    // rangement de Lightroom : année/mois/jour
    if let [.., year, month, day] = rel.split('/').collect::<Vec<_>>()[..] {
        if let Some(d) = folder_date(&format!("{year}-{month}-{day}")).filter(|_| year.len() == 4) {
            (date, parent) = (Some(d), year);
        }
    }
    // « 2026 14/06/2026 » n'apprend rien : sous une année ou sans dossier au-dessus, la date seule, en toutes lettres
    let year_only = parent.is_empty() || parent.len() == 4 && parent.bytes().all(|b| b.is_ascii_digit());
    let title = match date {
        Some((y, m, d)) if year_only => format!("{d} {} {y}", MONTHS[m as usize - 1]),
        Some((y, m, d)) => format!("{parent} {d:02}/{m:02}/{y}"),
        None => last.to_string(),
    };
    Shoot {
        rel: rel.into(),
        title,
        category: parent.into(),
        date: date.map(|(y, m, d)| format!("{y}:{m:02}:{d:02} 12:00:00")),
        mtime: oldest(raws).or(oldest(imgs)).unwrap_or(0),
        newest: raws.iter().chain(imgs).map(|f| f.e.mtime).max().unwrap_or(0),
        exports,
        raws: raw_photos,
        videos: Vec::new(),
        unread: BTreeMap::new(),
    }
}

const MONTHS: [&str; 12] =
    ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];

/// `20261113`, `2026-11-13`, `13_11_2026`, et sans zéros `2026-1-5` → (2026, 11, 13) ; `None` si le nom n'est pas une date.
fn folder_date(name: &str) -> Option<(u32, u32, u32)> {
    let digits = |s: &str| s.len() <= 4 && !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let parts: Vec<&str> = if name.len() == 8 && name.bytes().all(|b| b.is_ascii_digit()) {
        vec![&name[..4], &name[4..6], &name[6..]]
    } else {
        name.split(['_', '-', '.', ' ']).collect()
    };
    if parts.len() != 3 || !parts.iter().all(|p| digits(p)) {
        return None;
    }
    let (y, m, d) = match (parts[0].len(), parts[2].len()) {
        (4, _) => (parts[0], parts[1], parts[2]),
        (_, 4) => (parts[2], parts[1], parts[0]),
        _ => return None,
    };
    let (yn, mn, dn): (u32, u32, u32) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    let leap = yn % 4 == 0 && (yn % 100 != 0 || yn % 400 == 0);
    let days = match mn {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    ((1900..=2100).contains(&yn) && (1..=12).contains(&mn) && (1..=days).contains(&dn)).then_some((yn, mn, dn))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raw::tests::camera_jpeg;
    use crate::tests::fake_arw;

    fn shoots(files: &[(&str, u64)]) -> Vec<Shoot> {
        let files: Vec<FileEntry> = files
            .iter()
            .map(|(rel, size)| FileEntry { rel: rel.to_string(), size: *size, mtime: 0, online: false })
            .collect();
        build_shoots(Path::new("D:/Photos"), &files)
    }

    #[test]
    fn files_that_are_only_online_are_recognised() {
        // combinaisons habituelles de OneDrive (non relevées sur un vrai dossier) : « en ligne seulement », « toujours conservé » ;
        // puis un fichier ordinaire
        assert!(online_only(0x0050_1620));
        assert!(!online_only(0x0008_0420) && !online_only(0x20));
        let entry = |rel: &str, online| FileEntry { rel: rel.into(), size: 9, mtime: 1, online };
        let s = build_shoots(Path::new("Photos"), &[entry("s/A.ARW", true), entry("s/B.ARW", false), entry("s/export/A.jpg", false), entry("s/export/A.png", true)]);
        assert_eq!((s[0].raws[0].online, s[0].raws[1].online), (true, false));
        assert!(!s[0].exports[0].online, "c'est le JPG, présent sur le disque, qui s'affiche");
    }

    #[test]
    fn newest_file_and_photo_versions_follow_modification_dates() {
        let entry = |rel: &str, mtime| FileEntry { rel: rel.into(), size: 9, mtime, online: false };
        let s = build_shoots(Path::new("Photos"), &[entry("s/A.ARW", 10), entry("s/export/A.jpg", 30), entry("s/export/A.png", 20), entry("s/B.ARW", 15)]);
        assert_eq!(s[0].newest, 30, "un export arrivé après les RAW se voit sur le shooting");
        assert_eq!(s[0].exports[0].version, 30, "export en plusieurs formats : le plus récent");
        assert_eq!((s[0].raws[0].version, s[0].raws[1].version), (10, 15));
    }

    #[test]
    fn fingerprint_survives_a_renamed_folder_but_not_a_new_export() {
        let entry = |rel: &str, size, mtime| FileEntry { rel: rel.into(), size, mtime, online: false };
        let ids = |s: &[Shoot]| (s[0].raws[0].id.clone(), s[0].exports[0].id.clone());
        let before = build_shoots(Path::new("Photos"), &[entry("jour 1/A7V01.ARW", 9, 10), entry("jour 1/A7V01.jpg", 5, 20)]);
        let after = build_shoots(Path::new("Photos"), &[entry("mariage/jour 1/raw/a7v01.arw", 9, 10), entry("mariage/jour 1/A7V01.jpg", 5, 20)]);
        assert_ne!(before[0].raws[0].key, after[0].raws[0].key, "la clé est le chemin");
        assert_eq!(ids(&before), ids(&after), "l'empreinte ne dépend que du fichier");
        let again = build_shoots(Path::new("Photos"), &[entry("jour 1/A7V01.ARW", 9, 10), entry("jour 1/A7V01.jpg", 6, 30)]);
        assert_ne!(ids(&before).1, ids(&again).1, "un ré-export est un autre fichier");
    }

    const SHOT: &str = "2026:11:13 22:05:10";

    /// Un dossier photo dans le dossier temporaire, avec ces fichiers.
    fn library(name: &str, files: &[(&str, Vec<u8>)]) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("planche-scan-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for (rel, bytes) in files {
            std::fs::create_dir_all(d.join(rel).parent().unwrap()).unwrap();
            std::fs::write(d.join(rel), bytes).unwrap();
        }
        d
    }

    fn read(d: &Path) -> Vec<Shoot> {
        build_shoots(d, &walk(d).0)
    }

    /// Un RAW et le JPEG que l'appareil a écrit au même instant : une photo, un RAW qui n'a pas d'export.
    #[test]
    fn a_raw_and_the_jpeg_of_the_camera_are_one_photo() {
        let (arw, jpg) = (fake_arw(SHOT, 1), camera_jpeg(SHOT, SHOT, None));
        let d = library("duo", &[
            ("s/IMG_1.ARW", arw.clone()), ("s/img_1.JPG", jpg.clone()),
            ("s/IMG_2.ARW", arw.clone()), ("s/IMG_2.JPG", jpg.clone()), ("s/export/IMG_2.jpg", jpg.clone()),
            ("s/IMG_3.JPG", jpg.clone()),
        ]);
        let s = &read(&d)[0];
        assert_eq!(s.raws[0].files, BTreeMap::from([("raw", "s/IMG_1.ARW"), ("boitier", "s/img_1.JPG")].map(|(k, v)| (k.to_string(), v.to_string()))));
        assert_eq!(s.raws[0].twin.as_ref().unwrap().0, "s|img_1");
        // un export du même nom, rangé ailleurs, reste une photo finie : le JPEG de l'appareil ne le cache pas
        assert_eq!((s.raws[1].files["jpg"].as_str(), s.raws[1].files["boitier"].as_str()), ("s/export/IMG_2.jpg", "s/IMG_2.JPG"));
        assert_eq!(s.exports.iter().map(|p| (p.key.as_str(), p.src.as_str())).collect::<Vec<_>>(), [("s|img_2", "s/export/IMG_2.jpg"), ("s|img_3", "s/IMG_3.JPG")]);
        // l'un des deux n'est qu'en ligne : pas ouvert, donc pas réunis, même déjà comparés
        for online in ["s/IMG_1.ARW", "s/img_1.JPG"] {
            let mut files = walk(&d).0;
            files.iter_mut().find(|f| f.rel == online).unwrap().online = true;
            assert!(!build_shoots(&d, &files)[0].raws[0].files.contains_key("boitier"), "{online}");
        }
        // le JPEG repris sur place plus tard redevient une photo finie
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(3600);
        std::fs::File::options().write(true).open(d.join("s/img_1.JPG")).unwrap().set_modified(later).unwrap();
        let s = &read(&d)[0];
        assert_eq!((s.raws[0].files.contains_key("boitier"), s.exports.len()), (false, 3));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Dans le doute, deux photos, comme avant.
    #[test]
    fn a_jpeg_that_may_be_an_export_stays_apart() {
        let edited = "2026:12:20 09:00:00";
        let marked = |segment: u8, text: &str| {
            let mut j = camera_jpeg(SHOT, SHOT, None);
            let len = (text.len() as u16 + 2).to_be_bytes();
            j.splice(2..2, [&[0xFF, segment], &len[..], text.as_bytes()].concat());
            j
        };
        let jpegs = [
            ("retouche", camera_jpeg(SHOT, edited, None)),
            ("logiciel", camera_jpeg(SHOT, SHOT, Some("Adobe Lightroom Classic 15.0 (Windows)"))),
            ("autre prise", camera_jpeg("2026:11:13 22:05:11", "2026:11:13 22:05:11", None)),
            ("photoshop", marked(0xED, "Photoshop 3.0\0 8BIM")),
            ("historique", marked(0xE1, "http://ns.adobe.com/xap/1.0/\0<x:xmpmeta><xmpMM:History>")),
            ("sans exif", crate::tests::jpeg(16, 8)),
            ("abime", vec![0xFF, 0xD8, 0xFF]),
        ];
        for (name, jpg) in jpegs {
            let d = library("doute", &[("s/A.ARW", fake_arw(SHOT, 1)), ("s/A.JPG", jpg)]);
            assert!(!read(&d)[0].raws[0].files.contains_key("boitier"), "{name}");
            assert_eq!(read(&d)[0].exports.len(), 1, "{name}");
        }
        let jpg = || camera_jpeg(SHOT, SHOT, None);
        let clock = "0000:00:00 00:00:00";
        for (name, files) in [
            ("autre dossier", vec![("s/A.ARW", fake_arw(SHOT, 1)), ("s/JPG/A.JPG", jpg())]),
            ("autre nom", vec![("s/A.ARW", fake_arw(SHOT, 1)), ("s/A-2.JPG", jpg())]),
            ("deux RAW", vec![("s/A.ARW", fake_arw(SHOT, 1)), ("s/A.DNG", fake_arw(SHOT, 1)), ("s/A.JPG", jpg())]),
            ("horloge jamais réglée", vec![("s/A.ARW", fake_arw(clock, 1)), ("s/A.JPG", camera_jpeg(clock, clock, None))]),
        ] {
            let d = library("doute", &files);
            assert!(read(&d)[0].raws.iter().all(|p| !p.files.contains_key("boitier")), "{name}");
            assert_eq!(read(&d)[0].exports.len(), 1, "{name}");
            std::fs::remove_dir_all(&d).unwrap();
        }
    }

    #[test]
    fn videos_go_to_the_nearest_shoot_and_are_not_photos() {
        let s = shoots(&[
            ("mariage/A.ARW", 9),
            ("mariage/clips/C0001.MP4", 900),
            ("mariage/B.mov", 50),
            ("spotting/DSC1.ARW", 9),
            ("spotting/lemans/_MG_1.jpg", 5),
            ("spotting/lemans/tour.mts", 70),
            ("vacances/plage.mp4", 3), // aucune photo : pas un shooting
        ]);
        let videos = |rel: &str| s.iter().find(|x| x.rel == rel).unwrap().videos.iter().map(|v| (v.name.clone(), v.size)).collect::<Vec<_>>();
        assert_eq!(videos("mariage"), [("B.mov".to_string(), 50), ("C0001.MP4".to_string(), 900)]);
        assert_eq!(videos("spotting/lemans"), [("tour.mts".to_string(), 70)]);
        assert!(videos("spotting").is_empty());
        assert_eq!(s.len(), 3);
        assert!(s.iter().all(|x| x.raws.iter().chain(&x.exports).all(|p| !is_video(&p.src))));
    }

    #[test]
    fn raw_subfolder_makes_parent_the_shoot() {
        let s = shoots(&[("shootings/camille/raw/A.ARW", 9), ("shootings/camille/export/A.png", 5)]);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].rel, "shootings/camille");
        assert_eq!(s[0].title, "camille");
        assert_eq!(s[0].category, "shootings");
        assert_eq!(s[0].raws.len(), 1);
        assert_eq!(s[0].exports.len(), 1);
        assert_eq!(s[0].exports[0].files["raw"], "shootings/camille/raw/A.ARW");
        assert_eq!(s[0].raws[0].files["png"], "shootings/camille/export/A.png");
    }

    #[test]
    fn unmatched_subfolder_is_its_own_shoot() {
        let s = shoots(&[("spotting/DSC1.ARW", 9), ("spotting/lemans/_MG_1.jpg", 5)]);
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].rel.as_str(), s[0].raws.len(), s[0].exports.len()), ("spotting", 1, 0));
        assert_eq!((s[1].rel.as_str(), s[1].raws.len(), s[1].exports.len()), ("spotting/lemans", 0, 1));
        assert_eq!(s[1].category, "spotting");
        assert_eq!(s[0].category, "spotting", "le dossier parent se range avec ses sous-shootings");
    }

    #[test]
    fn images_next_to_the_raws_stay_in_the_shoot() {
        let s = shoots(&[("random/A.ARW", 9), ("random/vacances.jpg", 5)]);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].exports.len(), 1);
    }

    /// « dossier : RAW, photos finies » de chaque shooting.
    fn counts(files: &[&str]) -> Vec<(String, usize, usize)> {
        let files: Vec<_> = files.iter().map(|f| (*f, 5)).collect();
        shoots(&files).into_iter().map(|s| (s.rel, s.raws.len(), s.exports.len())).collect()
    }

    fn is(rel: &str, raws: usize, exports: usize) -> (String, usize, usize) {
        (rel.to_string(), raws, exports)
    }

    #[test]
    fn a_folder_of_images_is_a_shoot_even_without_raw() {
        assert_eq!(counts(&["Corse/a.jpg", "Corse/b.JPG", "Corse/plage/c.webp"]), [is("Corse", 0, 2), is("Corse/plage", 0, 1)]);
        assert_eq!(counts(&["Baptême/HD/a.jpg", "Baptême/Web/a.jpg"]), [is("Baptême", 0, 1)]);
    }

    #[test]
    fn every_brand_is_a_raw() {
        let files: Vec<String> = RAW_EXT.iter().map(|x| format!("s/{}.{}", x, x.to_uppercase())).collect();
        assert_eq!(counts(&files.iter().map(String::as_str).collect::<Vec<_>>()), [is("s", 9, 0)]);
    }

    /// Le dossier choisi est lui-même un shooting : il porte son nom, et ne prend pas les autres dossiers.
    #[test]
    fn photos_of_the_chosen_folder_itself_are_a_shoot() {
        let s = shoots(&[("DSC1.ARW", 9), ("raw/DSC2.ARW", 9), ("export/DSC1.jpg", 5), ("DCIM/C1.MP4", 5), ("Corse/a.jpg", 5), ("Corse/b.mp4", 5), ("Noël/DSC3.ARW", 9)]);
        assert_eq!(s.iter().map(|x| x.rel.as_str()).collect::<Vec<_>>(), ["", "Corse", "Noël"]);
        assert_eq!((s[0].title.as_str(), s[0].category.as_str(), s[0].raws.len(), s[0].exports.len(), s[0].videos.len()), ("Photos", "", 2, 1, 1));
        assert_eq!((s[0].raws[0].key.as_str(), s[0].exports[0].key.as_str()), ("DSC1.ARW", "|dsc1"));
        assert_eq!(s[1].category, "");
        // les retouches d'un shooting choisi directement, dans un dossier au nom libre
        assert_eq!(counts(&["DSC1.ARW", "pour les mariés/DSC1-2.jpg"]), [is("", 1, 1)]);
    }

    /// `export <nom de la collection>`, créé vide par l'import, est un dossier de sortie comme `export`.
    #[test]
    fn export_named_after_its_collection_is_an_output_folder() {
        let s = shoots(&[("Été/DSC1.ARW", 9), ("Été/DSC2.ARW", 9), ("Été/export été/DSC1.jpg", 5)]);
        assert_eq!((s.len(), s[0].raws.len(), s[0].exports.len()), (1, 2, 1));
        assert_eq!(s[0].raws[0].files["jpg"], "Été/export été/DSC1.jpg");
        assert_eq!(s[0].exports[0].key, "Été|dsc1");
        // des images sans aucun rapport avec les RAW restent dans la collection : pas de shooting « export Été »
        assert_eq!(counts(&["Été/DSC1.ARW", "Été/export Été/affiche.png", "Été/export Été/web/logo.png"]), [is("Été", 1, 2)]);
        assert_eq!(counts(&["Été/a.jpg", "Été/export Été/affiche.png"]), [is("Été", 0, 2)]);
        // la collection est elle-même le dossier choisi (`D:/Photos`)
        assert_eq!(counts(&["DSC1.ARW", "export Photos/affiche.png"]), [is("", 1, 1)]);
        // le nom d'une autre collection : un dossier ordinaire
        assert_eq!(counts(&["Été/DSC1.ARW", "Été/export Noël/affiche.png"]), [is("Été", 1, 0), is("Été/export Noël", 0, 1)]);
    }

    /// Une carte dont l'appareil a ouvert un second dossier : un seul shooting, et deux photos de même numéro restent deux photos.
    #[test]
    fn camera_folders_are_one_shoot_without_merging_same_numbers() {
        let s = shoots(&[
            ("carte/DCIM/100CANON/IMG_0001.CR3", 9),
            ("carte/DCIM/100CANON/IMG_0001.JPG", 5),
            ("carte/DCIM/100CANON/IMG_0002.JPG", 5),
            ("carte/DCIM/101CANON/IMG_0001.CR3", 9),
            ("carte/DCIM/101CANON/IMG_0001.JPG", 6),
        ]);
        assert_eq!((s.len(), s[0].rel.as_str(), s[0].title.as_str(), s[0].raws.len()), (1, "carte", "carte", 2));
        let made: Vec<_> = s[0].exports[..2].iter().map(|p| (p.key.as_str(), p.src.as_str(), p.files["raw"].as_str())).collect();
        assert_eq!(made, [
            ("carte|100canon/img_0001", "carte/DCIM/100CANON/IMG_0001.JPG", "carte/DCIM/100CANON/IMG_0001.CR3"),
            ("carte|101canon/img_0001", "carte/DCIM/101CANON/IMG_0001.JPG", "carte/DCIM/101CANON/IMG_0001.CR3"),
        ]);
        assert_eq!(s[0].exports[2].key, "carte|img_0002", "sans homonyme, la clé ne change pas");
        // une date n'est pas un dossier de carte
        assert_eq!(counts(&["match/20261113/a.jpg", "match/20261018/a.jpg"]).len(), 2);
    }

    #[test]
    fn an_image_folder_belongs_to_the_raws_when_half_of_its_names_do() {
        let raws = ["s/DSC1.ARW", "s/DSC2.ARW", "s/DSC3.ARW"];
        assert_eq!(counts(&[&raws[..], &["s/insta/DSC1.jpg", "s/insta/story.jpg"]].concat()), [is("s", 3, 2)]);
        // un numéro commun par hasard ne mélange pas les photos d'un autre
        let paul = ["s/Paul/DSC1.JPG", "s/Paul/P2.JPG", "s/Paul/P3.JPG"];
        assert_eq!(counts(&[&raws[..], &paul].concat()), [is("s", 3, 0), is("s/Paul", 0, 3)]);
    }

    #[test]
    fn a_forgotten_raw_does_not_swallow_the_shoots_below() {
        assert_eq!(counts(&["2025/X.ARW", "2025/Noël/A.ARW", "2025/Corse/B.ARW"]), [is("2025", 1, 0), is("2025/Corse", 1, 0), is("2025/Noël", 1, 0)]);
        assert_eq!(counts(&["Studio/Capture/A.ARW", "Studio/Output/A.jpg"]), [is("Studio", 1, 1)]);
        let s = shoots(&[("Mariage/raw/boitier A/1.ARW", 9)]);
        assert_eq!((s[0].title.as_str(), s[0].category.as_str()), ("boitier A", "Mariage"), "« raw » n'est pas une catégorie");
    }

    #[test]
    fn folders_sorted_by_date_get_a_date_as_title() {
        let s = shoots(&[("2025/12/24/A.ARW", 9), ("2026/2026-06-14/A.ARW", 9), ("20260701/A.ARW", 9), ("jour/12/24/A.ARW", 9)]);
        let got: Vec<_> = s.iter().map(|s| (s.title.as_str(), s.category.as_str(), s.date.as_deref())).collect();
        assert_eq!(got, [
            ("24 décembre 2025", "2025", Some("2025:12:24 12:00:00")),
            ("14 juin 2026", "2026", Some("2026:06:14 12:00:00")),
            ("1 juillet 2026", "", Some("2026:07:01 12:00:00")),
            ("24", "12", None),
        ]);
    }

    #[test]
    fn pixel_jpeg_is_linked_to_its_raw() {
        let s = shoots(&[("p/PXL_20260720_101500123.RAW-01.COVER.jpg", 5), ("p/PXL_20260720_101500123.RAW-02.ORIGINAL.dng", 9)]);
        assert_eq!(s[0].exports[0].files["raw"], "p/PXL_20260720_101500123.RAW-02.ORIGINAL.dng");
    }

    /// Ce que Planche ne lit pas est compté là où il se trouve ; hors de tout shooting, à part.
    #[test]
    fn unread_formats_are_counted() {
        let files = ["m/A.ARW", "m/raw/B.NRW", "m/C.heic", "m/D.HEIC", "iPhone/E.heic", "notes.txt"].map(|rel| FileEntry { rel: rel.into(), size: 1, mtime: 0, online: false });
        let s = build_shoots(Path::new("Photos"), &files);
        assert_eq!((s.len(), s[0].raws.len()), (1, 1));
        assert_eq!(s[0].unread, BTreeMap::from([("HEIC".to_string(), 2), ("NRW".to_string(), 1)]));
        assert_eq!(unread_elsewhere(&files, &s), BTreeMap::from([("HEIC".to_string(), 1)]));
    }

    #[test]
    fn same_stem_is_one_photo() {
        let s = shoots(&[("s/A.ARW", 99), ("s/JPG/A.jpg", 7), ("s/PNG/A.png", 28), ("s/insta/A.png", 3)]);
        let e = &s[0].exports;
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].src, "s/JPG/A.jpg");
        assert_eq!(e[0].full, "s/PNG/A.png");
        assert_eq!(e[0].files["png"], "s/PNG/A.png");
        assert_eq!(e[0].files["jpg"], "s/JPG/A.jpg");
        assert_eq!(e[0].files["raw"], "s/A.ARW");
        assert_eq!(e[0].key, "s|a");
    }

    #[test]
    fn edited_name_matches_raw_prefix() {
        let s = shoots(&[("s/DSC01.ARW", 9), ("s/DSC010.ARW", 9), ("s/x/DSC010-2.jpg", 5)]);
        assert_eq!(s[0].exports[0].files["raw"], "s/DSC010.ARW");
    }

    #[test]
    fn date_folder_gets_parent_title() {
        let s = shoots(&[("sport/handball/20261113/A.ARW", 9), ("sortie famille/28_04_2026/A.ARW", 9)]);
        assert_eq!(s[1].title, "handball 13/11/2026");
        assert_eq!(s[1].category, "handball");
        assert_eq!(s[0].title, "sortie famille 28/04/2026");
    }

    #[test]
    fn short_dates_are_read_and_impossible_ones_are_not() {
        for (name, date) in [("20261113", Some((2026, 11, 13))), ("2026-1-5", Some((2026, 1, 5))), ("1-5-2026", Some((2026, 5, 1))), ("2026_1_5", Some((2026, 1, 5)))] {
            assert_eq!(folder_date(name), date, "{name}");
        }
        assert_eq!((folder_date("29-02-2024"), folder_date("30.04.2026")), (Some((2024, 2, 29)), Some((2026, 4, 30))));
        for name in ["31-02-2026", "29-02-2026", "31-04-2026", "00-01-2026", "20260231", "2026-1a5", "vacances"] {
            assert_eq!(folder_date(name), None, "{name}");
        }
    }

    #[test]
    fn date_folder_sets_the_shoot_date() {
        let s = shoots(&[("sport/handball/20261018/A.ARW", 9), ("random/A.ARW", 9)]);
        assert_eq!(s[1].date.as_deref(), Some("2026:10:18 12:00:00"));
        assert_eq!(s[0].date, None);
    }

    #[test]
    fn top_level_shoot_has_no_category() {
        let s = shoots(&[("random/A.ARW", 9)]);
        assert_eq!((s[0].title.as_str(), s[0].category.as_str()), ("random", ""));
    }

    #[test]
    fn jpeg_and_tiff_spellings_are_one_format() {
        let s = shoots(&[("s/A.ARW", 9), ("s/a/A.JPEG", 5), ("s/b/A.TIFF", 50)]);
        let f = &s[0].exports[0].files;
        assert!(f.contains_key("jpg") && f.contains_key("tif"));
    }

    #[test]
    fn a_place_that_could_not_be_read_is_not_an_empty_place() {
        let unread = ["s/export".to_string()];
        assert!(was_read("s/A.ARW", &unread) && was_read("s export|a", &unread) && was_read("s/export 2/A.ARW", &unread));
        assert!(!was_read("s/export/A.ARW", &unread) && !was_read("s/export/web/A.ARW", &unread));
        assert!(!was_read("s|a", &unread), "la photo finie était peut-être dans ce sous-dossier");
        assert!(!was_read("|a", &unread) && was_read("A.ARW", &unread), "photo finie du dossier choisi lui-même");
        assert!(!was_read("s/A.ARW", &[String::new()]), "racine illisible : rien n'est parti");
    }

    #[test]
    fn walk_lists_photos_and_skips_what_nobody_put_there() {
        let d = std::env::temp_dir().join(format!("planche-walk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let skipped = [".cache", "$RECYCLE.BIN", "@eaDir", "Catalogue Previews.lrdata", "caché", "fr.planche.galerie"];
        for sub in [&["a/raw", "Windows"][..], &skipped].concat() {
            std::fs::create_dir_all(d.join(sub)).unwrap();
            std::fs::write(d.join(sub).join("y.jpg"), b"12345").unwrap();
        }
        assert!(std::process::Command::new("attrib").arg("+h").arg(d.join("caché")).status().unwrap().success());
        for f in ["a/raw/X.ARW", "a/x.jpg", "a/notes.txt", "a/._x.jpg", "a/z.heic"] {
            std::fs::write(d.join(f), b"12345").unwrap();
        }
        // un lien vers une photo, un lien vers un dossier : ni l'un ni l'autre n'est suivi (Windows peut refuser de les créer)
        let linked = std::os::windows::fs::symlink_file(d.join("a/x.jpg"), d.join("a/lien.jpg")).is_ok();
        let joined = std::process::Command::new("cmd").args(["/c", "mklink", "/j"]).args([d.join("a").join("boucle"), d.clone()]).output();
        println!("liens essayés : fichier {linked}, dossier {}", joined.is_ok_and(|o| o.status.success()));
        let rels = |root: &Path| {
            let mut rels: Vec<String> = walk(root).0.into_iter().map(|f| f.rel).collect();
            rels.sort();
            rels
        };
        let (all, chosen) = (rels(&d), rels(&d.join("caché")));
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(all, ["Windows/y.jpg", "a/raw/X.ARW", "a/raw/y.jpg", "a/x.jpg", "a/z.heic"]);
        assert_eq!(chosen, ["y.jpg"], "un dossier caché choisi directement est lu");
        assert!(system_folder("Program Files (x86)") && system_folder("windows") && !system_folder("Windows 2"));
    }

    /// Vraie photothèque : `GALERIE_TEST_ROOT=... cargo test real_library -- --ignored`
    #[test]
    #[ignore]
    fn real_library() {
        let root = std::env::var("GALERIE_TEST_ROOT").unwrap();
        let s = build_shoots(Path::new(&root), &walk(Path::new(&root)).0);
        for x in &s {
            println!("{:45} {:28} [{}] raw={} photos={}", x.rel, x.title, x.category, x.raws.len(), x.exports.len());
        }
        assert_eq!(s.len(), 21);
        assert_eq!(s.iter().map(|x| x.raws.len()).sum::<usize>(), 3304);
    }
}
