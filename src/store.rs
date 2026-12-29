//! Ce que l'application retient (favoris, tri, titres) dans son propre dossier, et la copie sans écrasement.
//!
//! Règle pour `state.json` : on ajoute des champs, on ne change jamais le type ni le sens d'un champ existant. Une version
//! garde les champs qu'elle ne connaît pas (`rest`) : revenir à une ancienne version puis à la nouvelle ne perd rien.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, BufRead, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhotoState {
    #[serde(default)]
    pub fav: bool,
    /// 0 aucun, 1 gardée, 2 rejetée
    #[serde(default)]
    pub flag: u8,
    /// Étoiles (1 à 5) d'une photo sans RAW ; celles d'un RAW sont dans son `.xmp` (voir `lightroom::rate`).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub stars: u8,
    /// Empreinte du fichier (voir `reattach`). Absente des états écrits avant elle : notée à la relecture suivante.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// RAW réuni avec le JPEG de l'appareil : l'empreinte de ce JPEG, qui reprend les marques si le RAW est supprimé (voir `join`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub twin: Option<String>,
    /// Champs écrits par une version plus récente : gardés tels quels.
    #[serde(flatten)]
    pub rest: BTreeMap<String, serde_json::Value>,
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

impl PhotoState {
    /// Ni favori, ni tri, ni étoile, ni champ d'une version plus récente : l'entrée n'a plus de raison d'être écrite.
    pub fn is_blank(&self) -> bool {
        !self.fav && self.flag == 0 && self.stars == 0 && self.rest.is_empty()
    }
}

/// Un dossier renommé ou déplacé change la clé de ses photos (leur chemin) : leur tri est retrouvé par l'empreinte du
/// fichier (nom, poids, date, voir `scan::Photo::id`), qui ne change pas. `current` : (clé, empreinte) des photos
/// présentes. Une entrée part vers une photo seulement si l'empreinte désigne une seule photo de chaque côté (deux copies
/// du même fichier ne partagent rien), si elle ne correspond plus à la photo qui est à sa place (dossier parti, ou remplacé
/// par un autre du même nom), et si cette place a bien été lue (`gone`) : un sous-dossier momentanément illisible ne se fait
/// pas prendre son tri. Une photo qui a son propre tri le garde, sauf s'il est celui d'un autre fichier, disparu.
/// Note aussi l'empreinte des photos triées (première relecture, ré-export). `true` si quelque chose a changé.
/// shortcut: une carte resservie avec les mêmes numéros et copiée par l'explorateur, sans que les anciennes photos soient
/// ailleurs, hérite de leurs marques : rien ne la distingue d'un ré-export (l'import, lui, le sait : voir `forget_others`)
pub fn reattach(photos: &mut BTreeMap<String, PhotoState>, current: &[(String, String)], gone: impl Fn(&str) -> bool) -> bool {
    let mut changed = recase(photos, current.iter().map(|(k, _)| k.as_str()));
    let now: HashMap<&str, &str> = current.iter().map(|(k, id)| (k.as_str(), id.as_str())).collect();
    let mut copies: HashMap<&str, usize> = HashMap::new();
    for (_, id) in current {
        *copies.entry(id).or_default() += 1;
    }
    let orphan = |key: &str, p: &PhotoState| now.get(key).is_none_or(|id| p.id.as_deref().is_some_and(|was| was != *id));
    let mut orphans: HashMap<&str, Option<&str>> = HashMap::new(); // None : plusieurs orphelines, on ne choisit pas
    let mut away: HashMap<&str, Option<&str>> = HashMap::new(); // celles des autres dossiers photo, qui passent après
    for (key, p) in photos.iter().filter(|(k, p)| orphan(k, p)) {
        let Some(id) = &p.id else { continue };
        if elsewhere(key) {
            let same = |k: &str| (photos[k].fav, photos[k].flag, photos[k].stars, &photos[k].rest) == (p.fav, p.flag, p.stars, &p.rest);
            away.entry(id).and_modify(|k| *k = k.filter(|k| same(k))).or_insert(Some(key));
        } else {
            orphans.entry(id).and_modify(|k| *k = None).or_insert(Some(key));
        }
    }
    let mut moved: Vec<(String, String, PhotoState)> = Vec::new();
    for (key, id) in current.iter().filter(|(_, id)| copies[id.as_str()] == 1) {
        if let Some(Some(old)) = orphans.get(id.as_str()).or_else(|| away.get(id.as_str())) {
            if (elsewhere(old) || gone(old)) && photos.get(key).is_none_or(|p| orphan(key, p)) {
                moved.push((old.to_string(), key.clone(), photos[*old].clone()));
            }
        }
    }
    // RAW renumérotés sur place (« Mariage-001 », « -002 »… après suppression de quelques-uns) : le nom, qui fait partie de
    // l'empreinte, désigne maintenant une autre photo ; poids et date désignent encore la bonne. Seulement là où un nom a changé
    // de photo : ailleurs, une voisine de rafale au même poids prendrait la marque d'une photo supprimée.
    let dir = |k: &str| k.rsplit_once('/').map_or(String::new(), |(d, _)| d.to_string());
    let file = |k: &str, id: &str| (dir(k), id.split_once('|').map_or(String::new(), |(_, rest)| rest.to_string()));
    let left: Vec<(&String, &PhotoState, &str)> = photos
        .iter()
        .filter(|(k, p)| !k.contains('|') && !elsewhere(k) && orphan(k, p))
        .filter_map(|(k, p)| Some((k, p, p.id.as_deref().filter(|id| !copies.contains_key(id))?)))
        .collect();
    let taken: HashSet<String> = left.iter().filter(|(k, ..)| now.contains_key(k.as_str())).map(|(k, ..)| dir(k)).collect();
    if !taken.is_empty() {
        let mut found: HashMap<(String, String), Vec<&String>> = HashMap::new();
        for (key, id) in current.iter().filter(|(k, _)| !k.contains('|') && taken.contains(&dir(k))) {
            found.entry(file(key, id)).or_default().push(key);
        }
        let mut renumbered: HashSet<String> = HashSet::new();
        for (old, p, id) in &left {
            if let Some([key]) = found.get(&file(old, id)).map(|v| &v[..]).filter(|_| gone(old)) {
                if photos.get(*key).is_none_or(|p| orphan(key, p)) {
                    moved.push((old.to_string(), key.to_string(), (*p).clone()));
                    renumbered.insert(dir(old));
                }
            }
        }
        // et la marque d'une photo supprimée ne reste pas à celle qui a pris son nom
        let lost: Vec<String> = left.iter().map(|(k, ..)| k.to_string()).filter(|k| now.contains_key(k.as_str()) && renumbered.contains(&dir(k))).collect();
        lost.iter().for_each(|k| drop(photos.remove(k)));
    }
    // toutes partent avant qu'aucune n'arrive : deux dossiers peuvent avoir échangé leur nom
    for (old, _, _) in &moved {
        // photo finie remplacée à sa place : c'est peut-être un ré-export, dont l'ancienne version a été rangée ailleurs ;
        // la marque la suit et reste. Un RAW ne se ré-exporte pas : la sienne ne fait que suivre. Un autre dossier photo garde
        // les siennes : cette photo n'en est peut-être qu'une copie, et y revenir doit tout rendre.
        if !elsewhere(old) && !(old.contains('|') && now.contains_key(old.as_str())) {
            photos.remove(old);
        }
    }
    changed |= !moved.is_empty();
    photos.extend(moved.into_iter().map(|(_, new, p)| (new, p)));
    for (key, id) in current {
        if let Some(p) = photos.get_mut(key).filter(|p| p.id.as_ref() != Some(id)) {
            p.id = Some(id.clone());
            changed = true;
        }
    }
    changed
}

/// Un JPEG de l'appareil réuni avec son RAW n'a plus de clé à lui : ses marques passent au RAW. `twins` : (clé du RAW, clé et
/// empreinte du JPEG quand il était à part). Il a pu changer de dossier entre-temps : l'empreinte le retrouve, avec les mêmes
/// précautions que `reattach`. Un export du même nom qui a gardé la clé garde aussi les marques.
/// Triés chacun de leur côté, le favori reste, et « gardée » l'emporte sur « rejetée ». Le RAW supprimé ensuite et le JPEG gardé,
/// les marques reviennent au JPEG (`PhotoState::twin`). `true` si quelque chose a changé.
pub fn join(photos: &mut BTreeMap<String, PhotoState>, twins: &[(String, String, String)], current: &[(String, String)], gone: impl Fn(&str) -> bool) -> bool {
    let here: HashMap<&str, &String> = current.iter().map(|(k, id)| (k.as_str(), id)).collect();
    let mut changed = false;
    let mut by_id: HashMap<&str, Option<&String>> = HashMap::new(); // None : plusieurs copies, on ne choisit pas
    for (key, id) in current {
        by_id.entry(id).and_modify(|k| *k = None).or_insert(Some(key));
    }
    let parted = |k: &str, p: &PhotoState| {
        let jpeg = by_id.get(p.twin.as_deref()?).copied().flatten()?;
        (!here.contains_key(k) && !elsewhere(k) && gone(k)).then(|| (k.to_string(), jpeg))
    };
    for (raw, jpeg) in photos.iter().filter_map(|(k, p)| parted(k, p)).collect::<Vec<_>>() {
        if !photos.contains_key(jpeg) {
            let mut p = photos.remove(&raw).expect("entrée listée");
            p.id = p.twin.take();
            photos.insert(jpeg.clone(), p);
            changed = true;
        }
    }
    if twins.is_empty() {
        return changed;
    }
    let mut lost: HashMap<String, Vec<String>> = HashMap::new(); // empreinte → clés sans photo
    for (key, p) in photos.iter().filter(|(k, _)| !here.contains_key(k.as_str())) {
        if let Some(id) = &p.id {
            lost.entry(id.clone()).or_default().push(key.clone());
        }
    }
    let mut copies: HashMap<&str, usize> = HashMap::new();
    for (_, _, id) in twins {
        *copies.entry(id).or_default() += 1;
    }
    for (raw, key, id) in twins {
        let own = !here.contains_key(key.as_str()) && photos.get(key).is_some_and(|p| p.id.as_ref().is_none_or(|was| was == id));
        let old = if own {
            Some(key)
        } else {
            match lost.get(id).map(Vec::as_slice) {
                Some([one]) if copies[id.as_str()] == 1 && (elsewhere(one) || gone(one)) => Some(one),
                _ => None,
            }
        };
        // un autre dossier photo garde sa marque (voir `reattach`) : elle n'est reprise que par une photo qui n'en a pas
        let jpeg = match old {
            Some(old) if elsewhere(old) && photos.contains_key(raw) => None,
            Some(old) if elsewhere(old) => photos.get(old).cloned(),
            Some(old) => photos.remove(old),
            None => None,
        };
        if let Some(p) = photos.get_mut(raw).filter(|p| p.twin.as_ref() != Some(id)) {
            p.twin = Some(id.clone());
            changed = true;
        }
        let Some(jpeg) = jpeg else { continue };
        let p = photos.entry(raw.clone()).or_default();
        p.twin = Some(id.clone());
        p.fav |= jpeg.fav;
        p.flag = if [p.flag, jpeg.flag].contains(&1) { 1 } else { p.flag.max(jpeg.flag) };
        p.stars = p.stars.max(jpeg.stars);
        for (field, value) in jpeg.rest {
            p.rest.entry(field).or_insert(value);
        }
        p.id = here.get(raw.as_str()).map(|id| id.to_string());
        changed = true;
    }
    changed
}

/// Des photos arrivent sous ces clés, avec ces empreintes : la marque laissée là par une autre photo, partie depuis, n'est pas
/// pour elles. Elle attend sa photo sous une clé à part, comme celles des autres dossiers photo (`elsewhere`) : un dossier renommé
/// pour libérer son nom retrouve son tri à la relecture suivante.
pub fn forget_others(photos: &mut BTreeMap<String, PhotoState>, arriving: &[(String, String)]) {
    for (key, _) in arriving {
        let theirs = |id: &String| arriving.iter().any(|(k, i)| k == key && i == id);
        if photos.get(key).is_some_and(|p| p.id.as_ref().is_some_and(|id| !theirs(id))) {
            let p = photos.remove(key).expect("entrée ci-dessus");
            photos.insert(format!("//parti/{}/{key}", p.id.as_deref().unwrap_or_default()), p);
        }
    }
}

/// Windows ne distingue pas `handball` de `Handball` : une entrée dont le nom n'a changé que de majuscules prend le nom lu
/// sur le disque (`names`), sauf s'il est déjà pris. `true` si quelque chose a changé.
fn recase<'a, T>(entries: &mut BTreeMap<String, T>, names: impl Iterator<Item = &'a str> + Clone) -> bool {
    let exact: HashSet<&str> = names.clone().collect();
    let lost: Vec<String> = entries.keys().filter(|k| !exact.contains(k.as_str())).cloned().collect();
    if lost.is_empty() {
        return false;
    }
    let by_case: HashMap<String, &str> = names.map(|n| (n.to_lowercase(), n)).collect();
    let mut changed = false;
    for old in lost {
        if let Some(new) = by_case.get(&old.to_lowercase()).filter(|n| !entries.contains_key(**n)) {
            let entry = entries.remove(&old).expect("entrée listée");
            entries.insert(new.to_string(), entry);
            changed = true;
        }
    }
    changed
}

/// Titre, catégorie et couverture d'un dossier dont seules les majuscules ont changé. `rels` : les shootings présents,
/// `files` : leurs photos, pour le chemin de la couverture.
pub fn recase_shoots(shoots: &mut BTreeMap<String, ShootState>, rels: &[&str], files: &[&str]) -> bool {
    let mut changed = recase(shoots, rels.iter().copied());
    for s in shoots.values_mut() {
        let mut cover: BTreeMap<String, ()> = s.cover.iter().map(|c| (c.clone(), ())).collect();
        if recase(&mut cover, files.iter().copied()) {
            s.cover = cover.into_keys().next();
            changed = true;
        }
    }
    changed
}

/// Quelques-unes de ces empreintes, toujours les mêmes tant que la collection change peu : celles dont le hachage est le plus
/// petit. Une photo ajoutée ou retirée n'en remplace qu'une. (Une version de Planche qui hacherait autrement les note à nouveau.)
pub fn sample(ids: &[&str]) -> Vec<String> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let hash = |id: &str| {
        let mut h = DefaultHasher::new();
        id.hash(&mut h);
        h.finish()
    };
    let mut ids: Vec<(u64, &str)> = ids.iter().map(|id| (hash(id), *id)).collect();
    ids.sort_unstable();
    ids.into_iter().take(5).map(|(_, id)| id.to_string()).collect()
}

/// Titre, catégorie et couverture suivent un dossier renommé ou déplacé, reconnu à ses photos (`ShootState::photos`). `now` : les
/// collections présentes et les empreintes de leurs photos ; `gone` : l'ancienne place a bien été lue. Une entrée part si aucune de
/// ses photos n'y est plus, vers la seule collection qui en a la plupart, et seulement si celle-ci n'a pas déjà les siens.
/// Note aussi les empreintes des collections présentes. `true` si quelque chose a changé.
pub fn follow_shoots(shoots: &mut BTreeMap<String, ShootState>, now: &[(&str, Vec<&str>)], gone: impl Fn(&str) -> bool) -> bool {
    if shoots.is_empty() {
        return false;
    }
    let samples: HashMap<&str, Vec<String>> = now.iter().map(|(rel, ids)| (*rel, sample(ids))).collect();
    fn name(id: &str) -> &str {
        id.split('|').next().unwrap_or(id)
    }
    let raw = |id: &str| crate::scan::kind(name(id)).is_some_and(|(_, _, raw)| raw);
    // dans le doute, elle est restée : une photo finie exportée à nouveau garde son nom ; et une collection reconnue à ses photos
    // finies l'est à ses RAW dès qu'il en arrive (ou l'inverse), les premières étant peut-être encore là
    let same = |noted: &str, id: &str| noted == id || raw(noted) != raw(id) || !raw(id) && name(noted) == name(id);
    let left = |rel: &str, s: &ShootState| {
        let still = now.iter().any(|(r, ids)| *r == rel && s.photos.iter().any(|noted| ids.iter().any(|id| same(noted, id))));
        !s.photos.is_empty() && !elsewhere(rel) && !still && gone(rel)
    };
    let mut to: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (old, s) in shoots.iter().filter(|(rel, s)| left(rel, s)) {
        let most = |there: &[String]| there.iter().filter(|id| s.photos.contains(id)).count() * 2 > there.len().max(s.photos.len());
        let found: Vec<&str> = samples.iter().filter(|(_, there)| most(there)).map(|(rel, _)| *rel).collect();
        if let [new] = found[..] {
            to.entry(new).or_default().push(old.clone());
        }
    }
    // toutes partent avant qu'aucune n'arrive : deux dossiers peuvent avoir échangé leur nom
    let free = |new: &str| shoots.get(new).is_none_or(|s| left(new, s));
    let moves: Vec<(&str, String)> = to.into_iter().filter(|(new, old)| old.len() == 1 && free(new)).map(|(new, mut old)| (new, old.remove(0))).collect();
    let moved: Vec<(&str, String, ShootState)> = moves.into_iter().filter_map(|(new, old)| shoots.remove(&old).map(|s| (new, old, s))).collect();
    let mut changed = !moved.is_empty();
    for (new, old, mut s) in moved {
        s.cover = s.cover.map(|c| match c.strip_prefix(&old) {
            Some(rest) if new.is_empty() => rest.trim_start_matches('/').to_string(),
            Some(rest) => format!("{new}/{}", rest.trim_start_matches('/')),
            None => c,
        });
        shoots.insert(new.to_string(), s);
    }
    for (rel, s) in shoots.iter_mut() {
        if let Some(there) = samples.get(rel.as_str()).filter(|there| **there != s.photos) {
            s.photos = there.clone();
            changed = true;
        }
    }
    changed
}

/// Cette photo, sans marque ici, en a une dans un autre dossier photo : sans une entrée qui le dise, `reattach` la reprendrait.
pub fn marked_elsewhere(photos: &BTreeMap<String, PhotoState>, id: Option<&str>) -> bool {
    id.is_some() && photos.iter().any(|(k, p)| elsewhere(k) && p.id.as_deref() == id)
}

/// Jusqu'à la version 0.1, `Mariage/ARW` était la collection ; c'est maintenant `Mariage` (`home` : voir `scan::home_of`), qui
/// reprend titre, catégorie et couverture si elle n'en a pas.
pub fn rehome_shoots(shoots: &mut BTreeMap<String, ShootState>, rels: &[&str], home: impl Fn(&str) -> String) -> bool {
    let kept: Vec<String> = shoots.keys().filter(|k| !rels.contains(&k.as_str())).cloned().collect();
    let mut changed = false;
    for old in kept {
        let new = home(&old);
        if rels.contains(&new.as_str()) && !shoots.contains_key(&new) {
            let entry = shoots.remove(&old).expect("entrée listée");
            shoots.insert(new, entry);
            changed = true;
        }
    }
    changed
}

/// Une clé d'un autre dossier photo est écrite en entier (`D:/Photos/s/A.ARW`) : elle ne se confond avec aucune de celui-ci.
fn elsewhere(key: &str) -> bool {
    key.get(1..2) == Some(":") || key.starts_with("//")
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShootState {
    pub title: Option<String>,
    pub category: Option<String>,
    pub cover: Option<String>,
    /// Cadrage de la couverture choisi en la faisant glisser : position (x, y) en pour cent, comme `object-position`.
    pub cover_pos: Option<(f32, f32)>,
    /// Empreintes de quelques photos de la collection : son dossier renommé se reconnaît à elles (voir `follow_shoots`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub photos: Vec<String>,
    /// Champs écrits par une version plus récente : gardés tels quels.
    #[serde(flatten)]
    pub rest: BTreeMap<String, serde_json::Value>,
}

impl ShootState {
    /// Rien de choisi, ni champ d'une version plus récente : l'entrée n'a plus de raison d'être écrite.
    pub fn is_blank(&self) -> bool {
        *self == ShootState { photos: self.photos.clone(), ..Default::default() }
    }

    /// `None` ne touche à rien ; un texte vide revient à la valeur tirée du dossier.
    /// Le cadrage appartient à sa couverture : en choisir une autre l'efface, rechoisir la même le garde.
    pub fn edit(&mut self, title: Option<String>, category: Option<String>, cover: Option<String>, pos: Option<(f32, f32)>) {
        // un nombre invalide s'écrirait « null » dans le fichier et le rendrait illisible : on l'ignore
        let pos = pos.filter(|(x, y)| x.is_finite() && y.is_finite()).map(|(x, y)| (x.clamp(0.0, 100.0), y.clamp(0.0, 100.0)));
        let another = cover.as_deref().is_some_and(|c| Some(c.trim()).filter(|c| !c.is_empty()) != self.cover.as_deref());
        if another || pos.is_some() {
            self.cover_pos = pos;
        }
        for (field, value) in [(&mut self.title, title), (&mut self.category, category), (&mut self.cover, cover)] {
            if let Some(v) = value {
                *field = Some(v.trim().to_string()).filter(|v| !v.is_empty());
            }
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub root: Option<String>,
    #[serde(default)]
    pub photos: BTreeMap<String, PhotoState>,
    #[serde(default)]
    pub shoots: BTreeMap<String, ShootState>,
    /// Champs écrits par une version plus récente : gardés tels quels.
    #[serde(flatten)]
    pub rest: BTreeMap<String, serde_json::Value>,
}

impl State {
    /// Change de dossier photo. Les clés sont relatives au dossier : celles de l'ancien sont écrites en entier, celles qui se
    /// trouvent sous le nouveau redeviennent relatives. Rien n'est effacé, et revenir à l'ancien dossier rend tout.
    /// `here` : (clé, empreinte) des photos du nouveau dossier, `rels` : ses shootings. Une photo qui s'y trouve à la même
    /// place garde sa clé : c'est la même photothèque, copiée ailleurs ou sur un disque qui a changé de lettre ; ses titres et
    /// couvertures restent alors aussi.
    pub fn change_root(&mut self, new: &str, here: &[(String, String)], rels: &[&str]) {
        let Some(old) = self.root.replace(new.to_string()) else { return };
        let clean = |p: &str| p.replace('\\', "/").trim_end_matches('/').to_string();
        let (old, new) = (clean(&old), clean(new));
        if old.to_lowercase() == new.to_lowercase() {
            return;
        }
        let full = |k: &str| {
            let sep = if k.is_empty() || k.starts_with('|') { "" } else { "/" }; // « | » : photo finie posée à la racine
            if elsewhere(k) { k.to_string() } else { format!("{old}{sep}{k}") }
        };
        let below = |k: &str| {
            let full = full(k);
            let rest = full.get(..new.len()).filter(|start| start.to_lowercase() == new.to_lowercase()).map(|_| &full[new.len()..])?;
            (rest.is_empty() || rest.starts_with(['/', '|'])).then(|| rest.trim_start_matches('/').to_string())
        };
        let here: HashMap<&str, &str> = here.iter().map(|(k, id)| (k.as_str(), id.as_str())).collect();

        let mut others = Vec::new();
        for (k, p) in std::mem::take(&mut self.photos) {
            match below(&k) {
                Some(key) => drop(self.photos.insert(key, p)),
                None => others.push((k, p)),
            }
        }
        let mut same_library = false;
        for (k, p) in others {
            let stays = p.id.is_some() && here.get(k.as_str()).copied() == p.id.as_deref() && !self.photos.contains_key(&k);
            same_library |= stays;
            self.photos.insert(if stays { k } else { full(&k) }, p);
        }

        let mut others = Vec::new();
        for (k, mut s) in std::mem::take(&mut self.shoots) {
            match below(&k) {
                Some(key) => {
                    s.cover = s.cover.map(|c| below(&c).unwrap_or(c));
                    self.shoots.insert(key, s);
                }
                None => others.push((k, s)),
            }
        }
        for (k, mut s) in others {
            // sans une seule photo marquée, les photos notées avec le titre disent que c'est la même photothèque
            let same = same_library || here.values().any(|id| s.photos.iter().any(|noted| noted == id));
            if same && rels.contains(&k.as_str()) && !self.shoots.contains_key(&k) {
                self.shoots.insert(k, s);
            } else {
                s.cover = s.cover.map(|c| full(&c));
                self.shoots.insert(full(&k), s);
            }
        }
    }
}

fn read_file(file: &Path) -> io::Result<Option<State>> {
    match std::fs::read(file) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// `Ok(None)` : pas encore d'état (premier lancement). `Err` : le fichier existe mais ne se lit pas ; il n'est pas touché.
pub fn read(dir: &Path) -> io::Result<Option<State>> {
    read_file(&dir.join("state.json"))
}

/// Si c'est le CONTENU qui est abîmé (et non le fichier qui est momentanément inaccessible), le range sous
/// state.bad.json pour ne jamais l'écraser. `true` : state.json n'existe plus, on peut le réécrire.
/// Un fichier abîmé d'avant reste aussi (`state.bad (2).json`) : il a peut-être des marques que rien d'autre n'a.
fn set_aside(dir: &Path, error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof)
        && (1..)
            .map(|n| if n == 1 { "state.bad.json".into() } else { format!("state.bad ({n}).json") })
            .map(|name| rename_new(&dir.join("state.json"), &dir.join(name)))
            .find(|r| !matches!(r, Err(e) if e.kind() == io::ErrorKind::AlreadyExists))
            .is_some_and(|r| r.is_ok())
}

/// Copies datées de l'état (`copies\state 2026-12-22.json`), une par jour d'utilisation, les dix dernières gardées : une
/// erreur remarquée le lendemain est déjà dans `state.bak.json`. De la plus ancienne à la plus récente.
fn dated_copies(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir.join("copies")).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("state ") && n.ends_with(".json")))
        .collect();
    found.sort();
    found
}

/// Double l'état du lancement en `state.bak.json`, et une fois par jour dans `copies`.
fn back_up(dir: &Path) {
    // copie à part puis remplacement : sur un disque plein, l'ancienne copie reste entière
    let duplicate = |to: &Path| {
        let tmp = to.with_extension("tmp");
        std::fs::copy(dir.join("state.json"), &tmp).and_then(|_| std::fs::rename(&tmp, to)).is_ok()
    };
    duplicate(&dir.join("state.bak.json"));
    let today = dir.join("copies").join(format!("state {}.json", day(SystemTime::now())));
    if !today.exists() && std::fs::create_dir_all(dir.join("copies")).is_ok() && duplicate(&today) {
        let copies = dated_copies(dir);
        for old in &copies[..copies.len().saturating_sub(10)] {
            let _ = std::fs::remove_file(old);
        }
    }
}

/// `2026-12-22` (heure universelle : autour de minuit, la copie peut porter la date de la veille).
pub fn day(t: SystemTime) -> String {
    // jours depuis 1970 → date (algorithme « civil from days » de Howard Hinnant)
    let z = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) / 86400 + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{m:02}-{:02}", yoe + era * 400 + u64::from(m <= 2), doy - (153 * mp + 2) / 5 + 1)
}

/// État au lancement, et s'il a fallu le reprendre d'une copie, ce qu'il faut en dire à l'utilisateur.
/// Un état sain qui contient quelque chose est doublé (voir `back_up`) : un état reparti de zéro ne remplace donc pas la
/// dernière bonne copie. Un fichier abîmé est mis de côté et l'on repart d'une copie ; un fichier disparu, de même : ce n'est
/// un premier lancement que s'il n'y a aucune copie.
pub fn load(dir: &Path) -> (State, Option<&'static str>) {
    let from_copy = || {
        let dated = dated_copies(dir).into_iter().rev();
        [dir.join("state.bak.json")].into_iter().chain(dated).find_map(|f| read_file(&f).ok().flatten())
    };
    let _alone = alone(dir); // une autre fenêtre enregistre peut-être ; sans verrou possible, on lit quand même
    let (moved, message) = match read(dir) {
        Ok(Some(state)) => {
            if !state.photos.is_empty() || !state.shoots.is_empty() {
                back_up(dir);
            }
            return (state, None);
        }
        Ok(None) => (true, "Le fichier des favoris et du tri avait disparu. Passevue a repris la dernière copie : les marques posées depuis peuvent manquer."),
        Err(e) => (set_aside(dir, &e), "Le fichier des favoris et du tri était abîmé. Passevue a repris la dernière copie : les marques posées depuis peuvent manquer."),
    };
    let Some(state) = from_copy() else { return (State::default(), None) };
    if moved {
        let _ = save(dir, &state); // sinon un lancement sans aucun changement repartirait de zéro
    }
    (state, moved.then_some(message))
}

pub fn save(dir: &Path, state: &State) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    write_file(&dir.join("state.json"), state)
}

fn write_file(to: &Path, state: &State) -> io::Result<()> {
    let tmp = to.with_extension("json.tmp");
    let write = || {
        let mut file = File::create(&tmp)?;
        file.write_all(&serde_json::to_vec_pretty(state)?)?;
        file.sync_all() // sur le disque avant le renommage : une coupure de courant ne laisse pas un fichier vide
    };
    // remplacement d'un coup : jamais de fichier à moitié écrit, et rien ne reste d'un échec (disque plein)
    write().and_then(|()| std::fs::rename(&tmp, to)).inspect_err(|_| drop(std::fs::remove_file(&tmp)))
}

/// Une seule fenêtre à la fois lit puis réécrit state.json : deux enregistrements au même instant perdraient une marque, ou se
/// prendraient leur fichier provisoire. Windows rend le verrou si la fenêtre qui le tient s'arrête.
fn alone(dir: &Path) -> io::Result<File> {
    std::fs::create_dir_all(dir)?;
    let lock = File::create(dir.join("state.lock"))?;
    for _ in 0..500 {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(TryLockError::Error(e)) => return Err(e),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    Err(io::Error::new(io::ErrorKind::TimedOut, "une autre fenêtre de Passevue enregistre depuis trop longtemps"))
}

/// Applique un changement et l'enregistre, en repartant de ce qui est sur le disque : une autre fenêtre de Planche
/// a pu enregistrer entre-temps, et on ne l'écrase pas avec une copie périmée.
/// Contenu abîmé : la mémoire est la dernière version saine, on met le fichier de côté et on la réécrit.
/// Fichier inaccessible ou écriture en échec : rien ne change, ni sur le disque ni en mémoire.
pub fn update(dir: &Path, memory: &mut State, change: impl FnOnce(&mut State)) -> io::Result<()> {
    let _alone = alone(dir)?;
    rewrite(dir, memory, change)
}

/// `update`, pour qui tient déjà le verrou.
fn rewrite(dir: &Path, memory: &mut State, change: impl FnOnce(&mut State)) -> io::Result<()> {
    let mut next = match read(dir) {
        Ok(Some(disk)) => disk,
        Ok(None) => memory.clone(),
        Err(e) if set_aside(dir, &e) => memory.clone(),
        Err(e) => return Err(e),
    };
    change(&mut next);
    save(dir, &next)?;
    *memory = next;
    Ok(())
}

/// Écrit une copie du tri là où on le demande, telle qu'elle est sur le disque : une autre fenêtre a pu marquer une photo.
pub fn save_copy(dir: &Path, memory: &State, to: &Path) -> io::Result<()> {
    write_file(to, &read(dir)?.unwrap_or_else(|| memory.clone()))
}

/// Lit une copie du tri, d'une version ou d'une autre. Presque n'importe quel JSON donnerait un état vide, et la reprise
/// effacerait tout : sans la liste des photos, ce n'est pas une copie.
pub fn read_copy(file: &Path) -> io::Result<State> {
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(file)?)?;
    if !json.get("photos").is_some_and(|p| p.is_object()) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "aucune liste de photos"));
    }
    Ok(serde_json::from_value(json)?)
}

/// Remplace tout le tri par celui d'une copie, ajusté par `place`. L'état remplacé est d'abord mis de côté dans `copies`, sous
/// un nom que le ménage des copies quotidiennes ne touche pas ; si cela échoue, rien ne change. Le verrou tient du début à la fin :
/// une marque posée entre les deux par une autre fenêtre ne serait ni dans l'un ni dans l'autre.
pub fn restore(dir: &Path, memory: &mut State, mut copy: State, place: impl FnOnce(&mut State)) -> io::Result<()> {
    let _alone = alone(dir)?;
    rewrite(dir, memory, |_| {})?; // state.json à jour, même s'il manquait ou était abîmé : c'est lui que l'on met de côté
    let (now, copies) = (dir.join("state.json"), dir.join("copies"));
    std::fs::create_dir_all(&copies)?;
    let go = AtomicI32::new(0);
    let already = |aside: &Path| same(File::open(&now)?, File::open(aside)?, &go);
    no_clobber(&copies, &format!("avant reprise {}", day(SystemTime::now())), ".json", |_| Ok(true), already, |tmp| {
        copy_file(&now, tmp, &go, None)?;
        flush(tmp)
    })?;
    place(&mut copy);
    rewrite(dir, memory, |s| *s = copy)
}

const PARTIAL: &str = ".copie-en-cours";

/// `Ok(false)` : un fichier identique (même nom, même contenu) est déjà là, rien n'est copié.
/// Un fichier différent du même nom n'est jamais écrasé : la copie devient `nom (2).ext`, `nom (3).ext`...
/// `stop` différent de zéro interrompt la copie en cours, sans rien laisser derrière elle.
pub fn copy_no_clobber(src: &Path, dest_dir: &Path, stop: &AtomicI32) -> io::Result<bool> {
    copy_where(src, dest_dir, stop, |_| Ok(true)).map(|(new, _)| new)
}

/// Le `.xmp` à mettre à côté de la copie d'un RAW : celui qui l'accompagne déjà, ou un nouveau (son contenu).
pub enum Sidecar {
    File(PathBuf),
    New(String),
}

/// Copie un RAW et son `.xmp` sous le même nom, choisi une fois pour les deux (`A (2).ARW`, `A (2).xmp`) : c'est par le nom que
/// Lightroom les réunit. Rend `copy_no_clobber` pour le RAW, et pour le `.xmp` : écrit (`Ok(true)`), déjà là (`Ok(false)`), ou la
/// raison, `AlreadyExists` quand un autre est à sa place (retouches faites depuis sur la copie) : il n'est pas remplacé.
pub fn copy_raw(src: &Path, note: Option<&Sidecar>, dest_dir: &Path, stop: &AtomicI32) -> io::Result<(bool, io::Result<bool>)> {
    let already = |dest: &Path| match note {
        None => io::Result::Ok(false),
        Some(Sidecar::New(text)) => Ok(std::fs::metadata(dest)?.len() == text.len() as u64 && same(text.as_bytes(), File::open(dest)?, stop)?),
        Some(Sidecar::File(from)) => Ok(std::fs::metadata(dest)?.len() == std::fs::metadata(from)?.len() && same(File::open(from)?, File::open(dest)?, stop)?),
    };
    // un `.xmp` laissé là par un autre RAW donnerait ses réglages à celui-ci : ce nom est pris
    let free = |dest: &Path| {
        let beside = dest.with_extension("xmp");
        Ok(std::fs::symlink_metadata(&beside).is_err() || already(&beside)?)
    };
    let (new, dest) = copy_where(src, dest_dir, stop, free)?;
    let Some(note) = note else { return Ok((new, Ok(false))) };
    let stem = dest.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    let taken = |dest: &Path| if already(dest)? { Ok(true) } else { Err(io::ErrorKind::AlreadyExists.into()) };
    let written = no_clobber(dest_dir, stem, ".xmp", |_| Ok(true), taken, |tmp| match note {
        Sidecar::New(text) => write_new(tmp, text.as_bytes(), None),
        Sidecar::File(from) => {
            copy_file(from, tmp, stop, None)?;
            flush(tmp)
        }
    });
    Ok((new, written.map(|(new, _)| new)))
}

/// `copy_no_clobber`, qui rend aussi la copie ; `free` : voir `no_clobber`.
fn copy_where(src: &Path, dest_dir: &Path, stop: &AtomicI32, free: impl Fn(&Path) -> io::Result<bool>) -> io::Result<(bool, PathBuf)> {
    let size = std::fs::metadata(src)?.len();
    let bad = || io::Error::new(io::ErrorKind::InvalidInput, "nom de fichier invalide");
    let stem = src.file_stem().and_then(|s| s.to_str()).ok_or_else(bad)?;
    let ext = src.extension().and_then(|s| s.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
    // même poids ne suffit pas : deux boîtiers aux mêmes numéros, ou une copie coupée par une ancienne version de Planche
    // shortcut: relancer une grosse copie relit les fichiers de même poids ; si c'est trop long, accepter même poids et même date
    let already = |dest: &Path| Ok(std::fs::metadata(dest)?.len() == size && same(File::open(src)?, File::open(dest)?, stop)?);
    no_clobber(dest_dir, stem, &ext, free, already, |tmp| {
        copy_file(src, tmp, stop, None)?;
        flush(tmp)
    })
}

/// Copie sous un nom déjà choisi (`stem` suivi de `ext`), relue sur le disque et comparée à l'original avant de prendre ce
/// nom. S'il est pris entre-temps : une erreur, rien n'est remplacé. `done` suit les octets copiés.
pub fn copy_checked(src: &Path, stem: &str, ext: &str, dest_dir: &Path, stop: &AtomicI32, done: &AtomicU64) -> io::Result<()> {
    let taken = |_: &Path| Err(io::Error::new(io::ErrorKind::AlreadyExists, "un autre fichier porte déjà ce nom"));
    no_clobber(dest_dir, stem, ext, |_| Ok(true), taken, |tmp| {
        copy_file(src, tmp, stop, Some(done))?;
        flush(tmp)?;
        if same(File::open(src)?, OnDisk::open(tmp)?, stop)? { Ok(()) } else { Err(io::Error::other("la copie diffère de l'original")) }
    })
    .map(drop)
}

/// Même contenu.
pub fn same_files(a: &Path, b: &Path, stop: &AtomicI32) -> io::Result<bool> {
    same(File::open(a)?, File::open(b)?, stop)
}

const PART: u64 = 1 << 16;

/// Mêmes 64 premiers Ko : un RAW y range l'heure, le boîtier et ses aperçus.
pub fn same_start(a: &Path, b: &Path, stop: &AtomicI32) -> io::Result<bool> {
    same(File::open(a)?.take(PART), File::open(b)?.take(PART), stop)
}

/// Mêmes 64 derniers Ko : une copie coupée par une panne garde parfois son poids entier, et finit alors par des zéros.
pub fn same_end(a: &Path, b: &Path, stop: &AtomicI32) -> io::Result<bool> {
    let last = |path: &Path| {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        file.seek(SeekFrom::Start(size.saturating_sub(PART)))?;
        io::Result::Ok(file)
    };
    same(last(a)?, last(b)?, stop)
}

/// Lit un fichier sur le disque même, sans la mémoire de Windows : elle rendrait ce qu'on vient d'y écrire, pas ce qui est
/// arrivé. En échange, Windows veut des lectures entières et alignées (4 Ko conviennent à tous les disques).
struct OnDisk {
    file: File,
    buf: Vec<u8>,
    at: usize,
    end: usize,
}

impl OnDisk {
    const ALIGN: usize = 4096;
    const CHUNK: usize = 1 << 20;

    fn open(path: &Path) -> io::Result<OnDisk> {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
        const FILE_SHARE_READ: u32 = 1; // `clean_partials`, dans une autre fenêtre, ne peut pas l'effacer pendant la relecture
        let file = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).custom_flags(FILE_FLAG_NO_BUFFERING).open(path)?;
        Ok(OnDisk { file, buf: vec![0; Self::CHUNK + Self::ALIGN], at: 0, end: 0 })
    }
}

impl Read for OnDisk {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.at == self.end {
            self.at = self.buf.as_ptr().align_offset(Self::ALIGN);
            self.end = self.at + self.file.read(&mut self.buf[self.at..self.at + Self::CHUNK])?;
        }
        let n = out.len().min(self.end - self.at);
        out[..n].copy_from_slice(&self.buf[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

/// Écrit `bytes` sous `stem.jpg` dans `dest_dir`, avec la même règle que `copy_no_clobber`, et lui donne la date
/// `modified` (celle du RAW dont il vient) pour qu'il se range à sa place ailleurs.
pub fn write_jpeg_no_clobber(bytes: &[u8], stem: &str, dest_dir: &Path, modified: Option<SystemTime>) -> io::Result<bool> {
    let already = |dest: &Path| Ok(std::fs::metadata(dest)?.len() == bytes.len() as u64 && same(bytes, File::open(dest)?, &AtomicI32::new(0))?);
    no_clobber(dest_dir, stem, ".jpg", |_| Ok(true), already, |tmp| write_new(tmp, bytes, modified)).map(|(new, _)| new)
}

fn write_new(tmp: &Path, bytes: &[u8], modified: Option<SystemTime>) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    // sans partage : `clean_partials`, dans une autre fenêtre, ne peut pas l'effacer pendant l'écriture
    let mut f = OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).open(tmp)?;
    f.write_all(bytes)?;
    if let Some(t) = modified {
        f.set_modified(t)?;
    }
    on_disk(&f)
}

/// Écrit un fichier entier à cette place. `held` : celui qui s'y trouve, tenu ouvert pour que personne n'y écrive d'ici là ; il
/// est remplacé. Sans lui, la place doit être libre.
pub fn put(path: &Path, bytes: &[u8], held: Option<File>) -> io::Result<()> {
    // chemins longs : voir no_clobber ; un lien reste un lien, c'est le fichier qu'il désigne qui est remplacé
    let real = match (&held, path.parent(), path.file_name()) {
        (None, Some(dir), Some(name)) => dir.canonicalize().map(|dir| dir.join(name)),
        _ => path.canonicalize(),
    };
    let path = &real.unwrap_or_else(|_| path.to_path_buf());
    let tmp = path.with_file_name(format!("planche-{}-{:?}{PARTIAL}", std::process::id(), std::thread::current().id()));
    let done = write_new(&tmp, bytes, None).and_then(|()| match held {
        Some(file) => {
            drop(file);
            std::fs::rename(&tmp, path)
        }
        None => rename_new(&tmp, path),
    }
    // 5, « accès refusé » : on vient d'écrire ici, rien n'est donc protégé ; un autre programme se sert de l'un des deux fichiers (32)
    .map_err(|e| if e.raw_os_error() == Some(5) { io::Error::from_raw_os_error(32) } else { e }));
    if done.is_err() {
        discard(&tmp);
    }
    done
}

/// Retire ce que des copies coupées (programme arrêté, panne de courant, clé retirée) ont laissé dans `dest_dir`.
/// Une copie en cours dans une autre fenêtre tient son fichier ouvert : Windows refuse alors de l'effacer.
pub fn clean_partials(dest_dir: &Path) {
    // ceux de ce Planche-ci servent encore : un import peut remplir le dossier où l'on donne des étoiles
    let mine = format!("planche-{}-", std::process::id());
    for e in std::fs::read_dir(dest_dir).into_iter().flatten().flatten() {
        let ours = e.file_name().to_str().is_some_and(|n| n.starts_with("planche-") && !n.starts_with(&mine) && n.ends_with(PARTIAL));
        if ours && e.file_type().is_ok_and(|t| t.is_file()) {
            discard(&e.path());
        }
    }
}

/// Choisit `nom.ext`, sinon `nom (2).ext`, `nom (3).ext`… sans jamais écraser ; un fichier de ce nom pour lequel `already`
/// répond oui est tenu pour déjà copié (`false`). `free` peut refuser un nom pourtant libre. Rend aussi le chemin choisi. `write` crée le fichier sous un nom provisoire, qui devient le vrai une
/// fois le fichier entier : une copie coupée ne laisse jamais un fichier qui a l'air bon.
fn no_clobber(
    dest_dir: &Path,
    stem: &str,
    ext: &str,
    free: impl Fn(&Path) -> io::Result<bool>,
    already: impl Fn(&Path) -> io::Result<bool>,
    write: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<(bool, PathBuf)> {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    // forme \\?\ : les chemins de plus de 260 caractères passent aussi (certains disques virtuels ne la donnent pas)
    let dest_dir = dest_dir.canonicalize().unwrap_or_else(|_| dest_dir.to_path_buf());
    let tmp = dest_dir.join(format!("planche-{}-{}{PARTIAL}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
    let mut write = Some(write);
    let mut place = || {
        let mut n = 1;
        loop {
            let dest = dest_dir.join(if n == 1 { format!("{stem}{ext}") } else { format!("{stem} ({n}){ext}") });
            match std::fs::symlink_metadata(&dest) {
                Ok(_) if already(&dest)? => return Ok((false, dest)),
                Ok(_) => {
                    n += 1;
                    continue;
                }
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                Err(_) if !free(&dest)? => {
                    n += 1;
                    continue;
                }
                Err(_) => {}
            }
            if let Some(write) = write.take() {
                write(&tmp)?;
            }
            match rename_new(&tmp, &dest) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {} // pris entre-temps par une autre fenêtre : on le regarde
                done => return done.map(|()| (true, dest)),
            }
        }
    };
    let placed = place();
    if !matches!(placed, Ok((true, _))) {
        discard(&tmp);
    }
    placed
}

/// Efface un fichier provisoire, même en lecture seule (la copie d'une photo protégée dans l'appareil l'est).
fn discard(tmp: &Path) {
    let _ = set_readonly(tmp, false);
    let _ = std::fs::remove_file(tmp);
}

fn set_readonly(path: &Path, on: bool) -> io::Result<()> {
    let mut rights = std::fs::metadata(path)?.permissions();
    rights.set_readonly(on);
    std::fs::set_permissions(path, rights)
}

/// Même contenu, jusqu'au bout.
fn same(a: impl Read, b: impl Read, stop: &AtomicI32) -> io::Result<bool> {
    let (mut a, mut b) = (io::BufReader::with_capacity(1 << 20, a), io::BufReader::with_capacity(1 << 20, b));
    loop {
        if stop.load(Ordering::SeqCst) != 0 {
            return Err(io::Error::other("copie arrêtée"));
        }
        let (x, y) = (a.fill_buf()?, b.fill_buf()?);
        let n = x.len().min(y.len());
        if n == 0 {
            return Ok(x.len() == y.len());
        }
        if x[..n] != y[..n] {
            return Ok(false);
        }
        a.consume(n);
        b.consume(n);
    }
}

/// Sur le disque, et pas seulement en mémoire, avant que le fichier prenne son vrai nom.
fn on_disk(f: &File) -> io::Result<()> {
    match f.sync_all() {
        // 1, 50, 120 : « fonction non prise en charge », réponse de certains lecteurs réseau ; la copie reste bonne
        Err(e) if matches!(e.raw_os_error(), Some(1 | 50 | 120)) => Ok(()),
        done => done,
    }
}

fn flush(tmp: &Path) -> io::Result<()> {
    // un fichier en lecture seule ne s'ouvre pas en écriture, ce que Windows demande ici
    let readonly = std::fs::metadata(tmp)?.permissions().readonly();
    if readonly {
        set_readonly(tmp, false)?;
    }
    on_disk(&OpenOptions::new().write(true).open(tmp)?)?;
    if readonly {
        set_readonly(tmp, true)?;
    }
    Ok(())
}

pub fn wide(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain([0]).collect()
}

#[link(name = "kernel32")]
extern "system" {
    fn MoveFileW(from: *const u16, to: *const u16) -> i32;
    fn CopyFileExW(from: *const u16, to: *const u16, progress: Option<OnCopy>, data: *const AtomicU64, cancel: *const AtomicI32, flags: u32) -> i32;
}

/// Renomme sans jamais remplacer un fichier existant (`std::fs::rename` le remplacerait).
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    // SAFETY : deux chaînes terminées par zéro, vivantes pendant l'appel
    if unsafe { MoveFileW(wide(from).as_ptr(), wide(to).as_ptr()) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Appelée par Windows pendant une copie : octets du fichier, octets copiés… et, en dernier, ce que `copy_file` a confié.
type OnCopy = extern "system" fn(i64, i64, i64, i64, u32, u32, *const u8, *const u8, *const AtomicU64) -> u32;

extern "system" fn on_copy(_: i64, copied: i64, _: i64, _: i64, _: u32, _: u32, _: *const u8, _: *const u8, done: *const AtomicU64) -> u32 {
    // SAFETY : `done` est nul ou vivant pendant toute la copie (voir `copy_file`)
    if let Some(done) = unsafe { done.as_ref() } {
        done.store(copied as u64, Ordering::SeqCst);
    }
    0 // continuer
}

/// Comme `std::fs::copy`, mais s'interrompt dès que `stop` n'est plus nul ; Windows efface alors le début de copie.
fn copy_file(from: &Path, to: &Path, stop: &AtomicI32, done: Option<&AtomicU64>) -> io::Result<()> {
    let from = from.canonicalize().unwrap_or_else(|_| from.to_path_buf()); // chemins longs : voir no_clobber
    let done = done.map_or(std::ptr::null(), |d| d as *const AtomicU64);
    // SAFETY : chaînes terminées par zéro, `stop` (un entier de 32 bits, le BOOL de Windows) et `done` vivants pendant l'appel
    let copied = unsafe { CopyFileExW(wide(&from).as_ptr(), wide(to).as_ptr(), Some(on_copy), done, stop, 0) };
    if copied == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GO: AtomicI32 = AtomicI32::new(0); // copie jamais arrêtée

    fn marked(id: &str) -> PhotoState {
        PhotoState { fav: true, flag: 1, id: Some(id.into()), ..Default::default() }
    }

    fn current(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter().map(|(k, id)| (k.to_string(), id.to_string())).collect()
    }

    #[test]
    fn renamed_folder_gets_its_marks_back() {
        let mut photos = BTreeMap::from([("jour 1/A.ARW".to_string(), marked("a.arw|9|10"))]);
        let now = current(&[("mariage/A.ARW", "a.arw|9|10"), ("mariage/B.ARW", "b.arw|9|10")]);
        assert!(reattach(&mut photos, &now, |_| true));
        assert_eq!(photos.keys().collect::<Vec<_>>(), ["mariage/A.ARW"]);
        assert_eq!(photos["mariage/A.ARW"], marked("a.arw|9|10"));
        assert!(!reattach(&mut photos, &now, |_| true), "rien de plus à faire, rien à réécrire");
    }

    #[test]
    fn nothing_moves_when_in_doubt() {
        let state = BTreeMap::from([("s/A.ARW".to_string(), marked("a")), ("t/A.ARW".to_string(), marked("b")), ("u/A.ARW".to_string(), marked("b"))]);
        // deux copies du même fichier dans la photothèque : on ne choisit pas
        let mut photos = state.clone();
        assert!(!reattach(&mut photos, &current(&[("x/A.ARW", "a"), ("y/A.ARW", "a")]), |_| true));
        assert_eq!(photos, state);
        // deux entrées orphelines pour la même empreinte : non plus
        assert!(!reattach(&mut photos, &current(&[("z/A.ARW", "b")]), |_| true));
        assert_eq!(photos, state);
        // l'ancienne place existe encore (sous-dossier illisible un instant) : elle garde son tri
        assert!(!reattach(&mut photos, &current(&[("x/A.ARW", "a")]), |_| false));
        assert_eq!(photos, state);
        // une photo qui a déjà son propre état ne prend pas celui d'une autre
        let mut photos = BTreeMap::from([("s/A.ARW".to_string(), marked("a")), ("x/A.ARW".to_string(), PhotoState { fav: false, flag: 2, id: None, ..Default::default() })]);
        reattach(&mut photos, &current(&[("x/A.ARW", "a")]), |_| true);
        assert_eq!((photos["s/A.ARW"].clone(), photos["x/A.ARW"].flag), (marked("a"), 2));
    }

    #[test]
    fn marks_written_before_fingerprints_get_one() {
        let mut photos = BTreeMap::from([("s/A.ARW".to_string(), PhotoState { fav: true, flag: 0, id: None, ..Default::default() })]);
        assert!(reattach(&mut photos, &current(&[("s/A.ARW", "a|1|2")]), |_| true));
        assert_eq!(photos["s/A.ARW"].id.as_deref(), Some("a|1|2"));
        // ré-export : nouvelle empreinte
        assert!(reattach(&mut photos, &current(&[("s/A.ARW", "a|3|4")]), |_| true));
        assert_eq!(photos["s/A.ARW"].id.as_deref(), Some("a|3|4"));
        // l'empreinte ne s'écrit pas dans un état qui n'en a pas : les anciens fichiers restent identiques
        let plain = serde_json::to_string(&PhotoState { fav: true, flag: 0, id: None, ..Default::default() }).unwrap();
        assert_eq!(plain, r#"{"fav":true,"flag":0}"#);
    }

    #[test]
    fn a_camera_jpeg_joined_to_its_raw_gives_it_its_marks() {
        let state = |fav, flag, id: &str| PhotoState { fav, flag, id: Some(id.into()), ..Default::default() };
        let one = |key: &str, p| BTreeMap::from([(key.to_string(), p)]);
        let twins = [("s/A.ARW", "s|a", "jpg")].map(|(r, k, id)| (r.to_string(), k.to_string(), id.to_string()));
        let now = current(&[("s/A.ARW", "raw")]);
        let joined = |mut photos: BTreeMap<String, PhotoState>| {
            assert!(join(&mut photos, &twins, &now, |_| true));
            assert!(!join(&mut photos, &twins, &now, |_| true), "une seule fois");
            photos
        };
        let both_of = |fav, flag| PhotoState { twin: Some("jpg".into()), ..state(fav, flag, "raw") };
        assert_eq!(joined(one("s|a", state(true, 1, "jpg"))), one("s/A.ARW", both_of(true, 1)));
        // un état écrit avant les empreintes
        assert_eq!(joined(one("s|a", PhotoState { flag: 2, ..Default::default() })), one("s/A.ARW", both_of(false, 2)));
        // dossier renommé avant que Planche ne les réunisse ; dossier photo changé : l'autre dossier garde aussi sa marque
        assert_eq!(joined(one("jour 1|a", state(true, 0, "jpg"))), one("s/A.ARW", both_of(true, 0)));
        let away = one("D:/Photos/s|a", state(true, 0, "jpg"));
        let both = away.clone().into_iter().chain(one("s/A.ARW", both_of(true, 0))).collect();
        assert_eq!(joined(away), both);
        // triés chacun de leur côté : rien de ce qui a été choisi ne se perd
        for (raw, jpeg, both) in [((true, 2), (false, 1), (true, 1)), ((false, 1), (true, 2), (true, 1)), ((false, 0), (false, 2), (false, 2))] {
            let mut photos = one("s/A.ARW", state(raw.0, raw.1, "raw"));
            photos.insert("s|a".into(), state(jpeg.0, jpeg.1, "jpg"));
            assert_eq!(joined(photos), one("s/A.ARW", both_of(both.0, both.1)));
        }
        // la clé vit encore (un export du même nom), ou celle d'une autre photo : personne ne bouge
        let mut photos = one("s|a", state(true, 1, "jpg"));
        assert!(!join(&mut photos, &twins, &current(&[("s/A.ARW", "raw"), ("s|a", "export")]), |_| true));
        let mut other = one("s|a", state(true, 1, "autre"));
        assert!(!join(&mut other, &twins, &now, |_| true));
        // l'ancienne place n'a pas pu être lue cette fois-ci
        assert!(!join(&mut one("jour 1|a", state(true, 0, "jpg")), &twins, &now, |_| false));
    }

    #[test]
    fn a_jpeg_whose_raw_is_deleted_takes_the_marks_back() {
        let joined = || BTreeMap::from([("s/A.ARW".to_string(), PhotoState { twin: Some("jpg".into()), ..marked("raw") })]);
        let part = |now: &[(&str, &str)], read: bool| {
            let mut photos = joined();
            join(&mut photos, &[], &current(now), |_| read).then_some(photos)
        };
        assert_eq!(part(&[("s|a", "jpg")], true), Some(BTreeMap::from([("s|a".to_string(), marked("jpg"))])));
        assert_eq!(part(&[("s/A.ARW", "raw"), ("s|a", "retouché")], true), None, "le RAW est là : il garde les siennes");
        assert_eq!(part(&[("s|a", "export")], true), None, "une autre image");
        assert_eq!(part(&[("s|a", "jpg"), ("t|a", "jpg")], true), None, "deux copies : on ne choisit pas");
        assert_eq!(part(&[("s|a", "jpg")], false), None, "dossier illisible cette fois-ci");
    }

    #[test]
    fn a_folder_replaced_by_another_of_the_same_name_does_not_give_its_marks_away() {
        // « carte » renommé « mariage », puis une nouvelle carte copiée sous « carte », avec les mêmes numéros
        let mut photos = BTreeMap::from([("carte/A.ARW".to_string(), marked("a")), ("carte/B.ARW".to_string(), marked("b"))]);
        let now = current(&[("mariage/A.ARW", "a"), ("mariage/B.ARW", "b"), ("carte/A.ARW", "neuf"), ("carte/B.ARW", "neuf aussi")]);
        assert!(reattach(&mut photos, &now, |_| true));
        assert_eq!(photos, BTreeMap::from([("mariage/A.ARW".to_string(), marked("a")), ("mariage/B.ARW".to_string(), marked("b"))]));
        // deux dossiers échangent leur nom : chacun garde son tri
        let rejected = PhotoState { flag: 2, id: Some("b".into()), ..Default::default() };
        let mut photos = BTreeMap::from([("un/A.ARW".to_string(), marked("a")), ("deux/A.ARW".to_string(), rejected.clone())]);
        assert!(reattach(&mut photos, &current(&[("un/A.ARW", "b"), ("deux/A.ARW", "a")]), |_| true));
        assert_eq!(photos, BTreeMap::from([("un/A.ARW".to_string(), rejected), ("deux/A.ARW".to_string(), marked("a"))]));
    }

    /// Une carte importée dans un dossier du même nom, avec les mêmes numéros : la nouvelle photo est à trier, et l'ancienne, rangée
    /// ailleurs sans que Planche ait relu le dossier, retrouve son tri dès qu'elle reparaît.
    #[test]
    fn marks_of_the_photos_an_import_replaces_wait_for_them() {
        let (old, same, new) = (("Corse/A.ARW", "a.arw|9|10"), ("Corse/B.ARW", "b.arw|9|20"), ("Corse/A.ARW", "a.arw|9|30"));
        let mut photos = BTreeMap::from([(old.0.to_string(), marked(old.1)), (same.0.to_string(), marked(same.1))]);
        forget_others(&mut photos, &current(&[new, same]));
        reattach(&mut photos, &current(&[new, same]), |_| true);
        assert_eq!((photos.get(new.0), photos.get(same.0)), (None, Some(&marked(same.1))));
        let renamed = ("Corse 2025/A.ARW", old.1);
        assert!(reattach(&mut photos, &current(&[new, same, renamed]), |_| true));
        assert_eq!((photos.get(new.0), photos.get(renamed.0)), (None, Some(&marked(old.1))));
    }

    #[test]
    fn a_finished_photo_exported_again_keeps_its_mark_even_when_the_old_version_is_put_away() {
        let mut photos = BTreeMap::from([("s|a".to_string(), marked("v1"))]);
        assert!(reattach(&mut photos, &current(&[("s|a", "v2"), ("anciennes|a", "v1")]), |_| true));
        assert_eq!(photos, BTreeMap::from([("s|a".to_string(), marked("v2")), ("anciennes|a".to_string(), marked("v1"))]));
    }

    #[test]
    fn a_change_of_case_keeps_marks_titles_and_covers() {
        let mut photos = BTreeMap::from([("handball/A.ARW".to_string(), marked("a")), ("handball|a".to_string(), marked("x"))]);
        assert!(reattach(&mut photos, &current(&[("Handball/A.ARW", "a"), ("Handball|a", "x")]), |_| false));
        assert_eq!(photos.keys().collect::<Vec<_>>(), ["Handball/A.ARW", "Handball|a"]);
        let titled = |cover: &str| ShootState { title: Some("Finale".into()), cover: Some(cover.into()), ..Default::default() };
        let mut shoots = BTreeMap::from([("handball".to_string(), titled("handball/A.ARW"))]);
        assert!(recase_shoots(&mut shoots, &["Handball"], &["Handball/A.ARW"]));
        assert_eq!(shoots, BTreeMap::from([("Handball".to_string(), titled("Handball/A.ARW"))]));
        assert!(!recase_shoots(&mut shoots, &["Handball"], &["Handball/A.ARW"]), "rien de plus à faire");
    }

    #[test]
    fn a_renamed_folder_keeps_its_title_and_cover() {
        let titled = |title: &str, cover: &str| ShootState { title: Some(title.into()), cover: Some(cover.into()), cover_pos: Some((10.0, 20.0)), ..Default::default() };
        let ids = |p: &str, n: usize| (0..n).map(|i| format!("{p}{i}.arw|9|{i}")).collect::<Vec<_>>();
        let (a, b, big) = (ids("a", 12), ids("b", 3), ids("c", 200));
        fn refs(v: &[String]) -> Vec<&str> {
            v.iter().map(String::as_str).collect()
        }
        let start = || {
            let mut shoots = BTreeMap::from([("un".to_string(), titled("Léa", "un/export/a.jpg")), ("deux".to_string(), titled("Match", "deux/b.ARW"))]);
            assert!(follow_shoots(&mut shoots, &[("un", refs(&a)), ("deux", refs(&b))], |_| true), "les empreintes se notent");
            shoots
        };
        let seen = |s: &BTreeMap<String, ShootState>| s.iter().map(|(rel, s)| (rel.clone(), s.title.clone().unwrap(), s.cover.clone().unwrap())).collect::<Vec<_>>();
        let after = |now: &[(&str, Vec<&str>)], read: bool| {
            let mut shoots = start();
            follow_shoots(&mut shoots, now, |_| read);
            assert!(!follow_shoots(&mut shoots, now, |_| read), "une seule fois");
            seen(&shoots)
        };
        let is = |v: &[(&str, &str, &str)]| v.iter().map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string())).collect::<Vec<_>>();
        let before = is(&[("deux", "Match", "deux/b.ARW"), ("un", "Léa", "un/export/a.jpg")]);
        // renommé et rangé ailleurs, une photo de moins et deux de plus
        let more: Vec<&str> = refs(&a)[1..].iter().copied().chain(["n1", "n2"]).collect();
        assert_eq!(after(&[("Mariages/Léa", more), ("deux", refs(&b))], true), is(&[("Mariages/Léa", "Léa", "Mariages/Léa/export/a.jpg"), ("deux", "Match", "deux/b.ARW")]));
        // les deux dossiers échangent leur nom ; un autre dossier prend l'ancien nom
        assert_eq!(after(&[("un", refs(&b)), ("deux", refs(&a))], true), is(&[("deux", "Léa", "deux/export/a.jpg"), ("un", "Match", "un/b.ARW")]));
        assert_eq!(after(&[("un", refs(&big)), ("trois", refs(&a)), ("deux", refs(&b))], true), is(&[("deux", "Match", "deux/b.ARW"), ("trois", "Léa", "trois/export/a.jpg")]));
        // dans le doute, rien ne bouge : copie à côté, deux copies, dossier non lu, quelques photos rangées ailleurs, versé dans un plus grand
        assert_eq!(after(&[("un", refs(&a)), ("copie", refs(&a)), ("deux", refs(&b))], true), before);
        assert_eq!(after(&[("x", refs(&a)), ("y", refs(&a)), ("deux", refs(&b))], true), before);
        assert_eq!(after(&[("x", refs(&a)), ("deux", refs(&b))], false), before);
        assert_eq!(after(&[("un", refs(&a[..6])), ("x", refs(&a[6..])), ("deux", refs(&b))], true), before);
        assert_eq!(after(&[("un", refs(&a)), ("grand", refs(&big).into_iter().chain(refs(&b)).collect())], true), before);
        // une collection qui a déjà son titre le garde ; à la racine et retour, la couverture suit
        assert_eq!(after(&[("deux", refs(&b).into_iter().chain(refs(&a)).collect())], true), before);
        let mut shoots = start();
        follow_shoots(&mut shoots, &[("", refs(&a))], |_| true);
        assert_eq!(shoots[""].cover.as_deref(), Some("export/a.jpg"));
        follow_shoots(&mut shoots, &[("un", refs(&a))], |_| true);
        assert_eq!(seen(&shoots), before);
        // les empreintes seules ne gardent pas une entrée, et ne s'écrivent pas dans un état qui n'en a pas
        assert!(ShootState { photos: b.clone(), ..Default::default() }.is_blank() && !start()["un"].is_blank());
        assert!(!serde_json::to_string(&ShootState::default()).unwrap().contains("photos"));
    }

    /// Rien ne dit que les photos de `A` en sont parties : elle garde titre et couverture.
    #[test]
    fn a_collection_that_stays_keeps_its_title() {
        let titled = |cover: &str| ShootState { title: Some("Famille".into()), cover: Some(cover.into()), ..Default::default() };
        let (jpg, raw) = (vec!["a1.jpg|1|1", "a2.jpg|1|2"], vec!["b1.arw|9|1", "b2.arw|9|2"]);
        for (first, then) in [
            (&raw, vec![("A", jpg.clone()), ("Archive/A", raw.clone())]), // ses RAW rangés à part
            (&jpg, vec![("A", raw.clone()), ("copie", jpg.clone())]),     // des RAW arrivent, une copie de ses photos finies est ailleurs
            (&jpg, vec![("A", vec!["a1.jpg|2|9", "a2.jpg|2|9"]), ("anciennes", jpg.clone())]), // exportées à nouveau
        ] {
            let mut shoots = BTreeMap::from([("A".to_string(), titled("A/export/a1.jpg"))]);
            follow_shoots(&mut shoots, &[("A", first.clone())], |_| true);
            follow_shoots(&mut shoots, &then, |_| true);
            assert_eq!(shoots.get("A").and_then(|s| s.cover.as_deref()), Some("A/export/a1.jpg"), "{then:?}");
        }
        // photothèque sur un autre disque, sans une photo marquée : ses titres restent
        let mut st = State { root: Some("C:/Photos".into()), ..Default::default() };
        st.shoots.insert("A".into(), ShootState { photos: sample(&raw), ..titled("A/b1.ARW") });
        st.change_root("D:/Photos", &[("A/b1.ARW".into(), raw[0].into())], &["A"]);
        assert!(st.shoots.contains_key("A"));
    }

    #[test]
    fn a_copy_being_checked_is_not_swept_by_another_window() {
        let d = dir("relue");
        let tmp = d.join(format!("planche-1-0{PARTIAL}"));
        fs::write(&tmp, [1; 9000]).unwrap();
        let _open = OnDisk::open(&tmp).unwrap();
        clean_partials(&d);
        assert!(tmp.exists());
    }

    #[test]
    fn another_photo_folder_shows_none_of_the_marks_and_coming_back_gives_them_all() {
        let titled = ShootState { title: Some("Plage".into()), cover: Some("s/A.ARW".into()), ..Default::default() };
        let start = State {
            root: Some("D:\\Photos".into()),
            photos: BTreeMap::from([("s/A.ARW".to_string(), marked("a")), ("s|a".to_string(), marked("x")), ("|seule".to_string(), marked("y"))]),
            shoots: BTreeMap::from([("s".to_string(), titled)]),
            ..Default::default()
        };
        // un autre dossier, avec un shooting du même nom et des photos du même numéro
        let mut s = start.clone();
        s.change_root("E:\\Autres", &current(&[("s/A.ARW", "autre")]), &["s"]);
        assert_eq!(s.photos.keys().collect::<Vec<_>>(), ["D:/Photos/s/A.ARW", "D:/Photos/s|a", "D:/Photos|seule"]);
        assert_eq!(s.shoots["D:/Photos/s"].cover.as_deref(), Some("D:/Photos/s/A.ARW"));
        s.change_root("D:\\Photos", &[], &[]);
        assert_eq!(s, start);
        // un de ses sous-dossiers, puis retour (majuscules différentes : le même dossier pour Windows)
        s.change_root("d:\\photos\\s", &[], &[]);
        assert_eq!(s.photos.keys().collect::<Vec<_>>(), ["A.ARW", "D:/Photos|seule", "|a"]);
        assert_eq!(s.shoots[""].cover.as_deref(), Some("A.ARW"));
        s.change_root("D:\\", &[], &[]);
        assert_eq!(s.photos.keys().map(|k| k.to_lowercase()).collect::<Vec<_>>(), ["photos|seule", "photos/s/a.arw", "photos/s|a"]);
        // la même photothèque sur un disque qui a changé de lettre : rien ne bouge
        let mut s = start.clone();
        s.change_root("F:\\Photos", &current(&[("s/A.ARW", "a"), ("s|a", "x"), ("|seule", "y")]), &["s", ""]);
        assert_eq!(s, State { root: Some("F:\\Photos".into()), ..start });
    }

    #[test]
    fn fields_of_a_newer_version_are_kept() {
        let d = dir("newer");
        let newer = r#"{"root":"C:/photos","langue":"en","photos":{"a":{"fav":false,"flag":0,"couleur":4}},"shoots":{"s":{"title":null,"category":null,"cover":null,"lieu":"Lyon"}}}"#;
        fs::write(d.join("state.json"), newer).unwrap();
        let mut s = read(&d).unwrap().expect("un état");
        assert!(!s.photos["a"].is_blank(), "une photo qui n'a que ce champ n'est pas effacée");
        update(&d, &mut s, |s| drop(s.photos.insert("b".into(), marked("b")))).unwrap();
        let on_disk: serde_json::Value = serde_json::from_slice(&fs::read(d.join("state.json")).unwrap()).unwrap();
        assert_eq!((&on_disk["langue"], &on_disk["photos"]["a"]["couleur"], &on_disk["shoots"]["s"]["lieu"]), (&"en".into(), &4.into(), &"Lyon".into()));
    }

    use std::fs;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("planche-store-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_copy_of_the_marks_can_be_taken_back() {
        let d = dir("take-back");
        let mut memory = State { root: Some("D:/P".into()), photos: BTreeMap::from([("s/A.ARW".into(), marked("a"))]), ..Default::default() };
        save(&d, &memory).unwrap();
        let kept = d.join("Tri de Planche.json");
        save_copy(&d, &memory, &kept).unwrap();
        update(&d, &mut memory, |s| drop(s.photos.insert("s/B.ARW".into(), marked("b")))).unwrap();
        let before = memory.clone();
        restore(&d, &mut memory, read_copy(&kept).unwrap(), |_| {}).unwrap();
        assert_eq!(memory.photos.keys().collect::<Vec<_>>(), ["s/A.ARW"]);
        assert_eq!(read(&d).unwrap().unwrap(), memory);
        // l'état remplacé est à côté, et une deuxième reprise le même jour ne l'écrase pas
        let aside = |n: &str| read_file(&d.join("copies").join(format!("avant reprise {}{n}.json", day(SystemTime::now())))).unwrap().unwrap();
        assert_eq!(aside(""), before);
        restore(&d, &mut memory, before.clone(), |_| {}).unwrap();
        assert_eq!((aside(""), aside(" (2)").photos.len(), &memory), (before.clone(), 1, &before));
        assert!(dated_copies(&d).is_empty(), "hors des dix copies quotidiennes, qui s'effacent d'elles-mêmes");
        // entre la mise de côté et le remplacement, une marque posée dans une autre fenêtre ne serait nulle part : elle attend
        let mut locked = false;
        restore(&d, &mut memory, before, |_| locked = matches!(File::create(d.join("state.lock")).unwrap().try_lock(), Err(TryLockError::WouldBlock))).unwrap();
        assert!(locked, "le verrou tient pendant toute la reprise");
    }

    #[test]
    fn a_copy_from_another_version_keeps_what_it_brings() {
        let d = dir("restore-version");
        let file = d.join("copie.json");
        // version plus récente : champs inconnus à chaque étage ; plus ancienne : ni empreinte, ni `shoots`
        fs::write(&file, r#"{"root":"D:/P","langue":"en","photos":{"s/A.ARW":{"fav":true,"note":4}},"shoots":{"s":{"title":"T","lieu":"Lyon"}}}"#).unwrap();
        let mut memory = State::default();
        restore(&d, &mut memory, read_copy(&file).unwrap(), |s| s.change_root("E:/Q", &[], &[])).unwrap();
        let text = fs::read_to_string(d.join("state.json")).unwrap();
        for kept in ["\"langue\": \"en\"", "\"note\": 4", "\"lieu\": \"Lyon\"", "D:/P/s/A.ARW"] {
            assert!(text.contains(kept), "{kept} dans {text}");
        }
        fs::write(&file, r#"{"root":"D:/P","photos":{"s/A.ARW":{"flag":1}}}"#).unwrap();
        assert_eq!(read_copy(&file).unwrap().photos["s/A.ARW"].flag, 1);
    }

    #[test]
    fn a_copy_that_cannot_be_written_leaves_nothing_behind() {
        let d = dir("copie-refusee");
        fs::create_dir_all(d.join("Tri.json/dedans")).unwrap(); // un dossier porte ce nom : le renommage échoue, comme sur un disque plein
        assert!(save_copy(&d, &State::default(), &d.join("Tri.json")).is_err());
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_bad_copy_changes_nothing() {
        let d = dir("restore-bad");
        let file = d.join("copie.json");
        for bad in ["", "{", "[]", "{}", r#"{"photos":[]}"#, r#"{"name":"planche","version":"1"}"#, r#"{"photos":{"a":{"flag":"garder"}}}"#] {
            fs::write(&file, bad).unwrap();
            assert!(read_copy(&file).is_err(), "{bad:?} n'est pas une copie du tri");
        }
        assert!(read_copy(&d.join("absente.json")).is_err());
        // l'état actuel ne peut pas être mis de côté (ici, un fichier à la place du dossier) : il n'est pas remplacé
        let mut memory = State { photos: BTreeMap::from([("s/A.ARW".into(), marked("a"))]), ..Default::default() };
        save(&d, &memory).unwrap();
        fs::write(d.join("copies"), "").unwrap();
        let before = memory.clone();
        assert!(restore(&d, &mut memory, State::default(), |_| {}).is_err());
        assert_eq!((read(&d).unwrap().unwrap(), memory), (before.clone(), before));
    }

    #[test]
    fn state_roundtrip() {
        let d = dir("roundtrip").join("pas/encore/créé");
        let mut s = State { root: Some("C:/photos".into()), ..State::default() };
        s.photos.insert("s|a".into(), PhotoState { fav: true, flag: 2, id: None, ..Default::default() });
        s.shoots.insert("s".into(), ShootState { title: Some("Été".into()), ..ShootState::default() });
        save(&d, &s).unwrap();
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1, "pas de fichier temporaire oublié");
        assert_eq!(load(&d).0, s);
    }

    #[test]
    fn missing_state_is_empty() {
        assert_eq!(load(&dir("missing")), (State::default(), None));
    }

    #[test]
    fn corrupt_state_is_backed_up() {
        let d = dir("corrupt");
        fs::write(d.join("state.json"), b"{ favoris: cass").unwrap();
        assert_eq!(load(&d), (State::default(), None));
        assert_eq!(fs::read(d.join("state.bad.json")).unwrap(), b"{ favoris: cass");
        // abîmé une seconde fois : le premier reste, avec des marques que rien d'autre n'a peut-être
        fs::write(d.join("state.json"), b"{ encore").unwrap();
        load(&d);
        assert_eq!(fs::read(d.join("state.bad.json")).unwrap(), b"{ favoris: cass");
        assert_eq!(fs::read(d.join("state.bad (2).json")).unwrap(), b"{ encore");
    }

    #[test]
    fn unreadable_state_is_set_aside_not_lost() {
        let d = dir("unreadable");
        fs::write(d.join("state.json"), b"\xff\xfe pas de l'UTF-8").unwrap();
        assert_eq!(load(&d), (State::default(), None));
        assert_eq!(fs::read(d.join("state.bad.json")).unwrap(), b"\xff\xfe pas de l'UTF-8");
    }

    #[test]
    fn read_tells_absent_from_broken_without_touching_the_file() {
        let d = dir("read");
        assert_eq!(read(&d).unwrap(), None);
        fs::write(d.join("state.json"), b"{ cass").unwrap();
        assert!(read(&d).is_err());
        assert_eq!(fs::read(d.join("state.json")).unwrap(), b"{ cass");
    }

    #[test]
    fn a_healthy_state_gets_a_backup_copy_at_launch() {
        let d = dir("backup");
        save(&d, &full()).unwrap();
        assert_eq!(load(&d), (full(), None));
        assert_eq!(fs::read(d.join("state.bak.json")).unwrap(), fs::read(d.join("state.json")).unwrap());
    }

    #[test]
    fn update_keeps_what_another_window_saved() {
        let d = dir("two-windows");
        let mut first = State { root: Some("C:/photos".into()), ..State::default() };
        let mut second = first.clone(); // seconde fenêtre, ouverte avant le favori de la première
        update(&d, &mut first, |s| drop(s.photos.insert("un".into(), PhotoState { fav: true, flag: 0, id: None, ..Default::default() }))).unwrap();
        update(&d, &mut second, |s| drop(s.photos.insert("deux".into(), PhotoState { fav: false, flag: 1, id: None, ..Default::default() }))).unwrap();
        let on_disk = read(&d).unwrap().expect("un état enregistré");
        assert!(on_disk.photos.contains_key("un") && on_disk.photos.contains_key("deux"));
        assert_eq!(second, on_disk, "la seconde fenêtre voit aussi le favori de la première");
    }

    #[test]
    fn update_repairs_a_broken_file_from_memory() {
        // fichier abîmé pendant que l'application tourne : la mémoire est la dernière version saine
        let d = dir("repair");
        let mut memory = State { root: Some("C:/photos".into()), ..State::default() };
        memory.photos.insert("un".into(), PhotoState { fav: true, flag: 0, id: None, ..Default::default() });
        fs::write(d.join("state.json"), b"{ cass").unwrap();
        update(&d, &mut memory, |s| drop(s.photos.insert("deux".into(), PhotoState { fav: false, flag: 1, id: None, ..Default::default() }))).unwrap();
        assert_eq!(read(&d).unwrap(), Some(memory.clone()));
        assert!(memory.photos.contains_key("un") && memory.photos.contains_key("deux"));
        assert_eq!(fs::read(d.join("state.bad.json")).unwrap(), b"{ cass", "le fichier abîmé est gardé de côté");
    }

    #[test]
    fn update_touches_nothing_when_the_file_cannot_be_read() {
        // un dossier à la place du fichier : la lecture échoue sans que le contenu soit en cause
        let d = dir("locked");
        fs::create_dir(d.join("state.json")).unwrap();
        let mut memory = State { root: Some("C:/photos".into()), ..State::default() };
        let before = memory.clone();
        assert!(update(&d, &mut memory, |s| s.root = Some("x".into())).is_err());
        assert_eq!(memory, before, "la mémoire n'est pas modifiée");
        assert!(d.join("state.json").is_dir() && !d.join("state.bad.json").exists(), "rien n'est déplacé");
    }

    #[test]
    fn a_failed_save_leaves_memory_as_it_was() {
        let d = dir("save-fails");
        let mut memory = State { root: Some("C:/photos".into()), ..State::default() };
        save(&d, &memory).unwrap();
        fs::create_dir(d.join("state.json.tmp")).unwrap(); // l'écriture va échouer
        let before = memory.clone();
        assert!(update(&d, &mut memory, |s| drop(s.photos.insert("un".into(), PhotoState { fav: true, flag: 0, id: None, ..Default::default() }))).is_err());
        assert_eq!(memory, before, "sinon l'écran et le disque ne disent plus la même chose");
        assert_eq!(read(&d).unwrap(), Some(before));
    }

    fn full() -> State {
        let mut s = State { root: Some("C:/photos".into()), ..State::default() };
        s.photos.insert("un".into(), PhotoState { fav: true, flag: 1, id: None, ..Default::default() });
        s
    }

    #[test]
    fn a_broken_state_comes_back_from_the_backup() {
        let d = dir("restore");
        save(&d, &full()).unwrap();
        assert_eq!(load(&d), (full(), None)); // lancement normal : la copie de secours est faite
        let backup = fs::read(d.join("state.bak.json")).unwrap();
        fs::write(d.join("state.json"), b"").unwrap(); // coupure de courant : fichier vide
        let (state, message) = load(&d);
        assert_eq!(state, full(), "on repart de la copie de secours");
        assert!(message.is_some_and(|m| m.contains("abîmé")), "et on le signale");
        assert_eq!(read(&d).unwrap(), Some(full()), "state.json est réécrit tout de suite");
        assert_eq!(fs::read(d.join("state.bak.json")).unwrap(), backup);
        assert_eq!(fs::read(d.join("state.bad.json")).unwrap(), b"");
    }

    #[test]
    fn a_state_that_vanished_comes_back_from_the_backup() {
        let d = dir("vanished");
        save(&d, &full()).unwrap();
        load(&d);
        fs::remove_file(d.join("state.json")).unwrap();
        let (state, message) = load(&d);
        assert_eq!(state, full());
        assert!(message.is_some_and(|m| m.contains("disparu")), "et on le dit");
        assert_eq!(load(&d), (full(), None), "le lancement suivant est normal");
        // copie de secours perdue elle aussi : la dernière copie datée
        fs::remove_file(d.join("state.json")).unwrap();
        fs::remove_file(d.join("state.bak.json")).unwrap();
        assert_eq!(load(&d).0, full());
    }

    #[test]
    fn one_dated_copy_a_day_and_the_last_ten_are_kept() {
        let d = dir("dated");
        fs::create_dir_all(d.join("copies")).unwrap();
        for n in 10..22 {
            fs::write(d.join(format!("copies/state 2020-01-{n}.json")), "{}").unwrap();
        }
        fs::write(d.join("copies/à moi.json"), "{}").unwrap();
        save(&d, &full()).unwrap();
        load(&d);
        load(&d);
        let copies = dated_copies(&d);
        assert_eq!(copies.len(), 10);
        assert!(copies[0].ends_with("state 2020-01-13.json"), "les plus anciennes partent : {copies:?}");
        assert_eq!(read_file(&copies[9]).unwrap(), Some(full()));
        assert!(d.join("copies/à moi.json").exists());
        for (secs, date) in [(0, "1970-01-01"), (951_782_400, "2000-02-29"), (1_798_675_200, "2026-12-31")] {
            assert_eq!(day(UNIX_EPOCH + std::time::Duration::from_secs(secs)), date);
        }
    }

    #[test]
    fn an_empty_state_does_not_replace_the_backup() {
        let d = dir("keep-backup");
        save(&d, &full()).unwrap();
        load(&d);
        let backup = fs::read(d.join("state.bak.json")).unwrap();
        save(&d, &State { root: Some("C:/photos".into()), ..State::default() }).unwrap(); // reparti de zéro
        load(&d);
        assert_eq!(fs::read(d.join("state.bak.json")).unwrap(), backup, "la dernière bonne copie reste");
    }

    #[test]
    fn a_file_that_cannot_be_read_at_launch_is_left_alone() {
        let d = dir("locked-at-launch");
        save(&d, &full()).unwrap();
        load(&d);
        fs::remove_file(d.join("state.json")).unwrap();
        fs::create_dir(d.join("state.json")).unwrap();
        assert_eq!(load(&d), (full(), None), "on travaille sur la copie de secours en attendant");
        assert!(d.join("state.json").is_dir() && !d.join("state.bad.json").exists());
    }

    #[test]
    fn a_state_saved_before_framing_existed_still_loads() {
        let d = dir("old-format");
        let old = br#"{"root":"C:/photos","photos":{},"shoots":{"s":{"title":"Ete","category":null,"cover":"s/a.jpg"}}}"#;
        fs::write(d.join("state.json"), old).unwrap();
        let s = read(&d).unwrap().expect("un état");
        assert_eq!((s.shoots["s"].cover.as_deref(), s.shoots["s"].cover_pos), (Some("s/a.jpg"), None));
    }

    #[test]
    fn framing_belongs_to_its_cover() {
        let mut s = ShootState::default();
        s.edit(None, None, Some("s/a.jpg".into()), Some((50.0, 13.0)));
        assert_eq!((s.cover.as_deref(), s.cover_pos), (Some("s/a.jpg"), Some((50.0, 13.0))));
        s.edit(Some("Titre".into()), None, None, None); // un autre réglage ne touche pas au cadrage
        assert_eq!(s.cover_pos, Some((50.0, 13.0)));
        s.edit(None, None, None, Some((40.0, 60.0))); // recadrer la même photo
        assert_eq!((s.cover.as_deref(), s.cover_pos), (Some("s/a.jpg"), Some((40.0, 60.0))));
        s.edit(None, None, Some("s/a.jpg".into()), None); // rechoisir la même photo ne défait pas son cadrage
        assert_eq!((s.cover.as_deref(), s.cover_pos), (Some("s/a.jpg"), Some((40.0, 60.0))));
        s.edit(None, None, Some("s/b.jpg".into()), None); // nouvelle couverture : l'ancien cadrage ne vaut plus
        assert_eq!((s.cover.as_deref(), s.cover_pos), (Some("s/b.jpg"), None));
        s.edit(None, None, None, Some((10.0, 10.0)));
        s.edit(None, None, Some(String::new()), None); // retour à la couverture par défaut : idem
        assert_eq!((s.cover.as_deref(), s.cover_pos), (None, None));
    }

    #[test]
    fn framing_stays_inside_the_photo_and_survives_a_save() {
        let mut s = ShootState::default();
        s.edit(None, None, None, Some((-20.0, 250.0)));
        assert_eq!(s.cover_pos, Some((0.0, 100.0)));
        // un nombre invalide s'écrirait « null » et rendrait tout le fichier illisible : il est ignoré
        s.edit(None, None, None, Some((f32::NAN, 10.0)));
        assert_eq!(s.cover_pos, Some((0.0, 100.0)));
        let d = dir("framing");
        let mut state = State::default();
        state.shoots.insert("s".into(), s);
        save(&d, &state).unwrap();
        assert_eq!(read(&d).unwrap(), Some(state));
    }

    #[test]
    fn copy_never_overwrites() {
        let d = dir("copy");
        for (sub, body) in [("un", "premier"), ("deux", "second, plus long"), ("out", "")] {
            fs::create_dir_all(d.join(sub)).unwrap();
            fs::write(d.join(sub).join("A.jpg"), body).unwrap();
        }
        fs::remove_file(d.join("out/A.jpg")).unwrap();
        let out = d.join("out");
        assert!(copy_no_clobber(&d.join("un/A.jpg"), &out, &GO).unwrap());
        assert!(copy_no_clobber(&d.join("deux/A.jpg"), &out, &GO).unwrap());
        assert!(!copy_no_clobber(&d.join("un/A.jpg"), &out, &GO).unwrap(), "déjà présent : ignoré");
        assert!(!copy_no_clobber(&d.join("deux/A.jpg"), &out, &GO).unwrap(), "déjà présent sous A (2) : ignoré");
        assert_eq!(fs::read_to_string(out.join("A.jpg")).unwrap(), "premier");
        assert_eq!(fs::read_to_string(out.join("A (2).jpg")).unwrap(), "second, plus long");
        assert_eq!(fs::read_dir(&out).unwrap().count(), 2);
    }

    #[test]
    fn camera_jpeg_is_written_beside_without_overwriting_and_dated_like_its_raw() {
        let d = dir("camera");
        let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_763_000_000);
        assert!(write_jpeg_no_clobber(b"jpeg du boitier", "A7V1", &d, Some(when)).unwrap());
        assert_eq!(fs::read(d.join("A7V1.jpg")).unwrap(), b"jpeg du boitier");
        assert_eq!(fs::metadata(d.join("A7V1.jpg")).unwrap().modified().unwrap(), when);
        assert!(!write_jpeg_no_clobber(b"jpeg du boitier", "A7V1", &d, None).unwrap(), "déjà copié : ignoré");
        assert!(write_jpeg_no_clobber(b"un autre jpeg", "A7V1", &d, None).unwrap());
        assert_eq!(fs::read(d.join("A7V1 (2).jpg")).unwrap(), b"un autre jpeg", "un fichier différent n'est pas écrasé");
    }

    #[test]
    fn two_photos_of_the_same_name_and_size_are_both_copied() {
        let d = dir("same-size");
        for (sub, body) in [("un", "RAW n 1"), ("deux", "RAW n 2"), ("out", "RAW n\0\0")] {
            fs::create_dir_all(d.join(sub)).unwrap();
            fs::write(d.join(sub).join("A.ARW"), body).unwrap(); // « out » : copie coupée, au bon poids, d'une ancienne version
        }
        let out = d.join("out");
        for again in [false, true] {
            assert_eq!(copy_no_clobber(&d.join("un/A.ARW"), &out, &GO).unwrap(), !again);
            assert_eq!(copy_no_clobber(&d.join("deux/A.ARW"), &out, &GO).unwrap(), !again);
        }
        assert_eq!(fs::read(out.join("A (2).ARW")).unwrap(), b"RAW n 1");
        assert_eq!(fs::read(out.join("A (3).ARW")).unwrap(), b"RAW n 2");
        assert_eq!(fs::read_dir(&out).unwrap().count(), 3);
    }

    #[test]
    fn a_raw_and_its_sidecar_always_get_the_same_name() {
        let d = dir("compagnon");
        for (rel, body) in [("un/A.ARW", "raw un"), ("un/A.xmp", "notes un"), ("deux/A.ARW", "raw deux"), ("deux/A.XMP", "notes deux"), ("out/B.xmp", "à une autre")] {
            fs::create_dir_all(d.join(rel).parent().unwrap()).unwrap();
            fs::write(d.join(rel), body).unwrap();
        }
        let out = d.join("out");
        let copy = |from: &str, note: Option<Sidecar>| {
            let (new, noted) = copy_raw(&d.join(from), note.as_ref(), &out, &GO).unwrap();
            (new, noted.map_err(|e| e.kind()))
        };
        let beside = |rel: &str| Some(Sidecar::File(d.join(rel)));
        let text = |name: &str| fs::read_to_string(out.join(name)).unwrap();
        assert_eq!(copy("un/A.ARW", beside("un/A.xmp")), (true, Ok(true)));
        assert_eq!(copy("deux/A.ARW", beside("deux/A.XMP")), (true, Ok(true)));
        assert_eq!((text("A.xmp"), text("A (2).ARW"), text("A (2).xmp")), ("notes un".into(), "raw deux".into(), "notes deux".into()));
        // recommencer n'ajoute rien, même pour la seconde
        assert_eq!(copy("deux/A.ARW", beside("deux/A.XMP")), (false, Ok(false)));
        // retouchée depuis dans Lightroom : ses réglages restent, et c'est dit
        fs::write(out.join("A.xmp"), "retouches").unwrap();
        assert_eq!(copy("un/A.ARW", beside("un/A.xmp")), (false, Err(io::ErrorKind::AlreadyExists)));
        assert_eq!(copy("un/A.ARW", Some(Sidecar::New("cinq étoiles".into()))), (false, Err(io::ErrorKind::AlreadyExists)));
        assert_eq!(text("A.xmp"), "retouches");
        // un `.xmp` resté seul n'est pas donné à un autre RAW, noté ou non
        fs::rename(d.join("un/A.ARW"), d.join("un/B.ARW")).unwrap();
        assert_eq!(copy("un/B.ARW", None), (true, Ok(false)));
        assert_eq!((out.join("B.ARW").exists(), text("B (2).ARW")), (false, "raw un".into()));
        // copiée avant d'être triée, puis de nouveau : sa note la rejoint
        assert_eq!(copy("un/B.ARW", Some(Sidecar::New("cinq étoiles".into()))), (false, Ok(true)));
        assert_eq!(text("B (2).xmp"), "cinq étoiles");
        assert_eq!(fs::read_dir(&out).unwrap().count(), 7, "rien de provisoire ne reste");
    }

    #[test]
    fn a_stopped_copy_leaves_nothing_and_leftovers_are_cleaned() {
        let d = dir("stopped");
        let out = d.join("out");
        fs::create_dir_all(&out).unwrap();
        fs::write(d.join("A.ARW"), vec![7; 3 << 20]).unwrap();
        assert!(copy_no_clobber(&d.join("A.ARW"), &out, &AtomicI32::new(1)).is_err());
        assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
        // un reste (panne de courant), même en lecture seule, part ; les fichiers des autres, non
        let left = out.join(format!("planche-1-0{PARTIAL}"));
        fs::write(&left, "moitié").unwrap();
        set_readonly(&left, true).unwrap();
        fs::write(out.join(format!("vacances{PARTIAL}")), "à moi").unwrap();
        clean_partials(&out);
        assert!(!left.exists());
        assert_eq!(fs::read_dir(&out).unwrap().count(), 1);
    }

    #[test]
    fn protected_photos_and_long_names_are_copied_whole() {
        let d = dir("protected");
        let out = d.join("o".repeat(120)).join("p".repeat(120));
        fs::create_dir_all(d.canonicalize().unwrap().join(out.strip_prefix(&d).unwrap())).unwrap();
        let photo = d.join(format!("{}.ARW", "n".repeat(100)));
        fs::write(&photo, "photo").unwrap();
        set_readonly(&photo, true).unwrap(); // protégée dans l'appareil
        let when = fs::metadata(&photo).unwrap().modified().unwrap();
        let out = out.canonicalize().unwrap();
        assert!(copy_no_clobber(&photo, &out, &GO).unwrap());
        let copy = out.join(photo.file_name().unwrap());
        assert_eq!(fs::read(&copy).unwrap(), b"photo");
        let md = fs::metadata(&copy).unwrap();
        assert!(md.permissions().readonly() && md.modified().unwrap() == when);
        // des étoiles pour une photo rangée là : un `.xmp` de plus, puis changé
        let beside = PathBuf::from(copy.with_extension("xmp").display().to_string().trim_start_matches(r"\\?\"));
        put(&beside, b"3", None).unwrap();
        put(&beside, b"4", Some(File::open(&beside).unwrap())).unwrap();
        assert_eq!(fs::read(&beside).unwrap(), b"4");
        assert_eq!(put(&beside, b"5", None).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        // et depuis un chemin long, écrit comme Planche l'écrit : sans la forme longue de Windows
        let long = PathBuf::from(copy.display().to_string().trim_start_matches(r"\\?\"));
        assert!(long.as_os_str().len() > 260);
        fs::create_dir(d.join("retour")).unwrap();
        assert!(copy_no_clobber(&long, &d.join("retour"), &GO).unwrap());
        for f in [&photo, &copy, &d.join("retour").join(photo.file_name().unwrap())] {
            set_readonly(f, false).unwrap();
        }
        fs::remove_dir_all(d.canonicalize().unwrap()).unwrap();
    }

    #[test]
    fn copy_fails_when_source_is_gone() {
        let d = dir("gone");
        assert!(copy_no_clobber(&d.join("absent.jpg"), &d, &GO).is_err());
    }

    #[test]
    fn a_checked_copy_is_read_back_from_the_disk_and_never_replaces() {
        let d = dir("verifiee");
        let (stop, done) = (AtomicI32::new(0), AtomicU64::new(0));
        // autour des tailles de lecture alignées : fichier vide, un secteur, un bloc et un reste
        for (i, len) in [0usize, 1, 4096, 4097, 1 << 20, (1 << 20) + 5000].into_iter().enumerate() {
            let bytes: Vec<u8> = (0..len).map(|n| (n * 7 % 251) as u8).collect();
            std::fs::write(d.join("a.ARW"), &bytes).unwrap();
            copy_checked(&d.join("a.ARW"), &format!("b{i}"), ".ARW", &d, &stop, &done).unwrap();
            assert_eq!(std::fs::read(d.join(format!("b{i}.ARW"))).unwrap(), bytes);
            assert_eq!(done.load(Ordering::SeqCst), len as u64);
        }
        let taken = copy_checked(&d.join("a.ARW"), "b0", ".ARW", &d, &stop, &done).unwrap_err();
        assert_eq!(taken.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(d.join("b0.ARW")).unwrap().len(), 0);
        stop.store(1, Ordering::SeqCst);
        assert!(copy_checked(&d.join("a.ARW"), "c", ".ARW", &d, &stop, &done).is_err());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 7, "rien de provisoire ne reste");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Un dossier « Sélection » qui contient des copies, ouvert un instant comme dossier de photos.
    #[test]
    fn a_copy_opened_elsewhere_does_not_take_the_mark_of_the_original() {
        let start = State { root: Some("D:\\Photos".into()), photos: BTreeMap::from([("s/A.ARW".to_string(), marked("a"))]), ..Default::default() };
        let mut s = start.clone();
        let copy = current(&[("A.ARW", "a")]);
        s.change_root("D:\\Photos\\Sélection", &copy, &[""]);
        reattach(&mut s.photos, &copy, |_| true);
        assert_eq!(s.photos["A.ARW"], marked("a"), "la copie montre la marque");
        assert!(marked_elsewhere(&s.photos, Some("a")) && !marked_elsewhere(&s.photos, Some("b")));
        let blank = PhotoState { id: Some("a".into()), ..Default::default() };
        s.photos.insert("A.ARW".into(), blank.clone()); // marque enlevée ici
        assert!(!reattach(&mut s.photos, &copy, |_| true), "elle ne revient pas");
        assert_eq!(s.photos["A.ARW"], blank);
        let both = current(&[("s/A.ARW", "a"), ("Sélection/A.ARW", "a")]);
        s.change_root("D:\\Photos", &both, &["s", "Sélection"]);
        reattach(&mut s.photos, &both, |_| true);
        assert_eq!(s.photos.get("s/A.ARW"), Some(&marked("a")), "revenir au dossier rend tout");
        // une troisième copie, ailleurs : deux entrées d'autres dossiers, avec la même marque, ne sont pas un doute
        let mut s = start.clone();
        for key in ["x/A.ARW", "y/A.ARW", "z/A.ARW"] {
            let copy = current(&[(key, "a")]);
            s.change_root(&format!("E:\\{key}"), &copy, &[]);
            reattach(&mut s.photos, &copy, |_| true);
            assert_eq!(s.photos.get(key), Some(&marked("a")));
        }
        // renommée ensuite : sa propre entrée passe avant celles des autres dossiers
        s.photos.get_mut("z/A.ARW").unwrap().flag = 2;
        reattach(&mut s.photos, &current(&[("zz/A.ARW", "a")]), |_| true);
        assert_eq!((s.photos["zz/A.ARW"].flag, s.photos.contains_key("z/A.ARW")), (2, false));
    }

    #[test]
    fn two_windows_saving_at_the_same_moment_lose_nothing() {
        let d = dir("same-moment");
        save(&d, &State::default()).unwrap();
        std::thread::scope(|sc| {
            for w in 0..3 {
                let d = &d;
                sc.spawn(move || {
                    let mut memory = State::default();
                    for n in 0..60 {
                        update(d, &mut memory, |s| drop(s.photos.insert(format!("{w}/{n}"), marked("a")))).unwrap();
                    }
                });
            }
        });
        assert_eq!(read(&d).unwrap().unwrap().photos.len(), 180);
        assert!(!d.join("state.bad.json").exists());
    }

    /// « Mariage-001 » supprimée, puis la série renumérotée sans trou : chaque nom désigne une autre photo.
    #[test]
    fn renumbered_raws_keep_their_own_marks() {
        let rejected = |id: &str| PhotoState { flag: 2, id: Some(id.into()), ..Default::default() };
        let mut photos = BTreeMap::from([("s/m-3.ARW".to_string(), marked("m-3.arw|9|30")), ("s/m-4.ARW".to_string(), rejected("m-4.arw|9|40"))]);
        photos.insert("s/m-1.ARW".into(), rejected("m-1.arw|9|10")); // celle qui a été supprimée
        let now = current(&[("s/m-1.ARW", "m-1.arw|9|20"), ("s/m-2.ARW", "m-2.arw|9|30"), ("s/m-3.ARW", "m-3.arw|9|40"), ("s/m-4.ARW", "m-4.arw|9|50")]);
        assert!(reattach(&mut photos, &now, |_| true));
        let expected = BTreeMap::from([("s/m-2.ARW".to_string(), marked("m-2.arw|9|30")), ("s/m-3.ARW".to_string(), rejected("m-3.arw|9|40"))]);
        assert_eq!(photos, expected);
        assert!(!reattach(&mut photos, &now, |_| true), "rien de plus à faire");
        // une photo supprimée sans rien renuméroter ne donne pas sa marque à sa voisine de rafale, de même poids
        let mut photos = BTreeMap::from([("s/m-3.ARW".to_string(), rejected("m-3.arw|9|30"))]);
        assert!(!reattach(&mut photos, &current(&[("s/m-4.ARW", "m-4.arw|9|30")]), |_| true));
        assert_eq!(photos.len(), 1);
    }
}
