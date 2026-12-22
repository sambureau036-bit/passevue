//! Images servies à l'interface : miniatures et versions écran, gardées en cache hors du dossier photo.

use crate::raw;
use crate::scan::{Shoot, IMG_EXT, RAW_EXT};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, Limits};
use rayon::prelude::*;
use std::fs;
use std::io::{self, BufRead, Cursor, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::collections::HashSet;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const THUMB: u32 = 800;
const SCREEN: u32 = 2560;
/// Place au plus d'une image décodée : 357 Mpx, ou 178 en 16 bits. Au-delà, le fichier est piégé ou abîmé.
const MAX_BYTES: u64 = 1 << 30;
/// Au-delà (90 Mpx, ou 45 en 16 bits), une image se décode seule : à six fois 1 Go, un PC ordinaire n'aurait plus de mémoire.
const BIG: u64 = MAX_BYTES / 4;
/// Poids au plus d'un aperçu rangé dans un RAW : 100 Mpx en qualité maximale en font une centaine de Mo.
const MAX_PREVIEW: u64 = 1 << 28;
/// À augmenter quand la lecture d'un format s'améliore : les miniatures déjà faites sont refaites.
const READER: u8 = 2;
/// Le même, pour les formats qui peuvent être transparents : eux seuls sont refaits depuis que la transparence a un fond.
const READER_ALPHA: u8 = 3;
/// Fond d'une image transparente dans un JPEG, qui n'en a pas : un gris où se voient un logo noir et un logo blanc.
const BACKDROP: u8 = 128;

/// Avancement de la préparation en tâche de fond.
pub static DONE: AtomicUsize = AtomicUsize::new(0);
pub static TOTAL: AtomicUsize = AtomicUsize::new(0);

/// Images demandées par l'interface et pas encore fabriquées : la préparation de fond leur laisse la place.
static ASKED: AtomicUsize = AtomicUsize::new(0);

/// Pourquoi les miniatures ne s'enregistrent plus (disque plein…). Vide tant que tout va bien.
static NOT_KEPT: Mutex<Option<io::ErrorKind>> = Mutex::new(None);

pub fn not_kept() -> Option<io::ErrorKind> {
    *NOT_KEPT.lock().unwrap()
}

/// Un chemin venu de l'interface ne doit jamais sortir du dossier photo.
pub fn valid_rel(rel: &str) -> bool {
    !rel.is_empty() && !rel.contains('\\') && Path::new(rel).components().all(|c| matches!(c, Component::Normal(_)))
}

/// `/t/dub%C3%A9/a.jpg` → (`t`, `dubé/a.jpg`). t : miniature, v : plein écran, o : original.
pub fn rel_from_url(path: &str) -> Option<(char, String)> {
    let (kind, rel) = path.strip_prefix('/')?.split_once('/')?;
    let kind = ['t', 'v', 'o'].into_iter().find(|k| kind == k.to_string())?;
    let rel = percent_encoding::percent_decode_str(rel).decode_utf8().ok()?.into_owned();
    valid_rel(&rel).then_some((kind, rel))
}

fn ext(rel: &str) -> String {
    rel.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default()
}

fn is_raw(ext: &str) -> bool {
    RAW_EXT.contains(&ext)
}

/// Trop lourd (PNG de 28 Mo) ou illisible par le navigateur (TIFF) : on affiche une version écran en JPEG.
fn needs_screen(ext: &str) -> bool {
    matches!(ext, "png" | "tif" | "tiff")
}

/// JPEG contenu dans un RAW : le plus léger dont le grand côté atteint `min_edge`, à défaut le plus grand.
fn raw_jpeg(path: &Path, min_edge: u32) -> Option<(Vec<u8>, u16)> {
    let info = raw::read_raw(path)?;
    let mut f = fs::File::open(path).ok()?;
    let size = f.metadata().ok()?.len();
    let fits = |&(at, len): &(u64, u64)| len <= MAX_PREVIEW && at.checked_add(len).is_some_and(|end| end <= size);
    let inside: Vec<(u64, u64)> = info.previews.iter().copied().filter(fits).collect();
    let mut big_enough = |at: u64| {
        f.seek(SeekFrom::Start(at)).is_ok() && raw::jpeg_dims(&mut f).is_some_and(|(w, h)| w.max(h) >= min_edge)
    };
    let (at, len) = inside.iter().copied().find(|&(at, _)| big_enough(at)).or(inside.last().copied())?;
    let mut bytes = vec![0u8; len as usize];
    f.seek(SeekFrom::Start(at)).ok()?;
    f.read_exact(&mut bytes).ok()?;
    Some((bytes, info.orientation))
}

fn oriented<R: BufRead + Seek + 'static>(reader: ImageReader<R>) -> Option<(impl ImageDecoder, Orientation)> {
    let mut dec = reader.with_guessed_format().ok()?.into_decoder().ok()?;
    let o = dec.orientation().unwrap_or(Orientation::NoTransforms);
    Some((dec, o))
}

/// Largeur et hauteur à l'affichage, d'après l'en-tête et l'orientation.
fn shown_dims<R: BufRead + Seek + 'static>(reader: ImageReader<R>) -> Option<(u32, u32)> {
    use Orientation::*;
    let (dec, o) = oriented(reader)?;
    let (w, h) = dec.dimensions();
    Some(if matches!(o, Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH) { (h, w) } else { (w, h) })
}

/// Dimensions à l'affichage d'un export, sans décoder l'image.
/// On ne charge que le premier mégaoctet : le décodeur JPEG avale tout ce qu'on lui donne, et un export pèse 7 à 28 Mo.
/// Un fichier dont l'en-tête est plus loin (un TIFF range le sien après les pixels) est relu en entier.
pub fn image_dims(path: &Path) -> Option<(u32, u32)> {
    const HEAD: u64 = 1 << 20;
    let mut head = Vec::new();
    fs::File::open(path).ok()?.take(HEAD).read_to_end(&mut head).ok()?;
    let truncated = head.len() as u64 == HEAD;
    shown_dims(ImageReader::new(Cursor::new(head))).or_else(|| if truncated { shown_dims(ImageReader::open(path).ok()?) } else { None })
}

/// Pose une image transparente sur un fond gris : sans cela, ses points invisibles, souvent noirs, avaleraient un logo noir.
fn opaque(img: DynamicImage) -> DynamicImage {
    if !img.color().has_alpha() {
        return img;
    }
    let mut img = img.into_rgba8();
    for p in img.pixels_mut().filter(|p| p.0[3] < 255) {
        let a = u32::from(p.0[3]);
        for c in &mut p.0[..3] {
            *c = ((u32::from(*c) * a + u32::from(BACKDROP) * (255 - a) + 127) / 255) as u8;
        }
        p.0[3] = 255;
    }
    img.into()
}

/// L'image redressée et son profil couleur (un export Adobe RGB ternirait sans lui). Une très grande image sort d'ici déjà
/// réduite à la version écran.
fn decode(path: &Path, ext: &str) -> Option<(DynamicImage, Option<Vec<u8>>)> {
    let (mut img, o, icc) = if is_raw(ext) {
        let (bytes, o) = raw_jpeg(path, THUMB)?;
        let img = image::load_from_memory_with_format(&bytes, ImageFormat::Jpeg).ok()?;
        (img, Orientation::from_exif(o as u8).unwrap_or(Orientation::NoTransforms), None)
    } else {
        let (mut dec, o) = oriented(ImageReader::open(path).ok()?)?;
        // 74 octets peuvent annoncer 1 000 000 × 1 000 000 points : la réservation échouerait et fermerait toute l'application,
        // sans panique à rattraper
        let bytes = dec.total_bytes();
        if bytes > MAX_BYTES {
            return None;
        }
        // un TIFF peut tenir en une seule bande, lue d'un bloc avant d'être décodée : la limite d'origine, 512 Mo en tout, refusait
        // un 16 bits de 45 Mpx
        let mut limits = Limits::default();
        limits.max_alloc = Some(2 * MAX_BYTES);
        dec.set_limits(limits).ok()?;
        static ALONE: Mutex<()> = Mutex::new(());
        let _alone = (bytes > BIG).then(|| ALONE.lock().unwrap_or_else(|e| e.into_inner()));
        let icc = dec.icc_profile().ok().flatten();
        let img = opaque(DynamicImage::from_decoder(dec).ok()?);
        let reduce = bytes > BIG && img.width().max(img.height()) >= 2 * SCREEN;
        (if reduce { img.thumbnail(SCREEN, SCREEN) } else { img }, o, icc)
    };
    img.apply_orientation(o);
    Some((img, icc))
}

/// Le JPEG de la miniature (`t`) ou de la version écran (`v`).
fn fitted(img: &DynamicImage, icc: &Option<Vec<u8>>, kind: char) -> Option<Vec<u8>> {
    let (max, quality) = if kind == 'v' { (SCREEN, 88) } else { (THUMB, 80) };
    let small;
    let img = if img.width().max(img.height()) > max {
        // thumbnail() est rapide et suffit pour une vignette ; Triangle est plus propre pour la version écran
        small = if max == THUMB { img.thumbnail(max, max) } else { img.resize(max, max, FilterType::Triangle) };
        &small
    } else {
        img
    };
    let mut buf = Vec::new();
    let mut enc = JpegEncoder::new_with_quality(&mut buf, quality);
    if let Some(icc) = icc {
        let _ = enc.set_icc_profile(icc.clone());
    }
    enc.encode_image(&img.to_rgb8()).ok()?;
    Some(buf)
}

fn save_fitted(img: &DynamicImage, icc: &Option<Vec<u8>>, kind: char, cache: &Path, dest: &Path) -> Option<()> {
    static REFUSED: AtomicUsize = AtomicUsize::new(0);
    let buf = fitted(img, icc, kind)?;
    // .tmp puis renommage : une image à moitié écrite n'est jamais servie
    let tmp = dest.with_extension(format!("{:?}.tmp", std::thread::current().id()));
    let written = fs::create_dir_all(cache).and_then(|_| fs::write(&tmp, buf)).and_then(|_| fs::rename(&tmp, dest));
    let Err(e) = written else {
        REFUSED.store(0, Ordering::SeqCst);
        return Some(());
    };
    let _ = fs::remove_file(&tmp);
    // un antivirus peut retenir un fichier un instant : en dehors du disque plein, il faut trois refus de suite
    if REFUSED.fetch_add(1, Ordering::SeqCst) >= 2 || e.kind() == io::ErrorKind::StorageFull {
        *NOT_KEPT.lock().unwrap() = Some(e.kind());
    }
    None
}

/// Nom en cache dérivé du chemin, de la taille et de la date : un fichier modifié obtient une nouvelle image.
/// L'ancienne est retirée par `sweep` à la fin de la préparation de fond suivante.
fn cache_file(cache: &Path, path: &Path, rel: &str, kind: char) -> Option<PathBuf> {
    let md = fs::metadata(path).ok()?;
    // un vieux scan peut être daté d'avant 1970 : l'écart compte alors dans l'autre sens
    let mtime = md.modified().ok()?.duration_since(UNIX_EPOCH).unwrap_or_else(|e| e.duration()).as_nanos();
    let reader = if matches!(ext(rel).as_str(), "png" | "tif" | "tiff" | "webp") { READER_ALPHA } else { READER };
    let mut h = 0xcbf29ce484222325u64; // FNV-1a : stable d'une version de Rust à l'autre, contrairement à DefaultHasher
    for b in [reader].into_iter().chain(rel.bytes()).chain(md.len().to_le_bytes()).chain(mtime.to_le_bytes()) {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    Some(cache.join(format!("{kind}{h:016x}.jpg")))
}

/// Chemin en cache de la miniature (`t`) ou de la version écran (`v`), créée au besoin.
/// Un PNG n'est décodé qu'une fois pour les deux.
pub fn cached(root: &Path, cache: &Path, rel: &str, kind: char) -> Option<PathBuf> {
    let (path, ext) = (root.join(rel), ext(rel));
    if !is_raw(&ext) && !IMG_EXT.contains(&ext.as_str()) {
        return None;
    }
    let thumb = cache_file(cache, &path, rel, 't')?;
    let screen = if needs_screen(&ext) { Some(cache_file(cache, &path, rel, 'v')?) } else { None };
    let wanted = if kind == 'v' { screen.clone()? } else { thumb.clone() };
    let make = || {
        if wanted.exists() {
            return Some(()); // faite pendant l'attente, par une autre demande de la même image
        }
        let (img, icc) = decode(&path, &ext)?;
        if let Some(screen) = screen.as_ref().filter(|s| !s.exists()) {
            save_fitted(&img, &icc, 'v', cache, screen)?;
        }
        if !thumb.exists() {
            save_fitted(&img, &icc, 't', cache, &thumb)?;
        }
        Some(())
    };
    if !wanted.exists() {
        a_few_at_once(is_raw(&ext), make)?;
    }
    Some(wanted)
}

/// Miniature ou version écran, du cache. Si elle n'a pas pu y être écrite (disque plein), elle est fabriquée pour cette fois :
/// une image absente veut toujours dire que la photo est illisible.
fn image_bytes(root: &Path, cache: &Path, rel: &str, kind: char) -> Option<Vec<u8>> {
    let kept = cached(root, cache, rel, kind).and_then(|p| fs::read(p).ok());
    kept.or_else(|| {
        let ext = ext(rel);
        a_few_at_once(is_raw(&ext), || {
            let (img, icc) = decode(&root.join(rel), &ext)?;
            fitted(&img, &icc, kind)
        })
    })
}

fn a_few_at_once<T: Send>(raw: bool, make: impl FnOnce() -> T + Send) -> T {
    struct Asked;
    impl Drop for Asked {
        fn drop(&mut self) {
            ASKED.fetch_sub(1, Ordering::SeqCst); // même si le décodeur panique
        }
    }
    // la préparation de fond a déjà son propre nombre de threads : pas de second étage
    let Some(pool) = on_demand(raw).filter(|_| rayon::current_thread_index().is_none()) else { return make() };
    ASKED.fetch_add(1, Ordering::SeqCst);
    let _asked = Asked;
    pool.install(make)
}

/// Images fabriquées à la demande de l'interface (arrivées après la préparation de fond) : quelques-unes à la fois.
/// Décoder une photo de 32 Mpx occupe une centaine de Mo : 45 vignettes demandées d'un coup ne doivent pas les cumuler.
/// Les images déjà en cache ne passent pas par ici.
/// Deux files : la vignette d'un RAW (50 ms) n'attend pas derrière des PNG de plus d'une seconde, d'une page parfois déjà quittée.
fn on_demand(raw: bool) -> Option<&'static rayon::ThreadPool> {
    static POOLS: [OnceLock<Option<rayon::ThreadPool>>; 2] = [OnceLock::new(), OnceLock::new()];
    POOLS[usize::from(raw)].get_or_init(|| {
        let threads = (std::thread::available_parallelism().map_or(4, |n| n.get()) / 2).clamp(2, 6);
        rayon::ThreadPoolBuilder::new().num_threads(threads).thread_name(|i| format!("vignettes-{i}")).build().ok()
    })
    .as_ref()
}

/// Le plus grand JPEG rangé par le boîtier dans un RAW, avec son orientation : ce que montre le plein écran,
/// et ce que « JPEG de l'appareil » copie. `None` si ce n'est pas un RAW lisible.
pub fn camera_jpeg(path: &Path) -> Option<Vec<u8>> {
    if !is_raw(&ext(path.to_str()?)) {
        return None;
    }
    let (jpeg, o) = raw_jpeg(path, u32::MAX)?;
    Some(raw::with_orientation(jpeg, o))
}

/// (type MIME, contenu) pour une image demandée par l'interface ; `None` si ce n'est pas une photo lisible.
pub fn respond(root: &Path, cache: &Path, kind: char, rel: &str) -> Option<(&'static str, Vec<u8>)> {
    let (path, ext) = (root.join(rel), ext(rel));
    if !is_raw(&ext) && !IMG_EXT.contains(&ext.as_str()) {
        return None;
    }
    // le navigateur ne sait pas afficher un TIFF, même au zoom ni nommé « .jpg », et ne redresse pas un WebP
    let screen = needs_screen(&ext) && (kind == 'v' || ext != "png");
    let foreign = || {
        let reader = ImageReader::open(&path).ok()?.with_guessed_format().ok()?;
        let format = reader.format()?;
        Some(format == ImageFormat::Tiff || format == ImageFormat::WebP && oriented(reader)?.1 != Orientation::NoTransforms)
    };
    match kind {
        't' => Some(("image/jpeg", image_bytes(root, cache, rel, 't')?)),
        _ if is_raw(&ext) => Some(("image/jpeg", camera_jpeg(&path)?)),
        // shortcut: ces fichiers-là, rares, sont redécodés à chaque affichage, sans passer par le cache
        _ if screen || foreign() == Some(true) => Some(("image/jpeg", image_bytes(root, cache, rel, 'v')?)),
        _ => {
            let mime = match ext.as_str() {
                "png" => "image/png",
                "webp" => "image/webp",
                _ => "image/jpeg",
            };
            Some((mime, fs::read(path).ok()?))
        }
    }
}

/// Prépare tout en tâche de fond, shootings récents d'abord. À la demande, `cached` fait le même travail.
/// S'arrête dès que `wanted` dit non (un autre dossier photo a été choisi), sans plus toucher au compteur, et rend alors `false`.
/// S'arrête aussi quand rien ne s'enregistre plus (voir `NOT_KEPT`). Laisse de côté les photos qui ne sont qu'en ligne : les
/// ouvrir téléchargerait toute la photothèque.
pub fn prewarm(root: &Path, cache: &Path, shoots: &[Shoot], wanted: impl Fn() -> bool + Sync) -> bool {
    if !wanted() {
        return false;
    }
    let mut order: Vec<&Shoot> = shoots.iter().collect();
    order.sort_by_key(|s| std::cmp::Reverse(s.mtime));
    let srcs = |s: &Shoot| -> Vec<String> { s.exports.iter().chain(&s.raws).filter(|p| !p.online).map(|p| p.src.clone()).collect() };
    *NOT_KEPT.lock().unwrap() = None;
    DONE.store(0, Ordering::SeqCst);
    TOTAL.store(order.iter().map(|s| srcs(s).len()).sum(), Ordering::SeqCst);
    // les 3/4 des cœurs : l'interface reste fluide pendant la préparation ; six au plus, chacun occupe environ 170 Mo
    let threads = (std::thread::available_parallelism().map_or(4, |n| n.get()) * 3 / 4).clamp(1, 6);
    let Ok(pool) = rayon::ThreadPoolBuilder::new().num_threads(threads).build() else { return false };
    for shoot in order {
        pool.install(|| {
            srcs(shoot).par_iter().for_each(|rel| {
                // ce que l'on regarde passe d'abord
                while ASKED.load(Ordering::SeqCst) > 0 && wanted() {
                    std::thread::sleep(Duration::from_millis(20));
                }
                if !wanted() || not_kept().is_some() {
                    return;
                }
                // un décodeur qui panique sur un fichier abîmé ne doit pas arrêter les autres
                let _ = std::panic::catch_unwind(|| {
                    cached(root, cache, rel, 't');
                    if needs_screen(&ext(rel)) {
                        cached(root, cache, rel, 'v');
                    }
                });
                if wanted() {
                    DONE.fetch_add(1, Ordering::SeqCst);
                }
            })
        });
    }
    if wanted() && not_kept().is_some() {
        TOTAL.store(0, Ordering::SeqCst); // arrêtée en route : l'interface n'annonce plus rien
    }
    wanted()
}

/// Ménage en fin de préparation : retire du cache les images qui ne correspondent plus à aucune photo (fichier
/// ré-exporté, renommé ou supprimé, dossier déplacé), et ce qu'une écriture coupée a laissé (`.tmp`). Ne touche qu'aux noms
/// que `cache_file` fabrique, et jamais à une image faite depuis `since` (début de la préparation) : celle d'une photo arrivée
/// entre-temps reste.
/// Compte large : toutes les versions d'une photo (R, zoom) sont gardées. Rend le nombre d'images retirées.
/// shortcut: un sous-dossier illisible au moment de la lecture perd ses miniatures, refaites à la visite suivante
pub fn sweep(root: &Path, cache: &Path, shoots: &[Shoot], since: SystemTime) -> usize {
    let mut keep = HashSet::new();
    for p in shoots.iter().flat_map(|s| s.exports.iter().chain(&s.raws)) {
        for rel in p.files.values().chain([&p.src, &p.full]) {
            let path = root.join(rel);
            keep.extend(cache_file(cache, &path, rel, 't'));
            if needs_screen(&ext(rel)) {
                keep.extend(cache_file(cache, &path, rel, 'v'));
            }
        }
    }
    let mut removed = 0;
    for e in ours(cache) {
        let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < since);
        if old && !keep.contains(&e.path()) && fs::remove_file(e.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Les fichiers du cache que `cache_file` et `save_fitted` (`.tmp`) ont nommés : les seuls que Planche compte et efface.
fn ours(cache: &Path) -> impl Iterator<Item = fs::DirEntry> {
    let made = |name: &str| {
        let b = name.as_bytes();
        let made = b.len() >= 21 && matches!(b[0], b't' | b'v') && b[1..17].iter().all(u8::is_ascii_hexdigit) && b[17] == b'.';
        made && (b.len() == 21 && name.ends_with(".jpg") || name.ends_with(".tmp"))
    };
    fs::read_dir(cache).into_iter().flatten().flatten().filter(move |e| e.file_name().to_str().is_some_and(made))
}

/// Place prise par les miniatures et les versions écran, en octets.
pub fn cache_size(cache: &Path) -> u64 {
    ours(cache).filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
}

/// Vide le cache : `cached` refait chaque image quand on la regarde. Celle qu'un autre programme tient ouverte reste.
pub fn clear(cache: &Path) {
    for e in ours(cache) {
        let _ = fs::remove_file(e.path());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raw::with_orientation;
    use image::{ImageFormat, Rgb, RgbImage};
    use std::fs;

    /// Dossier temporaire `<tmp>/planche-<nom>/{root,cache}`, vidé au départ.
    fn dirs(name: &str) -> (PathBuf, PathBuf) {
        let d = std::env::temp_dir().join(format!("planche-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("root/s")).unwrap();
        (d.join("root"), d.join("cache"))
    }

    fn encoded(w: u32, h: u32, f: ImageFormat) -> Vec<u8> {
        let mut b = Cursor::new(Vec::new());
        RgbImage::from_pixel(w, h, Rgb([200, 120, 40])).write_to(&mut b, f).unwrap();
        b.into_inner()
    }

    /// Faux RAW : en-tête TIFF, un IFD (orientation, offset, longueur), puis le JPEG.
    fn fake_arw(jpeg: &[u8], orientation: u16) -> Vec<u8> {
        let mut t = b"II*\0\x08\0\0\0\x03\0".to_vec();
        for (tag, typ, val) in [(0x0112u16, 3u16, orientation as u32), (0x0201, 4, 50), (0x0202, 4, jpeg.len() as u32)] {
            t.extend(tag.to_le_bytes());
            t.extend(typ.to_le_bytes());
            t.extend(1u32.to_le_bytes());
            t.extend(val.to_le_bytes());
        }
        t.extend([0u8; 4]);
        assert_eq!(t.len(), 50);
        t.extend(jpeg);
        t
    }

    /// Un seul essai de `prewarm` à la fois : son avancement et `NOT_KEPT` sont communs à toute l'application.
    fn alone() -> std::sync::MutexGuard<'static, ()> {
        static ALONE: Mutex<()> = Mutex::new(());
        ALONE.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn size_of(p: &Path) -> (u32, u32) {
        image::image_dimensions(p).unwrap()
    }

    #[test]
    fn rel_from_url_roundtrip() {
        assert_eq!(
            rel_from_url("/t/dub%C3%A9/jour%201/a%23b%25c.jpg"),
            Some(('t', "dubé/jour 1/a#b%c.jpg".to_string()))
        );
        assert_eq!(rel_from_url("/v/s/A.ARW"), Some(('v', "s/A.ARW".to_string())));
    }

    #[test]
    fn rel_from_url_rejects_parent() {
        for bad in ["/t/../x.jpg", "/t/a/..%2Fx.jpg", "/t/a%5C..%5Cx.jpg", "/t/C:/x.jpg", "/t//x.jpg", "/z/a.jpg", "/t/", "/t"] {
            assert_eq!(rel_from_url(bad), None, "{bad}");
        }
    }

    #[test]
    fn thumb_is_written_once() {
        let (root, cache) = dirs("once");
        fs::write(root.join("s/big.png"), encoded(2000, 1000, ImageFormat::Png)).unwrap();
        let t = cached(&root, &cache, "s/big.png", 't').unwrap();
        assert_eq!(size_of(&t), (800, 400));
        assert!(t.starts_with(&cache));
        let written = fs::metadata(&t).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert_eq!(cached(&root, &cache, "s/big.png", 't').unwrap(), t);
        assert_eq!(fs::metadata(&t).unwrap().modified().unwrap(), written);
    }

    #[test]
    fn png_gets_a_screen_version_from_the_same_decode() {
        let (root, cache) = dirs("screen");
        fs::write(root.join("s/big.png"), encoded(4000, 2000, ImageFormat::Png)).unwrap();
        cached(&root, &cache, "s/big.png", 't').unwrap();
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 2);
        assert_eq!(size_of(&cached(&root, &cache, "s/big.png", 'v').unwrap()), (2560, 1280));
    }

    #[test]
    fn small_image_is_not_enlarged() {
        let (root, cache) = dirs("small");
        fs::write(root.join("s/a.jpg"), encoded(300, 200, ImageFormat::Jpeg)).unwrap();
        assert_eq!(size_of(&cached(&root, &cache, "s/a.jpg", 't').unwrap()), (300, 200));
    }

    #[test]
    fn thumb_applies_exif_orientation() {
        let (root, cache) = dirs("exif");
        let p = root.join("s/a.jpg");
        fs::write(&p, with_orientation(encoded(400, 200, ImageFormat::Jpeg), 6)).unwrap();
        assert_eq!(image_dims(&p), Some((200, 400)));
        assert_eq!(size_of(&cached(&root, &cache, "s/a.jpg", 't').unwrap()), (200, 400));
    }

    #[test]
    fn thumb_keeps_the_color_profile() {
        // un export en Adobe RGB garde son profil, sinon ses couleurs ternissent dans la galerie
        use image::{ImageDecoder, ImageEncoder};
        let (root, cache) = dirs("icc");
        let profile: Vec<u8> = (0..400u32).map(|i| (i % 251) as u8).collect();
        let mut png = Vec::new();
        let mut enc = image::codecs::png::PngEncoder::new(&mut png);
        enc.set_icc_profile(profile.clone()).unwrap();
        let px = RgbImage::from_pixel(3000, 2000, Rgb([10, 200, 90]));
        enc.write_image(px.as_raw(), 3000, 2000, image::ExtendedColorType::Rgb8).unwrap();
        fs::write(root.join("s/a.png"), png).unwrap();
        for kind in ['t', 'v'] {
            let file = fs::File::open(cached(&root, &cache, "s/a.png", kind).unwrap()).unwrap();
            let mut dec = image::codecs::jpeg::JpegDecoder::new(std::io::BufReader::new(file)).unwrap();
            assert_eq!(dec.icc_profile().unwrap(), Some(profile.clone()), "{kind}");
        }
    }

    /// Les points invisibles d'un logo noir sont souvent noirs eux aussi : sans fond, il n'en resterait qu'un rectangle.
    #[test]
    fn a_transparent_image_gets_a_grey_backdrop() {
        let (root, cache) = dirs("alpha");
        let logo = image::RgbaImage::from_fn(300, 200, |x, _| image::Rgba([0, 0, 0, if x < 100 { 0 } else if x < 200 { 128 } else { 255 }]));
        logo.save(root.join("s/logo.png")).unwrap();
        logo.save(root.join("s/logo.webp")).unwrap();
        DynamicImage::from(logo).to_rgba16().save(root.join("s/logo16.png")).unwrap();
        for (rel, kind) in [("s/logo.png", 't'), ("s/logo.png", 'v'), ("s/logo16.png", 't'), ("s/logo.webp", 't')] {
            let shown = image::open(cached(&root, &cache, rel, kind).unwrap()).unwrap().to_luma8();
            for (x, grey) in [(50, 128u8), (150, 64), (250, 0)] {
                assert!(shown.get_pixel(x, 100).0[0].abs_diff(grey) < 4, "{rel} {kind} {x} : {:?}", shown.get_pixel(x, 100));
            }
        }
    }

    /// Un vieux scan daté de 1965 par son logiciel.
    #[test]
    fn a_file_dated_before_1970_has_its_thumb() {
        let (root, cache) = dirs("old");
        let p = root.join("s/a.jpg");
        fs::write(&p, encoded(300, 200, ImageFormat::Jpeg)).unwrap();
        let mut made = HashSet::new();
        for years in [5, 6] {
            let date = UNIX_EPOCH - Duration::from_secs(years * 31_536_000);
            fs::File::options().write(true).open(&p).unwrap().set_modified(date).unwrap();
            assert!(made.insert(cached(&root, &cache, "s/a.jpg", 't').unwrap()), "une autre date, une autre miniature");
        }
    }

    /// Ni TIFF, ni WebP à redresser : la photo ouverte et le zoom montrent alors la même image que la grille.
    #[test]
    fn what_a_browser_shows_wrong_is_served_as_a_jpeg() {
        let (root, cache) = dirs("foreign");
        let webp = |exif: Option<&[u8]>| {
            let mut out = Vec::new();
            let mut enc = image::codecs::webp::WebPEncoder::new_lossless(&mut out);
            if let Some(exif) = exif {
                enc.set_exif_metadata(exif.to_vec()).unwrap();
            }
            enc.write_image(&[90; 300 * 200 * 3], 300, 200, image::ExtendedColorType::Rgb8).unwrap();
            out
        };
        let upright = webp(None);
        fs::write(root.join("s/a.webp"), webp(Some(b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0"))).unwrap();
        fs::write(root.join("s/b.webp"), &upright).unwrap();
        fs::write(root.join("s/c.jpg"), encoded(300, 200, ImageFormat::Tiff)).unwrap();
        for kind in ['v', 'o'] {
            for (rel, dims) in [("s/a.webp", (200, 300)), ("s/c.jpg", (300, 200))] {
                let (mime, body) = respond(&root, &cache, kind, rel).unwrap();
                let img = image::load_from_memory_with_format(&body, ImageFormat::Jpeg).unwrap_or_else(|e| panic!("{rel} {kind} : {e}"));
                assert_eq!((mime, img.width(), img.height()), ("image/jpeg", dims.0, dims.1), "{rel} {kind}");
            }
            assert_eq!(respond(&root, &cache, kind, "s/b.webp").unwrap(), ("image/webp", upright.clone()));
        }
    }

    /// 45 Mpx en 16 bits, en une seule bande : 270 Mo à lire d'un bloc, puis autant une fois décodés.
    #[test]
    fn a_big_16_bit_tiff_in_one_strip_is_shown() {
        let (root, cache) = dirs("tiff16");
        let (w, h) = (8192u32, 5504u32);
        let mut t = b"II*\0\x08\0\0\0\x09\0".to_vec();
        for (tag, typ, count, val) in
            [(0x100u16, 4u16, 1u32, w), (0x101, 4, 1, h), (0x102, 3, 3, 122), (0x103, 3, 1, 1), (0x106, 3, 1, 2), (0x111, 4, 1, 128), (0x115, 3, 1, 3), (0x116, 4, 1, h), (0x117, 4, 1, w * h * 6)]
        {
            t.extend(tag.to_le_bytes());
            t.extend(typ.to_le_bytes());
            t.extend(count.to_le_bytes());
            t.extend(val.to_le_bytes());
        }
        t.extend([0, 0, 0, 0, 16, 0, 16, 0, 16, 0]);
        assert_eq!(t.len(), 128);
        let p = root.join("s/a.tif");
        fs::write(&p, t).unwrap();
        fs::File::options().write(true).open(&p).unwrap().set_len(128 + u64::from(w * h * 6)).unwrap();
        let shown = cached(&root, &cache, "s/a.tif", 'v').map(|p| size_of(&p));
        fs::remove_file(&p).unwrap();
        assert_eq!(shown, Some((2560, 1720)));
    }

    #[test]
    fn dims_of_a_big_jpeg_come_from_its_first_megabyte() {
        let (root, _) = dirs("big-jpeg");
        // du bruit, pour qu'un JPEG de 1500 × 1000 dépasse largement le mégaoctet
        let mut seed = 1u32;
        let noise = RgbImage::from_fn(1500, 1000, |_, _| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            Rgb([(seed >> 24) as u8, (seed >> 16) as u8, (seed >> 8) as u8])
        });
        let mut bytes = Cursor::new(Vec::new());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 95).encode_image(&noise).unwrap();
        let bytes = with_orientation(bytes.into_inner(), 6);
        assert!(bytes.len() > 2 << 20, "le fichier d'essai doit dépasser 2 Mo : {}", bytes.len());
        fs::write(root.join("s/big.jpg"), bytes).unwrap();
        assert_eq!(image_dims(&root.join("s/big.jpg")), Some((1000, 1500)), "dimensions redressées");
    }

    #[test]
    fn dims_of_a_file_whose_header_is_at_the_end_still_work() {
        // un TIFF range son répertoire après les pixels : au-delà du premier mégaoctet, il faut relire tout le fichier
        let (root, _) = dirs("big-tiff");
        let tiff = encoded(1000, 400, ImageFormat::Tiff);
        assert!(tiff.len() > 1 << 20);
        fs::write(root.join("s/big.tif"), tiff).unwrap();
        assert_eq!(image_dims(&root.join("s/big.tif")), Some((1000, 400)));
    }

    #[test]
    fn clearing_leaves_what_planche_did_not_make() {
        let (root, cache) = dirs("clear");
        fs::write(root.join("s/a.jpg"), encoded(900, 600, ImageFormat::Jpeg)).unwrap();
        let t = cached(&root, &cache, "s/a.jpg", 't').unwrap();
        let other = cache.join("vacances.jpg");
        fs::write(&other, "à quelqu'un").unwrap();
        assert_eq!(cache_size(&cache), fs::metadata(&t).unwrap().len());
        clear(&cache);
        assert_eq!((cache_size(&cache), t.exists(), other.exists()), (0, false, true));
        assert_eq!(cached(&root, &cache, "s/a.jpg", 't').unwrap(), t, "refaite à la demande");
        assert!(t.exists());
    }

    #[test]
    fn changed_file_gets_a_new_thumb() {
        let (root, cache) = dirs("changed");
        let p = root.join("s/a.jpg");
        fs::write(&p, encoded(300, 200, ImageFormat::Jpeg)).unwrap();
        let a = cached(&root, &cache, "s/a.jpg", 't').unwrap();
        fs::write(&p, encoded(200, 300, ImageFormat::Jpeg)).unwrap();
        let b = cached(&root, &cache, "s/a.jpg", 't').unwrap();
        assert_ne!(a, b);
        assert_eq!(size_of(&b), (200, 300));
    }

    #[test]
    fn raw_is_served_from_its_embedded_jpeg() {
        let (root, cache) = dirs("raw");
        let jpeg = encoded(1616, 1080, ImageFormat::Jpeg);
        fs::write(root.join("s/A.ARW"), fake_arw(&jpeg, 8)).unwrap();
        assert_eq!(size_of(&cached(&root, &cache, "s/A.ARW", 't').unwrap()), (535, 800));
        let (mime, body) = respond(&root, &cache, 'v', "s/A.ARW").unwrap();
        assert_eq!(mime, "image/jpeg");
        assert_eq!(body, with_orientation(jpeg, 8));
        assert_eq!(respond(&root, &cache, 't', "s/A.ARW").unwrap().0, "image/jpeg");
    }

    #[test]
    fn respond_serves_originals_and_screen_versions() {
        let (root, cache) = dirs("respond");
        let (jpg, png) = (encoded(300, 200, ImageFormat::Jpeg), encoded(3000, 2000, ImageFormat::Png));
        fs::write(root.join("s/a.jpg"), &jpg).unwrap();
        fs::write(root.join("s/b.png"), &png).unwrap();
        assert_eq!(respond(&root, &cache, 'v', "s/a.jpg").unwrap(), ("image/jpeg", jpg));
        assert_eq!(respond(&root, &cache, 'o', "s/b.png").unwrap(), ("image/png", png));
        let (mime, screen) = respond(&root, &cache, 'v', "s/b.png").unwrap();
        assert_eq!(mime, "image/jpeg");
        assert_eq!(image::load_from_memory(&screen).unwrap().width(), 2560);
    }

    #[test]
    fn respond_refuses_what_is_not_a_photo() {
        let (root, cache) = dirs("refuse");
        fs::write(root.join("s/notes.txt"), b"secret").unwrap();
        fs::write(root.join("s/bad.png"), b"pas une image").unwrap();
        fs::write(root.join("s/bad.ARW"), b"II*\0\x08\0\0\0").unwrap();
        fs::write(root.join("s/photo.txt"), encoded(30, 20, ImageFormat::Jpeg)).unwrap();
        assert!(respond(&root, &cache, 'o', "s/notes.txt").is_none() && respond(&root, &cache, 't', "s/photo.txt").is_none());
        assert!(respond(&root, &cache, 't', "s/bad.png").is_none());
        assert!(respond(&root, &cache, 'v', "s/bad.ARW").is_none());
        assert!(respond(&root, &cache, 't', "s/absent.jpg").is_none());
    }

    /// 74 octets qui annoncent 1 000 000 × 1 000 000 points : réserver la place d'une telle image ferme toute l'application,
    /// sans panique à rattraper.
    const BOMB: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\x0f\x42\x40\0\x0f\x42\x40\x08\x06\0\0\0\x5c\x6d\x38\x7d\0\0\0\x11IDAT\
        \x78\x9c\x63\x60\x18\x05\xa3\x60\x14\x0c\x77\0\0\x03\xe8\0\x01\xb3\xa6\xd3\x46\0\0\0\0IEND\xae\x42\x60\x82";

    #[test]
    fn an_image_too_big_to_decode_is_refused() {
        let (root, cache) = dirs("bomb");
        assert_eq!(BOMB.len(), 74);
        fs::write(root.join("s/a.png"), BOMB).unwrap();
        assert!(respond(&root, &cache, 't', "s/a.png").is_none() && respond(&root, &cache, 'v', "s/a.png").is_none());
        // un JPEG sain dont l'en-tête annonce 65500 × 65500, seul et dans un RAW
        let mut liar = encoded(64, 64, ImageFormat::Jpeg);
        let sof = liar.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
        liar[sof + 5..sof + 9].copy_from_slice(&[0xFF, 0xDC, 0xFF, 0xDC]);
        fs::write(root.join("s/b.jpg"), &liar).unwrap();
        fs::write(root.join("s/c.ARW"), fake_arw(&liar, 1)).unwrap();
        assert!(respond(&root, &cache, 't', "s/b.jpg").is_none() && respond(&root, &cache, 't', "s/c.ARW").is_none());
    }

    /// Une image absente veut toujours dire « illisible » : le cache qu'on ne peut pas écrire (disque plein) n'en est pas une.
    #[test]
    fn a_photo_shows_even_when_the_cache_cannot_be_written() {
        let _alone = alone();
        let (root, cache) = dirs("full-disk");
        fs::write(&cache, b"un fichier a la place du dossier").unwrap();
        fs::write(root.join("s/a.png"), encoded(3000, 2000, ImageFormat::Png)).unwrap();
        fs::write(root.join("s/bad.png"), b"pas une image").unwrap();
        let width = |kind| image::load_from_memory(&respond(&root, &cache, kind, "s/a.png").unwrap().1).unwrap().width();
        assert_eq!((width('t'), width('v')), (800, 2560));
        assert!(respond(&root, &cache, 't', "s/bad.png").is_none());
    }

    #[test]
    fn many_requests_at_once_all_get_their_image() {
        let (root, cache) = dirs("ondemand");
        for i in 0..12 {
            fs::write(root.join(format!("s/{i}.jpg")), encoded(1200, 800, ImageFormat::Jpeg)).unwrap();
        }
        // comme l'interface : chaque vignette demandée dans son propre thread, deux fois la même image
        let made: Vec<_> = std::thread::scope(|sc| {
            let (root, cache) = (&root, &cache);
            let asks: Vec<_> = (0..24).map(|i| sc.spawn(move || cached(root, cache, &format!("s/{}.jpg", i % 12), 't'))).collect();
            asks.into_iter().map(|a| a.join().unwrap()).collect()
        });
        assert!(made.iter().all(|m| m.as_ref().is_some_and(|p| p.exists())));
        assert_eq!(fs::read_dir(&cache).unwrap().filter(|e| e.as_ref().unwrap().path().extension().unwrap() == "jpg").count(), 12);
    }

    #[test]
    fn sweep_removes_only_old_images_of_photos_that_are_gone() {
        let (root, cache) = dirs("sweep");
        fs::write(root.join("s/A.png"), encoded(3000, 2000, ImageFormat::Png)).unwrap();
        fs::write(root.join("s/B.jpg"), encoded(1200, 800, ImageFormat::Jpeg)).unwrap();
        fs::write(root.join("s/C.ARW"), fake_arw(&encoded(1616, 1080, ImageFormat::Jpeg), 1)).unwrap(); // un shooting a des RAW
        let shoots = || crate::scan::build_shoots(&root, &crate::scan::walk(&root).0);
        let keep: Vec<_> = ["s/A.png", "s/B.jpg"].iter().map(|r| cached(&root, &cache, r, 't').unwrap()).collect();
        let screen = cached(&root, &cache, "s/A.png", 'v').unwrap();
        // B ré-exporté : nouvelle miniature, l'ancienne est orpheline
        let before = cached(&root, &cache, "s/B.jpg", 't').unwrap();
        fs::write(root.join("s/B.jpg"), encoded(1300, 800, ImageFormat::Jpeg)).unwrap();
        let after = cached(&root, &cache, "s/B.jpg", 't').unwrap();
        assert_ne!(before, after);
        // fichiers étrangers au cache, et une image orpheline mais toute récente
        fs::write(cache.join("notes.txt"), b"a moi").unwrap();
        fs::write(cache.join("rapport.tmp"), b"a moi").unwrap();
        let cut = cache.join("t0123456789abcdef.ThreadId(3).tmp"); // Planche arrêtée pendant une écriture
        fs::write(&cut, b"x").unwrap();
        let recent = cache.join("tfedcba9876543210.jpg");
        fs::write(&recent, b"x").unwrap();
        let since = SystemTime::now() - std::time::Duration::from_secs(60);
        let age = |p: &Path| fs::File::options().write(true).open(p).unwrap().set_modified(since - std::time::Duration::from_secs(3600)).unwrap();
        for p in fs::read_dir(&cache).unwrap() {
            let p = p.unwrap().path();
            if p != recent {
                age(&p);
            }
        }
        assert_eq!(sweep(&root, &cache, &shoots(), since), 2);
        assert!(!before.exists(), "miniature de l'ancien export retirée");
        assert!(!cut.exists(), "reste d'une écriture coupée retiré");
        for p in [&keep[0], &screen, &after, &recent] {
            assert!(p.exists(), "gardé : {}", p.display());
        }
        assert!(cache.join("notes.txt").exists() && cache.join("rapport.tmp").exists());
        // dossier supprimé du disque : tout son lot part, sauf l'image récente
        fs::remove_dir_all(root.join("s")).unwrap();
        assert_eq!(sweep(&root, &cache, &shoots(), since), 3);
        assert!(recent.exists());
        assert_eq!(sweep(&root, &cache, &[], since), 0, "rien de plus");
    }

    #[test]
    fn prewarm_prepares_every_photo_and_counts() {
        let _alone = alone();
        let (root, cache) = dirs("prewarm");
        fs::write(root.join("s/A.ARW"), fake_arw(&encoded(1616, 1080, ImageFormat::Jpeg), 1)).unwrap();
        fs::write(root.join("s/A.png"), encoded(3000, 2000, ImageFormat::Png)).unwrap();
        fs::write(root.join("s/bad.png"), b"pas une image").unwrap();
        let shoots = crate::scan::build_shoots(&root, &crate::scan::walk(&root).0);
        // dossier abandonné avant même le départ : rien n'est fait ; en route : on s'arrête là
        assert!(!prewarm(&root, &cache, &shoots, || false) && !cache.exists());
        let asked = AtomicUsize::new(0);
        assert!(!prewarm(&root, &cache, &shoots, || asked.fetch_add(1, Ordering::SeqCst) == 0));
        assert_eq!((DONE.load(Ordering::SeqCst), cache.exists()), (0, false));
        assert!(prewarm(&root, &cache, &shoots, || true));
        assert_eq!((DONE.load(Ordering::SeqCst), TOTAL.load(Ordering::SeqCst)), (3, 3));
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 3); // miniature RAW, miniature + version écran du PNG
    }

    #[test]
    fn prewarm_leaves_photos_that_are_only_online() {
        let _alone = alone();
        let (root, cache) = dirs("online");
        for f in ["s/a.jpg", "s/b.jpg"] {
            fs::write(root.join(f), encoded(300, 200, ImageFormat::Jpeg)).unwrap();
        }
        let mut shoots = crate::scan::build_shoots(&root, &crate::scan::walk(&root).0);
        shoots[0].exports[0].online = true;
        assert!(prewarm(&root, &cache, &shoots, || true));
        assert_eq!((DONE.load(Ordering::SeqCst), TOTAL.load(Ordering::SeqCst)), (1, 1));
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 1);
    }

    #[test]
    fn prewarm_stops_when_nothing_can_be_kept() {
        let _alone = alone();
        let (root, cache) = dirs("refused");
        fs::write(&cache, b"un fichier a la place du dossier").unwrap();
        for i in 0..200 {
            fs::write(root.join(format!("s/{i}.jpg")), encoded(30, 20, ImageFormat::Jpeg)).unwrap();
        }
        let shoots = crate::scan::build_shoots(&root, &crate::scan::walk(&root).0);
        assert!(prewarm(&root, &cache, &shoots, || true), "le ménage peut encore libérer de la place");
        assert!(not_kept().is_some());
        assert!(DONE.load(Ordering::SeqCst) < 100, "les autres photos ne sont pas décodées pour rien");
        assert_eq!(TOTAL.load(Ordering::SeqCst), 0);
        // le lancement suivant, une fois la place faite, repart de zéro
        fs::remove_file(&cache).unwrap();
        assert!(prewarm(&root, &cache, &shoots, || true) && not_kept().is_none());
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 200);
    }

    #[test]
    fn a_failed_write_leaves_nothing_behind() {
        let _alone = alone();
        let (root, cache) = dirs("leftover");
        fs::write(root.join("s/a.jpg"), encoded(30, 20, ImageFormat::Jpeg)).unwrap();
        // un dossier porte déjà le nom de la miniature : l'écriture réussit, le renommage non
        let dest = cache_file(&cache, &root.join("s/a.jpg"), "s/a.jpg", 't').unwrap();
        fs::create_dir_all(dest.join("x")).unwrap();
        assert!(save_fitted(&DynamicImage::new_rgb8(30, 20), &None, 't', &cache, &dest).is_none());
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 1);
    }

    #[test]
    fn raw_thumbs_do_not_wait_behind_heavy_ones_and_prewarm_lets_them_pass() {
        let _alone = alone();
        let (root, cache) = dirs("queues");
        fs::write(root.join("s/a.jpg"), encoded(300, 200, ImageFormat::Jpeg)).unwrap();
        let shoots = crate::scan::build_shoots(&root, &crate::scan::walk(&root).0);
        let (started, served) = (AtomicUsize::new(0), AtomicUsize::new(0));
        std::thread::scope(|sc| {
            // plus de longues demandes que la file des images lourdes n'a de fils
            for _ in 0..8 {
                sc.spawn(|| {
                    a_few_at_once(false, || {
                        started.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(500));
                        served.fetch_add(1, Ordering::SeqCst);
                    })
                });
            }
            while started.load(Ordering::SeqCst) < 2 {
                std::thread::sleep(Duration::from_millis(5));
            }
            a_few_at_once(true, || ());
            assert_eq!(served.load(Ordering::SeqCst), 0, "le RAW est passé sans attendre");
            assert!(prewarm(&root, &cache, &shoots, || true));
            assert_eq!(served.load(Ordering::SeqCst), 8, "la préparation a attendu que les demandes soient servies");
        });
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 1);
    }
}
