//! Lit dans un RAW les JPEG déjà rangés par le boîtier : aucun développement.
//! Conteneurs : TIFF (ARW, CR2, DNG, NEF, PEF, et à un détail près ORF et RW2), RAF (Fujifilm), CR3 (Canon, boîtes ISO).
//! Ces fichiers peuvent venir d'inconnus : aucune adresse ni longueur lue dedans n'est crue sur parole.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

pub struct RawInfo {
    pub orientation: u16,
    pub date: Option<String>,
    /// (offset, longueur) des JPEG contenus, du plus léger au plus lourd
    pub previews: Vec<(u64, u64)>,
    /// Taille de la vraie photo, dont les aperçus peuvent être une réduction ; `None` si le fichier ne la dit pas.
    pub full: Option<(u32, u32)>,
    /// Date du premier IFD (0x132) : un logiciel qui réécrit la photo y met la sienne.
    modified: Option<String>,
    /// Programme qui a écrit le fichier (0x131) : celui du boîtier, ou un logiciel de retouche.
    software: Option<String>,
}

/// Une date que l'appareil a vraiment écrite. Des zéros ou des blancs (horloge jamais réglée, date vidée par un logiciel) sont les
/// mêmes sur toute une séance, qui passerait pour une seule rafale.
fn real_date(date: &String) -> bool {
    let n: Option<Vec<u32>> = date.split(|c: char| !c.is_ascii_digit()).map(|x| x.parse().ok()).collect();
    date.len() == 19 && matches!(n.as_deref(), Some([1..=9999, 1..=12, 1..=31, 0..=23, 0..=59, 0..=59]))
}

/// Aperçus, orientation et date d'un RAW, reconnu à ses premiers octets.
pub fn parse<R: Read + Seek>(r: &mut R) -> Option<RawInfo> {
    let head = read_at(r, 0, 12)?;
    let mut info = if head.starts_with(b"FUJIFILM") {
        raf(r)?
    } else if &head[4..] == CR3 {
        cr3(r)?
    } else {
        tiff(r)?
    };
    info.previews.sort_by_key(|p| p.1);
    Some(info)
}

/// Fujifilm : place et longueur du JPEG à l'octet 84. Le RAF n'a pas d'EXIF à lui, tout est dans ce JPEG.
fn raf<R: Read + Seek>(r: &mut R) -> Option<RawInfo> {
    let h = read_at(r, 84, 12)?;
    let (at, len) = (be(&h[..4]), be(&h[4..8]));
    let info = tiff(&mut jpeg_tiff(Based { r: &mut *r, base: at })?)?;
    Some(RawInfo { previews: vec![(at, len)], full: raf_size(r, be(&h[8..])), ..info })
}

/// Taille de la photo d'un RAF, dans sa table de réglages : (balise, longueur, valeur) ; 0x111 = hauteur, largeur.
fn raf_size<R: Read + Seek>(r: &mut R, table: u64) -> Option<(u32, u32)> {
    let mut at = table + 4;
    for _ in 0..be(&read_at(r, table, 4)?).min(64) {
        let e = read_at(r, at, 8)?;
        if be(&e[..2]) == 0x111 {
            return Some((be(&e[6..]) as u32, be(&e[4..6]) as u32));
        }
        at += 4 + be(&e[2..4]);
    }
    None
}

const CR3: &[u8] = b"ftypcrx ";
/// Boîtes `uuid` d'un CR3 : les réglages, et l'aperçu de 1620 points.
const CANON: &[u8] = b"\x85\xc0\xb6\x87\x82\x0f\x11\xe0\x81\x11\xf4\xce\x46\x2b\x6a\x48";
const CANON_PREVIEW: &[u8] = b"\xea\xf4\x2b\x5e\x1c\x98\x4b\x88\xb9\xfb\xb7\xdc\x40\x6e\x4d\x16";

/// Canon CR3 : l'EXIF est coupé en petits TIFF (CMT1 : premier répertoire, CMT2 : réglages) ; le JPEG pleine taille est la
/// première piste, celui de 1620 points est dans PRVW.
fn cr3<R: Read + Seek>(r: &mut R) -> Option<RawInfo> {
    let all = (0, r.seek(SeekFrom::End(0)).ok()?);
    let (base, _) = find_box(r, all, &[b"moov", CANON, b"CMT1"])?;
    let mut info = tiff(&mut Based { r: &mut *r, base })?;
    info.previews.clear();
    if let Some(track) = find_box(r, all, &[b"moov", b"trak", b"mdia", b"minf", b"stbl"]) {
        if let (Some((len, _)), Some((at, _))) = (find_box(r, track, &[b"stsz"]), find_box(r, track, &[b"co64"])) {
            info.previews.push((be(&read_at(r, at + 8, 8)?), be(&read_at(r, len + 12, 4)?)));
        }
    }
    if let Some((at, end)) = find_box(r, all, &[CANON_PREVIEW]) {
        if let Some((at, _)) = find_box(r, (at + 8, end), &[b"PRVW"]) {
            info.previews.push((at + 16, be(&read_at(r, at + 12, 4)?)));
        }
    }
    // en HDR PQ, le boîtier range du HEVC à la place du JPEG
    info.previews.retain(|p| is_jpeg(r, p.0));
    Some(info)
}

/// Contenu (début, fin) de la première boîte trouvée en descendant `path` dans un fichier ISO. Un nom de 16 octets désigne
/// une boîte `uuid`.
fn find_box<R: Read + Seek>(r: &mut R, (mut at, end): (u64, u64), path: &[&[u8]]) -> Option<(u64, u64)> {
    let (want, rest) = path.split_first()?;
    // un vrai CR3 a moins de vingt boîtes par niveau
    for _ in 0..256 {
        if end.saturating_sub(at) < 8 {
            return None;
        }
        let h = read_at(r, at, 8)?;
        let (mut len, mut inside) = (be(&h[..4]), at + 8);
        if len == 1 {
            len = be(&read_at(r, inside, 8)?);
            inside += 8;
        }
        // une boîte ne déborde pas de celle qui la contient
        let next = at.saturating_add(len).min(end);
        if next < inside {
            return None;
        }
        let uuid = want.len() == 16;
        if if uuid { &h[4..] == b"uuid" && read_at(r, inside, 16)? == *want } else { h[4..] == **want } {
            let found = (inside + if uuid { 16 } else { 0 }, next);
            return if rest.is_empty() { Some(found) } else { find_box(r, found, rest) };
        }
        at = next;
    }
    None
}

fn be(b: &[u8]) -> u64 {
    b.iter().fold(0, |n, &x| n << 8 | x as u64)
}

/// Un JPEG affichable commence ici, et non des données de capteur (souvent rangées en JPEG sans perte).
fn is_jpeg<R: Read + Seek>(r: &mut R, at: u64) -> bool {
    r.seek(SeekFrom::Start(at)).is_ok() && jpeg_dims(r).is_some()
}

/// Olympus et OM System : l'aperçu n'est décrit que dans la note du fabricant, dont les adresses partent d'elle-même.
fn olympus<R: Read + Seek>(r: &mut R, exif_at: u64, le: bool) -> Option<(u64, u64)> {
    let find = |ifd: &[u8], tag| find_tag(ifd, tag, le).map(|e| u32_at(&e[8..], le) as u64);
    let note = find(&ifd_entries(r, exif_at, le)?, 0x927C)?;
    let head = read_at(r, note, 10)?;
    let start = if head.starts_with(b"OLYMPUS\0") { 12 } else if head.starts_with(b"OM SYSTEM\0") { 16 } else { return None };
    let settings = note + find(&ifd_entries(r, note + start, le)?, 0x2020)?;
    let ifd = ifd_entries(r, settings, le)?;
    Some((note + find(&ifd, 0x0101)?, find(&ifd, 0x0102)?))
}

/// Deuxième mot de l'en-tête : TIFF, Olympus (`RO`, `RS`), Panasonic (`U`).
const MAGIC: [u16; 4] = [42, 0x4F52, 0x5352, 0x55];

/// Parcourt les répertoires TIFF (IFD0, sous-IFD, IFD suivants) à la recherche des JPEG : balises 0x201 (adresse) et 0x202
/// (longueur) ; bande unique 0x111 et 0x117, pour CR2 et DNG ; 0x2E ou 0x127, pour Panasonic.
/// Orientation (0x112) et date (0x9003, à défaut 0x132) : celles du premier IFD.
fn tiff<R: Read + Seek>(r: &mut R) -> Option<RawInfo> {
    let head = read_at(r, 0, 8)?;
    let le = match &head[..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_ = |b: &[u8]| if le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) };
    let u32_ = |b: &[u8]| {
        let b = [b[0], b[1], b[2], b[3]];
        if le { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) }
    };
    let magic = u16_(&head[2..]);
    if !MAGIC.contains(&magic) {
        return None;
    }

    let mut info = RawInfo { orientation: 1, date: None, previews: Vec::new(), full: None, modified: None, software: None };
    let mut exif_at = 0;
    // la vraie taille, du plus au moins sûr : recadrage par défaut (0xC620), EXIF (0xA002), plus grande image annoncée (0x100)
    let (mut crop, mut largest) = (None, (0u32, 0u32));
    let mut todo = vec![u32_(&head[4..]) as u64];
    let mut seen = Vec::new();
    while let Some(off) = todo.pop() {
        // un fichier abîmé peut boucler sur lui-même : chaque IFD une seule fois, 32 au plus
        if off == 0 || seen.contains(&off) || seen.len() >= 32 {
            continue;
        }
        let first = seen.is_empty();
        seen.push(off);
        let mut ifd = || -> Option<Vec<u8>> {
            r.seek(SeekFrom::Start(off)).ok()?;
            let mut n = [0u8; 2];
            r.read_exact(&mut n).ok()?;
            let mut buf = vec![0u8; u16_(&n) as usize * 12 + 4];
            r.read_exact(&mut buf).ok()?;
            Some(buf)
        };
        let Some(buf) = ifd() else {
            if first {
                return None;
            }
            continue;
        };
        let (entries, next) = buf.split_at(buf.len() - 4);
        let (mut jpeg_at, mut jpeg_len, mut date_at) = (0u64, 0u64, 0u64);
        let (mut strip_at, mut strip_len, mut packed) = (0u64, 0u64, 0u16);
        let mut size = (0u32, 0u32);
        let mut software = None;
        let mut sides = [0u32; 4]; // Panasonic : bords haut, gauche, bas et droit de la photo sur le capteur
        for e in entries.chunks_exact(12) {
            let (count, value) = (u32_(&e[4..]), u32_(&e[8..]) as u64);
            match u16_(e) {
                0x002E if magic == 0x55 && first => (jpeg_at, jpeg_len) = (value, count as u64),
                0x0127 if magic == 0x55 && first => (strip_at, strip_len, packed) = (value, count as u64, 7),
                0x0004..=0x0007 if magic == 0x55 && first => sides[u16_(e) as usize - 4] = u16_(&e[8..]) as u32,
                0x0100 => size.0 = whole(e, le),
                0x0101 => size.1 = whole(e, le),
                0xC620 if count == 2 => crop = crop.or_else(|| pair(r, e, le)),
                0x0131 if first => software = Some((u16_(&e[2..]), count, value as u32)),
                0x0103 => packed = u16_(&e[8..]),
                0x0111 if count == 1 => strip_at = value,
                0x0117 if count == 1 => strip_len = value,
                0x8769 if first => exif_at = value,
                0x0201 => jpeg_at = value,
                0x0202 => jpeg_len = value,
                0x0112 if first => info.orientation = u16_(&e[8..]),
                0x0132 if first && count >= 19 => date_at = value,
                0x014a if count == 1 => todo.push(value),
                0x014a if count <= 16 => {
                    let mut offs = vec![0u8; count as usize * 4];
                    if r.seek(SeekFrom::Start(value)).is_ok() && r.read_exact(&mut offs).is_ok() {
                        todo.extend(offs.chunks_exact(4).map(|c| u32_(c) as u64));
                    }
                }
                _ => {}
            }
        }
        if jpeg_at > 0 && jpeg_len > 0 {
            info.previews.push((jpeg_at, jpeg_len));
        }
        // 6 et 7 : la bande est en JPEG ; un ARW décrit le même aperçu des deux façons
        if matches!(packed, 6 | 7) && strip_len > 0 && strip_at != jpeg_at && is_jpeg(r, strip_at) {
            info.previews.push((strip_at, strip_len));
        }
        if date_at > 0 {
            info.modified = read_at(r, date_at, 19).and_then(|d| String::from_utf8(d).ok());
        }
        if let Some((typ, count, value)) = software {
            info.software = ascii(r, typ, count, value);
        }
        let [top, left, bottom, right] = sides;
        for size in [size, (right.saturating_sub(left), bottom.saturating_sub(top))] {
            // en 64 bits : un fichier abîmé annonce n'importe quoi
            if u64::from(size.0) * u64::from(size.1) > u64::from(largest.0) * u64::from(largest.1) {
                largest = size;
            }
        }
        todo.push(u32_(next) as u64);
    }
    if matches!(magic, 0x4F52 | 0x5352) {
        info.previews.extend(olympus(r, exif_at, le).filter(|p| is_jpeg(r, p.0)));
    }
    // un logiciel qui réécrit le fichier (DNG de Lightroom) change la date du premier répertoire : la prise de vue prime
    let exif = if exif_at > 0 { ifd_entries(r, exif_at, le) } else { None }.unwrap_or_default();
    let shot = find_tag(&exif, 0x9003, le)
        .and_then(|e| ascii(r, u16_at(&e[2..], le), u32_at(&e[4..], le), u32_at(&e[8..], le)))
        .filter(real_date);
    info.date = shot.or_else(|| info.modified.clone().filter(real_date));
    let side = |tag| find_tag(&exif, tag, le).map_or(0, |e| whole(e, le));
    // shortcut: Olympus ne donne ici que le capteur, 16 points plus large que la photo
    info.full = crop.into_iter().chain([(side(0xA002), side(0xA003)), largest]).find(|s| s.0 > 0 && s.1 > 0);
    Some(info)
}

/// Nombre entier, écrit sur 2 ou 4 octets.
fn whole(e: &[u8], le: bool) -> u32 {
    if u16_at(&e[2..], le) == 3 { u16_at(&e[8..], le) as u32 } else { u32_at(&e[8..], le) }
}

/// Deux nombres : dans l'entrée s'ils font 2 octets chacun, sinon rangés ailleurs, en entiers ou en fractions.
fn pair<R: Read + Seek>(r: &mut R, e: &[u8], le: bool) -> Option<(u32, u32)> {
    let at = u32_at(&e[8..], le) as u64;
    match u16_at(&e[2..], le) {
        3 => Some((u16_at(&e[8..], le) as u32, u16_at(&e[10..], le) as u32)),
        4 => read_at(r, at, 8).map(|b| (u32_at(&b, le), u32_at(&b[4..], le))),
        5 => read_at(r, at, 16).map(|b| (u32_at(&b, le) / u32_at(&b[4..], le).max(1), u32_at(&b[8..], le) / u32_at(&b[12..], le).max(1))),
        _ => None,
    }
}

pub fn read_raw(path: &Path) -> Option<RawInfo> {
    parse(&mut BufReader::new(File::open(path).ok()?))
}

/// Réglages de prise de vue, lus dans le répertoire EXIF (renvoi 0x8769 du premier IFD) : de quoi comprendre
/// un flou ou du bruit. Un champ absent ou nul (ouverture d'un objectif manuel) reste vide.
#[derive(Debug, Default, PartialEq, serde::Serialize)]
pub struct Exif {
    /// temps de pose, en secondes
    pub exposure: Option<f64>,
    pub aperture: Option<f64>,
    pub iso: Option<u32>,
    /// focale réelle, en mm
    pub focal: Option<f64>,
    pub lens: Option<String>,
    /// « 2026:11:13 22:05:10 »
    pub date: Option<String>,
}

fn u16_at(b: &[u8], le: bool) -> u16 {
    if le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) }
}

fn u32_at(b: &[u8], le: bool) -> u32 {
    let b = [b[0], b[1], b[2], b[3]];
    if le { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) }
}

/// Les entrées (12 octets chacune) d'un IFD ; 256 au plus, un fichier abîmé n'en annonce pas 65 535.
fn ifd_entries<R: Read + Seek>(r: &mut R, off: u64, le: bool) -> Option<Vec<u8>> {
    r.seek(SeekFrom::Start(off)).ok()?;
    let mut n = [0u8; 2];
    r.read_exact(&mut n).ok()?;
    let mut buf = vec![0u8; (u16_at(&n, le) as usize).min(256) * 12];
    r.read_exact(&mut buf).ok()?;
    Some(buf)
}

fn find_tag(ifd: &[u8], tag: u16, le: bool) -> Option<&[u8]> {
    ifd.chunks_exact(12).find(|e| u16_at(e, le) == tag)
}

fn read_at<R: Read + Seek>(r: &mut R, off: u64, len: usize) -> Option<Vec<u8>> {
    let mut b = vec![0u8; len];
    r.seek(SeekFrom::Start(off)).ok()?;
    r.read_exact(&mut b).ok()?;
    Some(b)
}

/// Fraction non signée (type 5), rangée hors de l'entrée ; `None` si nulle.
fn rational<R: Read + Seek>(r: &mut R, typ: u16, value: u32, le: bool) -> Option<f64> {
    let b = (typ == 5).then(|| read_at(r, value as u64, 8))??;
    let (n, d) = (u32_at(&b, le), u32_at(&b[4..], le));
    (n > 0 && d > 0).then(|| n as f64 / d as f64)
}

/// Texte (type 2) de plus de 4 octets, donc rangé hors de l'entrée ; zéros et blancs de fin retirés.
fn ascii<R: Read + Seek>(r: &mut R, typ: u16, count: u32, value: u32) -> Option<String> {
    let b = (typ == 2 && (5..=128).contains(&count)).then(|| read_at(r, value as u64, count as usize))??;
    let s = String::from_utf8_lossy(&b).trim_end_matches(['\0', ' ']).to_string();
    // objectif manuel ou non reconnu : Sony écrit « ---- »
    (!s.is_empty() && !s.chars().all(|c| c == '-')).then_some(s)
}

/// Lit les réglages dans un conteneur TIFF : un RAW, un TIFF, ou le bloc EXIF d'un JPEG (voir `Based`).
fn exif<R: Read + Seek>(r: &mut R) -> Option<Exif> {
    let head = read_at(r, 0, 8)?;
    let le = match &head[..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    if !MAGIC.contains(&u16_at(&head[2..], le)) {
        return None;
    }
    let first = u32_at(&head[4..], le) as u64;
    let ifd0 = ifd_entries(r, first, le)?;
    // sans renvoi mais avec un temps de pose : ce premier répertoire est déjà celui des réglages (CMT2 d'un CR3)
    let at = match find_tag(&ifd0, 0x8769, le) {
        Some(e) => u32_at(&e[8..], le) as u64,
        None => find_tag(&ifd0, 0x829A, le).map(|_| first)?,
    };
    let mut out = Exif::default();
    let (mut iso, mut index) = (None, None);
    for e in ifd_entries(r, at, le)?.chunks_exact(12) {
        let (typ, count, value) = (u16_at(&e[2..], le), u32_at(&e[4..], le), u32_at(&e[8..], le));
        match u16_at(e, le) {
            0x829A => out.exposure = rational(r, typ, value, le),
            0x829D => out.aperture = rational(r, typ, value, le),
            0x920A => out.focal = rational(r, typ, value, le),
            0x8827 if typ == 3 => iso = Some(u16_at(&e[8..], le) as u32),
            // au-delà de 65 535 ISO, la balise ci-dessus plafonne ; l'indice d'exposition recommandé prend le relais
            0x8832 if typ == 4 => index = Some(value),
            0x9003 => out.date = ascii(r, typ, count, value).filter(real_date),
            0xA434 => out.lens = ascii(r, typ, count, value),
            _ => {}
        }
    }
    out.iso = match iso {
        Some(65535) | None => index.or(iso),
        _ => iso,
    }
    .filter(|&v| v > 0);
    Some(out)
}

/// Un lecteur dont la position 0 est `base` : le TIFF rangé dans un JPEG compte ses renvois depuis son propre début.
struct Based<R> {
    r: R,
    base: u64,
}

impl<R: Read> Read for Based<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.r.read(buf)
    }
}

impl<R: Seek> Seek for Based<R> {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let pos = match pos {
            SeekFrom::Start(n) => SeekFrom::Start(self.base.checked_add(n).ok_or(std::io::ErrorKind::InvalidInput)?),
            other => other,
        };
        Ok(self.r.seek(pos)?.saturating_sub(self.base))
    }
}

/// Segments lus au plus dans l'en-tête d'un JPEG : un vrai en a quelques dizaines, un fichier abîmé des millions de vides.
const SEGMENTS: usize = 1000;

fn jpeg_exif<R: Read + Seek>(r: R) -> Option<Exif> {
    exif(&mut jpeg_tiff(r)?)
}

/// Le petit TIFF rangé dans le bloc EXIF d'un JPEG (segment APP1 « Exif\0\0 »), cherché avant le début de l'image.
fn jpeg_tiff<R: Read + Seek>(mut r: R) -> Option<Based<R>> {
    let mut b = [0u8; 4];
    r.seek(SeekFrom::Start(0)).ok()?;
    r.read_exact(&mut b[..2]).ok()?;
    if b[..2] != [0xFF, 0xD8] {
        return None;
    }
    for _ in 0..SEGMENTS {
        r.read_exact(&mut b).ok()?;
        let len = u16::from_be_bytes([b[2], b[3]]) as u64;
        if b[0] != 0xFF || matches!(b[1], 0xD9 | 0xDA) || len < 2 {
            return None;
        }
        let start = r.stream_position().ok()?;
        if b[1] == 0xE1 && len >= 8 {
            let mut id = [0u8; 6];
            r.read_exact(&mut id).ok()?;
            if &id == b"Exif\0\0" {
                return Some(Based { r, base: start + 6 });
            }
        }
        r.seek(SeekFrom::Start(start + len - 2)).ok()?;
    }
    None
}

/// Réglages de prise de vue d'une photo ; rien pour PNG et WebP.
pub fn read_exif(path: &Path) -> Option<Exif> {
    exif_of(BufReader::new(File::open(path).ok()?))
}

fn exif_of<R: Read + Seek>(mut r: R) -> Option<Exif> {
    let head = read_at(&mut r, 0, 12)?;
    let base = if head.starts_with(b"FUJIFILM") || head.starts_with(b"IIU\0") {
        // Fujifilm n'a que l'EXIF de son JPEG, et celui de Panasonic n'a pas les ISO : son JPEG est complet
        let (at, _) = *parse(&mut r)?.previews.last()?;
        return jpeg_exif(Based { r, base: at });
    } else if head.starts_with(&[0xFF, 0xD8]) {
        return jpeg_exif(r);
    } else if &head[4..] == CR3 {
        let all = (0, r.seek(SeekFrom::End(0)).ok()?);
        find_box(&mut r, all, &[b"moov", CANON, b"CMT2"])?.0
    } else {
        0
    };
    exif(&mut Based { r, base })
}

/// Largeur et hauteur d'un JPEG, en sautant de segment en segment jusqu'à l'en-tête d'image (SOF). `None` s'il n'est pas de
/// ceux qu'un navigateur affiche : sans perte (C3, données de capteur d'un CR2 ou d'un DNG) ou en 12 bits.
pub fn jpeg_dims<R: Read + Seek>(r: &mut R) -> Option<(u32, u32)> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b[..2]).ok()?;
    if b[..2] != [0xFF, 0xD8] {
        return None;
    }
    for _ in 0..SEGMENTS {
        r.read_exact(&mut b).ok()?;
        let len = u16::from_be_bytes([b[2], b[3]]) as i64;
        match (b[0], b[1]) {
            (0xFF, 0xC0..=0xC2) => {
                let mut s = [0u8; 5];
                r.read_exact(&mut s).ok()?;
                let (w, h) = (u16::from_be_bytes([s[3], s[4]]) as u32, u16::from_be_bytes([s[1], s[2]]) as u32);
                return (s[0] == 8 && w > 0 && h > 0).then_some((w, h));
            }
            (0xFF, 0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF | 0xD9 | 0xDA) | (0..=0xFE, _) => return None,
            _ if len < 2 => return None,
            _ => r.seek(SeekFrom::Current(len - 2)).ok()?,
        };
    }
    None
}

/// Dimensions de l'aperçu à l'affichage (largeur et hauteur échangées si la photo est verticale), heure de prise de vue et
/// dimensions de la vraie photo, lues en une seule ouverture du fichier.
pub fn raw_meta(path: &Path) -> Option<((u32, u32), Option<String>, Option<(u32, u32)>)> {
    let mut f = BufReader::new(File::open(path).ok()?);
    let info = parse(&mut f)?;
    f.seek(SeekFrom::Start(info.previews.last()?.0)).ok()?;
    let dims = jpeg_dims(&mut f)?;
    let turned = |(w, h)| if info.orientation >= 5 { (h, w) } else { (w, h) };
    Some((turned(dims), info.date, info.full.map(turned)))
}

/// `jpeg` est-il celui que l'appareil a écrit en même temps que `raw`, et tel qu'il l'a écrit ? Même prise de vue, même
/// programme, et aucune trace de retouche ; dans le doute, non. `None` : un des deux fichiers ne s'ouvre pas en ce moment.
pub fn same_shot(raw: &Path, jpeg: &Path) -> Option<bool> {
    let (mut raw, mut jpeg) = (BufReader::new(File::open(raw).ok()?), BufReader::new(File::open(jpeg).ok()?));
    let mut same = || {
        let shot = parse(&mut raw)?;
        let twin = tiff(&mut jpeg_tiff(&mut jpeg)?)?;
        let date = shot.date?; // sans date (horloge jamais réglée), rien ne dit que c'est la même prise de vue
        // Panasonic n'écrit son nom que dans l'EXIF de l'aperçu
        let software = shot.software.or_else(|| tiff(&mut jpeg_tiff(Based { r: &mut raw, base: shot.previews.last()?.0 })?)?.software);
        // une retouche garde l'heure de prise de vue, mais écrit la sienne en 0x132 ; un développement fait dans l'appareil aussi
        let untouched = twin.date.as_ref() == Some(&date) && twin.modified.as_ref() == Some(&date) && twin.software == software;
        Some(untouched && !edited(&mut jpeg)?)
    };
    Some(same().unwrap_or(false))
}

/// Un logiciel a laissé sa marque dans l'en-tête de ce JPEG : bloc de Photoshop (que Lightroom écrit aussi), historique ou
/// réglages de retouche. `None` : en-tête abîmé.
fn edited<R: Read + Seek>(r: &mut R) -> Option<bool> {
    const TRACES: [&[u8]; 4] = [b"xmpMM:History", b"crs:HasSettings=\"True\"", b"darktable:", b"digiKam:"];
    r.seek(SeekFrom::Start(2)).ok()?;
    for _ in 0..SEGMENTS {
        let mut b = [0u8; 4];
        r.read_exact(&mut b).ok()?;
        let len = u16::from_be_bytes([b[2], b[3]]) as usize;
        match (b[0], b[1]) {
            (0xFF, 0xC0..=0xC2 | 0xDA) => return Some(false), // l'image commence
            (0..=0xFE, _) => return None,
            _ if len < 2 => return None,
            _ => {}
        }
        let mut body = vec![0u8; len - 2];
        r.read_exact(&mut body).ok()?;
        let has = |t: &[u8]| body.windows(t.len()).any(|w| w == t);
        if b[1] == 0xED && body.starts_with(b"Photoshop") || b[1] == 0xE1 && TRACES.into_iter().any(has) {
            return Some(true);
        }
    }
    None
}

/// Comme `raw_meta`, pour un JPEG : quelques Ko lus en tête, là où `thumbs::image_dims` en lit un mégaoctet (une carte est lente).
pub fn jpeg_meta(path: &Path) -> Option<((u32, u32), Option<String>)> {
    let mut f = BufReader::new(File::open(path).ok()?);
    let (w, h) = jpeg_dims(&mut f)?;
    let info = jpeg_tiff(f).and_then(|mut t| tiff(&mut t));
    Some((if info.as_ref().is_some_and(|i| i.orientation >= 5) { (h, w) } else { (w, h) }, info.and_then(|i| i.date)))
}

/// Le JPEG contenu dans un RAW n'a souvent pas d'EXIF : l'orientation est dans le RAW.
/// On la lui ajoute (segment APP1 de 36 octets) pour que le navigateur le redresse, sans le réencoder.
pub fn with_orientation(jpeg: Vec<u8>, o: u16) -> Vec<u8> {
    // Fujifilm et Panasonic l'y ont déjà écrite, avec les réglages
    let own = jpeg_tiff(std::io::Cursor::new(&jpeg)).and_then(|mut t| tiff(&mut t));
    if !(2..=8).contains(&o) || jpeg.len() < 2 || own.is_some_and(|i| i.orientation == o) {
        return jpeg;
    }
    let mut out = Vec::with_capacity(jpeg.len() + 36);
    out.extend_from_slice(&[0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x22]);
    out.extend_from_slice(b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0");
    out.extend_from_slice(&[o as u8, 0, 0, 0, 0, 0, 0, 0]);
    out.extend_from_slice(&jpeg[2..]);
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::Cursor;

    /// Un petit JPEG tel qu'un appareil l'écrit : prise de vue (0x9003), dernière écriture (0x132), programme.
    pub fn camera_jpeg(shot: &str, modified: &str, software: Option<&str>) -> Vec<u8> {
        dated(crate::tests::jpeg(16, 8), shot, modified, software)
    }

    pub fn dated(mut j: Vec<u8>, shot: &str, modified: &str, software: Option<&str>) -> Vec<u8> {
        let text = |t: &mut Vec<u8>, s: &str| (s.len() as u32 + 1, put(t, format!("{s}\0").as_bytes()));
        let tiff = container(b"II*\0", |t| {
            let (shot, modified) = (text(t, shot), text(t, modified));
            let exif = put(t, &ifd(&[entry(0x9003, 2, shot.0, shot.1)], 0));
            let software = software.map(|s| text(t, s)).map(|(n, at)| entry(0x0131, 2, n, at));
            software.into_iter().chain([entry(0x0132, 2, modified.0, modified.1), entry(0x8769, 4, 1, exif)]).collect()
        });
        j.splice(2..2, [&[0xFF, 0xE1], &(tiff.len() as u16 + 8).to_be_bytes()[..], b"Exif\0\0", &tiff].concat());
        j
    }

    /// Un RAW dont l'aperçu est `preview` et la vraie photo de `size` points.
    pub fn camera_raw(shot: &str, preview: &[u8], size: (u32, u32)) -> Vec<u8> {
        container(b"II*\0", |t| {
            let (jpeg, date) = (put(t, preview), put(t, format!("{shot}\0").as_bytes()));
            let exif = put(t, &ifd(&[entry(0x9003, 2, 20, date), entry(0xA002, 4, 1, size.0), entry(0xA003, 4, 1, size.1)], 0));
            vec![entry(0x0201, 4, 1, jpeg), entry(0x0202, 4, 1, preview.len() as u32), entry(0x8769, 4, 1, exif)]
        })
    }

    fn entry(tag: u16, typ: u16, count: u32, val: u32) -> Vec<u8> {
        [&tag.to_le_bytes()[..], &typ.to_le_bytes(), &count.to_le_bytes(), &val.to_le_bytes()].concat()
    }

    fn ifd(entries: &[Vec<u8>], next: u32) -> Vec<u8> {
        let mut v = (entries.len() as u16).to_le_bytes().to_vec();
        entries.iter().for_each(|e| v.extend(e));
        v.extend(next.to_le_bytes());
        v
    }

    /// en-tête(8) | IFD0 @8 (66 o) | date @74 (20 o) | IFD1 @94 (42 o) | SubIFD @136 (30 o) | A @166 | B @176 | C @206
    fn tiff() -> Vec<u8> {
        let mut t = b"II*\0\x08\0\0\0".to_vec();
        t.extend(ifd(
            &[
                entry(0x0112, 3, 1, 8),
                entry(0x0132, 2, 20, 74),
                entry(0x014a, 4, 1, 136),
                entry(0x0201, 4, 1, 176),
                entry(0x0202, 4, 1, 30),
            ],
            94,
        ));
        t.extend(b"2026:11:13 22:05:10\0");
        t.extend(ifd(&[entry(0x0112, 3, 1, 1), entry(0x0201, 4, 1, 166), entry(0x0202, 4, 1, 10)], 0));
        t.extend(ifd(&[entry(0x0201, 4, 1, 206), entry(0x0202, 4, 1, 50)], 0));
        assert_eq!(t.len(), 166);
        t.resize(256, 0);
        t
    }

    #[test]
    fn tiff_previews_are_found_in_every_ifd() {
        let i = parse(&mut Cursor::new(tiff())).unwrap();
        assert_eq!(i.previews, [(166, 10), (176, 30), (206, 50)]);
    }

    #[test]
    fn orientation_and_date_come_from_the_first_ifd() {
        let i = parse(&mut Cursor::new(tiff())).unwrap();
        assert_eq!(i.orientation, 8);
        assert_eq!(i.date.as_deref(), Some("2026:11:13 22:05:10"));
    }

    /// Horloge jamais réglée, ou date vidée par un logiciel : pas de date, plutôt que la même pour toute une séance.
    #[test]
    fn a_date_that_means_nothing_is_no_date() {
        for empty in ["0000:00:00 00:00:00", "    :  :     :  :  ", "2026:00:00 00:00:00", "2026:11:13 24:61:00"] {
            let jpeg = camera_jpeg(empty, empty, None);
            assert_eq!(jpeg_exif(Cursor::new(&jpeg)).unwrap().date, None, "{empty}");
            assert_eq!(parse(&mut Cursor::new(camera_raw(empty, &jpeg, (9, 9)))).unwrap().date, None, "{empty}");
        }
        for real in ["1958:06:01 12:00:00", "2026-11-13 22:05:10"] {
            assert_eq!(jpeg_exif(Cursor::new(camera_jpeg(real, real, None))).unwrap().date.as_deref(), Some(real));
        }
    }

    #[test]
    fn truncated_raw_is_none() {
        assert!(parse(&mut Cursor::new(b"II*\0\x08\0\0\0".to_vec())).is_none());
        assert!(parse(&mut Cursor::new(b"pas un tiff du tout".to_vec())).is_none());
        assert!(parse(&mut Cursor::new(Vec::new())).is_none());
    }

    #[test]
    fn looping_ifd_chain_ends() {
        let mut t = b"II*\0\x08\0\0\0".to_vec();
        t.extend(ifd(&[entry(0x0201, 4, 1, 40), entry(0x0202, 4, 1, 4)], 8)); // l'IFD suivant est lui-même
        t.resize(64, 0);
        assert_eq!(parse(&mut Cursor::new(t)).unwrap().previews, [(40, 4)]);
    }

    #[test]
    fn jpeg_dims_reads_sof() {
        let mut j = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        j.extend([0u8; 14]);
        j.extend([0xFF, 0xC0, 0x00, 0x11, 0x08, 0x12, 0x40, 0x1B, 0x60, 0x03]);
        assert_eq!(jpeg_dims(&mut Cursor::new(j)), Some((7008, 4672)));
        assert_eq!(jpeg_dims(&mut Cursor::new(vec![0xFF, 0xD8, 0xFF, 0xD9])), None);
        assert_eq!(jpeg_dims(&mut Cursor::new(b"nope".to_vec())), None);
    }

    #[test]
    fn with_orientation_inserts_exif() {
        let jpeg = vec![0xFF, 0xD8, 0xFF, 0xDB, 1, 2, 3];
        let out = with_orientation(jpeg.clone(), 8);
        assert_eq!(out.len(), jpeg.len() + 36);
        assert_eq!(out[..6], [0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x22]);
        assert_eq!(&out[6..12], b"Exif\0\0");
        assert_eq!(out[38..], jpeg[2..]);
        // la balise lue comme le ferait un navigateur : IFD à +8, 1 entrée, tag 0x0112, valeur 8
        let tiff = &out[12..38];
        assert_eq!(&tiff[..4], b"II*\0");
        assert_eq!(u16::from_le_bytes([tiff[10], tiff[11]]), 0x0112);
        assert_eq!(u16::from_le_bytes([tiff[18], tiff[19]]), 8);
    }

    #[test]
    fn with_orientation_leaves_upright_photos_alone() {
        let jpeg = vec![0xFF, 0xD8, 0xFF, 0xDB, 1, 2, 3];
        assert_eq!(with_orientation(jpeg.clone(), 1), jpeg);
        assert_eq!(with_orientation(jpeg.clone(), 0), jpeg);
        let fuji = jpeg_with_exif(90, 60);
        assert_eq!(with_orientation(fuji.clone(), 6), fuji, "déjà écrite dans ce JPEG");
        assert_eq!(with_orientation(fuji.clone(), 8).len(), fuji.len() + 36);
    }

    /// en-tête(8) | IFD0 @8 (18 o) : renvoi EXIF | IFD EXIF @26 (2 + 12 × n + 4) | valeurs rangées à la suite
    fn tiff_with_exif(exif: &[(u16, u16, u32, &[u8])]) -> Vec<u8> {
        let at = 26 + 2 + 12 * exif.len() as u32 + 4;
        let mut t = b"II*\0\x08\0\0\0".to_vec();
        t.extend(ifd(&[entry(0x8769, 4, 1, 26)], 0));
        let (mut entries, mut data) = (Vec::new(), Vec::<u8>::new());
        for &(tag, typ, count, bytes) in exif {
            if bytes.len() <= 4 {
                let mut v = bytes.to_vec();
                v.resize(4, 0);
                entries.push([&tag.to_le_bytes()[..], &typ.to_le_bytes(), &count.to_le_bytes(), &v].concat());
            } else {
                entries.push(entry(tag, typ, count, at + data.len() as u32));
                data.extend(bytes);
            }
        }
        t.extend(ifd(&entries, 0));
        assert_eq!(t.len() as u32, at);
        t.extend(data);
        t
    }

    fn frac(n: u32, d: u32) -> Vec<u8> {
        [n.to_le_bytes(), d.to_le_bytes()].concat()
    }

    fn sony_a7() -> Vec<u8> {
        let lens = b"FE 70-200mm F2.8 GM OSS II\0";
        tiff_with_exif(&[
            (0x829A, 5, 1, &frac(1, 1000)),
            (0x829D, 5, 1, &frac(28, 10)),
            (0x8827, 3, 1, &6400u16.to_le_bytes()),
            (0x9003, 2, 20, b"2026:11:13 22:05:10\0"),
            (0x920A, 5, 1, &frac(85, 1)),
            (0xA434, 2, lens.len() as u32, lens),
        ])
    }

    #[test]
    fn exif_settings_are_read_from_the_exif_directory() {
        let e = exif(&mut Cursor::new(sony_a7())).unwrap();
        assert_eq!(
            e,
            Exif {
                exposure: Some(0.001),
                aperture: Some(2.8),
                iso: Some(6400),
                focal: Some(85.0),
                lens: Some("FE 70-200mm F2.8 GM OSS II".into()),
                date: Some("2026:11:13 22:05:10".into()),
            }
        );
    }

    #[test]
    fn exif_of_a_jpeg_is_found_after_other_segments() {
        let tiff = sony_a7();
        let mut j = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        j.extend([0u8; 14]);
        j.extend([0xFF, 0xE1]);
        j.extend(((tiff.len() + 8) as u16).to_be_bytes());
        j.extend(b"Exif\0\0");
        j.extend(&tiff);
        j.extend([0xFF, 0xDA, 0x00, 0x02, 0xFF, 0xD9]);
        assert_eq!(jpeg_exif(Cursor::new(j)), exif(&mut Cursor::new(tiff)));
        // JPEG sans EXIF (ceux rangés dans les RAW Sony) : rien, sans erreur
        assert_eq!(jpeg_exif(Cursor::new(vec![0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x02])), None);
    }

    #[test]
    fn very_high_iso_and_manual_lens() {
        let e = exif(&mut Cursor::new(tiff_with_exif(&[
            (0x829D, 5, 1, &frac(0, 0)),
            (0x8827, 3, 1, &65535u16.to_le_bytes()),
            (0x8832, 4, 1, &102400u32.to_le_bytes()),
            (0xA434, 2, 5, b"----\0"),
        ])))
        .unwrap();
        assert_eq!((e.aperture, e.iso, e.lens), (None, Some(102400), None));
    }

    #[test]
    fn no_exif_directory_is_none() {
        assert_eq!(exif(&mut Cursor::new(tiff())), None);
        assert_eq!(exif(&mut Cursor::new(b"pas un tiff".to_vec())), None);
        // renvoi EXIF hors du fichier
        let mut t = b"II*\0\x08\0\0\0".to_vec();
        t.extend(ifd(&[entry(0x8769, 4, 1, 9999)], 0));
        assert_eq!(exif(&mut Cursor::new(t)), None);
    }

    // ---------- les autres marques : un fichier minuscule par conteneur, avec ce que le lecteur doit y trouver

    /// Pose `bytes` à la suite de `t` et rend son adresse.
    fn put(t: &mut Vec<u8>, bytes: &[u8]) -> u32 {
        t.extend(bytes);
        (t.len() - bytes.len()) as u32
    }

    /// Un conteneur TIFF dont le premier répertoire est écrit en dernier : `fill` range le reste et le rend.
    fn container(magic: &[u8; 4], fill: impl FnOnce(&mut Vec<u8>) -> Vec<Vec<u8>>) -> Vec<u8> {
        let mut t = [&magic[..], &[0; 4]].concat();
        let entries = fill(&mut t);
        let at = put(&mut t, &ifd(&entries, 0));
        t[4..8].copy_from_slice(&at.to_le_bytes());
        t
    }

    /// Un début de JPEG : l'en-tête d'image (`sof` : C0 ordinaire, C3 sans perte), assez pour en lire les dimensions.
    fn jpeg_head(sof: u8, w: u16, h: u16) -> Vec<u8> {
        let (w, h) = (w.to_be_bytes(), h.to_be_bytes());
        vec![0xFF, 0xD8, 0xFF, sof, 0, 17, 8, h[0], h[1], w[0], w[1], 3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1, 0xFF, 0xDA]
    }

    /// Un JPEG avec un bloc EXIF : orientation 6 et réglages.
    fn jpeg_with_exif(w: u16, h: u16) -> Vec<u8> {
        let tiff = container(b"II*\0", |t| {
            let date = put(t, DATE);
            let settings = put(t, &ifd(&[entry(0x8827, 3, 1, 640), entry(0x9003, 2, 20, date)], 0));
            vec![entry(0x0112, 3, 1, 6), entry(0x8769, 4, 1, settings)]
        });
        let mut j = vec![0xFF, 0xD8, 0xFF, 0xE1];
        j.extend((tiff.len() as u16 + 8).to_be_bytes());
        j.extend(b"Exif\0\0");
        j.extend(tiff);
        j.extend(&jpeg_head(0xC0, w, h)[2..]);
        j
    }

    const DATE: &[u8; 20] = b"2026:06:14 15:00:01\0";
    const SHOT: Option<&str> = Some("2026:06:14 15:00:01");

    /// Dimensions, orientation et date de prise de vue du plus grand aperçu.
    fn best(t: &[u8]) -> (Option<(u32, u32)>, u16, Option<String>) {
        let i = parse(&mut Cursor::new(t)).unwrap();
        let (at, len) = *i.previews.last().unwrap();
        assert!(at + len <= t.len() as u64);
        (jpeg_dims(&mut Cursor::new(&t[at as usize..])), i.orientation, i.date)
    }

    fn iso(t: &[u8]) -> Option<u32> {
        exif_of(Cursor::new(t)).unwrap().iso
    }

    /// Canon CR2 et DNG : l'image pleine taille est une bande en JPEG (0x111 / 0x117), à côté des données du capteur,
    /// elles aussi rangées en JPEG mais sans perte, et plus lourdes.
    #[test]
    fn cr2_and_dng_previews_are_single_jpeg_strips() {
        for packed in [6, 7] {
            let t = container(b"II*\0", |t| {
                let (full, sensor, date) = (put(t, &jpeg_head(0xC0, 6720, 4480)), put(t, &[jpeg_head(0xC3, 3360, 4480), vec![0; 99]].concat()), put(t, DATE));
                let settings = put(t, &ifd(&[entry(0x8827, 3, 1, 800), entry(0x9003, 2, 20, date)], 0));
                let raw = put(t, &ifd(&[entry(0x0103, 3, 1, packed), entry(0x0111, 4, 1, sensor), entry(0x0117, 4, 1, 122)], 0));
                let edited = put(t, b"2026:12:20 09:00:00\0");
                vec![
                    entry(0x0103, 3, 1, packed),
                    entry(0x0111, 4, 1, full),
                    entry(0x0112, 3, 1, 8),
                    entry(0x0117, 4, 1, 23),
                    entry(0x0132, 2, 20, edited), // Lightroom y écrit la date de sa conversion : la prise de vue prime
                    entry(0x014a, 4, 1, raw),
                    entry(0x8769, 4, 1, settings),
                ]
            });
            assert_eq!(best(&t), (Some((6720, 4480)), 8, SHOT.map(String::from)));
            assert_eq!(iso(&t), Some(800));
        }
    }

    /// Olympus : l'aperçu n'est décrit que dans la note du fabricant, dont les adresses partent d'elle-même.
    #[test]
    fn orf_preview_is_in_the_maker_note() {
        for (magic, name) in [(b"IIRO", &b"OLYMPUS\0II\x03\0"[..]), (b"IIRS", b"OM SYSTEM\0\0\0II\x04\0")] {
            let t = container(magic, |t| {
                put(t, b"de quoi decaler la note");
                let note = put(t, name);
                let settings_at = name.len() as u32 + 18;
                put(t, &ifd(&[entry(0x2020, 13, 1, settings_at)], 0));
                put(t, &ifd(&[entry(0x0101, 4, 1, settings_at + 30), entry(0x0102, 4, 1, 23)], 0));
                put(t, &jpeg_head(0xC0, 3200, 2400));
                let exif = put(t, &ifd(&[entry(0x8827, 3, 1, 200), entry(0x927C, 7, 99, note)], 0));
                vec![entry(0x0112, 3, 1, 1), entry(0x8769, 4, 1, exif)]
            });
            assert_eq!(best(&t).0, Some((3200, 2400)));
            assert_eq!(iso(&t), Some(200));
        }
    }

    /// Panasonic : l'aperçu est une balise du premier répertoire ; ses réglages complets sont dans l'EXIF de cet aperçu.
    #[test]
    fn rw2_preview_and_settings_are_in_its_jpeg() {
        for tag in [0x002E, 0x0127] {
            let jpeg = jpeg_with_exif(1920, 1440);
            let t = container(b"IIU\0", |t| {
                let at = put(t, &jpeg);
                vec![entry(tag, 7, jpeg.len() as u32, at), entry(0x0112, 3, 1, 6)]
            });
            assert_eq!(best(&t), (Some((1920, 1440)), 6, None));
            assert_eq!(iso(&t), Some(640));
        }
    }

    /// Fujifilm : place et longueur du JPEG à l'octet 84 ; orientation, date et réglages dans ce JPEG.
    #[test]
    fn raf_is_read_from_its_jpeg() {
        let jpeg = jpeg_with_exif(4416, 2944);
        let mut t = b"FUJIFILMCCD-RAW ".to_vec();
        t.resize(84, 0);
        t.extend(100u32.to_be_bytes());
        t.extend((jpeg.len() as u32).to_be_bytes());
        t.resize(100, 0);
        t.extend(jpeg);
        assert_eq!(best(&t), (Some((4416, 2944)), 6, SHOT.map(String::from)));
        assert_eq!(iso(&t), Some(640));
    }

    fn iso_box(name: &[u8; 4], inside: &[u8]) -> Vec<u8> {
        [&(inside.len() as u32 + 8).to_be_bytes()[..], name, inside].concat()
    }

    /// Canon CR3 : des boîtes ISO ; CMT1 et CMT2 sont de petits TIFF, la première piste est le JPEG pleine taille.
    fn cr3(full: &[u8]) -> Vec<u8> {
        let cmt1 = container(b"II*\0", |t| {
            let date = put(t, DATE);
            vec![entry(0x0112, 3, 1, 8), entry(0x0132, 2, 20, date)]
        });
        let cmt2 = container(b"II*\0", |t| {
            let pose = put(t, &frac(1, 250));
            vec![entry(0x829A, 5, 1, pose), entry(0x8827, 3, 1, 1600)]
        });
        let small = jpeg_head(0xC0, 1620, 1080);
        let build = |at: u64| {
            let canon = [CANON, &iso_box(b"CMT1", &cmt1), &iso_box(b"CMT2", &cmt2)].concat();
            let stsz = [&[0; 4][..], &(full.len() as u32).to_be_bytes(), &1u32.to_be_bytes()].concat();
            let co64 = [&[0; 4][..], &1u32.to_be_bytes(), &at.to_be_bytes()].concat();
            let stbl = iso_box(b"stbl", &[iso_box(b"stsz", &stsz), iso_box(b"co64", &co64)].concat());
            let trak = iso_box(b"trak", &iso_box(b"mdia", &iso_box(b"minf", &stbl)));
            let prvw = [&[0; 12][..], &(small.len() as u32).to_be_bytes(), &small].concat();
            [
                iso_box(b"ftyp", b"crx \0\0\0\x01crx isom"),
                iso_box(b"moov", &[iso_box(b"uuid", &canon), trak].concat()),
                iso_box(b"uuid", &[CANON_PREVIEW, &[0; 8], &iso_box(b"PRVW", &prvw)].concat()),
                [&1u32.to_be_bytes()[..], b"mdat", &(16 + full.len() as u64).to_be_bytes()].concat(), // longueur sur 64 bits
            ]
            .concat()
        };
        let at = build(0).len() as u64;
        [&build(at)[..], full].concat()
    }

    #[test]
    fn cr3_previews_and_settings_are_in_its_boxes() {
        let t = cr3(&[jpeg_head(0xC0, 6960, 4640), vec![0; 99]].concat());
        assert_eq!(best(&t), (Some((6960, 4640)), 8, SHOT.map(String::from)));
        assert_eq!(iso(&t), Some(1600));
        // en HDR PQ, le boîtier range du HEVC dans la première piste : il reste l'aperçu de 1620 points
        assert_eq!(best(&cr3(&[0; 200])).0, Some((1620, 1080)));
    }

    /// Des longueurs et des adresses absurdes : une réponse, tout de suite, et ni dépassement ni boucle.
    #[test]
    fn absurd_sizes_are_refused() {
        let mut t = cr3(&jpeg_head(0xC0, 6960, 4640));
        let mdat = t.windows(4).position(|w| w == b"mdat").unwrap();
        t[mdat + 4..mdat + 12].fill(0xFF);
        assert!(parse(&mut Cursor::new(&t)).is_some());
        for i in 0..t.len() - 8 {
            let mut bad = t.clone();
            bad[i..i + 8].fill(0xFF);
            let _ = (parse(&mut Cursor::new(&bad)), exif_of(Cursor::new(&bad)));
        }
        // des milliers de balises d'aperçu, des millions de segments ou de boîtes vides
        let many: Vec<_> = (0..5000).map(|_| entry(0x002E, 7, 9, 9)).collect();
        assert!(parse(&mut Cursor::new(container(b"IIU\0", |_| many))).unwrap().previews.len() < 10);
        let empty = [vec![0xFF, 0xD8], [0xFF, 0xE2, 0, 2].repeat(5000), jpeg_head(0xC0, 9, 9)[2..].to_vec()].concat();
        assert_eq!(jpeg_dims(&mut Cursor::new(&empty)), None);
        assert!(jpeg_exif(Cursor::new(empty)).is_none());
    }

    #[test]
    fn a_jpeg_no_browser_shows_is_not_a_preview() {
        assert_eq!(jpeg_dims(&mut Cursor::new(jpeg_head(0xC2, 90, 60))), Some((90, 60)), "progressif");
        assert_eq!(jpeg_dims(&mut Cursor::new(jpeg_head(0xC3, 90, 60))), None, "sans perte : données du capteur");
        assert_eq!(jpeg_dims(&mut Cursor::new(jpeg_head(0xC0, 0, 60))), None);
        let mut twelve_bits = jpeg_head(0xC1, 90, 60);
        twelve_bits[6] = 12;
        assert_eq!(jpeg_dims(&mut Cursor::new(twelve_bits)), None);
    }

    /// Un vrai RAW par marque (`audit\echantillons`) : la taille de l'aperçu, celle de la photo, et le JPEG que Fujifilm et
    /// Panasonic rangent dans le RAW, avec tous ses réglages, reconnu comme pris au même instant.
    /// `GALERIE_ECHANTILLONS=... cargo test real_brands -- --ignored`
    #[test]
    #[ignore]
    fn real_brands() {
        let dir = std::path::PathBuf::from(std::env::var("GALERIE_ECHANTILLONS").unwrap());
        let sizes = |name: &str| raw_meta(&dir.join(name)).map(|(dims, _, full)| (dims, full.unwrap())).unwrap();
        for (name, preview, full) in [
            ("Canon_1294.CR2", (6000, 4000), (6000, 4000)),
            ("Canon_7896.CR3", (6000, 4000), (6000, 4000)),
            ("DJI_7823.DNG", (960, 720), (4024, 3016)),
            ("Fujifilm_8771.RAF", (4416, 2944), (6240, 4160)),
            ("Google_7751.DNG", (2560, 1928), (8144, 6128)),
            ("Nikon_7815.NEF", (6048, 4032), (6064, 4040)),
            ("Olympus_4126.ORF", (3200, 2400), (5200, 3904)),
            ("Panasonic_7971.RW2", (1920, 1440), (5184, 3888)),
            ("Pentax_7133.PEF", (4800, 3200), (4832, 3238)),
        ] {
            let turn = |(w, h): (u32, u32)| (w.max(h), w.min(h));
            let (dims, real) = sizes(name);
            assert_eq!((turn(dims), turn(real)), (preview, full), "{name}");
        }
        let jpeg = std::env::temp_dir().join(format!("planche-marques-{}.jpg", std::process::id()));
        for name in ["Fujifilm_8771.RAF", "Panasonic_7971.RW2"] {
            let raw = dir.join(name);
            let (at, len) = *read_raw(&raw).unwrap().previews.last().unwrap();
            std::fs::write(&jpeg, read_at(&mut File::open(&raw).unwrap(), at, len as usize).unwrap()).unwrap();
            assert_eq!(same_shot(&raw, &jpeg), Some(true), "{name}");
            assert_eq!(same_shot(&dir.join("Nikon_7815.NEF"), &jpeg), Some(false), "{name}");
        }
        std::fs::remove_file(&jpeg).unwrap();
    }

    /// `GALERIE_TEST_ROOT=... cargo test real_arw -- --ignored`
    #[test]
    #[ignore]
    fn real_arw() {
        let p = Path::new(&std::env::var("GALERIE_TEST_ROOT").unwrap())
            .join("shootings/sport/handball/20261113/A7V09309.ARW");
        let i = read_raw(&p).unwrap();
        assert_eq!(i.previews.len(), 3);
        assert_eq!(i.orientation, 8);
        assert!(i.date.unwrap().starts_with("2026:11:13"));
        assert_eq!(raw_meta(&p), Some(((4672, 7008), Some("2026:11:13 22:05:10".to_string()), Some((4672, 7008)))));
        // réglages lus dans le répertoire EXIF du RAW (valeurs non vérifiées à l'avance : seulement leur présence)
        let e = read_exif(&p).unwrap();
        assert!(e.exposure.is_some() && e.iso.is_some() && e.focal.is_some(), "{e:?}");
        println!("{e:?}");
    }
}
