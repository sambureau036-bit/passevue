#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Planche : galerie photo locale par shooting. Le dossier photo n'est que lu, sauf par `import`, qui y ajoute des fichiers.

mod import;
mod lightcraft;
mod lightroom;
mod raw;
mod scan;
mod store;
mod thumbs;

use rayon::prelude::*;
use scan::{Photo, Shoot, RAW_EXT};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};
use store::ShootState;
use tauri::http::Response;
use tauri::Manager;
use tauri_plugin_window_state::StateFlags;

struct App {
    /// Dossier de l'application (état + cache), jamais dans le dossier photo.
    data: PathBuf,
    state: Mutex<store::State>,
    /// Résultat de la dernière lecture du dossier photo.
    shoots: Mutex<Arc<Vec<Shoot>>>,
    /// Préparation des miniatures déjà lancée pour ce numéro de dossier photo (voir `RUN`).
    warmed: AtomicUsize,
    /// L'état vient d'une copie de secours : à dire une fois à l'utilisateur.
    restored: Mutex<Option<&'static str>>,
}

static APP: OnceLock<App> = OnceLock::new();

/// Numéro du dossier photo choisi : il augmente à chaque changement, et la préparation de l'ancien dossier s'arrête.
static RUN: AtomicUsize = AtomicUsize::new(1);

fn app() -> &'static App {
    APP.get().expect("initialisé dans main")
}

/// Le dossier photo enregistré, s'il est joignable. Reçoit une copie du chemin : un disque lent met du temps à répondre, et
/// l'état ne doit pas rester verrouillé pendant ce temps (`P` attendrait derrière les vignettes).
fn reachable(root: Option<String>) -> Option<PathBuf> {
    root.map(PathBuf::from).filter(|p| p.is_dir())
}

fn root() -> Result<PathBuf, String> {
    let chosen = app().state.lock().unwrap().root.clone();
    reachable(chosen).ok_or_else(|| "Dossier de photos introuvable".to_string())
}

#[derive(Serialize)]
struct Card {
    rel: String,
    title: String,
    category: String,
    /// Date du nom de dossier, sinon prise de vue du premier RAW (`2026:11:13 22:05:10`), sinon l'interface se rabat sur `mtime`.
    date: Option<String>,
    mtime: u64,
    /// Fichier le plus récent du shooting : voir `Shoot::newest`.
    newest: u64,
    /// Empreinte de tous les fichiers du shooting (noms, poids, dates) : l'interface voit qu'un fichier a été ajouté,
    /// retiré, renommé ou remplacé.
    sig: String,
    cover: Option<String>,
    /// Largeur / hauteur de la couverture à l'affichage : l'interface en déduit ce qui dépasse du bandeau.
    /// Donné seulement par `get_shoot`.
    cover_ratio: Option<f32>,
    /// Cadrage choisi pour cette couverture, s'il y en a un.
    cover_pos: Option<(f32, f32)>,
    n_exports: usize,
    n_raws: usize,
    n_videos: usize,
    /// Photos gardées (RAW et photos finies) : l'avancement du tri, sur la carte de l'accueil. Voir `count_flags`.
    n_kept: usize,
    /// Photos sans marque : des RAW, ou des photos finies s'il n'y a pas de RAW (ce qu'on trie). Voir `count_flags`.
    n_todo: usize,
    /// Photos qui ne sont qu'en ligne (voir `scan::online_only`).
    n_online: usize,
    unread: BTreeMap<String, usize>,
}

fn title(s: &Shoot, o: Option<&ShootState>) -> String {
    o.and_then(|o| o.title.clone()).unwrap_or_else(|| s.title.clone())
}

/// Couvertures par défaut déjà cherchées, par dossier de shooting et nombre de photos : la recherche relit des en-têtes
/// de fichiers, et les shootings sont relus à chaque navigation.
static COVERS: Mutex<BTreeMap<(PathBuf, usize, usize), String>> = Mutex::new(BTreeMap::new());

/// Les photos à partir de la première prise : le compteur du boîtier repart à 0001 après 9999, et la fin de la séance passerait
/// avant son début. Un trou dans les numéros ne suffit pas (photos déjà choisies) : l'heure des deux photos décide.
fn from_the_first<'a>(root: &Path, photos: &'a [Photo]) -> impl Iterator<Item = &'a Photo> {
    let series = |p: &Photo| p.name.trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
    let gap = photos.windows(2).position(|w| counter(&w[1].name) > counter(&w[0].name) + 5000 && series(&w[0]) == series(&w[1]));
    let earlier = |i: usize| {
        let folders = Folders::of(root, [&photos[i], &photos[0]].into_iter());
        let taken = |p: &Photo| if p.online { None } else { sized(root, &folders, p).2 };
        taken(&photos[i]).zip(taken(&photos[0])).is_some_and(|(a, b)| a < b)
    };
    let start = gap.map(|i| i + 1).filter(|&i| earlier(i)).unwrap_or(0);
    photos[start..].iter().chain(&photos[..start])
}

/// Sans choix de l'utilisateur : une photo finie plutôt qu'un RAW, et la première horizontale, qui tient dans le cadre 3:2
/// de l'accueil sans perdre son sujet ; à défaut la première photo. Une photo qui n'est qu'en ligne ne sert qu'en dernier recours.
fn default_cover(root: &Path, s: &Shoot) -> Option<String> {
    let key = (root.join(&s.rel), s.exports.len(), s.raws.len());
    let known = COVERS.lock().unwrap().get(&key).cloned();
    let photos = if s.exports.is_empty() { &s.raws } else { &s.exports };
    if let Some(cover) = known.filter(|c| photos.iter().any(|p| p.src == *c)) {
        return Some(cover);
    }
    let landscape = |p: &&Photo| meta(&root.join(&p.src)).is_some_and(|((w, h), ..)| w > h);
    let here = || from_the_first(root, photos).filter(|p| !p.online);
    let cover = here().find(landscape).or(here().next()).or(photos.first())?.src.clone();
    COVERS.lock().unwrap().insert(key, cover.clone());
    Some(cover)
}

/// Ce qui a été lu dans des fichiers, par chemin, avec ce qui montre qu'un fichier a changé depuis.
type Kept<S, T> = Mutex<BTreeMap<PathBuf, (S, T)>>;

/// Poids, date de modification et date d'arrivée dans son dossier : un fichier remplacé sous le même nom n'a plus les mêmes.
type Stamp = (u64, SystemTime, Option<SystemTime>);

/// `None` : à relire à chaque fois. Un disque en FAT32 date à deux secondes près : un fichier tout juste écrit peut encore changer
/// sans que rien ne le montre.
fn stamp(md: &Metadata) -> Option<Stamp> {
    let at = md.modified().ok().filter(|at| at.elapsed().is_ok_and(|age| age.as_secs() > 3))?;
    Some((md.len(), at, md.created().ok()))
}

/// Ce que `read` lit dans le fichier `path`, qui n'est ouvert que s'il a changé depuis la dernière fois (`now`).
fn unless_known<S: PartialEq, T: Clone>(kept: &Kept<S, T>, path: PathBuf, now: Option<S>, read: impl FnOnce(&Path) -> Option<T>) -> Option<T> {
    if let Some((_, known)) = kept.lock().unwrap().get(&path).filter(|(then, _)| Some(then) == now.as_ref()) {
        return Some(known.clone());
    }
    let found = read(&path)?;
    if let Some(now) = now {
        let mut kept = kept.lock().unwrap();
        // quelques Mo au plus, même après avoir parcouru toute une archive
        if kept.len() >= 20_000 {
            kept.clear();
        }
        kept.insert(path, (now, found.clone()));
    }
    Some(found)
}

/// Les dossiers de quelques photos, listés maintenant : un seul accès au disque par dossier dit quels fichiers y sont et lesquels
/// ont changé, au lieu d'un ou deux par photo. Dossier → nom en minuscules → fichier ; un dossier illisible n'y est pas.
struct Folders(HashMap<String, HashMap<String, Metadata>>);

impl Folders {
    fn list<'a>(root: &Path, rels: impl Iterator<Item = &'a String>) -> Self {
        let dirs: BTreeSet<&str> = rels.map(|rel| rel.rsplit_once('/').map_or("", |(dir, _)| dir)).collect();
        let list = |dir: &str| {
            let file = |e: std::io::Result<std::fs::DirEntry>| e.and_then(|e| Ok((e.file_name().to_string_lossy().to_lowercase(), e.metadata()?)));
            Some((dir.to_string(), std::fs::read_dir(root.join(dir)).ok()?.map(file).collect::<Result<_, _>>().ok()?))
        };
        Folders(dirs.into_par_iter().filter_map(list).collect())
    }

    /// Ceux des fichiers que `photos_out` lit pour ces photos.
    fn of<'a>(root: &Path, photos: impl Iterator<Item = &'a Photo>) -> Self {
        let files = |p: &'a Photo| [Some(&p.src), p.files.get("raw"), p.files.get("boitier")].into_iter().flatten();
        Self::list(root, photos.filter(|p| !p.online).flat_map(files))
    }

    /// `None` : le dossier ne se lit pas ; `Some(None)` : le fichier n'y est pas.
    fn get(&self, rel: &str) -> Option<Option<&Metadata>> {
        let (dir, name) = rel.rsplit_once('/').unwrap_or(("", rel));
        Some(self.0.get(dir)?.get(&name.to_lowercase()))
    }

    fn stamp(&self, rel: &str) -> Option<Stamp> {
        stamp(self.get(rel)??)
    }
}

/// Dates déjà lues par `shoot_date`, avec l'empreinte de la photo : l'accueil les demande toutes à chaque retour.
static DATES: Kept<String, String> = Mutex::new(BTreeMap::new());

/// Date du nom de dossier, sinon prise de vue du premier RAW, sinon de la première photo finie (sur le disque : lire un
/// en-tête en ligne téléchargerait la photo).
fn shoot_date(root: &Path, s: &Shoot) -> Option<String> {
    let first = |photos: &[Photo], read: fn(&Path) -> Option<String>| {
        let p = from_the_first(root, photos).find(|p| !p.online)?;
        unless_known(&DATES, root.join(&p.src), Some(p.id.clone()), read)
    };
    let of_raw = || first(&s.raws, |path| raw::read_raw(path)?.date);
    let of_export = || first(&s.exports, |path| raw::read_exif(path)?.date);
    s.date.clone().or_else(of_raw).or_else(of_export)
}

/// `2026:11:13 22:05:10` → secondes depuis 1970, sans fuseau : ne sert qu'à ranger des shootings entre eux.
fn seconds(date: &str) -> Option<u64> {
    let n: Vec<i64> = date.split([':', ' ']).map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
    let [y, m, d, hh, mm, ss] = n[..] else { return None };
    // jours depuis 1970 (algorithme « days from civil » de Howard Hinnant)
    let y = if m <= 2 { y - 1 } else { y };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let days = era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468;
    u64::try_from(days * 86400 + hh * 3600 + mm * 60 + ss).ok()
}

fn signature(s: &Shoot) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    for p in s.raws.iter().chain(&s.exports) {
        (&p.src, &p.id, &p.files, p.version).hash(&mut h);
    }
    for v in &s.videos {
        (&v.rel, v.size).hash(&mut h);
    }
    s.unread.hash(&mut h);
    format!("{:x}", h.finish()) // en texte : JavaScript arrondirait un nombre de 64 bits
}

fn card(root: &Path, s: &Shoot, o: Option<&ShootState>) -> Card {
    let wanted = o.and_then(|o| o.cover.clone());
    // la lecture du dossier vient de voir ses photos : l'accueil ne redemande pas au disque la couverture de chaque shooting
    let seen = |c: &String| s.exports.iter().chain(&s.raws).any(|p| p.src == *c);
    let chosen = wanted.clone().filter(|c| seen(c) || thumbs::valid_rel(c) && root.join(c).is_file());
    // le cadrage a été réglé pour une photo précise : si elle a disparu, il ne s'applique pas à sa remplaçante
    let cover_pos = o.and_then(|o| o.cover_pos).filter(|_| wanted.is_some() == chosen.is_some());
    let cover = chosen.or_else(|| default_cover(root, s));
    Card {
        rel: s.rel.clone(),
        title: title(s, o),
        category: o.and_then(|o| o.category.clone()).unwrap_or_else(|| s.category.clone()),
        date: shoot_date(root, s),
        mtime: s.mtime,
        newest: s.newest,
        sig: signature(s),
        cover,
        cover_ratio: None, // rempli à l'ouverture du shooting : ici, il faudrait relire la couverture de chaque shooting à chaque navigation
        cover_pos,
        n_exports: s.exports.len(),
        n_raws: s.raws.len(),
        n_videos: s.videos.len(),
        n_kept: 0,
        n_todo: 0,
        n_online: s.raws.iter().chain(&s.exports).filter(|p| p.online).count(),
        unread: s.unread.clone(),
    }
}

/// Le tri de chaque shooting, compté dans l'état déjà en mémoire (`cards` et `shoots` dans le même ordre).
fn count_flags(cards: &mut [Card], shoots: &[Shoot], photos: &BTreeMap<String, store::PhotoState>) {
    let flag = |p: &scan::Photo| photos.get(&p.key).map_or(0, |x| x.flag);
    for (c, s) in cards.iter_mut().zip(shoots) {
        c.n_kept = s.raws.iter().chain(&s.exports).filter(|p| flag(p) == 1).count();
        let sorted = if s.raws.is_empty() { &s.exports } else { &s.raws };
        c.n_todo = sorted.iter().filter(|p| flag(p) == 0).count();
    }
}

#[derive(Serialize)]
struct Home {
    root: Option<String>,
    /// Dossier choisi mais injoignable en ce moment (disque débranché, lecteur réseau endormi) : l'accueil le nomme au lieu de
    /// faire comme si aucun dossier n'avait été choisi.
    missing: Option<String>,
    shoots: Vec<Card>,
    /// Photos non lues qui ne sont dans aucun shooting.
    unread: BTreeMap<String, usize>,
    /// Message à afficher une fois à l'accueil.
    notice: Option<&'static str>,
    /// Aucune photo n'a jamais été triée, dans aucun dossier : l'interface aide sur la première.
    novice: bool,
    version: &'static str,
}

fn home(root: Option<&Path>, shoots: &[Shoot], custom: &BTreeMap<String, ShootState>) -> Home {
    let cards = root.map(|root| shoots.par_iter().map(|s| card(root, s, custom.get(&s.rel))).collect()); // en parallèle : la première recherche des couvertures ouvre des centaines de fichiers
    Home { root: root.map(|r| r.display().to_string()), missing: None, shoots: cards.unwrap_or_default(), notice: None, novice: false, unread: BTreeMap::new(), version: env!("CARGO_PKG_VERSION") }
}

/// (clé, empreinte) de toutes les photos.
fn keys_and_ids(shoots: &[Shoot]) -> Vec<(String, String)> {
    shoots.iter().flat_map(|s| s.raws.iter().chain(&s.exports)).map(|p| (p.key.clone(), p.id.clone())).collect()
}

/// Les photos qui font reconnaître une collection : ses RAW, qui ne changent pas ; ses photos finies si elle n'a qu'elles.
fn shoot_ids(s: &Shoot) -> Vec<&str> {
    let photos = if s.raws.is_empty() { &s.exports } else { &s.raws };
    photos.iter().map(|p| p.id.as_str()).collect()
}

/// (clé du RAW, ancienne clé et empreinte du JPEG de l'appareil) : voir `scan::Photo::twin`.
fn twins(shoots: &[Shoot]) -> impl Iterator<Item = (&String, &String, &String)> {
    shoots.iter().flat_map(|s| &s.raws).filter_map(|p| p.twin.as_ref().map(|(key, id)| (&p.key, key, id)))
}

/// Les photos d'un dossier que l'on ouvre, pour `State::change_root` : les JPEG d'appareil aussi, sous leur ancienne clé ;
/// `reattach` passe leurs marques aux RAW juste après.
fn keys_with_twins(shoots: &[Shoot]) -> Vec<(String, String)> {
    twins(shoots).map(|(_, key, id)| (key.clone(), id.clone())).chain(keys_and_ids(shoots)).collect()
}

/// Fait suivre le tri des photos déplacées ou renommées avec leur dossier, et note l'empreinte des photos triées (voir
/// `store::reattach`) ; titre, catégorie et couverture suivent aussi (voir `store::follow_shoots`). `unread` : voir `scan::walk`.
/// N'écrit state.json que si quelque chose a changé ; un échec d'écriture ne perd rien.
fn reattach(root: &Path, unread: &[String], shoots: &[Shoot]) {
    let current = keys_and_ids(shoots);
    let twins: Vec<_> = twins(shoots).map(|(raw, key, id)| (raw.clone(), key.clone(), id.clone())).collect();
    let rels: Vec<&str> = shoots.iter().map(|s| s.rel.as_str()).collect();
    let files: Vec<&str> = shoots.iter().flat_map(|s| s.raws.iter().chain(&s.exports)).map(|p| p.src.as_str()).collect();
    let of_shoots: Vec<(&str, Vec<&str>)> = shoots.iter().map(|s| (s.rel.as_str(), shoot_ids(s))).collect();
    let chosen = scan::chosen_name(root);
    let apply = |s: &mut store::State| {
        // le dossier photo a pu être changé pendant la lecture, ici ou dans une autre fenêtre : elle ne vaut plus rien
        s.root.as_deref().map(Path::new) == Some(root)
            && store::reattach(&mut s.photos, &current, |key| scan::was_read(key, unread))
                | store::join(&mut s.photos, &twins, &current, |key| scan::was_read(key, unread))
                | store::recase_shoots(&mut s.shoots, &rels, &files)
                | store::follow_shoots(&mut s.shoots, &of_shoots, |rel| scan::was_read(&format!("{rel}|"), unread))
                | store::rehome_shoots(&mut s.shoots, &rels, |rel| scan::home_of(rel, &chosen).to_string())
    };
    let mut st = app().state.lock().unwrap();
    if apply(&mut st.clone()) {
        let _ = store::update(&app().data, &mut st, |s| {
            apply(s);
        });
    }
}

/// Voir `store::forget_others` ; une photo finie encore là (un export, dans son dossier) garde sa marque.
fn forget_the_departed(root: &Path, arriving: &[(String, String)]) {
    let shoots = app().shoots.lock().unwrap().clone();
    let keys: HashSet<&str> = arriving.iter().map(|(k, _)| k.as_str()).collect();
    let here: HashSet<&str> = shoots
        .iter()
        .flat_map(|s| s.raws.iter().chain(&s.exports))
        .filter(|p| keys.contains(p.key.as_str()) && scan::still_there(root, p))
        .map(|p| p.key.as_str())
        .collect();
    let arriving: Vec<_> = arriving.iter().filter(|(k, _)| !here.contains(k.as_str())).cloned().collect();
    let _ = edit(|st| {
        if st.root.as_deref().map(Path::new) == Some(root) {
            store::forget_others(&mut st.photos, &arriving);
        }
    });
}

/// Une lecture du dossier photo.
#[derive(Clone)]
struct Reading {
    root: PathBuf,
    at: Instant,
    took: Duration,
    shoots: Arc<Vec<Shoot>>,
    /// Voir `scan::unread_elsewhere`.
    elsewhere: BTreeMap<String, usize>,
}

/// La dernière lecture.
static READ: Mutex<Option<Reading>> = Mutex::new(None);

/// Lit le dossier photo, et rend aussi les dossiers illisibles (voir `scan::walk`).
fn read_photos(root: &Path) -> (Reading, Vec<String>) {
    let start = Instant::now();
    let (files, unread) = scan::walk(root);
    let shoots = scan::build_shoots(root, &files);
    let elsewhere = scan::unread_elsewhere(&files, &shoots);
    let read = Reading { root: root.into(), at: Instant::now(), took: start.elapsed(), shoots: Arc::new(shoots), elsewhere };
    *READ.lock().unwrap() = Some(read.clone());
    (read, unread)
}

/// Un disque entier prend dix secondes à lire : cette lecture ressert pendant dix fois sa durée. Un dossier de photos se lit en
/// moins d'une seconde, et l'est à chaque fois.
fn recent_reading(root: &Path) -> Option<Reading> {
    let read = READ.lock().unwrap().clone()?;
    (read.root == root && read.took > Duration::from_secs(1) && read.at.elapsed() < read.took * 10).then_some(read)
}

/// Relit le dossier photo : la galerie suit ce qui a changé sur le disque.
fn rescan() -> (Home, Arc<Vec<Shoot>>) {
    let run = RUN.load(Ordering::SeqCst); // avant le dossier : s'il change entre les deux, la préparation sera à refaire
    let chosen = {
        let mut st = app().state.lock().unwrap();
        // une autre fenêtre de Planche a pu enregistrer un favori ou un tri : on repart de ce qui est sur le disque
        // shortcut: si l'autre fenêtre change de dossier photo, celle-ci bascule ici sans prévenir ; rien n'est perdu
        if let Ok(Some(disk)) = store::read(&app().data) {
            *st = disk;
        }
        st.root.clone()
    };
    let root = reachable(chosen.clone());
    let missing = chosen.filter(|_| root.is_none());
    let (shoots, elsewhere) = match &root {
        Some(root) => {
            // une lecture resservie ne prouve pas qu'une photo est partie : comme si la racine était illisible
            let again = recent_reading(root).map(|read| (read, vec![String::new()]));
            let (read, unread) = again.unwrap_or_else(|| read_photos(root));
            reattach(root, &unread, &read.shoots); // avant les cartes : elles montrent les titres et les nombres retrouvés
            (read.shoots, read.elsewhere)
        }
        None => Default::default(),
    };
    let state = app().state.lock().unwrap().clone();
    let mut home = home(root.as_deref(), &shoots, &state.shoots);
    (home.missing, home.unread, home.novice) = (missing, elsewhere, state.photos.is_empty());
    count_flags(&mut home.shoots, &shoots, &state.photos);
    *app().shoots.lock().unwrap() = shoots.clone();
    if let Some(root) = root {
        if app().warmed.fetch_max(run, Ordering::SeqCst) < run {
            let (cache, shoots) = (app().data.join("cache"), shoots.clone());
            std::thread::spawn(move || {
                let since = std::time::SystemTime::now();
                let finished = thumbs::prewarm(&root, &cache, &shoots, || RUN.load(Ordering::SeqCst) == run);
                // ménage pour le dossier encore choisi seulement : un changement de dossier en cours de route
                // ne doit pas vider le cache de l'autre
                let chosen = app().state.lock().unwrap().root.clone();
                if finished && reachable(chosen).as_ref() == Some(&root) {
                    thumbs::sweep(&root, &cache, &shoots, since);
                }
            });
        }
    }
    (home, shoots)
}

/// Vrai plein écran, sans barre de titre ni bord, pour le diaporama ; la page ne peut pas le demander elle-même.
/// shortcut: fermer Planche pendant un diaporama retient la taille de l'écran entier pour la fenêtre
#[tauri::command]
fn fullscreen(window: tauri::Window, on: bool) -> Result<(), String> {
    window.set_fullscreen(on).map_err(|e| e.to_string())
}

/// Montre la fenêtre, d'abord sur la couleur de la page : sans elle, WebView2 affiche du blanc avant son premier rendu.
#[tauri::command]
fn show_window(window: tauri::WebviewWindow, rgb: (u8, u8, u8)) -> Result<(), String> {
    let _ = window.set_background_color(Some(tauri::window::Color(rgb.0, rgb.1, rgb.2, 255)));
    window.show().map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn get_home() -> Home {
    let mut home = rescan().0;
    home.notice = app().restored.lock().unwrap().take();
    home
}

#[derive(Serialize)]
struct P {
    #[serde(flatten)]
    photo: Photo,
    w: u32,
    h: u32,
    fav: bool,
    flag: u8,
    shoot: String,
    shoot_rel: String,
    /// Heure de prise de vue lue dans le fichier (`2026:11:13 22:05:10`) : sert à l'ordre, et à l'interface pour repérer
    /// les rafales. `None` pour un PNG ou un WebP sans RAW.
    date: Option<String>,
    /// Étoiles (0 à 5), lues dans le .xmp du RAW ; un export reprend celles de son RAW. Sans RAW, celles du tri.
    stars: u8,
    /// La photo a des réglages de développement dans Lightroom.
    developed: bool,
    /// Taille de la vraie photo, quand ce que Planche en montre est nettement plus petit (aperçu réduit de certains boîtiers).
    real: Option<(u32, u32)>,
}

/// Numéro du boîtier en fin de nom : `A7V09999` → 9999.
fn counter(name: &str) -> u32 {
    let digits = name.len() - name.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    name[name.len() - digits.min(4)..].parse().unwrap_or(0)
}

/// Ordre de prise de vue : l'heure lue dans le fichier, puis le nom ; une photo sans heure va à la fin.
/// Le nom seul ne suffit pas : le compteur du boîtier repart à 0001 après 9999, et la fin d'une séance passerait avant son début.
/// shortcut: une horloge de boîtier reculée en pleine séance mélange ses photos (comme le tri par heure de Lightroom)
fn capture_order(raws: &mut [P]) {
    raws.sort_by(|a, b| (a.date.is_none(), &a.date, &a.photo.name).cmp(&(b.date.is_none(), &b.date, &b.photo.name)));
    // L'heure est à la seconde : une rafale à cheval sur 9999 → 0001 reste à départager, grands numéros d'abord.
    for burst in raws.chunk_by_mut(|a, b| a.date == b.date) {
        let numbers = || burst.iter().map(|p| counter(&p.photo.name));
        if numbers().max().unwrap_or(0) - numbers().min().unwrap_or(0) > 5000 {
            burst.sort_by_key(|p| counter(&p.photo.name) < 5000);
        }
    }
}

/// Les exports suivent l'ordre de leurs RAW ; ceux qui n'en ont pas restent à la fin, par nom. Sans aucun RAW, l'ordre de prise
/// de vue.
fn follow_raws(exports: &mut [P], raws: &[P]) {
    if raws.is_empty() {
        return capture_order(exports);
    }
    let rank: HashMap<&str, usize> = raws.iter().enumerate().map(|(i, p)| (p.photo.src.as_str(), i)).collect();
    let place = |p: &P| p.photo.files.get("raw").and_then(|raw| rank.get(raw.as_str())).copied().unwrap_or(usize::MAX);
    exports.sort_by_key(place);
}

/// Dimensions à l'affichage, heure de prise de vue, et pour un RAW dimensions de la vraie photo.
type Meta = ((u32, u32), Option<String>, Option<(u32, u32)>);

/// En-têtes déjà lus : ceux des photos, et à part ceux des JPEG `boitier`, où l'heure ne se lit pas de la même façon.
static METAS: Kept<Stamp, Meta> = Mutex::new(BTreeMap::new());
static JPEGS: Kept<Stamp, ((u32, u32), Option<String>)> = Mutex::new(BTreeMap::new());

fn meta(path: &Path) -> Option<Meta> {
    let is_raw = path.extension().and_then(|e| e.to_str()).is_some_and(|e| RAW_EXT.contains(&e.to_lowercase().as_str()));
    if is_raw { raw::raw_meta(path) } else { Some((thumbs::image_dims(path)?, raw::read_exif(path).and_then(|x| x.date), None)) }
}

/// Une photo telle qu'elle s'affiche : `full` devient le JPEG de l'appareil s'il est plus grand que l'aperçu du RAW (`src`, qui
/// reste le RAW), et `real` dit la taille de la photo quand même le plus grand des deux est réduit.
fn sized(root: &Path, folders: &Folders, p: &Photo) -> (Photo, (u32, u32), Option<String>, Option<(u32, u32)>) {
    let mut p = p.clone();
    let meta = |rel: &String| unless_known(&METAS, root.join(rel), folders.stamp(rel), meta);
    let jpeg = p.files.get("boitier").and_then(|rel| Some((rel.clone(), unless_known(&JPEGS, root.join(rel), folders.stamp(rel), raw::jpeg_meta)?)));
    let (dims, date, real) = match (meta(&p.src), jpeg) {
        (Some((small, date, real)), Some((rel, (large, _)))) if large.0 > small.0 => {
            p.full = rel;
            (large, date, real)
        }
        // aperçu illisible : le JPEG de l'appareil en tient lieu
        (None, Some((rel, (dims, date)))) => {
            p.full = rel;
            (dims, date, None)
        }
        (found, _) => found.unwrap_or(((3, 2), None, None)), // illisible → 3:2, la vignette restera un fond neutre
    };
    // un export sans heure (PNG, WebP, métadonnées enlevées) prend celle de son RAW
    let date = date.or_else(|| p.files.get("raw").filter(|raw| **raw != p.src).and_then(|raw| meta(raw)?.1));
    (p, dims, date, real.filter(|real| u64::from(dims.0) * 10 < u64::from(real.0) * 9))
}

/// `folders` : ceux de ces photos (voir `Folders::of`).
fn photos_out<'a>(root: &Path, folders: &Folders, photos: impl Iterator<Item = &'a Photo>, shoot: &Shoot, title: &str) -> Vec<P> {
    let photos: Vec<&Photo> = photos.collect();
    // en-têtes lus en parallèle ; illisible → 3:2, la vignette restera un fond neutre
    // shortcut: en ligne seulement → 3:2 aussi, sans heure ni notes Lightroom jusqu'à la visite qui suit son téléchargement
    let read = |p: &&Photo| {
        if p.online {
            return (((*p).clone(), (3, 2), None, None), lightroom::Note::default());
        }
        // les notes Lightroom sont à côté du RAW ; un export reprend celles du RAW dont il vient
        let note = p.files.get("raw").and_then(|raw| note(root, folders, raw)).unwrap_or_default();
        (sized(root, folders, p), note)
    };
    let metas: Vec<_> = photos.par_iter().map(read).collect();
    let st = app().state.lock().unwrap();
    photos
        .into_iter()
        .zip(metas)
        .map(|(p, ((photo, (w, h), date, real), note))| {
            let s = st.photos.get(&p.key).cloned().unwrap_or_default();
            let stars = if photo.files.contains_key("raw") { note.stars } else { s.stars };
            let developed = note.developed;
            P { photo, w, h, fav: s.fav, flag: s.flag, shoot: title.into(), shoot_rel: shoot.rel.clone(), date, stars, developed, real }
        })
        .collect()
}

#[derive(Serialize)]
struct ShootOut {
    #[serde(flatten)]
    card: Card,
    exports: Vec<P>,
    raws: Vec<P>,
    videos: Vec<scan::Video>,
    /// Lightroom ou Lightroom Classic est installé : la page propose d'y ouvrir la collection.
    lightroom: bool,
    /// LightCraft est installé : même chose.
    lightcraft: bool,
}

#[tauri::command(async)]
fn get_shoot(rel: String) -> Result<ShootOut, String> {
    let root = root()?;
    let shoots = rescan().1;
    let s = shoots.iter().find(|s| s.rel == rel).ok_or("Cette collection n'existe plus : son dossier a été déplacé, renommé ou supprimé.")?;
    let custom = app().state.lock().unwrap().shoots.get(&rel).cloned(); // `card` lit le disque : pas sous le verrou
    let mut card = card(&root, s, custom.as_ref());
    let folders = Folders::of(&root, s.raws.iter().chain(&s.exports));
    let mut raws = photos_out(&root, &folders, s.raws.iter(), s, &card.title);
    capture_order(&mut raws);
    let mut exports = photos_out(&root, &folders, s.exports.iter(), s, &card.title);
    follow_raws(&mut exports, &raws);
    // la couverture est l'une de ces photos, dont les dimensions viennent d'être lues
    let shows = |p: &&P, cover: &String| p.photo.src == *cover || p.photo.files.get("boitier") == Some(cover);
    let cover = card.cover.as_ref().and_then(|c| exports.iter().chain(&raws).find(|p| shows(p, c)));
    card.cover_ratio = cover.map(|p| p.w as f32 / p.h as f32);
    let lightroom = lightroom::installed().iter().any(Option::is_some);
    Ok(ShootOut { exports, raws, videos: s.videos.clone(), lightroom, lightcraft: lightcraft::installed().is_some(), card })
}

/// Les favoris, shooting par shooting, du plus récent au plus ancien. Un RAW favori qui a une photo finie se montre
/// en photo finie, avec sa propre clé et son état (`F` le retire bien des favoris) ; si cette photo finie est elle-même
/// en favori, elle suffit.
#[tauri::command(async)]
fn get_favorites() -> Result<Vec<P>, String> {
    let root = root()?;
    let shoots = rescan().1;
    let (favs, custom): (BTreeSet<String>, _) = {
        let st = app().state.lock().unwrap();
        (st.photos.iter().filter(|(_, p)| p.fav).map(|(k, _)| k.clone()).collect(), st.shoots.clone())
    };
    // les favoris, et les photos finies qui se montrent à leur place
    let shown = |p: &&Photo| favs.contains(&p.key) || p.files.get("raw").is_some_and(|raw| favs.contains(raw));
    let folders = Folders::of(&root, shoots.iter().flat_map(|s| s.raws.iter().chain(&s.exports)).filter(shown));
    let mut groups: Vec<(u64, Vec<P>)> = shoots
        .par_iter()
        .filter(|s| s.exports.iter().chain(&s.raws).any(|p| favs.contains(&p.key)))
        .map(|s| {
            let title = title(s, custom.get(&s.rel));
            let export_of = |raw: &Photo| s.exports.iter().find(|e| e.files.get("raw") == Some(&raw.src));
            let picked = s.raws.iter().filter(|p| favs.contains(&p.key) && !export_of(p).is_some_and(|e| favs.contains(&e.key)));
            let mut raws = photos_out(&root, &folders, picked, s, &title);
            capture_order(&mut raws);
            for p in &mut raws {
                if let Some(e) = export_of(&p.photo) {
                    let found = if e.online { None } else { unless_known(&METAS, root.join(&e.src), folders.stamp(&e.src), meta) };
                    (p.w, p.h) = found.map_or((p.w, p.h), |(dims, ..)| dims);
                    (p.photo.src, p.photo.full, p.photo.version) = (e.src.clone(), e.full.clone(), e.version);
                    p.real = None;
                }
            }
            let mut exports = photos_out(&root, &folders, s.exports.iter().filter(|p| favs.contains(&p.key)), s, &title);
            if s.raws.is_empty() {
                capture_order(&mut exports);
            }
            let when = shoot_date(&root, s).as_deref().and_then(seconds).unwrap_or(s.mtime);
            (when, exports.into_iter().chain(raws).collect())
        })
        .collect();
    groups.sort_by_key(|(when, _)| std::cmp::Reverse(*when));
    Ok(groups.into_iter().flat_map(|(_, photos)| photos).collect())
}

fn edit(change: impl FnOnce(&mut store::State)) -> Result<(), String> {
    let mut st = app().state.lock().unwrap();
    store::update(&app().data, &mut st, change).map_err(|e| format!("Le changement n'a pas été enregistré. Réessayez, ou vérifiez la place libre sur le disque. ({e})"))
}

/// Le favori, le tri et les étoiles d'une photo, avant ou après une marque. `stars` : seulement quand la marque en donne.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Marks {
    fav: bool,
    flag: u8,
    /// -1 : rejetée dans Bridge (voir `lightroom::rate`).
    stars: Option<i8>,
}

/// Une marque à poser. Seul le champ donné change : l'autre a pu changer depuis une autre fenêtre.
#[derive(Deserialize)]
struct Mark {
    key: String,
    /// Empreinte de la photo que l'on voyait : après une renumérotation, la même clé en désigne une autre.
    id: Option<String>,
    fav: Option<bool>,
    flag: Option<u8>,
    stars: Option<i8>,
    /// Pour annuler : ce que le geste avait laissé. Un champ qui n'y est plus a été trié depuis, ailleurs : il reste tel quel.
    left: Option<Marks>,
}

#[derive(Debug, PartialEq, Serialize)]
struct Marked {
    was: Marks,
    now: Marks,
    /// Pourquoi les étoiles n'ont pas été enregistrées.
    trouble: Option<String>,
}

fn rate(raw: &Path, stars: i8, left: Option<i8>) -> Result<(i8, i8), String> {
    use std::io::ErrorKind::{InvalidData, NotFound, PermissionDenied, StorageFull};
    lightroom::rate(raw, stars.clamp(-1, 5), left).map_err(|e| match e.kind() {
        _ if matches!(e.raw_os_error(), Some(32 | 33)) => "Un autre programme se sert du fichier .xmp. Réessayez dans un instant.".into(),
        InvalidData => "Le fichier .xmp à côté du RAW ne se lit pas : il est laissé tel quel.".into(),
        NotFound => "Le RAW est introuvable. Vérifiez que le disque est branché.".into(),
        PermissionDenied => "Le dossier de photos, ou le fichier .xmp, est protégé en écriture.".into(),
        StorageFull => "Le disque est plein.".into(),
        _ => e.to_string(),
    })
}

/// Un geste, sur une ou plusieurs photos, chacune avec sa marque (`G` en pose deux différentes, annuler en rend autant qu'il y
/// en avait) : une seule écriture de state.json. Rend pour chacune l'état d'avant et d'après, lus sur le disque, ou rien si
/// elle est refusée : son fichier n'est plus à sa place (renommé, déplacé, supprimé pendant que Planche était ouverte), et
/// une marque écrite sous l'ancien nom serait perdue sans que rien ne le dise.
/// Les étoiles vont dans le `.xmp` du RAW, là où Lightroom range les siennes ; dans state.json pour une photo sans RAW.
/// shortcut: une autre fenêtre qui repose exactement la même marque ne se distingue pas ; annuler l'enlève aussi
#[tauri::command(async)]
fn mark_photos(marks: Vec<Mark>) -> Result<Vec<Option<Marked>>, String> {
    let wanted: HashSet<&str> = marks.iter().map(|m| m.key.as_str()).collect();
    let shoots = app().shoots.lock().unwrap().clone();
    let known: HashMap<&str, &Photo> = shoots
        .iter()
        .flat_map(|s| s.raws.iter().chain(&s.exports))
        .filter(|p| wanted.contains(p.key.as_str()))
        .map(|p| (p.key.as_str(), p))
        .collect();
    let chosen = app().state.lock().unwrap().root.clone();
    let root = reachable(chosen.clone());
    // dossier photo injoignable (disque débranché en plein tri) : rien ne dit que la photo est partie, la marque est gardée
    // (une photo finie ré-exportée est encore elle : voir `still_there`)
    let same = |m: &Mark, p: &Photo| p.key != p.src || m.id.as_ref().is_none_or(|id| *id == p.id);
    let raw_of = |m: &Mark| m.stars.and_then(|_| known.get(m.key.as_str())?.files.get("raw"));
    let raws: HashMap<&str, &Photo> = {
        let wanted: HashSet<&String> = marks.iter().filter_map(raw_of).collect();
        shoots.iter().flat_map(|s| &s.raws).filter(|p| wanted.contains(&p.src)).map(|p| (p.src.as_str(), p)).collect()
    };
    // les étoiles d'un export s'écrivent à côté de son RAW : lui aussi doit être le même qu'à la lecture
    let same_raw = |root: &Path, m: &Mark| raw_of(m).is_none_or(|raw| raws.get(raw.as_str()).is_some_and(|p| scan::still_there(root, p)));
    let here = |m: &Mark| root.as_deref().is_none_or(|root| known.get(m.key.as_str()).is_some_and(|p| same(m, p) && scan::still_there(root, p) && same_raw(root, m)));
    let kept: Vec<bool> = marks.par_iter().map(here).collect();
    let mut done: Vec<Option<Marked>> = marks.iter().map(|_| None).collect();
    if kept.contains(&false) {
        *READ.lock().unwrap() = None; // ce qui a été lu n'est plus vrai
    }
    if !kept.contains(&true) {
        return Ok(done);
    }
    // une écriture par RAW, même si plusieurs de ses exports sont marqués
    let to_rate: HashMap<&String, &Mark> = marks.iter().zip(&kept).filter(|(_, kept)| **kept).filter_map(|(m, _)| Some((raw_of(m)?, m))).collect();
    // une autre fenêtre a changé de dossier photo : rien ne sera enregistré, pas plus les étoiles que le reste
    if !to_rate.is_empty() && store::read(&app().data).is_ok_and(|disk| disk.is_some_and(|disk| disk.root != chosen)) {
        return Ok(done);
    }
    let folder = Path::new(chosen.as_deref().unwrap_or_default());
    // Planche arrêtée en pleine écriture : ses fichiers provisoires partent aux premières étoiles données dans le même dossier
    static SWEPT: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
    for dir in to_rate.keys().filter_map(|raw| Some(folder.join(raw).parent()?.to_path_buf())).collect::<BTreeSet<_>>() {
        if SWEPT.lock().unwrap().insert(dir.clone()) {
            store::clean_partials(&dir);
        }
    }
    let rated: HashMap<&String, Result<(i8, i8), String>> = to_rate
        .into_par_iter()
        .map(|(raw, m)| (raw, rate(&folder.join(raw), m.stars.unwrap_or(0), m.left.and_then(|l| l.stars))))
        .collect();
    let mut apply = |st: &mut store::State| {
        // une autre fenêtre a changé de dossier photo : ces clés, relatives, y désigneraient d'autres photos
        if st.root != chosen {
            return;
        }
        for ((m, done), _) in marks.iter().zip(&mut done).zip(&kept).filter(|(_, kept)| **kept) {
            let p = st.photos.entry(m.key.clone()).or_default();
            let mut was = Marks { fav: p.fav, flag: p.flag, stars: None };
            p.fav = m.fav.filter(|_| m.left.is_none_or(|l| l.fav == p.fav)).unwrap_or(p.fav);
            p.flag = m.flag.filter(|_| m.left.is_none_or(|l| l.flag == p.flag)).unwrap_or(p.flag).min(2);
            let mut now = Marks { fav: p.fav, flag: p.flag, stars: None };
            let mut trouble = None;
            match raw_of(m).map(|raw| &rated[raw]) {
                Some(Ok((before, after))) => (was.stars, now.stars) = (Some(*before), Some(*after)),
                Some(Err(why)) => trouble = Some(why.clone()),
                None => {
                    if let Some(stars) = m.stars {
                        was.stars = Some(p.stars as i8);
                        p.stars = if m.left.is_none_or(|l| l.stars == was.stars) { stars.clamp(0, 5) as u8 } else { p.stars };
                        now.stars = Some(p.stars as i8);
                    }
                }
            }
            *done = Some(Marked { was, now, trouble });
            // l'empreinte part avec le premier tri : un dossier renommé juste après le retrouve
            if let Some(photo) = known.get(m.key.as_str()) {
                p.id = Some(photo.id.clone());
                p.twin = photo.twin.as_ref().map(|(_, id)| id.clone());
            }
            if p.is_blank() {
                let p = st.photos.remove(&m.key).expect("entrée ci-dessus");
                if store::marked_elsewhere(&st.photos, p.id.as_deref()) {
                    st.photos.insert(m.key.clone(), p);
                }
            }
        }
    };
    if let Err(why) = edit(&mut apply) {
        if !rated.values().any(|r| r.as_ref().is_ok_and(|(before, after)| before != after)) {
            return Err(why);
        }
        // des étoiles sont déjà dans les .xmp : le dire, pour que l'écran les montre et que « Annuler » les reprenne
        apply(&mut app().state.lock().unwrap().clone());
        for (m, done) in marks.iter().zip(&mut done) {
            let (Some(done), raw) = (done, raw_of(m).is_some()) else { continue };
            done.now = Marks { stars: if raw { done.now.stars } else { done.was.stars }, ..done.was };
            if !raw || m.fav.is_some() || m.flag.is_some() {
                done.trouble = Some(why.clone());
            }
        }
    }
    Ok(done)
}

/// Notes déjà lues, par RAW, avec ce qui date leur `.xmp`.
static NOTES: Kept<Stamp, lightroom::Note> = Mutex::new(BTreeMap::new());

/// La note Lightroom d'un RAW ; seul un `.xmp` présent, et qui a changé, est ouvert. `None` : pas de `.xmp`, ou il ne se lit pas.
fn note(root: &Path, folders: &Folders, raw: &str) -> Option<lightroom::Note> {
    let xmp = folders.get(&Path::new(raw).with_extension("xmp").to_string_lossy());
    if matches!(xmp, Some(None)) {
        return None;
    }
    unless_known(&NOTES, root.join(raw), xmp.flatten().and_then(stamp), lightroom::read)
}

/// Les notes de ces RAW telles qu'elles sont maintenant : Lightroom a pu les changer pendant que la page était affichée. `None` :
/// rien à dire (RAW introuvable, disque débranché, ou fichier qu'il faudrait télécharger).
#[tauri::command(async)]
fn get_notes(raws: Vec<String>) -> Result<Vec<Option<lightroom::Note>>, String> {
    use std::os::windows::fs::MetadataExt;
    let root = root()?;
    let folders = Folders::list(&root, raws.iter().filter(|rel| thumbs::valid_rel(rel)));
    let read = |rel: &String| {
        folders.get(rel)??; // le RAW est là
        match folders.get(&Path::new(rel).with_extension("xmp").to_string_lossy())? {
            None => Some(lightroom::Note::default()),
            Some(md) if scan::online_only(md.file_attributes()) => None,
            Some(_) => note(&root, &folders, rel),
        }
    };
    Ok(raws.par_iter().map(read).collect())
}

/// Lightroom est-il ouvert, et Lightroom Classic ? Ni l'un ni l'autre ne relit de lui-même les étoiles d'une photo qu'il connaît :
/// Planche le rappelle (`lightroomTip`, ui/app.js). Seule une majuscule distingue leurs programmes (vu dans leurs dossiers, 10.1 et 16.1).
#[tauri::command(async)]
fn lightroom_open() -> [bool; 2] {
    ["lightroom.exe", "Lightroom.exe"].map(running)
}

/// Le dossier d'une collection à montrer dans Lightroom, et combien de ses photos sont ailleurs. Lightroom n'ouvre qu'un dossier, sans
/// ses sous-dossiers : celui qui a le plus de RAW, ce qu'on y retouche ; sans RAW, celui qui a le plus de photos.
fn lightroom_folder(s: &scan::Shoot) -> Option<(&str, usize)> {
    let photos = if s.raws.is_empty() { &s.exports } else { &s.raws };
    let mut folders = BTreeMap::<&str, usize>::new();
    for p in photos {
        *folders.entry(p.src.rsplit_once('/').map_or("", |(dir, _)| dir)).or_default() += 1;
    }
    // à égalité, le premier par nom
    let (dir, n) = folders.into_iter().rev().max_by_key(|(_, n)| *n)?;
    Some((dir, photos.len() - n))
}

#[derive(Serialize)]
struct Sent {
    /// Lightroom Classic, et non Lightroom.
    classic: bool,
    /// Il tournait déjà : il garde alors les étoiles qu'il a déjà lues (essayé avec la 10.1). Lancé par ce clic, il lit les nouvelles.
    running: bool,
    /// Le nom du dossier ouvert, et le nombre de photos de la collection qui sont dans d'autres.
    folder: String,
    elsewhere: usize,
}

/// Ouvre le dossier d'une collection dans Lightroom : celui des deux qui tourne, sinon Lightroom, sinon Classic. Lightroom 10.1
/// montre le dossier dans son onglet « Local », même déjà ouvert, sans rien envoyer en ligne (essayé). Classic : pas essayé.
#[tauri::command(async)]
fn open_lightroom(rel: String) -> Result<Sent, String> {
    let root = root()?;
    let shoots = rescan().1;
    let s = shoots.iter().find(|s| s.rel == rel).ok_or("Cette collection n'existe plus : son dossier a été déplacé, renommé ou supprimé.")?;
    let (dir, elsewhere) = lightroom_folder(s).ok_or("Cette collection n'a pas de photo à ouvrir dans Lightroom.")?;
    let [cloud, classic] = lightroom::installed();
    let running = lightroom_open();
    let (exe, classic) = match (cloud, classic) {
        (_, Some(exe)) if running == [false, true] => (exe, true),
        (Some(exe), _) => (exe, false),
        (None, Some(exe)) => (exe, true),
        (None, None) => return Err("Lightroom n'est pas installé sur ce PC.".into()),
    };
    let path = if dir.is_empty() { root } else { root.join(dir) };
    let folder = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    std::process::Command::new(exe)
        .arg(path.display().to_string().replace('/', "\\"))
        .spawn()
        .map_err(|e| format!("Lightroom ne s'est pas ouvert. ({e})"))?;
    Ok(Sent { classic, running: running[classic as usize], folder, elsewhere })
}

/// Ouvre une collection dans LightCraft, avec ses étoiles : ses RAW, et ses photos qui n'en ont pas.
#[tauri::command(async)]
fn open_lightcraft(handle: tauri::AppHandle, rel: String) -> Result<lightcraft::Opened, String> {
    let root = root()?;
    let shoots = rescan().1;
    let s = shoots.iter().find(|s| s.rel == rel).ok_or("Cette collection n'existe plus : son dossier a été déplacé, renommé ou supprimé.")?;
    let photos = || s.raws.iter().chain(s.exports.iter().filter(|p| !p.files.contains_key("raw")));
    let folders = Folders::of(&root, photos());
    let sorted = |key: &str| app().state.lock().unwrap().photos.get(key).map_or(0, |p| p.stars);
    let shown: Vec<_> = photos()
        .filter(|p| !p.online) // l'ajouter ferait télécharger tout le fichier
        .map(|p| match p.files.get("raw") {
            Some(raw) => (root.join(raw), note(&root, &folders, raw).map(|n| n.stars)),
            None => (root.join(&p.src), Some(sorted(&p.key))),
        })
        .collect();
    if shown.is_empty() {
        return Err("Cette collection n'a pas de photo à ouvrir dans LightCraft.".into());
    }
    lightcraft::open(&app().data, handle.path().picture_dir().ok(), &root.join(&s.rel), &shown)
}

/// Un programme de ce nom, à la majuscule près, tourne en ce moment.
fn running(name: &str) -> bool {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    #[repr(C)]
    struct Entry {
        size: u32,
        usage: u32,
        id: u32,
        heap: usize,
        rest: [u32; 5],
        exe: [u16; 260],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, process: u32) -> *mut std::ffi::c_void;
        fn Process32FirstW(snapshot: *mut std::ffi::c_void, entry: *mut Entry) -> i32;
        fn Process32NextW(snapshot: *mut std::ffi::c_void, entry: *mut Entry) -> i32;
    }
    const TH32CS_SNAPPROCESS: u32 = 2;
    let mut e = Entry { size: std::mem::size_of::<Entry>() as u32, usage: 0, id: 0, heap: 0, rest: [0; 5], exe: [0; 260] };
    // SAFETY : la structure est PROCESSENTRY32W, sa taille est dite, et la liste reste ouverte pendant les appels
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list as isize == -1 {
            return false;
        }
        let _close = OwnedHandle::from_raw_handle(list);
        let mut more = Process32FirstW(list, &mut e);
        while more != 0 {
            if e.exe.iter().take_while(|c| **c != 0).copied().eq(name.encode_utf16()) {
                return true;
            }
            more = Process32NextW(list, &mut e);
        }
    }
    false
}

/// `null` ne touche à rien ; un texte vide revient à la valeur tirée du dossier (voir `ShootState::edit`).
#[tauri::command(async)]
fn set_shoot(
    rel: String,
    title: Option<String>,
    category: Option<String>,
    cover: Option<String>,
    pos: Option<(f32, f32)>,
) -> Result<(), String> {
    let shoots = app().shoots.lock().unwrap().clone();
    edit(|st| {
        let s = st.shoots.entry(rel.clone()).or_default();
        s.edit(title, category, cover, pos);
        // notées avec le titre : un dossier renommé juste après le retrouve
        if let Some(shoot) = shoots.iter().find(|s| s.rel == rel) {
            s.photos = store::sample(&shoot_ids(shoot));
        }
        if s.is_blank() {
            st.shoots.remove(&rel);
        }
    })
}

#[tauri::command(async)]
fn pick_folder(title: String) -> Option<String> {
    rfd::FileDialog::new().set_title(title).pick_folder().map(|p| p.display().to_string())
}

/// Change de dossier photo. Le tri de l'ancien est gardé à part et revient avec lui (voir `State::change_root`).
/// Rend le shooting quand il n'y en a qu'un : l'interface l'ouvre aussitôt.
#[tauri::command(async)]
fn set_root(dir: String) -> Result<Option<String>, String> {
    if !Path::new(&dir).is_dir() {
        return Err("Dossier introuvable".into());
    }
    if import::on_card(Path::new(&dir)) {
        return Err("C'est une carte mémoire : choisissez un dossier de votre PC. « Nouvelle collection » y copiera ensuite ces photos.".into());
    }
    let (Reading { shoots, .. }, unread) = read_photos(Path::new(&dir));
    let rels: Vec<&str> = shoots.iter().map(|s| s.rel.as_str()).collect();
    edit(|st| st.change_root(&dir, &keys_with_twins(&shoots), &rels))?;
    reattach(Path::new(&dir), &unread, &shoots); // `rescan` peut resservir cette lecture, qui ne prouverait plus rien
    RUN.fetch_add(1, Ordering::SeqCst);
    Ok(if let [only] = &shoots[..] { Some(only.rel.clone()) } else { None })
}

/// Où enregistrer une copie du tri, ou laquelle reprendre. `kind` et `name` : la sorte de fichier et son nom, dans la langue de l'interface.
#[tauri::command(async)]
fn pick_copy(save: bool, kind: String, name: String) -> Option<String> {
    let dialog = rfd::FileDialog::new().add_filter(kind, &["json"]);
    let name = format!("{name} {}.json", store::day(std::time::SystemTime::now()));
    let file = if save { dialog.set_file_name(name).save_file() } else { dialog.pick_file() };
    file.map(|p| p.display().to_string())
}

#[tauri::command(async)]
fn save_copy(file: String) -> Result<(), String> {
    let st = app().state.lock().unwrap().clone(); // une clé USB lente ne bloque pas le tri
    store::save_copy(&app().data, &st, Path::new(&file)).map_err(|e| format!("La copie n'a pas été enregistrée. Choisissez un autre dossier. ({e})"))
}

/// Photos qui portent une marque.
fn count_marks(st: &store::State) -> usize {
    st.photos.values().filter(|p| p.fav || p.flag != 0 || p.stars != 0).count()
}

fn read_copy(file: &str) -> Result<store::State, String> {
    store::read_copy(Path::new(file)).map_err(|_| "Ce fichier n'est pas une copie du tri de Passevue, ou il est abîmé. Rien n'a changé.".into())
}

/// Photos marquées dans la copie, et dans le tri actuel qu'elle remplacerait : de quoi choisir avant de reprendre.
#[tauri::command(async)]
fn check_copy(file: String) -> Result<(usize, usize), String> {
    Ok((count_marks(&read_copy(&file)?), count_marks(&app().state.lock().unwrap())))
}

/// Reprend une copie du tri (voir `store::restore`). Le dossier photo ouvert reste le même : une copie venue d'un autre PC, ou
/// d'avant un déménagement, y retrouve ses photos (voir `State::change_root`). Sans lui, c'est celui de la copie qui s'ouvre.
#[tauri::command(async)]
fn restore_copy(file: String) -> Result<(), String> {
    let copy = read_copy(&file)?;
    let chosen = app().state.lock().unwrap().root.clone();
    let here = reachable(chosen).map(|root| (read_photos(&root), root));
    let place = |s: &mut store::State| {
        if let Some(((read, _), root)) = &here {
            let rels: Vec<&str> = read.shoots.iter().map(|s| s.rel.as_str()).collect();
            s.change_root(&root.display().to_string(), &keys_with_twins(&read.shoots), &rels);
        }
    };
    store::restore(&app().data, &mut app().state.lock().unwrap(), copy, place)
        .map_err(|e| format!("La copie n'a pas été reprise. Le tri n'a pas changé. ({e})"))?;
    match &here {
        Some(((read, unread), root)) => reattach(root, unread, &read.shoots),
        None => drop(RUN.fetch_add(1, Ordering::SeqCst)), // un autre dossier s'ouvre : ses miniatures sont à préparer
    }
    Ok(())
}

/// Le dossier où Planche range le tri, ses copies et les miniatures.
#[tauri::command(async)]
fn open_data() -> Result<(), String> {
    explorer().arg(&app().data).spawn().map(drop).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn cache_size() -> u64 {
    thumbs::cache_size(&app().data.join("cache"))
}

/// Vide les miniatures. La préparation en cours s'arrête, sinon elle remplirait aussitôt : le reste se refait à l'affichage,
/// et le prochain lancement prépare tout à nouveau.
#[tauri::command(async)]
fn clear_cache() -> u64 {
    app().warmed.fetch_max(RUN.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
    thumbs::TOTAL.store(0, Ordering::SeqCst);
    thumbs::clear(&app().data.join("cache"));
    cache_size()
}

#[derive(Serialize, Default)]
struct Copied {
    copied: usize,
    skipped: usize,
    failed: usize,
    /// « nom du fichier : raison », pour chaque échec.
    failures: Vec<String>,
    /// `.xmp` mis à côté des RAW copiés ; et ceux qui étaient déjà là, différents, donc laissés.
    notes: usize,
    notes_kept: usize,
}

/// Avancement de la copie en cours (fichiers traités, fichiers à traiter), lu par l'interface pendant qu'elle attend.
static COPY_DONE: AtomicUsize = AtomicUsize::new(0);
static COPY_TOTAL: AtomicUsize = AtomicUsize::new(0);

#[tauri::command]
fn copy_progress() -> (usize, usize) {
    (COPY_DONE.load(Ordering::SeqCst), COPY_TOTAL.load(Ordering::SeqCst))
}

/// Une copie est en cours : fermer la fenêtre pose d'abord la question.
static COPYING: AtomicBool = AtomicBool::new(false);
/// Différent de zéro : la copie en cours doit s'arrêter (voir `store::copy_no_clobber`).
static STOP_COPY: AtomicI32 = AtomicI32::new(0);

#[link(name = "kernel32")]
extern "system" {
    /// Vaut pour le fil d'exécution qui l'appelle, jusqu'à l'appel suivant ; rend ce qu'il avait demandé avant.
    fn SetThreadExecutionState(flags: u32) -> u32;
}
const ES_CONTINUOUS: u32 = 0x8000_0000;
const ES_SYSTEM_REQUIRED: u32 = 1;

/// Tant qu'elle existe, une copie est en cours, et le PC ne se met pas en veille de lui-même ; elle se termine même si un RAW abîmé
/// fait paniquer le décodeur.
struct Copying;
impl Drop for Copying {
    fn drop(&mut self) {
        // SAFETY : un drapeau
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        COPYING.store(false, Ordering::SeqCst);
    }
}

fn start_copy() -> Result<Copying, String> {
    if COPYING.swap(true, Ordering::SeqCst) {
        return Err("Une copie est déjà en cours.".into());
    }
    STOP_COPY.store(0, Ordering::SeqCst);
    // SAFETY : un drapeau
    unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
    Ok(Copying)
}

/// Réponse « Arrêter et fermer » à la question posée quand on ferme pendant une copie.
#[tauri::command(async)]
fn stop_and_close(window: tauri::Window) -> Result<(), String> {
    STOP_COPY.store(1, Ordering::SeqCst);
    // dix secondes au plus : un lecteur réseau qui ne répond plus n'empêche pas de fermer
    for _ in 0..200 {
        if !COPYING.load(Ordering::SeqCst) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    window.close().map_err(|e| e.to_string())
}

/// Numéro de volume et de fichier d'un dossier : les mêmes quel que soit le chemin qui y mène (lettre, partage réseau).
fn identity(dir: &Path) -> Option<(u32, u64)> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    #[link(name = "kernel32")]
    extern "system" {
        fn GetFileInformationByHandle(file: *mut std::ffi::c_void, info: *mut [u32; 13]) -> i32;
    }
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000; // demandé par Windows pour ouvrir un dossier
    let f = std::fs::OpenOptions::new().access_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(dir).ok()?;
    let mut info = [0u32; 13]; // BY_HANDLE_FILE_INFORMATION : volume en 7, numéro de fichier en 11 et 12
    // SAFETY : fichier ouvert et tableau de la taille de la structure, vivants pendant l'appel
    let ok = unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut info) } != 0;
    ok.then_some((info[7], u64::from(info[11]) << 32 | u64::from(info[12])))
}

/// `dest` est sûrement en dehors du dossier photo : ni lui, ni dedans, par aucun chemin (casse, liens, `..`, lecteur réseau,
/// partage). Dans le doute, non.
/// shortcut: un partage ouvert directement sur un sous-dossier du dossier photo ne se reconnaît pas (ses parents n'y sont pas)
fn outside(dest: &Path, root: &Path) -> bool {
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let (dest, root) = (real(dest), real(root));
    let (Some(_), Some(id)) = (identity(&dest), identity(&root)) else { return false };
    // numéro 0 : ce disque ne numérote pas ses fichiers, il ne reste que le chemin
    !dest.starts_with(&root) && (id.1 == 0 || !dest.ancestors().any(|d| identity(d) == Some(id)))
}

/// Un RAW part avec son `.xmp` (voir `sidecar_of`). `camera` : copier à sa place le JPEG que le boîtier a rangé dedans (rendu du
/// boîtier, sans retouche), sous `nom.jpg`.
#[tauri::command(async)]
fn copy_files(rels: Vec<String>, dest: String, camera: Option<bool>, ids: Option<HashMap<String, String>>) -> Result<Copied, String> {
    let (root, dest) = (root()?, PathBuf::from(dest));
    if !dest.is_dir() {
        return Err("Le dossier choisi pour la copie est introuvable : choisissez-en un autre.".into());
    }
    // Planche ne modifie jamais le dossier photo, pas même par une copie : elle y deviendrait un export de plus
    if !outside(&dest, &root) {
        return Err("Ce dossier fait partie du dossier de photos : choisissez-en un en dehors.".into());
    }
    let _copying = start_copy()?;
    store::clean_partials(&dest);
    COPY_DONE.store(0, Ordering::SeqCst);
    COPY_TOTAL.store(rels.len(), Ordering::SeqCst);
    let mut out = Copied::default();
    let marks = app().state.lock().unwrap().photos.clone();
    // gardée par son export : c'est aussi ce RAW que l'on garde, s'il n'a pas de marque à lui
    let shoots = app().shoots.lock().unwrap().clone();
    let by_export: HashMap<&String, &store::PhotoState> =
        shoots.iter().flat_map(|s| &s.exports).filter_map(|p| Some((p.files.get("raw")?, marks.get(&p.key).filter(|m| m.flag == 1)?))).collect();
    for rel in rels {
        let is_raw = scan::kind(&rel).is_some_and(|(_, _, raw)| raw);
        let copied = if !thumbs::valid_rel(&rel) {
            Err(format!("chemin refusé : {rel}"))
        } else if ids.as_ref().and_then(|ids| ids.get(&rel)).is_some_and(|id| root.join(&rel).exists() && !scan::same_file(&root, &rel, id)) {
            // des RAW renumérotés pendant la sélection : ce nom est maintenant celui d'une autre photo
            Err("ce n'est plus la photo affichée, rouvrez la collection".into())
        } else if is_raw && camera.unwrap_or(false) {
            copy_camera_jpeg(&root.join(&rel), &dest)
        } else if is_raw {
            let raw = root.join(&rel);
            let kept = marks.get(&rel).filter(|m| m.flag != 0).or(by_export.get(&rel).copied());
            store::copy_raw(&raw, sidecar_of(&raw, kept).as_ref(), &dest, &STOP_COPY).map_err(|e| e.to_string()).map(|(new, noted)| {
                match noted {
                    Ok(written) => out.notes += usize::from(written),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => out.notes_kept += 1,
                    Err(e) => {
                        out.failed += 1;
                        out.failures.push(format!("notes de {} : {e}", rel.rsplit('/').next().unwrap_or(&rel)));
                    }
                }
                new
            })
        } else {
            store::copy_no_clobber(&root.join(&rel), &dest, &STOP_COPY).map_err(|e| e.to_string())
        };
        if STOP_COPY.load(Ordering::SeqCst) != 0 {
            break; // la fenêtre se ferme
        }
        match copied {
            Ok(true) => out.copied += 1,
            Ok(false) => out.skipped += 1,
            Err(e) => {
                out.failed += 1;
                out.failures.push(format!("{} : {e}", rel.rsplit('/').next().unwrap_or(&rel)));
            }
        }
        COPY_DONE.fetch_add(1, Ordering::SeqCst);
    }
    Ok(out)
}

/// Le `.xmp` qui accompagne la copie d'un RAW : le sien tel quel, sinon les marques de Planche en étoiles (1 : gardée, 5 : gardée
/// et favori). Rien pour une photo rejetée ou à trier. Des étoiles données puis enlevées laissent un `.xmp` de Planche, sans étoile
/// ni rien d'autre : il compte pour absent.
fn sidecar_of(raw: &Path, marks: Option<&store::PhotoState>) -> Option<store::Sidecar> {
    let own = raw.with_extension("xmp");
    let ext = raw.extension()?.to_str()?;
    let empty = |own: &Path| {
        let blank = lightroom::sidecar(0, ext);
        own.metadata().is_ok_and(|md| md.len() == blank.len() as u64) && std::fs::read(own).is_ok_and(|xml| xml == blank.as_bytes())
    };
    if own.is_file() && !empty(&own) {
        return Some(store::Sidecar::File(own));
    }
    let stars = marks.filter(|m| m.flag == 1).map(|m| if m.fav { 5 } else { 1 })?;
    Some(store::Sidecar::New(lightroom::sidecar(stars, ext)))
}

fn copy_camera_jpeg(raw: &Path, dest: &Path) -> Result<bool, String> {
    let jpeg = thumbs::camera_jpeg(raw).ok_or("aucun JPEG de l'appareil dans ce RAW")?;
    let stem = raw.file_stem().and_then(|s| s.to_str()).ok_or("nom de fichier invalide")?;
    let modified = std::fs::metadata(raw).and_then(|m| m.modified()).ok();
    store::write_jpeg_no_clobber(&jpeg, stem, dest, modified).map_err(|e| e.to_string())
}

/// L'explorateur de Windows par son chemin complet : par son seul nom, un `explorer.exe` posé à côté de Planche passerait avant.
fn explorer() -> std::process::Command {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    std::process::Command::new(PathBuf::from(windows).join("explorer.exe"))
}

/// Montre le fichier d'origine, sélectionné, dans l'explorateur Windows. Chemin vide : le dossier photo lui-même.
#[tauri::command(async)]
fn reveal(rel: String) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    if !rel.is_empty() && !thumbs::valid_rel(&rel) {
        return Err("chemin refusé".into());
    }
    let path = if rel.is_empty() { root()? } else { root()?.join(&rel) }.display().to_string().replace('/', "\\");
    // raw_arg : l'explorateur veut exactement /select,"chemin", guillemets compris
    explorer()
        .raw_arg(format!("/select,\"{path}\""))
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}

/// Ouvre une vidéo d'un shooting avec le programme que Windows lui associe (le lecteur vidéo).
#[tauri::command]
fn open_video(rel: String) -> Result<(), String> {
    let path = root()?.join(&rel);
    if !thumbs::valid_rel(&rel) || !scan::is_video(&rel) || !path.is_file() {
        return Err("Cette vidéo a été déplacée ou supprimée.".into());
    }
    play(&path)
}

#[cfg(windows)]
fn play(path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let path = path.display().to_string().replace('/', "\\");
    // entre guillemets : une virgule ou un espace dans le chemin ne coupent pas l'argument de l'explorateur
    explorer().raw_arg(format!("\"{path}\"")).spawn().map(drop).map_err(|e| e.to_string())
}

#[cfg(not(windows))]
fn play(path: &Path) -> Result<(), String> {
    std::process::Command::new("xdg-open").arg(path).spawn().map(drop).map_err(|e| e.to_string())
}

/// Chemins Windows des fichiers à mettre dans le presse-papiers : chemins refusés et fichiers introuvables sautés.
fn clip_paths(root: &Path, rels: &[String]) -> Vec<String> {
    rels.iter()
        .filter(|r| thumbs::valid_rel(r))
        .map(|r| root.join(r))
        .filter(|p| p.is_file())
        .map(|p| p.display().to_string().replace('/', "\\"))
        .collect()
}

#[cfg(windows)]
fn files_to_clipboard(paths: &[String]) -> Result<(), String> {
    use clipboard_win::{options::DoClear, raw, Clipboard};
    let _open = Clipboard::new_attempts(10).map_err(|e| format!("Le presse-papiers est utilisé par un autre programme. Réessayez dans un instant. ({e})"))?;
    // DoClear : sinon un texte copié avant resterait à côté, et certaines applications colleraient le texte
    raw::set_file_list_with(paths, DoClear).map_err(|e| e.to_string())
}

#[cfg(not(windows))]
fn files_to_clipboard(_: &[String]) -> Result<(), String> {
    Err("copier des fichiers dans le presse-papiers : Windows seulement".into())
}

/// Ctrl+C : les fichiers dans le presse-papiers, comme le fait l'explorateur ; Ctrl+V les colle dans un dossier,
/// un mail, une conversation. Renvoie le nombre de fichiers copiés.
#[tauri::command(async)]
fn clip_files(rels: Vec<String>) -> Result<usize, String> {
    let paths = clip_paths(&root()?, &rels);
    if paths.is_empty() {
        return Err("Fichier introuvable, rien n'a été copié. Vérifiez que le disque est branché.".into());
    }
    files_to_clipboard(&paths)?;
    Ok(paths.len())
}

/// Réglages de prise de vue d'un fichier, lus à la demande pour la seule photo affichée (touche I).
#[tauri::command(async)]
fn get_info(rel: String) -> Option<raw::Exif> {
    thumbs::valid_rel(&rel).then_some(())?;
    raw::read_exif(&root().ok()?.join(&rel))
}

/// Miniatures préparées, à préparer, et ce qui empêche de les enregistrer.
#[tauri::command]
fn progress() -> (usize, usize, Option<String>) {
    let trouble = thumbs::not_kept().map(|why| not_kept_text(why, &app().data.join("cache")));
    (thumbs::DONE.load(Ordering::SeqCst), thumbs::TOTAL.load(Ordering::SeqCst), trouble)
}

fn not_kept_text(why: std::io::ErrorKind, cache: &Path) -> String {
    let problem = if why == std::io::ErrorKind::StorageFull {
        let disk = cache.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
        format!("Le disque {disk} est plein : les miniatures ne s'enregistrent plus")
    } else {
        format!("Les miniatures ne s'enregistrent pas dans {}", cache.display())
    };
    format!("{problem}. Vos photos et votre tri ne risquent rien, mais l'affichage est plus lent.")
}

/// Première version de WebView2 qui affiche Planche en entier (`anchor()`, ui/overlay.css).
/// La même que `minimumWebview2Version` dans tauri.conf.json, que l'installateur demande.
const WEBVIEW2_MIN: u32 = 125;

#[derive(Debug, PartialEq)]
enum WebView2 {
    Missing,
    Old,
    Ready,
}

fn webview2(version: Option<&str>) -> WebView2 {
    match version.and_then(|v| v.split('.').next()?.parse::<u32>().ok()) {
        None => WebView2::Missing,
        Some(major) if major < WEBVIEW2_MIN => WebView2::Old,
        Some(_) => WebView2::Ready,
    }
}

/// Le composant de Windows qui affiche l'interface manque ou date trop : le dire, avec la page de Microsoft,
/// au lieu de la boîte en anglais de Tauri. Rend faux quand Planche ne doit pas s'ouvrir.
fn webview2_usable() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    let found = webview2(tauri::webview_version().ok().as_deref());
    // la page n'existe pas encore : la langue de Windows, français ou non
    let french = unsafe { GetUserDefaultUILanguage() } & 0x3ff == 0x0c;
    let text = match found {
        WebView2::Ready => return true,
        WebView2::Missing if !french => "Passevue can’t open: Microsoft’s WebView2 component is missing on this PC. It is free.\n\n\
            Open the Microsoft page to install it?",
        WebView2::Old if !french => "Microsoft’s WebView2 component is too old on this PC: Passevue will not display properly.\n\n\
            Open the Microsoft page to update it? (“No” opens Passevue anyway.)",
        WebView2::Missing => "Passevue ne peut pas s'ouvrir : le composant WebView2 de Microsoft manque sur ce PC. Il est gratuit.\n\n\
            Ouvrir la page de Microsoft pour l'installer ?",
        WebView2::Old => "Le composant WebView2 de Microsoft est trop ancien sur ce PC : Passevue s'affichera mal.\n\n\
            Ouvrir la page de Microsoft pour le mettre à jour ? (« Non » ouvre Passevue quand même.)",
    };
    let open_page = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Warning)
        .set_title("Passevue")
        .set_description(text)
        .set_buttons(rfd::MessageButtons::YesNo)
        .show()
        == rfd::MessageDialogResult::Yes;
    if open_page {
        let language = if french { "fr-fr" } else { "en-us" };
        let _ = explorer().arg(format!("https://developer.microsoft.com/{language}/microsoft-edge/webview2/consumer/")).spawn();
    }
    found == WebView2::Old && !open_page
}

fn main() {
    if !webview2_usable() {
        return;
    }
    let context = tauri::generate_context!();
    // GALERIE_DATA : pour essayer l'application sans toucher aux vraies données
    let data = std::env::var_os("GALERIE_DATA").map(PathBuf::from).unwrap_or_else(|| {
        // l'identifiant de tauri.conf.json : une variante d'essai de l'installateur, qui en porte un autre, a ses propres données
        PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(&context.config().identifier)
    });
    // les préférences d'affichage (thème, langue, filtres) sont dans le profil de WebView2 : il suit les données d'essai
    if std::env::var_os("GALERIE_DATA").is_some() && std::env::var_os("WEBVIEW2_USER_DATA_FOLDER").is_none() {
        std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", data.join("webview"));
    }
    let (state, restored) = store::load(&data);
    let _ = APP.set(App {
        data,
        state: Mutex::new(state),
        shoots: Mutex::default(),
        warmed: AtomicUsize::new(0),
        restored: Mutex::new(restored),
    });

    // Fenêtre : elle revient sur l'écran, à la taille et agrandie ou non comme on l'a laissée (fichier rangé avec l'état,
    // donc sous GALERIE_DATA aussi). Elle reste cachée jusqu'à ce que la page demande à paraître (show_window).
    let window_state = app().data.join("window-state.json");
    let first_launch = !window_state.exists();
    tauri::Builder::default()
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_filename(window_state.to_string_lossy())
                // le plugin ne montre pas la fenêtre lui-même : c'est show_window qui le fait
                // ni le plein écran du diaporama : Planche ne se rouvre jamais en plein écran
                .with_state_flags(StateFlags::all() & !StateFlags::VISIBLE & !StateFlags::FULLSCREEN)
                .build(),
        )
        .setup(move |app| {
            if let Some(window) = app.get_webview_window("main") {
                if first_launch {
                    let _ = window.maximize(); // premier lancement : agrandie, comme avant
                }
                // taille retenue d'un grand écran débranché depuis : le bas de la page, et ses boutons, seraient hors de l'écran
                if let (Ok(page), Ok(Some(screen))) = (window.inner_size(), window.current_monitor()) {
                    let room = screen.work_area().size;
                    if page.width > room.width || page.height > room.height {
                        let _ = window.maximize();
                    }
                }
                // filet de sécurité : une page qui ne finit jamais de charger ne laisse pas une fenêtre invisible
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(4));
                    let _ = window.show();
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if COPYING.load(Ordering::SeqCst) && STOP_COPY.load(Ordering::SeqCst) == 0 {
                    api.prevent_close();
                    let _ = window.unminimize(); // fermée depuis la barre des tâches : la question doit se voir
                    let _ = window.set_focus();
                    if let Some(page) = window.app_handle().get_webview_window(window.label()) {
                        let _ = page.eval("askClose()");
                    }
                }
            }
        })
        // http://img.localhost/<t|v|o>/<chemin relatif>, et /c/… pour une carte (voir import::thumb) : toutes les images de l'interface passent par ici
        .register_asynchronous_uri_scheme_protocol("img", |_ctx, request, responder| {
            let path = request.uri().path().to_string();
            tauri::async_runtime::spawn_blocking(move || {
                // un décodeur qui panique sur un fichier abîmé donne une image manquante, pas une requête sans réponse
                let found = std::panic::catch_unwind(|| {
                    if let Some(on_card) = path.strip_prefix("/c/") {
                        return import::thumb(on_card);
                    }
                    let (kind, rel) = thumbs::rel_from_url(&path)?;
                    thumbs::respond(&root().ok()?, &app().data.join("cache"), kind, &rel)
                });
                let response = match found.ok().flatten() {
                    Some((mime, body)) => Response::builder().header("Content-Type", mime).body(body),
                    None => Response::builder().status(404).body(Vec::new()),
                };
                responder.respond(response.expect("réponse valide"));
            });
        })
        .invoke_handler(tauri::generate_handler![
            get_home,
            get_shoot,
            get_favorites,
            mark_photos,
            get_notes,
            lightroom_open,
            open_lightroom,
            open_lightcraft,
            set_shoot,
            pick_folder,
            set_root,
            pick_copy,
            save_copy,
            check_copy,
            restore_copy,
            open_data,
            cache_size,
            clear_cache,
            copy_files,
            copy_progress,
            stop_and_close,
            reveal,
            get_info,
            clip_files,
            fullscreen,
            show_window,
            open_video,
            progress,
            import::import_cards,
            import::import_open,
            import::import_check,
            import::import_run,
            import::import_cut,
            import::import_forget,
            import::import_progress,
            import::import_stop
        ])
        .run(context)
        .expect("erreur au lancement");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str, date: Option<&str>, raw: Option<&str>) -> P {
        let files = raw.map(|r| ("raw".to_string(), format!("s/{r}.ARW"))).into_iter().collect();
        let photo = Photo { key: name.into(), name: name.into(), src: format!("s/{name}.ARW"), full: String::new(), files, version: 0, id: String::new(), twin: None, online: false };
        P { photo, w: 3, h: 2, fav: false, flag: 0, shoot: String::new(), shoot_rel: String::new(), date: date.map(String::from), stars: 0, developed: false, real: None }
    }

    fn names(v: &[P]) -> Vec<&str> {
        v.iter().map(|p| p.photo.name.as_str()).collect()
    }

    #[test]
    fn lightroom_gets_the_folder_of_most_raws() {
        let at = |srcs: &[&str]| srcs.iter().map(|src| Photo { src: src.to_string(), ..p("x", None, None).photo }).collect::<Vec<_>>();
        let shoot = |raws: &[&str], exports: &[&str]| scan::Shoot {
            rel: "mariage".into(),
            title: String::new(),
            category: String::new(),
            date: None,
            mtime: 0,
            newest: 0,
            exports: at(exports),
            raws: at(raws),
            videos: vec![],
            unread: BTreeMap::new(),
        };
        let both = shoot(&["mariage/carte 2/1.ARW", "mariage/carte 2/2.ARW", "mariage/carte 1/3.ARW"], &["mariage/export/1.jpg"; 4]);
        assert_eq!(lightroom_folder(&both), Some(("mariage/carte 2", 1)), "les RAW, pas les exports");
        assert_eq!(lightroom_folder(&shoot(&["b/1.ARW", "a/2.ARW"], &[])), Some(("a", 1)), "à égalité, le premier");
        assert_eq!(lightroom_folder(&shoot(&[], &["mariage/export/1.jpg"])), Some(("mariage/export", 0)));
        assert_eq!(lightroom_folder(&shoot(&["1.ARW"], &[])), Some(("", 0)), "le dossier choisi lui-même");
        assert_eq!(lightroom_folder(&shoot(&[], &[])), None);
    }

    #[test]
    fn clipboard_gets_existing_files_only_with_windows_separators() {
        let root = std::env::temp_dir().join(format!("planche-clip-{}", std::process::id()));
        std::fs::create_dir_all(root.join("défilé/export")).unwrap();
        std::fs::write(root.join("défilé/export/Élodie l'été.jpg"), b"x").unwrap();
        let rels = ["défilé/export/Élodie l'été.jpg", "défilé/absente.jpg", "../dehors.jpg", "défilé/export"].map(String::from);
        let got = clip_paths(&root, &rels);
        assert_eq!(got, [format!("{}\\défilé\\export\\Élodie l'été.jpg", root.display()).replace('/', "\\")]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn missing_or_old_webview2_is_recognized() {
        for (version, expected) in [
            (None, WebView2::Missing),
            (Some(""), WebView2::Missing),
            (Some("109.0.1518.140"), WebView2::Old),
            (Some("125.0.2535.51"), WebView2::Ready),
            (Some("143.0.3650.96 beta"), WebView2::Ready),
        ] {
            assert_eq!(webview2(version), expected, "{version:?}");
        }
    }

    /// Le dossier des données vient de l'identifiant : en changer perdrait de vue le tri de tout le monde.
    #[test]
    fn installer_settings_match_the_app() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"], "fr.planche.galerie");
        assert_eq!(conf["version"], env!("CARGO_PKG_VERSION"), "le numéro de l'installateur et celui de l'accueil");
        assert_eq!(conf["bundle"]["windows"]["minimumWebview2Version"], format!("{WEBVIEW2_MIN}.0.0.0"));
        assert_eq!(conf["bundle"]["windows"]["nsis"]["installMode"], "currentUser");
    }

    #[test]
    fn raws_follow_capture_time_when_the_counter_restarts() {
        // séance à cheval sur 9999 → 0001 : rangée par nom, sa fin passerait avant son début
        let mut v = vec![
            p("A7V00001", Some("2026:11:20 11:30:00"), None),
            p("A7V00002", Some("2026:11:20 11:31:00"), None),
            p("A7V09998", Some("2026:11:20 11:10:00"), None),
            p("A7V09999", Some("2026:11:20 11:11:00"), None),
        ];
        capture_order(&mut v);
        assert_eq!(names(&v), ["A7V09998", "A7V09999", "A7V00001", "A7V00002"]);
    }

    #[test]
    fn a_burst_across_the_restart_stays_in_order() {
        let t = Some("2026:11:20 11:10:00"); // quatre vues dans la même seconde
        let mut v = vec![p("A7V00001", t, None), p("A7V00002", t, None), p("A7V09998", t, None), p("A7V09999", t, None)];
        capture_order(&mut v);
        assert_eq!(names(&v), ["A7V09998", "A7V09999", "A7V00001", "A7V00002"]);
    }

    #[test]
    fn same_second_keeps_name_order_and_unreadable_raws_go_last() {
        let t = Some("2026:11:20 11:10:00");
        let mut v = vec![
            p("A7V00001", None, None),
            p("A7V00012", t, None),
            p("A7V00011", t, None),
            p("A7V00020", Some("2026:11:20 11:09:59"), None),
        ];
        capture_order(&mut v);
        assert_eq!(names(&v), ["A7V00020", "A7V00011", "A7V00012", "A7V00001"]);
    }

    #[test]
    fn exports_follow_their_raws() {
        let mut raws = vec![p("A7V00001", Some("2026:11:20 11:30:00"), None), p("A7V09999", Some("2026:11:20 11:10:00"), None)];
        capture_order(&mut raws);
        let mut exports = vec![
            p("A7V00001", None, Some("A7V00001")),
            p("A7V00001-2", None, Some("A7V00001")),
            p("A7V09999", None, Some("A7V09999")),
            p("sans-raw", None, None),
        ];
        follow_raws(&mut exports, &raws);
        assert_eq!(names(&exports), ["A7V09999", "A7V00001", "A7V00001-2", "sans-raw"]);
        // sans aucun RAW : l'heure lue dans les photos elles-mêmes
        let mut alone = vec![p("a", None, None), p("b", Some("2026:11:20 11:30:00"), None), p("c", Some("2026:11:20 11:10:00"), None)];
        follow_raws(&mut alone, &[]);
        assert_eq!(names(&alone), ["c", "b", "a"]);
    }

    /// Faux RAW : en-tête TIFF, un IFD (orientation, date, JPEG), la date, puis un petit JPEG.
    pub fn fake_arw(date: &str, orientation: u32) -> Vec<u8> {
        let mut jpeg = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(16, 8).write_to(&mut jpeg, image::ImageFormat::Jpeg).unwrap();
        let jpeg = jpeg.into_inner();
        let mut t = b"II*\0\x08\0\0\0\x04\0".to_vec();
        for (tag, typ, count, val) in [(0x0112u16, 3u16, 1u32, orientation), (0x0132, 2, 20, 62), (0x0201, 4, 1, 82), (0x0202, 4, 1, jpeg.len() as u32)] {
            t.extend(tag.to_le_bytes());
            t.extend(typ.to_le_bytes());
            t.extend(count.to_le_bytes());
            t.extend(val.to_le_bytes());
        }
        t.extend([0u8; 4]);
        t.extend(date.as_bytes());
        t.push(0);
        assert_eq!(t.len(), 82);
        t.extend(jpeg);
        t
    }

    /// La même marque sur plusieurs photos ; rend les clés refusées.
    fn set_photos(keys: Vec<String>, fav: Option<bool>, flag: Option<u8>) -> Result<Vec<String>, String> {
        let done = mark_photos(keys.iter().map(|k| Mark { key: k.clone(), id: None, fav, flag, stars: None, left: None }).collect())?;
        Ok(keys.into_iter().zip(done).filter(|(_, d)| d.is_none()).map(|(k, _)| k).collect())
    }

    fn set_photo(key: String, fav: Option<bool>, flag: Option<u8>) -> Result<Vec<String>, String> {
        set_photos(vec![key], fav, flag)
    }

    /// Les commandes elles-mêmes, avec leur état global : c'est le branchement qui protège favoris et tri.
    #[test]
    fn commands_follow_capture_order_and_keep_another_windows_work() {
        let d = std::env::temp_dir().join(format!("planche-commands-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (root, data) = (d.join("root"), d.join("data"));
        std::fs::create_dir_all(root.join("s")).unwrap();
        std::fs::write(root.join("s/A7V09999.ARW"), fake_arw("2026:11:20 11:10:00", 1)).unwrap();
        std::fs::write(root.join("s/A7V00001.ARW"), fake_arw("2026:11:20 11:30:00", 1)).unwrap();
        // noté et développé dans Lightroom ; un export de ce RAW, un autre sans rapport
        std::fs::write(root.join("s/A7V09999.xmp"), br#"<x:xmpmeta><rdf:Description xmp:Rating="3" crs:HasSettings="True"/></x:xmpmeta>"#).unwrap();
        std::fs::write(root.join("s/A7V09999-2.jpg"), jpeg(16, 8)).unwrap();
        std::fs::write(root.join("s/sans-raw.jpg"), jpeg(16, 8)).unwrap();
        let state = store::State { root: Some(root.display().to_string()), ..Default::default() };
        // déjà faites : pas de préparation de miniatures pendant le test
        let app = App { data: data.clone(), state: Mutex::new(state), shoots: Mutex::default(), warmed: AtomicUsize::new(usize::MAX), restored: Mutex::new(Some("reprise")) };
        assert!(APP.set(app).is_ok(), "un seul test a le droit d'installer l'état global");

        assert_eq!(get_home().notice.is_some(), true, "la reprise sur la copie de secours est annoncée");
        assert_eq!(get_home().notice, None, "une seule fois");

        let raws = |s: ShootOut| s.raws.into_iter().map(|p| (p.photo.name, p.flag)).collect::<Vec<_>>();
        assert_eq!(raws(get_shoot("s".into()).unwrap()), [("A7V09999".to_string(), 0), ("A7V00001".to_string(), 0)]);
        // notes Lightroom : sur le RAW, et sur l'export qui en vient
        let lightroom = |v: &[P]| v.iter().map(|p| (p.photo.name.clone(), p.stars, p.developed)).collect::<Vec<_>>();
        let opened = get_shoot("s".into()).unwrap();
        assert_eq!(lightroom(&opened.raws), [("A7V09999".to_string(), 3, true), ("A7V00001".to_string(), 0, false)]);
        assert_eq!(lightroom(&opened.exports), [("A7V09999-2".to_string(), 3, true), ("sans-raw".to_string(), 0, false)]);
        // l'heure de prise de vue part vers l'interface, qui en tire les rafales
        let sent = serde_json::to_value(&opened.raws[0]).unwrap();
        assert_eq!(sent["date"], "2026:11:20 11:10:00");
        // un export sans heure prend celle de son RAW ; sans RAW non plus, il n'en a pas
        assert_eq!(opened.exports.iter().map(|p| p.date.as_deref()).collect::<Vec<_>>(), [Some("2026:11:20 11:10:00"), None]);

        // proportions de la couverture : données à l'ouverture du shooting (ses photos sont lues de toute façon),
        // pas à l'accueil, qui relirait la couverture de chaque shooting à chaque navigation
        assert_eq!(get_shoot("s".into()).unwrap().card.cover_ratio, Some(2.0));
        assert_eq!(get_home().shoots[0].cover_ratio, None);

        let (k1, k2) = ("s/A7V09999.ARW".to_string(), "s/A7V00001.ARW".to_string());
        let other_window = |key: &str, flag: u8| {
            // une autre fenêtre de Planche écrit directement sur le disque
            let mut disk = store::read(&data).unwrap().unwrap();
            disk.photos.entry(key.to_string()).or_default().flag = flag;
            store::save(&data, &disk).unwrap();
        };
        let marks = |disk: &store::State, key: &str| (disk.photos[key].fav, disk.photos[key].flag);
        set_photo(k1.clone(), Some(true), None).unwrap();
        other_window(&k1, 1);
        // cette fenêtre voit le tri de l'autre dès la navigation suivante
        assert_eq!(raws(get_shoot("s".into()).unwrap())[0], ("A7V09999".to_string(), 1));
        other_window(&k2, 2);
        // sans avoir rien relu, elle retire son favori : le tri posé par l'autre fenêtre reste, sur les deux photos
        set_photo(k1.clone(), Some(false), None).unwrap();
        let disk = store::read(&data).unwrap().unwrap();
        assert_eq!(marks(&disk, &k1), (false, 1));
        assert_eq!(marks(&disk, &k2), (false, 2));

        // une sélection marquée d'un coup : seul le champ demandé change, sur chaque photo
        set_photos(vec![k1.clone(), k2.clone()], Some(true), None).unwrap();
        let disk = store::read(&data).unwrap().unwrap();
        assert_eq!(marks(&disk, &k1), (true, 1));
        assert_eq!(marks(&disk, &k2), (true, 2));
        set_photos(vec![k1.clone(), k2.clone()], Some(false), Some(0)).unwrap();
        assert!(store::read(&data).unwrap().unwrap().photos.is_empty(), "une photo revenue à zéro n'est plus écrite");

        // un geste pose des marques différentes et rend l'état d'avant, lu sur le disque ; l'annuler ne rend que le champ changé,
        // et seulement là où personne n'a retrié depuis
        other_window(&k2, 2);
        let mark = |key: &String, flag: u8, left: Option<Marks>| Mark { key: key.clone(), id: None, fav: None, flag: Some(flag), stars: None, left };
        let done = mark_photos(vec![mark(&k1, 1, None), mark(&k2, 1, None), mark(&"s/absente.ARW".into(), 1, None)]).unwrap();
        let [zero, kept, rejected] = [0, 1, 2].map(|flag| Marks { fav: false, flag, stars: None });
        assert_eq!(done, [Some(Marked { was: zero, now: kept, trouble: None }), Some(Marked { was: rejected, now: kept, trouble: None }), None]);
        set_photo(k1.clone(), Some(true), None).unwrap();
        other_window(&k2, 0);
        let done = mark_photos(vec![mark(&k1, 0, Some(kept)), mark(&k2, 2, Some(kept))]).unwrap();
        assert_eq!(done[1], Some(Marked { was: zero, now: zero, trouble: None }), "retriée depuis dans l'autre fenêtre : laissée");
        let disk = store::read(&data).unwrap().unwrap();
        assert_eq!((marks(&disk, &k1), disk.photos.contains_key(&k2)), ((true, 0), false));
        // une autre photo porte maintenant ce nom (série renumérotée) : la marque n'est pas pour elle
        let on = |id: &str| mark_photos(vec![Mark { id: Some(id.into()), ..mark(&k2, 1, None) }]).unwrap()[0].is_some();
        assert!(!on("a7v00001.arw|7|7"));
        assert!(on(&opened.raws[1].photo.id));
        set_photo(k2.clone(), None, Some(0)).unwrap();
        set_photo(k1.clone(), Some(false), None).unwrap();

        // étoiles : dans le .xmp du RAW, le même pour son export ; dans state.json pour une photo sans RAW
        let rate = |keys: &[&str], n: i8, left: Option<i8>| {
            let one = |k: &&str| Mark { fav: None, flag: None, stars: Some(n), left: left.map(|n| Marks { stars: Some(n), ..zero }), ..mark(&k.to_string(), 0, None) };
            let done = mark_photos(keys.iter().map(one).collect()).unwrap();
            done.into_iter().map(|d| d.map(|d| (d.was.stars.unwrap_or(9), d.now.stars.unwrap_or(9)))).collect::<Vec<_>>()
        };
        let xmp = |name: &str| std::fs::read_to_string(root.join("s").join(name)).unwrap();
        let (export, alone) = (opened.exports[0].photo.key.as_str(), opened.exports[1].photo.key.as_str());
        let before = xmp("A7V09999.xmp");
        let left_behind = root.join("s/planche-1-ThreadId(9).copie-en-cours");
        std::fs::write(&left_behind, "arrêtée en pleine écriture").unwrap();
        assert_eq!(rate(&[&k1, export, &k2, alone, "s/absente.ARW"], 5, None), [Some((3, 5)), Some((3, 5)), Some((0, 5)), Some((0, 5)), None]);
        assert!(!left_behind.exists());
        assert_eq!(xmp("A7V09999.xmp"), before.replace("Rating=\"3\"", "Rating=\"5\""), "les réglages n'ont pas bougé");
        assert!(xmp("A7V00001.xmp").contains("xmp:Rating=\"5\""));
        let shown = get_shoot("s".into()).unwrap();
        assert_eq!(shown.raws.iter().chain(&shown.exports).map(|p| p.stars).collect::<Vec<_>>(), [5; 4]);
        let disk = store::read(&data).unwrap().unwrap();
        assert_eq!(disk.photos.iter().map(|(k, p)| (k.as_str(), p.stars)).collect::<Vec<_>>(), [(alone, 5)], "rien d'autre dans le tri");
        // changées depuis dans Lightroom : annuler les laisse, et la page les voit
        std::fs::write(root.join("s/A7V09999.xmp"), before.replace("Rating=\"3\"", "Rating=\"1\"")).unwrap();
        assert_eq!(rate(&[&k1, alone], 3, Some(5)), [Some((1, 1)), Some((5, 3))]);
        let notes = get_notes(vec![k1.clone(), "s/absente.ARW".into(), "../s/A7V09999.ARW".into()]).unwrap();
        assert_eq!(notes, [Some(lightroom::Note { stars: 1, developed: true }), None, None]);
        // un .xmp protégé : dit pourquoi, et l'autre photo est notée
        let protect = |on| {
            let file = root.join("s/A7V09999.xmp");
            let mut rights = std::fs::metadata(&file).unwrap().permissions();
            rights.set_readonly(on);
            std::fs::set_permissions(&file, rights).unwrap();
        };
        protect(true);
        let done = mark_photos(vec![Mark { flag: None, stars: Some(2), ..mark(&k1, 0, None) }]).unwrap();
        assert!(done[0].as_ref().unwrap().trouble.as_ref().is_some_and(|why| why.contains("protégé en écriture")), "{done:?}");
        protect(false);
        // le tri ne s'enregistre pas (disque plein) : les étoiles déjà dans le .xmp sont dites, celles d'une photo sans RAW refusées
        std::fs::create_dir(data.join("state.json.tmp")).unwrap();
        let star = |key: &str, n: i8| Mark { key: key.into(), flag: None, stars: Some(n), ..mark(&k1, 0, None) };
        let done = mark_photos(vec![star(&k1, 4), star(alone, 4)]).unwrap();
        let told = |i: usize| done[i].as_ref().map(|d| (d.was.stars, d.now.stars, d.trouble.is_some()));
        assert_eq!([told(0), told(1)], [Some((Some(1), Some(4), false)), Some((Some(3), Some(3), true))]);
        assert!(mark_photos(vec![star(alone, 4)]).is_err());
        std::fs::remove_dir(data.join("state.json.tmp")).unwrap();
        // une autre fenêtre a changé de dossier photo : la photo est refusée, son .xmp n'est donc pas touché
        let ours = store::read(&data).unwrap().unwrap();
        store::save(&data, &store::State { root: Some("ailleurs".into()), ..ours.clone() }).unwrap();
        assert_eq!(mark_photos(vec![star(&k1, 2)]).unwrap(), [None]);
        assert!(xmp("A7V09999.xmp").contains("Rating=\"4\""));
        store::save(&data, &ours).unwrap();
        // comme avant ces essais
        std::fs::write(root.join("s/A7V09999.xmp"), before).unwrap();
        std::fs::remove_file(root.join("s/A7V00001.xmp")).unwrap();
        rate(&[alone], 0, None);
        assert!(store::read(&data).unwrap().unwrap().photos.is_empty());

        // JPEG du boîtier : sorti du RAW sous nom.jpg, daté comme lui ; un JPEG part tel quel
        let out = d.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let r = copy_files(vec![k1.clone(), "s/sans-raw.jpg".into(), "s/absente.jpg".into()], out.display().to_string(), Some(true), None).unwrap();
        assert_eq!((r.copied, r.failed, r.notes), (2, 1, 0));
        assert!(r.failures[0].starts_with("absente.jpg : "), "l'échec dit quel fichier : {:?}", r.failures);
        assert_eq!(copy_progress(), (3, 3));
        // pendant une copie, le PC ne se met pas en veille ; après, il peut (Windows rend l'état demandé avant cet appel)
        let awake = |flags: u32| unsafe { SetThreadExecutionState(flags) } & 1 == 1;
        awake(ES_CONTINUOUS);
        {
            let _copying = start_copy().unwrap();
            assert!(awake(ES_CONTINUOUS | ES_SYSTEM_REQUIRED), "une copie en cours retient la veille");
        }
        assert!(!awake(ES_CONTINUOUS));
        // jamais dans le dossier photo, ni dans un de ses sous-dossiers, même écrit autrement
        let into = |p: PathBuf| copy_files(vec![k1.clone()], p.display().to_string(), None, None);
        assert!(into(root.clone()).is_err());
        assert!(into(root.join("s").join("..").join("s")).is_err());
        assert!(!root.join("s/A7V09999 (2).ARW").exists());
        let jpeg = std::fs::read(out.join("A7V09999.jpg")).unwrap();
        assert_eq!(&jpeg[..2], [0xFF, 0xD8]);
        assert_eq!(image::load_from_memory(&jpeg).unwrap().width(), 16);
        let dated = |p: &Path| std::fs::metadata(p).unwrap().modified().unwrap();
        assert_eq!(dated(&out.join("A7V09999.jpg")), dated(&root.join(&k1)));

        // les RAW partent avec leurs notes : celles de Lightroom telles quelles, sinon le tri de Planche en étoiles
        let raws_out = d.join("raws");
        std::fs::create_dir_all(&raws_out).unwrap();
        let copy = || copy_files(vec![k1.clone(), k2.clone()], raws_out.display().to_string(), Some(false), None).map(|r| (r.copied, r.skipped, r.notes, r.notes_kept)).unwrap();
        set_photo(k2.clone(), Some(true), Some(1)).unwrap();
        assert_eq!(copy(), (2, 0, 2, 0));
        assert_eq!(std::fs::read(raws_out.join("A7V09999.xmp")).unwrap(), std::fs::read(root.join("s/A7V09999.xmp")).unwrap());
        assert_eq!(lightroom::read(&raws_out.join("A7V00001.ARW")), Some(lightroom::Note { stars: 5, developed: false }));
        assert!(!root.join("s/A7V00001.xmp").exists(), "rien n'est écrit dans le dossier photo");
        assert_eq!(copy(), (0, 2, 0, 0));
        set_photo(k2.clone(), Some(false), None).unwrap(); // gardée seulement : le `.xmp` d'avant n'est pas remplacé
        assert_eq!(copy(), (0, 2, 0, 1));
        set_photo(k2.clone(), None, Some(0)).unwrap();
        // gardée par son export (onglet Photos), copiée en RAW : l'étoile promise part aussi, sauf si le RAW a sa propre marque
        std::fs::write(root.join("s/A7V00001.jpg"), self::jpeg(16, 8)).unwrap();
        get_home();
        set_photo("s|a7v00001".into(), None, Some(1)).unwrap();
        let star = |name: &str| {
            let out = d.join(name);
            std::fs::create_dir_all(&out).unwrap();
            copy_files(vec![k2.clone()], out.display().to_string(), Some(false), None).unwrap();
            lightroom::read(&out.join("A7V00001.ARW")).map(|n| n.stars)
        };
        assert_eq!(star("etoile"), Some(1));
        set_photo(k2.clone(), None, Some(2)).unwrap();
        assert_eq!(star("rejetee"), None);
        set_photos(vec![k2.clone(), "s|a7v00001".into()], None, Some(0)).unwrap();
        std::fs::remove_file(root.join("s/A7V00001.jpg")).unwrap();
        get_home();

        // titre donné dans l'ancienne version, où ce dossier de rangement était lui-même la collection
        let mut old = store::read(&data).unwrap().unwrap();
        old.shoots.insert("s/ARW".into(), ShootState { title: Some("Match".into()), ..Default::default() });
        store::save(&data, &old).unwrap();
        assert_eq!(get_home().shoots[0].title, "Match");
        set_shoot("s".into(), Some(String::new()), None, None, None).unwrap();
        assert_eq!(get_home().shoots[0].title, "s", "effacé, il ne revient pas");

        // cadrage de la couverture : enregistré avec elle, effacé quand on en choisit une autre
        let cover = |h: Home| (h.shoots[0].cover.clone().unwrap(), h.shoots[0].cover_pos);
        set_shoot("s".into(), None, None, Some(k1.clone()), Some((50.0, 13.0))).unwrap();
        assert_eq!(cover(get_home()), (k1.clone(), Some((50.0, 13.0))));
        set_shoot("s".into(), None, None, Some(k2.clone()), None).unwrap();
        assert_eq!(cover(get_home()), (k2.clone(), None));

        // dossier renommé dans l'explorateur : le tri du RAW et le favori de l'export le suivent
        set_photo(k1.clone(), None, Some(1)).unwrap();
        set_photo("s|a7v09999-2".into(), Some(true), None).unwrap();
        std::fs::rename(root.join("s"), root.join("mariage")).unwrap();
        get_home();
        let disk = store::read(&data).unwrap().unwrap();
        assert_eq!(marks(&disk, "mariage/A7V09999.ARW"), (false, 1));
        assert_eq!(marks(&disk, "mariage|a7v09999-2"), (true, 0));
        assert!(!disk.photos.contains_key(&k1) && !disk.photos.contains_key("s|a7v09999-2"), "déplacé, pas copié");
        let renamed = get_shoot("mariage".into()).unwrap();
        assert_eq!((renamed.raws[0].flag, renamed.exports[0].fav), (1, true));

        // favoris : un RAW qui a une photo finie se montre en photo finie, sous sa propre clé ; pas de doublon
        let (raw, export) = ("mariage/A7V09999.ARW".to_string(), "mariage|a7v09999-2".to_string());
        set_photo(export.clone(), Some(false), None).unwrap();
        set_photo(raw.clone(), Some(true), None).unwrap();
        let shown = |v: Vec<P>| v.into_iter().map(|p| (p.photo.key, p.photo.src, p.fav)).collect::<Vec<_>>();
        assert_eq!(shown(get_favorites().unwrap()), [(raw.clone(), "mariage/A7V09999-2.jpg".to_string(), true)]);
        set_photo(export.clone(), Some(true), None).unwrap();
        assert_eq!(shown(get_favorites().unwrap()), [(export.clone(), "mariage/A7V09999-2.jpg".to_string(), true)]);
        // shootings du plus récent au plus ancien, quel que soit l'ordre des dossiers
        std::fs::create_dir_all(root.join("zzz")).unwrap();
        std::fs::write(root.join("zzz/A7V00010.ARW"), fake_arw("2026:12:01 09:00:00", 1)).unwrap();
        get_home(); // une photo ne se marque qu'une fois vue par une relecture
        set_photo("zzz/A7V00010.ARW".into(), Some(true), None).unwrap();
        let order = get_favorites().unwrap().into_iter().map(|p| p.shoot_rel).collect::<Vec<_>>();
        assert_eq!(order, ["zzz", "mariage"]);

        // photos renommées pendant que Planche est ouverte (18-C) : la marque est refusée, et le shooting change d'empreinte
        let card = |rel: &str| get_home().shoots.into_iter().find(|c| c.rel == rel).unwrap();
        std::fs::write(root.join("zzz/A7V00011.ARW"), fake_arw("2026:12:01 09:00:01", 1)).unwrap();
        let before = card("zzz").sig;
        assert_eq!(card("zzz").sig, before);
        std::fs::rename(root.join("zzz/A7V00011.ARW"), root.join("zzz/Marie.ARW")).unwrap();
        let (kept, renamed) = ("zzz/A7V00010.ARW".to_string(), "zzz/A7V00011.ARW".to_string());
        assert_eq!(set_photos(vec![kept.clone(), renamed.clone()], None, Some(1)).unwrap(), [renamed.clone()]);
        let disk = store::read(&data).unwrap().unwrap();
        assert_eq!(marks(&disk, &kept), (true, 1));
        assert!(!disk.photos.contains_key(&renamed));
        assert_ne!(card("zzz").sig, before);

        // JPEG trié, puis réuni avec son RAW arrivé après lui : une seule photo, qui garde le tri
        let jpeg_of = |rel: &str| std::fs::write(root.join(rel), raw::tests::camera_jpeg("2026:12:01 09:00:02", "2026:12:01 09:00:02", None)).unwrap();
        jpeg_of("zzz/A7V00012.JPG");
        get_home();
        set_photo("zzz|a7v00012".into(), Some(true), Some(1)).unwrap();
        std::fs::write(root.join("zzz/A7V00012.ARW"), fake_arw("2026:12:01 09:00:02", 1)).unwrap();
        let joined = get_shoot("zzz".into()).unwrap();
        let both = joined.raws.iter().find(|p| p.photo.name == "A7V00012").unwrap();
        assert_eq!((both.fav, both.flag, both.photo.files["boitier"].as_str(), joined.exports.len()), (true, 1, "zzz/A7V00012.JPG", 0));
        let disk = store::read(&data).unwrap().unwrap();
        assert_eq!(marks(&disk, "zzz/A7V00012.ARW"), (true, 1));
        assert!(!disk.photos.contains_key("zzz|a7v00012"));
        // le RAW supprimé ensuite, le JPEG gardé : le tri revient au JPEG, même posé après la réunion ; et retourne au RAW s'il revient
        std::fs::write(root.join("zzz/A7V00013.ARW"), fake_arw("2026:12:01 09:00:03", 1)).unwrap();
        std::fs::write(root.join("zzz/A7V00013.JPG"), raw::tests::camera_jpeg("2026:12:01 09:00:03", "2026:12:01 09:00:03", None)).unwrap();
        get_home();
        set_photo("zzz/A7V00013.ARW".into(), None, Some(1)).unwrap();
        std::fs::rename(root.join("zzz/A7V00013.ARW"), d.join("A7V00013.ARW")).unwrap();
        let alone = get_shoot("zzz".into()).unwrap().exports.into_iter().map(|p| (p.photo.name, p.flag)).collect::<Vec<_>>();
        assert_eq!(alone, [("A7V00013".to_string(), 1)]);
        std::fs::rename(d.join("A7V00013.ARW"), root.join("zzz/A7V00013.ARW")).unwrap();
        assert!(raws(get_shoot("zzz".into()).unwrap()).contains(&("A7V00013".to_string(), 1)));
        set_photo("zzz/A7V00013.ARW".into(), None, Some(0)).unwrap();
        std::fs::remove_file(root.join("zzz/A7V00013.ARW")).unwrap();
        std::fs::remove_file(root.join("zzz/A7V00013.JPG")).unwrap();
        get_home();
        let disk = store::read(&data).unwrap().unwrap();
        // copie du tri d'un autre PC, d'avant la réunion, où les deux étaient triés chacun de leur côté : rien ne se perd non plus
        let twin = super::app().shoots.lock().unwrap().iter().flat_map(|s| &s.raws).find_map(|p| p.twin.clone()).unwrap();
        let mut copy = store::State { root: Some("E:/ailleurs".into()), ..Default::default() };
        copy.photos.insert("zzz/A7V00012.ARW".into(), store::PhotoState { flag: 2, ..disk.photos["zzz/A7V00012.ARW"].clone() });
        copy.photos.get_mut("zzz/A7V00012.ARW").unwrap().fav = false;
        copy.photos.insert(twin.0, store::PhotoState { fav: true, id: Some(twin.1), ..Default::default() });
        let file = d.join("copie.json");
        std::fs::write(&file, serde_json::to_vec(&copy).unwrap()).unwrap();
        restore_copy(file.display().to_string()).unwrap();
        assert_eq!(marks(&store::read(&data).unwrap().unwrap(), "zzz/A7V00012.ARW"), (true, 2));
        store::save(&data, &disk).unwrap();
        get_home();

        // autre dossier photo, avec un shooting et un numéro identiques : aucune marque ; au retour, elles sont toutes là
        let other = d.join("autres");
        std::fs::create_dir_all(other.join("zzz")).unwrap();
        std::fs::write(other.join("zzz/A7V00010.ARW"), [fake_arw("2024:01:01 09:00:00", 1), vec![0; 9]].concat()).unwrap();
        let photos = store::read(&data).unwrap().unwrap().photos;
        set_root(other.display().to_string()).unwrap();
        assert_eq!(raws(get_shoot("zzz".into()).unwrap()), [("A7V00010".to_string(), 0)]);
        assert!(get_favorites().unwrap().is_empty());
        set_root(root.display().to_string()).unwrap();
        get_home();
        assert_eq!(store::read(&data).unwrap().unwrap().photos, photos);
        assert!(set_root(d.join("absent").display().to_string()).is_err());

        // un seul shooting, le dossier choisi lui-même : rendu à l'interface, qui l'ouvre
        let only = d.join("Baptême");
        std::fs::create_dir_all(&only).unwrap();
        std::fs::write(only.join("b.jpg"), self::jpeg(16, 8)).unwrap();
        assert_eq!(set_root(only.display().to_string()).unwrap().as_deref(), Some(""));
        assert_eq!(get_shoot(String::new()).unwrap().card.title, "Baptême");
        // une lecture longue (tout un disque) ressert, jusqu'à ce qu'une marque refusée montre qu'elle est périmée
        let n = || get_home().shoots[0].n_exports;
        READ.lock().unwrap().as_mut().unwrap().took = Duration::from_secs(60);
        std::fs::rename(only.join("b.jpg"), only.join("c.jpg")).unwrap();
        std::fs::write(only.join("d.jpg"), self::jpeg(16, 8)).unwrap();
        assert_eq!(n(), 1);
        assert_eq!(set_photo("|b".into(), None, Some(1)).unwrap(), ["|b"]);
        assert_eq!(n(), 2);
        // un import aussi la périme : la collection paraît tout de suite
        READ.lock().unwrap().as_mut().unwrap().took = Duration::from_secs(60);
        std::fs::create_dir_all(d.join("carte")).unwrap();
        std::fs::write(d.join("carte/IMG_9.JPG"), self::jpeg(16, 8)).unwrap();
        let id = import::tests::open(&d.join("carte"), &only);
        import::import_run(id, vec![0], String::new(), "Corse".into(), false).unwrap();
        assert!(get_home().shoots.iter().any(|s| s.rel == "Corse"));
        // supprimée puis réimportée, une photo retrouve sa marque ; une autre au même nom (compteur reparti) n'en hérite pas
        std::fs::write(d.join("carte/IMG_8.ARW"), fake_arw("2026:12:01 09:00:00", 1)).unwrap();
        let again = |name: &str| {
            let id = import::tests::open(&d.join("carte"), &only);
            import::import_run(id, vec![0, 1], String::new(), name.into(), only.join(name).exists()).unwrap();
            get_home();
            let s = get_shoot(name.into()).unwrap();
            (s.raws[0].flag, s.exports[0].flag)
        };
        assert_eq!(again("Corse"), (0, 0));
        assert!(set_photos(vec!["Corse/IMG_8.ARW".into(), "Corse|img_9".into()], None, Some(2)).unwrap().is_empty());
        std::fs::remove_dir_all(only.join("Corse")).unwrap();
        assert_eq!(again("Corse"), (2, 2), "les mêmes photos");
        std::fs::remove_dir_all(only.join("Corse")).unwrap();
        std::fs::write(d.join("carte/IMG_8.ARW"), [fake_arw("2026:12:02 09:00:00", 1), vec![0]].concat()).unwrap();
        std::fs::write(d.join("carte/IMG_9.JPG"), self::jpeg(32, 8)).unwrap();
        assert_eq!(again("Corse"), (0, 0), "d'autres photos");
        // ancien dossier renommé pour libérer son nom, sans relecture avant l'import : son tri le suit au lieu d'être effacé
        assert!(set_photos(vec!["Corse/IMG_8.ARW".into()], None, Some(1)).unwrap().is_empty());
        std::fs::rename(only.join("Corse"), only.join("Corse 2025")).unwrap();
        std::fs::write(d.join("carte/IMG_8.ARW"), [fake_arw("2026:12:03 09:00:00", 1), vec![0; 2]].concat()).unwrap();
        std::fs::write(d.join("carte/IMG_9.JPG"), self::jpeg(48, 8)).unwrap();
        assert_eq!(again("Corse"), (0, 0), "la nouvelle collection est à trier");
        assert_eq!(get_shoot("Corse 2025".into()).unwrap().raws[0].flag, 1, "l'ancienne garde son tri");
        set_root(root.display().to_string()).unwrap();
        get_home();

        // dossier photo débranché : la marque d'une photo déjà affichée est gardée
        std::fs::rename(&root, d.join("débranché")).unwrap();
        assert!(set_photos(vec![kept.clone()], None, Some(2)).unwrap().is_empty());
        assert_eq!(marks(&store::read(&data).unwrap().unwrap(), &kept), (true, 2));
        let _ = std::fs::remove_dir_all(&d); // un antivirus tient parfois un fichier qui vient d'être renommé
    }

    pub fn jpeg(w: u32, h: u32) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(w, h).write_to(&mut bytes, image::ImageFormat::Jpeg).unwrap();
        bytes.into_inner()
    }

    /// Une petite photothèque dans le dossier temporaire ; rend la carte de son unique shooting.
    fn only_card(name: &str, files: &[(&str, Vec<u8>)], custom: Option<ShootState>) -> Card {
        let d = std::env::temp_dir().join(format!("planche-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for (rel, bytes) in files {
            std::fs::create_dir_all(d.join(rel).parent().unwrap()).unwrap();
            std::fs::write(d.join(rel), bytes).unwrap();
        }
        let custom: BTreeMap<String, ShootState> = custom.map(|c| ("s".to_string(), c)).into_iter().collect();
        let shoots = scan::build_shoots(&d, &scan::walk(&d).0);
        let mut home = home(Some(&d), &shoots, &custom);
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(home.shoots.len(), 1);
        home.shoots.remove(0)
    }

    const NOON: &str = "2026:11:20 12:00:00";

    #[test]
    fn default_cover_is_the_first_landscape_finished_photo() {
        let files = [("s/A.ARW", fake_arw(NOON, 1)), ("s/a.jpg", jpeg(20, 30)), ("s/b.jpg", jpeg(30, 20)), ("s/c.jpg", jpeg(30, 20))];
        let card = only_card("cover-landscape", &files, None);
        assert_eq!(card.cover.as_deref(), Some("s/b.jpg"));
    }

    #[test]
    fn default_cover_stays_a_finished_photo_even_when_all_are_vertical() {
        // le RAW est horizontal, mais la couverture doit montrer une photo finie
        let card = only_card("cover-vertical", &[("s/A.ARW", fake_arw(NOON, 1)), ("s/a.jpg", jpeg(20, 30))], None);
        assert_eq!(card.cover.as_deref(), Some("s/a.jpg"));
    }

    #[test]
    fn default_cover_of_an_unedited_shoot_is_its_first_landscape_raw() {
        // A1 est verticale (orientation 6), A2 horizontale
        let card = only_card("cover-raw", &[("s/A1.ARW", fake_arw(NOON, 6)), ("s/A2.ARW", fake_arw(NOON, 1))], None);
        assert_eq!(card.cover.as_deref(), Some("s/A2.ARW"));
    }

    /// Le compteur du boîtier repart à 0001 après 9999 : la séance commence pourtant par 9998, la veille.
    #[test]
    fn cover_and_date_come_from_the_first_photo_taken() {
        let (eve, next) = ("2026:11:20 23:59:00", "2026:11:21 00:03:00");
        let raws = |a, b| [("s/K0001.ARW", fake_arw(b, 1)), ("s/K0002.ARW", fake_arw(b, 1)), ("s/K9998.ARW", fake_arw(a, 1)), ("s/K9999.ARW", fake_arw(a, 1))];
        let card = only_card("cover-wrap", &raws(eve, next), None);
        assert_eq!((card.cover.as_deref(), card.date.as_deref()), (Some("s/K9998.ARW"), Some(eve)));
        // les photos finies, sans date à elles, suivent leurs RAW
        let png = |rel| (rel, { let mut b = std::io::Cursor::new(Vec::new()); image::RgbImage::new(30, 20).write_to(&mut b, image::ImageFormat::Png).unwrap(); b.into_inner() });
        let card = only_card("cover-wrap-png", &[&raws(eve, next)[..], &[png("s/K0001.png"), png("s/K9999.png")]].concat(), None);
        assert_eq!(card.cover.as_deref(), Some("s/K9999.png"));
        // de grands numéros pris après : rien ne change
        let card = only_card("cover-no-wrap", &raws(next, eve), None);
        assert_eq!((card.cover.as_deref(), card.date.as_deref()), (Some("s/K0001.ARW"), Some(eve)));
    }

    #[test]
    fn a_chosen_cover_wins_and_keeps_its_framing() {
        let files = [("s/A.ARW", fake_arw(NOON, 1)), ("s/a.jpg", jpeg(20, 30)), ("s/b.jpg", jpeg(30, 20))];
        let chosen = ShootState { cover: Some("s/a.jpg".into()), cover_pos: Some((50.0, 13.0)), ..Default::default() };
        let card = only_card("cover-chosen", &files, Some(chosen));
        assert_eq!(card.cover.as_deref(), Some("s/a.jpg"));
        assert_eq!(card.cover_pos, Some((50.0, 13.0)), "le cadrage choisi suit la couverture");
    }

    #[test]
    fn the_photo_folder_is_recognized_through_any_path() {
        let d = std::env::temp_dir().canonicalize().unwrap().join(format!("planche-outside-{}", std::process::id()));
        for sub in ["photos/s", "photos bis"] {
            std::fs::create_dir_all(d.join(sub)).unwrap();
        }
        let root = d.join("photos");
        assert!(outside(&d.join("photos bis"), &root) && outside(&d, &root));
        for inside in ["photos", "photos/s", "PHOTOS/S", "photos bis/../photos/s"] {
            assert!(!outside(&d.join(inside), &root), "{inside}");
        }
        assert!(!outside(&d.join("absent"), &root), "dans le doute, non");
        // le même dossier par le partage d'administration de ce PC (absent sur certains : rien à vérifier alors)
        let plain = d.display().to_string().trim_start_matches(r"\\?\").replacen(':', "$", 1);
        let share = PathBuf::from(format!(r"\\localhost\{plain}"));
        if share.is_dir() {
            assert!(!outside(&share.join("photos").join("s"), &root));
            assert!(outside(&share.join("photos bis"), &root));
        } else {
            eprintln!("partage absent : non vérifié");
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_reduced_preview_gives_way_to_the_camera_jpeg_and_says_its_size() {
        use crate::raw::tests::{camera_raw, dated};
        let d = std::env::temp_dir().join(format!("planche-sized-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for name in ["A", "B", "C"] {
            std::fs::write(d.join(format!("{name}.RW2")), camera_raw(NOON, &jpeg(48, 32), (120, 80))).unwrap();
        }
        std::fs::write(d.join("A.JPG"), dated(jpeg(120, 80), NOON, NOON, None)).unwrap();
        std::fs::write(d.join("B.JPG"), dated(jpeg(30, 20), NOON, NOON, None)).unwrap();
        let s = &scan::build_shoots(&d, &scan::walk(&d).0)[0];
        let shown = |i: usize| {
            let (p, dims, _, real) = sized(&d, &Folders::of(&d, s.raws.iter()), &s.raws[i]);
            (p.src, p.full, dims, real)
        };
        assert_eq!(shown(0), ("A.RW2".into(), "A.JPG".into(), (120, 80), None), "le JPEG de l'appareil est entier");
        assert_eq!(shown(1), ("B.RW2".into(), "B.RW2".into(), (48, 32), Some((120, 80))), "il est plus petit que l'aperçu");
        assert_eq!(shown(2), ("C.RW2".into(), "C.RW2".into(), (48, 32), Some((120, 80))));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn capture_dates_become_seconds() {
        assert_eq!(seconds("1970:01:01 00:00:00"), Some(0));
        assert_eq!(seconds("2026:11:13 22:05:10"), Some(1_794_607_510));
        assert_eq!(seconds("2000:02:29 00:00:00"), Some(951_782_400));
        assert_eq!(seconds("2026:11:13"), None);
        assert_eq!(seconds("    :  :     :  :  "), None);
    }

    #[test]
    fn home_without_root() {
        for missing in [None, Some("Z:/dossier/débranché".to_string())] {
            let state = store::State { root: missing, ..Default::default() };
            let home = home(reachable(state.root).as_deref(), &[], &state.shoots);
            assert!(home.root.is_none() && home.shoots.is_empty());
        }
        assert_eq!(reachable(Some(std::env::temp_dir().display().to_string())), Some(std::env::temp_dir()));
    }

    #[test]
    fn a_full_disk_is_named() {
        let cache = Path::new(r"C:\Users\x\cache");
        assert!(not_kept_text(std::io::ErrorKind::StorageFull, cache).starts_with("Le disque C: est plein"));
        let other = not_kept_text(std::io::ErrorKind::PermissionDenied, cache);
        assert!(!other.contains("plein") && other.contains(r"C:\Users\x\cache"), "{other}");
    }

    #[test]
    fn stars_given_then_removed_leave_nothing_to_copy() {
        let d = std::env::temp_dir().join(format!("planche-sans-etoile-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (raw, xmp) = (d.join("A.ARW"), d.join("A.xmp"));
        std::fs::write(&raw, b"").unwrap();
        let kept = store::PhotoState { flag: 1, ..Default::default() };
        let one = lightroom::sidecar(1, "ARW");
        for stars in [4, 0] {
            lightroom::rate(&raw, stars, None).unwrap();
        }
        assert!(xmp.is_file());
        assert!(matches!(sidecar_of(&raw, Some(&kept)), Some(store::Sidecar::New(text)) if text == one));
        assert!(sidecar_of(&raw, None).is_none());
        // un autre logiciel y a rangé quelque chose, ou des étoiles y sont : il part tel quel
        for text in [lightroom::sidecar(0, "ARW").replace("Planche", "Un Autre"), lightroom::sidecar(3, "ARW")] {
            std::fs::write(&xmp, text).unwrap();
            assert!(matches!(sidecar_of(&raw, Some(&kept)), Some(store::Sidecar::File(_))));
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Un fichier que personne d'autre ne peut ouvrir (`share_mode(0)`) montre qu'il n'a pas été rouvert.
    #[test]
    fn a_second_visit_opens_only_what_changed() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = std::env::temp_dir().join(format!("planche-revisite-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        // écrits il y a `age` secondes : ce qui vient de l'être est toujours relu
        let put = |name: &str, bytes: &[u8], age: u64| {
            std::fs::write(d.join(name), bytes).unwrap();
            let file = std::fs::File::options().write(true).open(d.join(name)).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(age)).unwrap();
        };
        let xmp = |stars: u8| lightroom::sidecar(stars, "arw").into_bytes();
        let lock = |name: &str| std::fs::File::options().read(true).share_mode(0).open(d.join(name)).unwrap();
        let folders = |raw: &str| Folders::list(&d, [&raw.to_string()].into_iter());
        let photo = |raw: &str| unless_known(&METAS, d.join(raw), folders(raw).stamp(raw), meta).map(|(dims, date, _)| (dims, date.unwrap()));
        let stars = |raw: &str| note(&d, &folders(raw), raw).map(|n| n.stars);

        let later = "2026:11:20 12:00:09";
        put("A.ARW", &fake_arw(NOON, 1), 60);
        put("A.XMP", &xmp(2), 60);
        let first = (Some(((16, 8), NOON.to_string())), Some(2));
        assert_eq!((photo("A.ARW"), stars("A.ARW")), first);
        {
            let _held = (lock("A.ARW"), lock("A.XMP"));
            assert_eq!((photo("A.ARW"), stars("A.ARW")), first, "rien n'est rouvert");
        }
        // une autre photo du même nom et du même poids ; la même note au même poids
        put("A.ARW", &fake_arw(later, 6), 50);
        put("A.XMP", &xmp(5), 50);
        assert_eq!((photo("A.ARW"), stars("A.ARW")), (Some(((8, 16), later.to_string())), Some(5)));
        // écrits à l'instant : rien n'en est retenu, un disque en FAT32 ne montrerait pas le changement suivant
        put("A.XMP", &xmp(1), 0);
        assert_eq!(stars("A.ARW"), Some(1));
        assert!(NOTES.lock().unwrap()[&d.join("A.ARW")].1.stars == 5);
        // .xmp supprimé, puis revenu
        std::fs::remove_file(d.join("A.XMP")).unwrap();
        assert_eq!(stars("A.ARW"), None);
        put("A.xmp", &xmp(3), 40);
        assert_eq!(stars("A.ARW"), Some(3));
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(folders("A.ARW").get("A.ARW").is_none(), true, "dossier parti : rien à en dire");
    }

    #[test]
    fn what_is_kept_stays_bounded() {
        let kept: Kept<u8, u8> = Mutex::default();
        for n in 0..20_001 {
            unless_known(&kept, n.to_string().into(), Some(0), |_| Some(0));
        }
        assert_eq!(kept.lock().unwrap().len(), 1);
    }

    /// Lire un en-tête suffit à télécharger une photo qui n'est qu'en ligne : l'accueil et la page d'un shooting ne l'ouvrent pas.
    #[test]
    fn photos_that_are_only_online_are_not_opened() {
        let d = std::env::temp_dir().join(format!("planche-en-ligne-{}", std::process::id()));
        std::fs::create_dir_all(d.join("s")).unwrap();
        for f in ["s/a.png", "s/b.png"] {
            image::RgbImage::new(40, 10).save(d.join(f)).unwrap();
        }
        let mut shoots = scan::build_shoots(&d, &scan::walk(&d).0);
        assert_eq!(default_cover(&d, &shoots[0]).as_deref(), Some("s/a.png"));
        COVERS.lock().unwrap().clear();
        shoots[0].exports[0].online = true;
        assert_eq!(default_cover(&d, &shoots[0]).as_deref(), Some("s/b.png"));
        assert_eq!(card(&d, &shoots[0], None).n_online, 1);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn card_counts_kept_photos_of_its_own_shoot() {
        let d = std::env::temp_dir().join(format!("planche-kept-{}", std::process::id()));
        std::fs::create_dir_all(d.join("s")).unwrap();
        for f in ["s/A.ARW", "s/B.ARW", "s/C.ARW", "s/b.jpg"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        let shoots = scan::build_shoots(&d, &scan::walk(&d).0);
        let mut home = home(Some(&d), &shoots, &BTreeMap::new());
        std::fs::remove_dir_all(&d).unwrap();
        let state = |flag| store::PhotoState { flag, ..Default::default() };
        let photos = BTreeMap::from([
            ("s/A.ARW".to_string(), state(1)),
            ("s/B.ARW".to_string(), state(2)),
            (shoots[0].exports[0].key.clone(), state(1)), // une photo finie gardée compte aussi
            ("autre/X.ARW".to_string(), state(1)),        // un autre shooting ne compte pas
        ]);
        count_flags(&mut home.shoots, &shoots, &photos);
        assert_eq!(home.shoots[0].n_kept, 2);
        assert_eq!(home.shoots[0].n_todo, 1); // C seul : les photos finies ne comptent que sans RAW
    }

    #[test]
    fn a_running_program_is_found_by_its_exact_name() {
        let me = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        assert!(running(&me));
        assert!(!running(&me.to_uppercase()), "« Lightroom.exe » (Classic) n'est pas « lightroom.exe »");
    }

    #[test]
    fn card_uses_custom_title_and_ignores_a_vanished_cover() {
        let d = std::env::temp_dir().join(format!("planche-card-{}", std::process::id()));
        std::fs::create_dir_all(d.join("s")).unwrap();
        std::fs::write(d.join("s/a.jpg"), b"x").unwrap();
        std::fs::write(d.join("s/A.ARW"), b"x").unwrap();
        let custom = ShootState { title: Some("Été".into()), category: None, cover: Some("s/parti.jpg".into()), cover_pos: Some((50.0, 13.0)), ..Default::default() };
        let shoots = scan::build_shoots(&d, &scan::walk(&d).0);
        let home = home(Some(&d), &shoots, &BTreeMap::from([("s".to_string(), custom)]));
        std::fs::remove_dir_all(&d).unwrap();
        let c = &home.shoots[0];
        assert_eq!((c.title.as_str(), c.cover.as_deref(), c.n_exports, c.n_raws), ("Été", Some("s/a.jpg"), 1, 1));
        assert_eq!(c.cover_pos, None, "le cadrage d'une couverture disparue ne s'applique pas à une autre photo");
    }
}
