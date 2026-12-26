//! Ce que Lightroom a noté à côté d'un RAW (fichier `.xmp` de même nom) : étoiles et développement.
//! Planche y écrit les étoiles (`rate`), et rien d'autre : les réglages de Lightroom restent à l'octet près, le RAW n'est pas ouvert.

use crate::store;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Adresses des deux espaces de noms : le préfixe (`rdf`, `xmp`) est libre, c'est l'adresse qui compte.
const RDF: &[u8] = b"http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const XMP: &[u8] = b"http://ns.adobe.com/xap/1.0/";

/// La note est dans le premier kilo-octet d'un fichier de Lightroom, les réglages quelques kilo-octets plus loin.
const HEAD: u64 = 64 << 10;
/// Quand Lightroom embarque une table de profil (jusqu'à 74 Mo constatés), le marqueur de développement
/// se retrouve vers la fin : à moins de 300 Ko de la fin sur les fichiers observés.
const TAIL: u64 = 1 << 20;

#[derive(Debug, Default, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Note {
    /// 0 à 5 étoiles.
    pub stars: u8,
    /// La photo a des réglages de développement.
    pub developed: bool,
}

/// `None` : pas de fichier `.xmp` à côté de ce RAW.
pub fn read(raw: &Path) -> Option<Note> {
    let mut file = File::open(raw.with_extension("xmp")).ok()?;
    let len = file.metadata().ok()?.len();
    let mut head = Vec::new();
    Read::by_ref(&mut file).take(HEAD).read_to_end(&mut head).ok()?;
    let mut settings = value(&head, b"crs:HasSettings").map(<[u8]>::to_vec);
    let mut stars = places(&head).rating.map(|at| stars_in(&head[at]).max(0) as u8);
    if stars.is_none() && len > HEAD {
        // un autre logiciel peut ranger la note après les réglages : elle se cherche alors dans tout le fichier
        let mut all = Vec::new();
        file.seek(SeekFrom::Start(0)).ok()?;
        Read::by_ref(&mut file).read_to_end(&mut all).ok()?;
        stars = places(&all).rating.map(|at| stars_in(&all[at]).max(0) as u8);
    }
    if settings.is_none() && len > HEAD {
        // On lit la fin sans lire le milieu. Si la fin touche le début, on recule de quelques octets
        // pour que le marqueur ne tombe jamais à cheval sur les deux lectures.
        // shortcut: un marqueur placé à plus de 1 Mo de la fin d'un gros fichier n'est pas vu, lire tout le fichier s'il le faut
        let from = len.saturating_sub(TAIL);
        let from = if from <= HEAD { from.min(HEAD - 64) } else { from };
        let mut tail = Vec::new();
        file.seek(SeekFrom::Start(from)).ok()?;
        file.take(TAIL + 64).read_to_end(&mut tail).ok()?;
        settings = value(&tail, b"crs:HasSettings").map(<[u8]>::to_vec);
    }
    Some(Note {
        stars: stars.unwrap_or(0),
        developed: settings.is_some_and(|v| v.eq_ignore_ascii_case(b"true")),
    })
}

/// Un `.xmp` qui ne porte que des étoiles, pour un RAW d'extension `ext` qui n'en a pas : Lightroom Classic et Capture One le lisent
/// à l'import. `xmp:Rating` : de 1 à 5 (documentation d'Adobe). `SidecarForExtension` : comme dans les fichiers de Lightroom,
/// l'extension du RAW en majuscules, sans espace.
pub fn sidecar(stars: u8, ext: &str) -> String {
    format!(
        "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"Planche\">\n <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n  \
         <rdf:Description rdf:about=\"\"\n    xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\"\n    \
         xmlns:photoshop=\"http://ns.adobe.com/photoshop/1.0/\"\n   xmp:Rating=\"{stars}\"\n   \
         photoshop:SidecarForExtension=\"{}\"/>\n </rdf:RDF>\n</x:xmpmeta>\n",
        ext.to_uppercase()
    )
}

/// Donne `stars` étoiles à un RAW, dans son `.xmp`, créé s'il n'y en a pas. `left` : pour annuler, les étoiles que le geste avait
/// laissées ; si elles ont changé depuis (dans Lightroom), rien n'est écrit. Rend les étoiles d'avant et d'après : -1 pour une photo
/// rejetée dans Bridge, qui n'a pas d'étoile mais doit le redevenir si le geste est annulé.
pub fn rate(raw: &Path, stars: i8, left: Option<i8>) -> io::Result<(i8, i8)> {
    if !raw.is_file() {
        return Err(io::ErrorKind::NotFound.into()); // disque débranché : ne pas prendre son .xmp pour absent
    }
    for _ in 0..20 {
        match rate_once(raw, stars, left) {
            // 32, 33 : Lightroom est en train de l'écrire ; AlreadyExists : il vient de le créer ; NotFound : une autre fenêtre,
            // qui ouvre ce dossier, a pris le fichier provisoire pour un reste (`clean_partials`)
            Err(e) if matches!(e.raw_os_error(), Some(32 | 33)) || matches!(e.kind(), io::ErrorKind::AlreadyExists | io::ErrorKind::NotFound) => std::thread::sleep(Duration::from_millis(50)),
            done => return done,
        }
    }
    rate_once(raw, stars, left)
}

fn rate_once(raw: &Path, stars: i8, left: Option<i8>) -> io::Result<(i8, i8)> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1; // personne d'autre n'écrit entre la lecture et l'écriture
    let path = raw.with_extension("xmp");
    let mut file = match OpenOptions::new().read(true).write(true).share_mode(FILE_SHARE_READ).open(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if stars <= 0 || left.is_some_and(|l| l != 0) {
                return Ok((0, 0));
            }
            let ext = raw.extension().and_then(|e| e.to_str()).unwrap_or_default();
            return store::put(&path, sidecar(stars as u8, ext).as_bytes(), None).map(|()| (0, stars));
        }
        opened => opened?,
    };
    let mut xml = Vec::new();
    Read::by_ref(&mut file).take(HEAD).read_to_end(&mut xml)?;
    let mut seen = places(&xml);
    if seen.rating.is_none() {
        file.read_to_end(&mut xml)?;
        seen = places(&xml);
    }
    let Places { rating: found, date, add } = seen;
    let was = found.clone().map_or(0, |at| stars_in(&xml[at]));
    if was.max(0) == stars.max(0) || left.is_some_and(|l| l != was) {
        return Ok((was, was));
    }
    if let Some(at) = date.clone() {
        stamp(&mut xml[at], SystemTime::now());
    }
    match found {
        // un chiffre pour un autre : quelques octets changent sur place, le fichier (jusqu'à 74 Mo) n'est pas réécrit
        Some(at) if at.len() == 1 && stars >= 0 => {
            xml[at.start] = b'0' + stars as u8;
            let date = date.unwrap_or(at.clone());
            let changed = at.start.min(date.start)..at.end.max(date.end);
            file.seek(SeekFrom::Start(changed.start as u64))?;
            file.write_all(&xml[changed])?;
        }
        found => {
            file.read_to_end(&mut xml)?;
            let (at, text) = match found {
                Some(at) => (at, stars.to_string()),
                None => {
                    let (at, ns) = add.ok_or(io::ErrorKind::InvalidData)?;
                    (at..at, format!("{ns} xmp:Rating=\"{stars}\""))
                }
            };
            xml.splice(at, text.into_bytes());
            store::put(&path, &xml, Some(file))?;
        }
    }
    Ok((was, stars))
}

/// Où sont, dans un `.xmp`, les étoiles et la date des notes.
#[derive(Default)]
struct Places {
    rating: Option<Range<usize>>,
    date: Option<Range<usize>>,
    /// Où ajouter des étoiles, et l'espace de noms à déclarer avec. `None` : ce n'est pas du XMP, il est coupé, ou les étoiles y sont
    /// écrites d'une façon qui ne se lit pas ici ; en ajouter le rendrait illisible, réglages compris.
    add: Option<(usize, &'static str)>,
}

/// Lit les balises une à une : le même texte dans une légende, un commentaire ou une description imbriquée n'est pas la note.
/// Le début seul d'un fichier convient aussi : ce qui y est entier est rendu.
/// shortcut: un préfixe redéfini plus loin garde son dernier sens, même hors de sa balise ; aucun logiciel connu ne le fait
fn places(xml: &[u8]) -> Places {
    let mut found = Places::default();
    let mut ns: Vec<(&[u8], &[u8])> = Vec::new();
    // profondeur en cours, et celle des descriptions de la photo
    let (mut depth, mut top) = (0usize, None);
    let mut add = None;
    let mut at = 0;
    let to = |from: usize, end: &[u8]| xml.get(from..)?.windows(end.len()).position(|w| w == end).map(|n| from + n);
    while let Some(open) = to(at, b"<") {
        let tag = &xml[open..];
        let skipped: Option<&[u8]> = [(&b"<!--"[..], &b"-->"[..]), (b"<![CDATA[", b"]]>"), (b"<?", b"?>"), (b"<!", b">"), (b"</", b">")]
            .into_iter()
            .find_map(|(start, end)| tag.starts_with(start).then_some(end));
        if let Some(end) = skipped {
            let (Some(n), Some(d)) = (to(open, end), depth.checked_sub(tag.starts_with(b"</").into())) else { return found };
            (at, depth) = (n + end.len(), d);
            continue;
        }
        let Some(name_end) = tag.iter().position(|b| b.is_ascii_whitespace() || b"/>".contains(b)).map(|n| open + n) else { return found };
        let mut attributes = Vec::new();
        at = name_end;
        // la balise est lue jusqu'au bout : se referme-t-elle seule ? `None` : elle est coupée
        let alone = loop {
            at += xml[at..].iter().take_while(|b| b.is_ascii_whitespace()).count();
            if xml[at..].starts_with(b">") || xml[at..].starts_with(b"/>") {
                let alone = xml[at] == b'/';
                at += 1 + alone as usize;
                break Some(alone);
            }
            let Some(equal) = to(at, b"=") else { break None };
            let from = equal + 1 + xml[equal + 1..].iter().take_while(|b| b.is_ascii_whitespace()).count();
            let quote @ (b"\"" | b"'") = xml.get(from..from + 1).unwrap_or_default() else { break None };
            let Some(end) = to(from + 1, quote) else { break None };
            let name = xml[at..equal].trim_ascii_end();
            if let Some(prefix) = name.strip_prefix(b"xmlns:") {
                ns.push((prefix, &xml[from + 1..end]));
            }
            attributes.push((name, from + 1..end));
            at = end + 1;
        };
        let bound = |prefix: &[u8]| ns.iter().rev().find(|(p, _)| *p == prefix).map(|(_, uri)| *uri);
        // un préfixe qui n'est déclaré nulle part a son sens habituel
        let is = |name: &[u8], uri: &[u8], usual: &[u8], local: &[u8]| {
            name.strip_suffix(local).and_then(|n| n.strip_suffix(b":")).is_some_and(|prefix| bound(prefix).map_or(prefix == usual, |u| u == uri))
        };
        let (rating, date) = (|name: &[u8]| is(name, XMP, b"xmp", b"Rating"), |name: &[u8]| is(name, XMP, b"xmp", b"MetadataDate"));
        let name = &xml[open + 1..name_end];
        if is(name, RDF, b"rdf", b"Description") && top.is_none_or(|top| top == depth) {
            top = Some(depth);
            for (name, value) in attributes {
                if rating(name) {
                    found.rating.get_or_insert(value);
                } else if date(name) {
                    found.date.get_or_insert(value);
                }
            }
            add = add.or(match bound(b"xmp") {
                Some(XMP) => Some((name_end, "")),
                None => Some((name_end, " xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\"")),
                Some(_) => return found,
            });
        }
        let Some(alone) = alone else { return found };
        if (rating(name) || date(name)) && top.is_some_and(|top| top + 1 == depth) {
            let place = if rating(name) { &mut found.rating } else { &mut found.date };
            match to(at, b"<") {
                Some(end) if !alone && xml[end..].starts_with(b"</") => drop(place.get_or_insert(at..end)),
                _ if rating(name) => return found, // vide, ou dit autrement
                _ => {}
            }
        }
        depth += !alone as usize;
    }
    if depth == 0 {
        found.add = add;
    }
    found
}

/// Met à l'heure une date XMP (`2026-10-09T00:23:42+02:00`), sans changer sa longueur ni son fuseau. Une autre forme reste telle
/// quelle.
fn stamp(date: &mut [u8], now: SystemTime) {
    let Ok(text) = std::str::from_utf8(date) else { return };
    let shift = match text.len().checked_sub(6).and_then(|n| text.get(n..)) {
        _ if text.ends_with('Z') => 0,
        Some(zone) if zone.starts_with(['+', '-']) => {
            let part = |r| zone.get(r).and_then(|n: &str| n.parse::<i64>().ok());
            let (Some(h), Some(m)) = (part(1..3), part(4..6)) else { return };
            (h * 3600 + m * 60) * if zone.starts_with('-') { -1 } else { 1 }
        }
        _ => return,
    };
    let Some(n) = text.get(11..).and_then(|time| time.find(['.', '+', '-', 'Z'])).map(|n| n + 11).filter(|n| [16, 19].contains(n)) else { return };
    let local = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()).saturating_add_signed(shift);
    let s = local % 86400;
    let text = format!("{}T{:02}:{:02}:{:02}", store::day(UNIX_EPOCH + Duration::from_secs(local)), s / 3600, s / 60 % 60, s % 60);
    date[..n].copy_from_slice(&text.as_bytes()[..n]);
}

/// De 0 à 5 étoiles, ou -1 (rejetée dans Bridge). Un nombre à virgule est permis (`4.0`).
fn stars_in(value: &[u8]) -> i8 {
    std::str::from_utf8(value).ok().and_then(|v| v.trim().parse::<f32>().ok()).map_or(0, |n| n.clamp(-1.0, 5.0) as i8)
}

/// La valeur d'un réglage, écrit en attribut (`nom="valeur"`, la forme de Lightroom) ou en élément (`<nom>valeur</nom>`). Pour lire
/// seulement, et même au milieu d'un fichier : ce qu'on change se cherche avec `places`.
fn value<'a>(xml: &'a [u8], name: &[u8]) -> Option<&'a [u8]> {
    let after = xml.windows(name.len()).position(|w| w == name)? + name.len();
    let rest = &xml[after..];
    let (skip, end) = match (rest.first()?, rest.get(1)) {
        (b'=', Some(&quote @ (b'"' | b'\''))) => (2, quote),
        (b'>', _) => (1, b'<'),
        _ => return None,
    };
    let text = &rest[skip..];
    Some(&text[..text.iter().position(|&b| b == end)?])
}

/// Les deux programmes d'Adobe : sa clé dans le registre, et sa place d'office. `lightroom:`, lui, lance Classic (vu avec 10.1 et 16.1).
const CLOUD: (&str, &str) = ("Adobe.LightroomCC", r"Adobe\Adobe Lightroom CC\lightroom.exe");
const CLASSIC: (&str, &str) = ("Adobe.AdobeLightroom", r"Adobe\Adobe Lightroom Classic\Lightroom.exe");

/// Lightroom, puis Lightroom Classic, s'ils sont installés.
pub fn installed() -> [Option<PathBuf>; 2] {
    [CLOUD, CLASSIC].map(|(class, usual)| {
        let known = open_command(class).and_then(|c| program(&c));
        let usual = || std::env::var_os("ProgramFiles").map(|dir| Path::new(&dir).join(usual));
        known.filter(|p| p.is_file()).or_else(|| usual().filter(|p| p.is_file()))
    })
}

/// Le programme d'une commande du registre. Adobe écrit le sien sans guillemets, espaces compris : il finit à `.exe`.
fn program(command: &str) -> Option<PathBuf> {
    let command = command.trim_start().trim_start_matches('"');
    let end = command.to_ascii_lowercase().find(".exe")? + 4;
    Some(command[..end].into())
}

/// Ce que Windows lance pour ouvrir un fichier de cette classe : `HKEY_CLASSES_ROOT\<class>\shell\open\command`.
fn open_command(class: &str) -> Option<String> {
    const HKEY_CLASSES_ROOT: isize = 0x8000_0000_u32 as i32 as isize;
    registry(HKEY_CLASSES_ROOT, &format!(r"{class}\shell\open\command"))
}

/// Le texte par défaut d'une clé du registre.
pub fn registry(hive: isize, key: &str) -> Option<String> {
    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(key: isize, sub: *const u16, value: *const u16, flags: u32, kind: *mut u32, data: *mut u16, size: *mut u32) -> i32;
    }
    const RRF_RT_REG_SZ: u32 = 2; // du texte, toujours fini par un zéro
    let sub: Vec<u16> = key.encode_utf16().chain([0]).collect();
    let mut text = [0u16; 1024];
    let mut size = std::mem::size_of_val(&text) as u32;
    // SAFETY : `sub` finit par un zéro, et `size` dit la place de `text`, en octets
    let failed = unsafe {
        RegGetValueW(hive, sub.as_ptr(), std::ptr::null(), RRF_RT_REG_SZ, std::ptr::null_mut(), text.as_mut_ptr(), &mut size)
    };
    let len = text.iter().position(|c| *c == 0)?;
    (failed == 0).then(|| String::from_utf16_lossy(&text[..len]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// Écrit `A.ARW` (vide) et son `.xmp`, rend le chemin du RAW.
    fn raw_with(name: &str, xmp: &[u8]) -> PathBuf {
        let d = std::env::temp_dir().join(format!("planche-xmp-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("A.ARW"), b"").unwrap();
        fs::write(d.join("A.xmp"), xmp).unwrap();
        d.join("A.ARW")
    }

    /// Même forme que les fichiers de Lightroom : la note en tête, les réglages plus loin.
    fn xmp(rating: &str, settings: &str, filler: usize) -> Vec<u8> {
        let table = "A".repeat(filler);
        format!(
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n <rdf:RDF>\n  <rdf:Description rdf:about=\"\"\n   xmp:Rating=\"{rating}\"\n   \
             xmp:CreatorTool=\"ILCE-7M5 v1.01\"\n   crs:Version=\"17.0\"\n   crs:Table_9A92=\"{table}\"\n   \
             crs:HasSettings=\"{settings}\"\n   crs:AlreadyApplied=\"False\">\n  </rdf:Description>\n </rdf:RDF>\n</x:xmpmeta>\n"
        )
        .into_bytes()
    }

    #[test]
    fn program_of_a_registry_command() {
        // tels que les installateurs d'Adobe les écrivent (10.1 et 16.1), puis avec des guillemets
        for (command, exe) in [
            (r#"C:\Program Files\Adobe\Adobe Lightroom CC\lightroom.exe "%L""#, r"C:\Program Files\Adobe\Adobe Lightroom CC\lightroom.exe"),
            (r#""D:\Été\Lightroom.EXE" "%1""#, r"D:\Été\Lightroom.EXE"),
        ] {
            assert_eq!(program(command), Some(PathBuf::from(exe)));
        }
        assert_eq!(program("rundll32 truc.dll"), None);
        assert_eq!(open_command("Planche.Nexiste.Pas"), None);
        assert!(open_command("batfile").is_some_and(|c| c.contains("%1")), "le registre se lit");
    }

    #[test]
    fn stars_and_development_are_read_from_the_sidecar() {
        assert_eq!(read(&raw_with("both", &xmp("4", "True", 100))), Some(Note { stars: 4, developed: true }));
        assert_eq!(read(&raw_with("rated", &xmp("2", "False", 100))), Some(Note { stars: 2, developed: false }));
        assert_eq!(read(&raw_with("developed", &xmp("0", "True", 100))), Some(Note { stars: 0, developed: true }));
    }

    #[test]
    fn a_sidecar_written_by_planche_is_read_back() {
        for stars in [1, 5] {
            assert_eq!(read(&raw_with("ecrit", sidecar(stars, "arw").as_bytes())), Some(Note { stars, developed: false }));
        }
    }

    #[test]
    fn rating_changes_the_stars_and_nothing_else() {
        // tel que Lightroom l'écrit, table de profil comprise : même longueur, seuls le chiffre et la date changent
        let before = String::from_utf8(xmp("0", "True", 3 << 20)).unwrap().replace("xmp:CreatorTool", "xmp:MetadataDate=\"2020-10-09T00:23:42+02:00\"\n   xmp:CreatorTool");
        let raw = raw_with("rate", before.as_bytes());
        assert_eq!(rate(&raw, 4, None).unwrap(), (0, 4));
        let after = fs::read_to_string(raw.with_extension("xmp")).unwrap();
        let date = after.split("MetadataDate=\"").nth(1).unwrap()[..25].to_string();
        assert!(date > "2026-12-21".to_string() && date.ends_with("+02:00"), "{date}");
        assert!(after.replace(&date, "2020-10-09T00:23:42+02:00").replace("Rating=\"4\"", "Rating=\"0\"") == before, "le reste a changé");
        assert_eq!(read(&raw), Some(Note { stars: 4, developed: true }));
        // annuler : seulement si personne n'y a touché depuis
        assert_eq!(rate(&raw, 0, Some(2)).unwrap(), (4, 4));
        assert_eq!(rate(&raw, 0, Some(4)).unwrap(), (4, 0));
        let mut date = *b"2026-10-09T00:23+02:00";
        stamp(&mut date, UNIX_EPOCH + Duration::from_secs(23 * 3600));
        assert_eq!(&date, b"1970-01-02T01:00+02:00");
        assert_eq!(fs::read_dir(raw.parent().unwrap()).unwrap().count(), 2, "aucun fichier provisoire ne reste");
    }

    #[test]
    fn stars_can_be_added_where_there_were_none() {
        for (name, xml, expected) in [
            ("plus", r#"<rdf:Description a="x>y" xmlns:xmp="http://ns.adobe.com/xap/1.0/" crs:B="1"><c/></rdf:Description>"#, r#"<rdf:Description xmp:Rating="3" a="x>y" xmlns:xmp="http://ns.adobe.com/xap/1.0/" crs:B="1"><c/></rdf:Description>"#),
            ("ns", r#"<rdf:Description a="1"/>"#, r#"<rdf:Description xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmp:Rating="3" a="1"/>"#),
            ("moins", r#"<rdf:Description xmp:Rating="-1"/>"#, r#"<rdf:Description xmp:Rating="3"/>"#),
            ("element", "<rdf:Description><xmp:Rating>5</xmp:Rating></rdf:Description>", "<rdf:Description><xmp:Rating>3</xmp:Rating></rdf:Description>"),
        ] {
            let raw = raw_with(name, xml.as_bytes());
            rate(&raw, 3, None).unwrap();
            assert_eq!(fs::read_to_string(raw.with_extension("xmp")).unwrap(), expected);
        }
        // rejetée dans Bridge : pas d'étoile, donc rien à enlever ; annuler lui rend sa marque
        let rejected = r#"<rdf:Description xmp:Rating="-1"/>"#;
        let raw = raw_with("rejetee", rejected.as_bytes());
        for (stars, left, done) in [(0, None, (-1, -1)), (3, None, (-1, 3)), (-1, Some(3), (3, -1))] {
            assert_eq!(rate(&raw, stars, left).unwrap(), done);
        }
        assert_eq!(fs::read_to_string(raw.with_extension("xmp")).unwrap(), rejected);
        // pas du XMP, ou une écriture inconnue : refusé, et laissé tel quel
        for xml in ["", "n'importe quoi", r#"<rdf:Description xmp:Rating="2"#] {
            let raw = raw_with("refus", xml.as_bytes());
            assert_eq!(rate(&raw, 3, None).unwrap_err().kind(), io::ErrorKind::InvalidData);
            assert_eq!(fs::read_to_string(raw.with_extension("xmp")).unwrap(), xml);
        }
        // sans .xmp : il est créé, sauf pour dire « aucune étoile » ; sans RAW (disque débranché), jamais
        let raw = raw_with("cree", b"");
        fs::remove_file(raw.with_extension("xmp")).unwrap();
        assert_eq!(rate(&raw, 0, None).unwrap(), (0, 0));
        assert_eq!(read(&raw), None);
        assert_eq!(rate(&raw, 2, None).unwrap(), (0, 2));
        assert_eq!(fs::read_to_string(raw.with_extension("xmp")).unwrap(), sidecar(2, "ARW"));
        fs::remove_file(&raw).unwrap();
        assert_eq!(rate(&raw, 1, None).unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_sidecar_being_written_is_waited_for() {
        use std::os::windows::fs::OpenOptionsExt;
        let raw = raw_with("pris", &xmp("1", "True", 10));
        let held = OpenOptions::new().write(true).share_mode(0).open(raw.with_extension("xmp")).unwrap();
        let lightroom = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(held);
        });
        assert_eq!(rate(&raw, 5, None).unwrap(), (1, 5));
        lightroom.join().unwrap();
        let _held = OpenOptions::new().write(true).share_mode(0).open(raw.with_extension("xmp")).unwrap();
        assert_eq!(rate(&raw, 3, None).unwrap_err().raw_os_error(), Some(32));
    }

    /// Ce que d'autres logiciels écrivent, chaque fois avec les étoiles à lire, puis le fichier attendu avec trois étoiles.
    #[test]
    fn stars_are_found_where_they_are_and_nowhere_else() {
        const NS: &str = r#"xmlns:xmp="http://ns.adobe.com/xap/1.0/""#;
        let autre = r#"xmlns:ns1="http://ns.adobe.com/xap/1.0/""#;
        for (name, before, stars, expected) in [
            // le même texte dans un commentaire, une légende ou une description imbriquée n'est pas la note
            ("commentaire", format!(r#"<!-- xmp:Rating="5" --><rdf:Description {NS} xmp:Rating="1"/>"#), 1, r#"<!-- xmp:Rating="5" --><rdf:Description NS xmp:Rating="3"/>"#),
            ("legende", format!(r#"<rdf:Description {NS} dc:title="xmp:Rating='5' <rdf:Description" xmp:Rating="1"/>"#), 1, r#"<rdf:Description NS dc:title="xmp:Rating='5' <rdf:Description" xmp:Rating="3"/>"#),
            ("texte", format!(r#"<rdf:Description {NS}><dc:title>xmp:Rating="5"</dc:title></rdf:Description>"#), 0, r#"<rdf:Description xmp:Rating="3" NS><dc:title>xmp:Rating="5"</dc:title></rdf:Description>"#),
            ("cdata", format!(r#"<rdf:Description {NS}><dc:title><![CDATA[<xmp:Rating>5</xmp:Rating>]]></dc:title></rdf:Description>"#), 0, r#"<rdf:Description xmp:Rating="3" NS><dc:title><![CDATA[<xmp:Rating>5</xmp:Rating>]]></dc:title></rdf:Description>"#),
            ("imbriquee", format!(r#"<rdf:Description {NS}><a:b><rdf:Description xmp:Rating="5"/></a:b><xmp:Rating>1</xmp:Rating></rdf:Description>"#), 1, r#"<rdf:Description NS><a:b><rdf:Description xmp:Rating="5"/></a:b><xmp:Rating>3</xmp:Rating></rdf:Description>"#),
            // une description par famille de réglages (ExifTool), la note dans la dernière
            ("plusieurs", format!(r#"<rdf:RDF><rdf:Description a:b="1"><a:c>x</a:c></rdf:Description><rdf:Description {NS}><xmp:Rating>4</xmp:Rating></rdf:Description></rdf:RDF>"#), 4, r#"<rdf:RDF><rdf:Description a:b="1"><a:c>x</a:c></rdf:Description><rdf:Description NS><xmp:Rating>3</xmp:Rating></rdf:Description></rdf:RDF>"#),
            // le préfixe est libre : c'est l'adresse qui compte
            ("prefixe", format!(r#"<rdf:Description {autre} ns1:Rating="4"/>"#), 4, r#"<rdf:Description xmlns:ns1="http://ns.adobe.com/xap/1.0/" ns1:Rating="3"/>"#),
            ("apres", format!(r#"<rdf:Description ns1:Rating="4" {autre}/>"#), 4, r#"<rdf:Description ns1:Rating="3" xmlns:ns1="http://ns.adobe.com/xap/1.0/"/>"#),
            ("voisine", format!(r#"<rdf:Description {NS} xmp:RatingPercent="75" xmp:Rating="4"/>"#), 4, r#"<rdf:Description NS xmp:RatingPercent="75" xmp:Rating="3"/>"#),
            ("espaces", format!(r#"<rdf:Description {NS} xmp:Rating = '4' />"#), 4, r#"<rdf:Description NS xmp:Rating = '3' />"#),
            ("decimale", format!(r#"<rdf:Description {NS} xmp:Rating="4.0"/>"#), 4, r#"<rdf:Description NS xmp:Rating="3"/>"#),
            ("attribut", format!("\u{feff}<rdf:Description {NS}>\r\n<xmp:Rating a:b='>'> 4 </xmp:Rating>\r\n</rdf:Description>"), 4, "\u{feff}<rdf:Description NS>\r\n<xmp:Rating a:b='>'>3</xmp:Rating>\r\n</rdf:Description>"),
        ] {
            let raw = raw_with(name, before.as_bytes());
            assert_eq!(read(&raw).unwrap().stars, stars, "{name}");
            assert_eq!(rate(&raw, 3, None).unwrap(), (stars as i8, 3), "{name}");
            assert_eq!(fs::read_to_string(raw.with_extension("xmp")).unwrap(), expected.replace("NS", NS), "{name}");
            assert_eq!(read(&raw).unwrap().stars, 3, "{name}");
        }
    }

    #[test]
    fn stars_far_from_the_start_are_read_too() {
        let far = format!(r#"<rdf:RDF><rdf:Description crs:HasSettings="True" crs:Table="{}"/><rdf:Description><xmp:Rating>4</xmp:Rating></rdf:Description></rdf:RDF>"#, "A".repeat(3 << 20));
        let raw = raw_with("loin", far.as_bytes());
        assert_eq!(read(&raw), Some(Note { stars: 4, developed: true }));
        assert_eq!(rate(&raw, 5, None).unwrap(), (4, 5));
        assert!(fs::read_to_string(raw.with_extension("xmp")).unwrap() == far.replace(">4<", ">5<"));
    }

    #[test]
    fn a_damaged_sidecar_is_left_as_it_is() {
        let utf16: Vec<u8> = "\u{feff}<rdf:Description xmp:Rating=\"2\"/>".encode_utf16().flat_map(u16::to_le_bytes).collect();
        for (name, xml) in [
            ("utf16", &utf16[..]),
            ("coupe", br#"<rdf:RDF><rdf:Description crs:Exposure="1"><crs:Curve>0, 0"#),
            ("coupe-commentaire", br#"<rdf:RDF><rdf:Description crs:Exposure="1"/><!-- "#),
            ("vide", br#"<rdf:Description><xmp:Rating/></rdf:Description>"#),
            ("detour", br#"<rdf:Description><xmp:Rating><rdf:value>2</rdf:value></xmp:Rating></rdf:Description>"#),
        ] {
            let raw = raw_with(name, xml);
            assert_eq!(rate(&raw, 3, None).map_err(|e| e.kind()), Err(io::ErrorKind::InvalidData), "{name}");
            assert_eq!(fs::read(raw.with_extension("xmp")).unwrap(), xml, "{name}");
        }
    }

    #[test]
    fn a_sidecar_being_read_elsewhere_is_waited_for() {
        use std::os::windows::fs::OpenOptionsExt;
        // un antivirus ou l'indexation lit le fichier : il ne peut pas être remplacé tant que ce n'est pas fini
        let raw = raw_with("lu", b"<rdf:Description/>");
        let open = || OpenOptions::new().read(true).share_mode(3).open(raw.with_extension("xmp")).unwrap();
        let held = open();
        let reader = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(held);
        });
        assert_eq!(rate(&raw, 5, None).unwrap(), (0, 5));
        reader.join().unwrap();
        fs::write(raw.with_extension("xmp"), "<rdf:Description/>").unwrap();
        let _held = open();
        assert_eq!(rate(&raw, 3, None).unwrap_err().raw_os_error(), Some(32), "pas « protégé en écriture »");
        assert_eq!(fs::read_to_string(raw.with_extension("xmp")).unwrap(), "<rdf:Description/>");
        assert_eq!(fs::read_dir(raw.parent().unwrap()).unwrap().count(), 2, "aucun fichier provisoire ne reste");
    }

    #[test]
    fn a_long_path_gets_its_sidecar() {
        let raw = raw_with("long", b"");
        let deep = raw.parent().unwrap().join("d".repeat(120)).join("e".repeat(120));
        fs::create_dir_all(deep.parent().unwrap().parent().unwrap().canonicalize().unwrap().join("d".repeat(120)).join("e".repeat(120))).unwrap();
        fs::write(deep.join("A.ARW"), b"").unwrap();
        assert_eq!(rate(&deep.join("A.ARW"), 2, None).unwrap(), (0, 2));
        assert_eq!(read(&deep.join("A.ARW")).unwrap().stars, 2);
    }

    #[test]
    fn a_linked_sidecar_stays_a_link() {
        let raw = raw_with("lien", b"");
        let (link, real) = (raw.with_extension("xmp"), raw.with_file_name("ailleurs.txt"));
        fs::rename(&link, &real).unwrap();
        fs::write(&real, "<rdf:Description/>").unwrap();
        if std::os::windows::fs::symlink_file(&real, &link).is_err() {
            return; // Windows ne laisse pas tout le monde créer un lien
        }
        assert_eq!(rate(&raw, 3, None).unwrap(), (0, 3));
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert!(fs::read_to_string(&real).unwrap().contains("xmp:Rating=\"3\""));
    }

    #[test]
    fn two_raws_of_the_same_name_rated_together_share_one_sidecar() {
        let raw = raw_with("homonymes", b"");
        let xmp = raw.with_extension("xmp");
        fs::write(raw.with_extension("DNG"), b"").unwrap();
        fs::write(raw.with_file_name("A.ARW.xmp"), "à un autre logiciel").unwrap();
        for start in [None, Some("<rdf:Description/>"), Some("<rdf:Description xmp:Rating=\"1\"/>")] {
            let _ = fs::remove_file(&xmp);
            if let Some(start) = start {
                fs::write(xmp.with_extension("XMP"), start).unwrap();
            }
            std::thread::scope(|s| {
                let two = [raw.clone(), raw.with_extension("DNG")].map(|raw| s.spawn(move || rate(&raw, 5, None).unwrap().1));
                assert_eq!(two.map(|t| t.join().unwrap()), [5, 5]);
            });
            let text = fs::read_to_string(&xmp).unwrap();
            assert_eq!(text.matches("xmp:Rating=\"5\"").count(), 1, "{text}");
        }
        assert_eq!(fs::read_to_string(raw.with_file_name("A.ARW.xmp")).unwrap(), "à un autre logiciel");
        assert_eq!(fs::read_dir(raw.parent().unwrap()).unwrap().count(), 4);
    }

    #[test]
    fn a_raw_without_sidecar_has_no_note() {
        let raw = raw_with("none", b"");
        fs::remove_file(raw.with_extension("xmp")).unwrap();
        assert_eq!(read(&raw), None);
    }

    #[test]
    fn rating_written_as_an_element_is_read_too() {
        let other_tool = b"<x:xmpmeta><rdf:Description>\n<xmp:Rating>3</xmp:Rating>\n<crs:HasSettings>True</crs:HasSettings>\n</rdf:Description></x:xmpmeta>";
        assert_eq!(read(&raw_with("element", other_tool)), Some(Note { stars: 3, developed: true }));
    }

    #[test]
    fn odd_ratings_never_break_the_display() {
        // -1 veut dire « rejetée » dans Adobe Bridge : pas d'étoile
        assert_eq!(read(&raw_with("rejected", &xmp("-1", "False", 10))).unwrap().stars, 0);
        assert_eq!(read(&raw_with("too-many", &xmp("9", "False", 10))).unwrap().stars, 5);
        assert_eq!(read(&raw_with("text", &xmp("beaucoup", "False", 10))).unwrap().stars, 0);
        assert_eq!(read(&raw_with("empty", b"")), Some(Note::default()));
        assert_eq!(read(&raw_with("garbage", &[0xFF, 0xFE, 0x00, 0x12])), Some(Note::default()));
    }

    #[test]
    fn development_is_found_after_a_huge_embedded_table() {
        // Lightroom range des tables de plusieurs dizaines de Mo avant ce marqueur : on lit le début et la fin, pas le milieu
        assert_eq!(read(&raw_with("huge-true", &xmp("5", "True", 3 << 20))), Some(Note { stars: 5, developed: true }));
        assert_eq!(read(&raw_with("huge-false", &xmp("1", "False", 3 << 20))), Some(Note { stars: 1, developed: false }));
    }

    #[test]
    fn a_marker_sitting_just_past_the_first_block_is_not_missed() {
        // quelle que soit la taille du remplissage, le marqueur ne doit jamais tomber entre le début et la fin lus
        for filler in [(64 << 10) - 200, (64 << 10) - 120, 64 << 10, (64 << 10) + 500, 1 << 20, (1 << 20) + (64 << 10)] {
            assert_eq!(read(&raw_with("edge", &xmp("3", "True", filler))), Some(Note { stars: 3, developed: true }), "{filler}");
        }
    }

    /// Un fichier de `len` octets dont le marqueur de développement commence exactement à l'octet `at`.
    fn xmp_marker_at(at: usize, len: usize) -> Vec<u8> {
        let mut x = b"<x:xmpmeta><rdf:Description xmp:Rating=\"2\" crs:Table=\"".to_vec();
        x.resize(at - 2, b'A');
        x.extend(b"\" crs:HasSettings=\"True\" crs:Other=\"");
        x.resize(len - 3, b'B');
        x.extend(b"\"/>");
        x
    }

    #[test]
    fn a_marker_cut_by_the_end_of_the_first_block_is_read_from_the_second() {
        let (head, tail) = (HEAD as usize, TAIL as usize);
        // le marqueur commence 10 octets avant la fin du premier bloc : la première lecture le coupe en deux.
        // Tant que la seconde lecture touche la première, elle doit reculer assez pour le reprendre en entier.
        for len in [head + 500, head + tail - 5, head + tail] {
            let note = read(&raw_with("cut", &xmp_marker_at(head - 10, len)));
            assert_eq!(note, Some(Note { stars: 2, developed: true }), "fichier de {len} octets");
        }
    }

    /// Vrais fichiers, COPIÉS à part (il y écrit) : `GALERIE_TEST_COPIE=... cargo test rate_real -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn rate_real_copies() {
        let root = std::env::var("GALERIE_TEST_COPIE").unwrap();
        let raws: Vec<_> = crate::scan::walk(Path::new(&root)).0.into_iter().map(|f| Path::new(&root).join(f.rel)).collect();
        let masked = |xml: &[u8]| {
            let mut xml = xml.to_vec();
            let seen = places(&xml);
            for at in [seen.rating, seen.date] {
                xml[at.unwrap()].fill(b'_');
            }
            xml
        };
        let started = std::time::Instant::now();
        for raw in &raws {
            let xmp = raw.with_extension("xmp");
            let (before, note) = (fs::read(&xmp).unwrap(), read(raw).unwrap());
            for stars in [(note.stars + 1) % 6, note.stars] {
                rate(raw, stars as i8, None).unwrap();
                let after = fs::read(&xmp).unwrap();
                assert!(masked(&after) == masked(&before), "{}", xmp.display());
                assert_eq!(read(raw), Some(Note { stars, ..note }), "{}", xmp.display());
            }
        }
        println!("{} fichiers, deux fois, en {:?}", raws.len(), started.elapsed());
    }

    /// Vrais fichiers : `GALERIE_TEST_ROOT=... cargo test real_sidecars -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_sidecars() {
        let root = std::env::var("GALERIE_TEST_ROOT").unwrap();
        let raws: Vec<_> = crate::scan::walk(Path::new(&root)).0.into_iter().filter(|f| f.rel.to_lowercase().ends_with(".arw")).collect();
        let started = std::time::Instant::now();
        let notes: Vec<Note> = raws.iter().filter_map(|f| read(&Path::new(&root).join(&f.rel))).collect();
        let rated = notes.iter().filter(|n| n.stars > 0).count();
        let developed = notes.iter().filter(|n| n.developed).count();
        println!("{} RAW, {} notes, {rated} notées, {developed} développées, en {:?}", raws.len(), notes.len(), started.elapsed());
        // comptés à part, par un autre moyen, le 21/12/2026
        assert_eq!((notes.len(), rated, developed), (468, 288, 440));
        let by_stars = |s| notes.iter().filter(|n| n.stars == s).count();
        assert_eq!([by_stars(1), by_stars(2), by_stars(3), by_stars(4), by_stars(5)], [158, 31, 15, 53, 31]);
    }
}
