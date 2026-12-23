//! La bibliothèque du launcher, sans interface : les roms du dossier `rom` (à côté du launcher),
//! ce qu'on lit dans leur en-tête (nom, éditeur, icône), l'ajout d'une rom et les préférences.
//!
//! Les dossiers de jeux sont de vrais sous-dossiers de `rom` : une rom y est désignée par son chemin relatif
//! (`Nintendo/jeu.nds`, avec des `/` partout), et les favoris d'une rom à la racine restent valables.
//!
//! Les roms ne sont jamais émulées : elles identifient le jeu (code `AQIE`...) pour trouver son module
//! natif, et donnent ses fichiers à la fenêtre Assets (F6) et au runtime.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::i18n::{t, tr};

const HEADER_SIZE: usize = 0x200;
/// CRC du logo Nintendo, le même dans toutes les roms DS.
const LOGO_CRC: u16 = 0xCF56;
const BANNER_SIZE: usize = 0x840;
const ICON_SIZE: usize = 32;
/// Langues du titre de la bannière, par ordre de préférence : français, anglais, puis les autres.
const TITLE_LANGUAGES: [usize; 6] = [2, 1, 3, 5, 4, 0];

#[derive(Clone, Debug)]
pub struct RomInfo {
    /// Chemin relatif au dossier des roms (voir plus haut).
    pub file: String,
    pub path: PathBuf,
    pub title: String,
    pub publisher: String,
    /// Code du jeu (`AQIE`) : les 3 premières lettres le nomment, la dernière donne la région.
    pub code: String,
    pub internal_name: String,
    pub size: u64,
    /// Icône 32x32 de la bannière, en RGBA. Vide si la rom n'a pas de bannière.
    pub icon: Vec<u8>,
}

impl RomInfo {
    pub fn region(&self) -> &'static str {
        match self.code.as_bytes().get(3) {
            Some(b'E') => "USA",
            Some(b'P') => "Europe",
            Some(b'J') => tr("Japan", "Japon"),
            Some(b'F') => "France",
            Some(b'D') => tr("Germany", "Allemagne"),
            Some(b'S') => tr("Spain", "Espagne"),
            Some(b'I') => tr("Italy", "Italie"),
            Some(b'K') => tr("Korea", "Coree"),
            _ => tr("Other", "Autre"),
        }
    }

    /// Couleur moyenne de l'icône (fond de la jaquette).
    pub fn average_color(&self) -> [f32; 3] {
        let (mut sum, mut count) = ([0u32; 3], 0u32);
        for pixel in self.icon.chunks_exact(4).filter(|p| p[3] != 0) {
            for (total, value) in sum.iter_mut().zip(pixel) {
                *total += u32::from(*value);
            }
            count += 1;
        }
        if count == 0 {
            return [0.3, 0.32, 0.38];
        }
        sum.map(|total| total as f32 / count as f32 / 255.0)
    }
}

fn le16(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn le32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn ascii(bytes: &[u8]) -> String {
    bytes.iter().take_while(|b| **b != 0).map(|b| *b as char).collect::<String>().trim().to_string()
}

/// Icône de la bannière : 4x4 tuiles de 8x8 en 4 bits par pixel, palette 16 couleurs BGR555
/// (la couleur 0 est transparente).
fn decode_icon(banner: &[u8]) -> Vec<u8> {
    let (bitmap, palette) = (&banner[0x20..0x220], &banner[0x220..0x240]);
    let mut rgba = vec![0u8; ICON_SIZE * ICON_SIZE * 4];
    for y in 0..ICON_SIZE {
        for x in 0..ICON_SIZE {
            let tile = (y / 8) * 4 + x / 8;
            let byte = bitmap[tile * 32 + (y % 8) * 4 + (x % 8) / 2];
            let index = if x % 2 == 0 { byte & 0xF } else { byte >> 4 } as usize;
            if index == 0 {
                continue;
            }
            let color = le16(palette, index * 2);
            let channel = |shift: u16| (((color >> shift) & 0x1F) as u32 * 255 / 31) as u8;
            let out = (y * ICON_SIZE + x) * 4;
            rgba[out..out + 4].copy_from_slice(&[channel(0), channel(5), channel(10), 255]);
        }
    }
    rgba
}

/// Titre de la bannière : « Jeu\nSous-titre\nEditeur » (l'éditeur est toujours la dernière ligne).
fn banner_title(banner: &[u8]) -> Option<(String, String)> {
    for language in TITLE_LANGUAGES {
        let start = 0x240 + language * 0x100;
        let units: Vec<u16> = banner[start..start + 0x100].chunks_exact(2).map(|c| le16(c, 0)).take_while(|u| *u != 0).collect();
        let text = String::from_utf16_lossy(&units);
        let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        match lines.as_slice() {
            [] => continue,
            [title] => return Some((title.to_string(), String::new())),
            [title @ .., publisher] => return Some((title.join(" - "), publisher.to_string())),
        }
    }
    None
}

fn parse_rom(file: &str, path: &Path, header: &[u8], banner: Option<&[u8]>, size: u64) -> RomInfo {
    let internal_name = ascii(&header[0..12]);
    let code = ascii(&header[0x0C..0x10]);
    let (title, publisher) = banner.and_then(banner_title).unwrap_or_else(|| (internal_name.clone(), String::new()));
    RomInfo { file: file.to_string(), path: path.to_path_buf(), title, publisher, code, internal_name, size, icon: banner.map(decode_icon).unwrap_or_default() }
}

/// Le titre, l'éditeur et l'icône d'une rom déjà en mémoire (`.srl` dans une autre rom).
pub fn read_rom_bytes(file: &str, bytes: &[u8]) -> Result<RomInfo, String> {
    if bytes.len() < HEADER_SIZE || le16(bytes, 0x15C) != LOGO_CRC {
        return Err(t!("{file}: not a DS rom", "{file} : pas une rom DS"));
    }
    let banner_at = le32(bytes, 0x68) as usize;
    let banner = (banner_at != 0).then(|| bytes.get(banner_at..banner_at + BANNER_SIZE)).flatten();
    Ok(parse_rom(file, Path::new(file), &bytes[..HEADER_SIZE], banner, bytes.len() as u64))
}

/// L'en-tête d'une rom DS, suivi de sa bannière si elle en a une (le reste du fichier n'est pas lu). Erreur si ce n'est pas
/// une rom.
pub fn read_head(path: &Path) -> Result<Vec<u8>, String> {
    let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut file = File::open(path).map_err(|e| format!("{file_name} : {e}"))?;
    let mut header = [0u8; HEADER_SIZE];
    file.read_exact(&mut header).map_err(|_| t!("{file_name}: not a DS rom (too small)", "{file_name} : pas une rom DS (trop petit)"))?;
    if le16(&header, 0x15C) != LOGO_CRC {
        return Err(t!("{file_name}: not a DS rom", "{file_name} : pas une rom DS"));
    }
    let banner_at = u64::from(le32(&header, 0x68));
    let mut banner = vec![0u8; BANNER_SIZE];
    let has_banner = banner_at != 0 && file.seek(SeekFrom::Start(banner_at)).is_ok() && file.read_exact(&mut banner).is_ok();
    let mut head = header.to_vec();
    if has_banner {
        head.extend(banner);
    }
    Ok(head)
}

pub fn is_head(bytes: &[u8]) -> bool {
    bytes.len() == HEADER_SIZE || bytes.len() == HEADER_SIZE + BANNER_SIZE
}

/// La rom d'après ce que `read_head` a rendu.
pub fn rom_from_head(file: &str, path: &Path, head: &[u8], size: u64) -> RomInfo {
    let (header, banner) = head.split_at(HEADER_SIZE);
    parse_rom(file, path, header, (!banner.is_empty()).then_some(banner), size)
}

pub fn read_rom(path: &Path) -> Result<RomInfo, String> {
    let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let head = read_head(path)?;
    let size = path.metadata().map_err(|e| format!("{file_name} : {e}"))?.len();
    Ok(rom_from_head(&file_name, path, &head, size))
}

/// Le dossier `rom` à côté de l'exécutable (le launcher et le studio sont dans le même dossier).
pub fn rom_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("NDSGS_ROM_DIR") {
        return PathBuf::from(dir);
    }
    let exe = std::env::current_exe().unwrap_or_default();
    exe.parent().unwrap_or(Path::new(".")).join("rom")
}

fn has_rom_extension(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("nds") || e.eq_ignore_ascii_case("dsi"))
}

/// Un fichier du dossier des roms, ou un sous-dossier (`nom/`, 0, 0).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RomFile {
    pub name: String,
    pub size: u64,
    /// Date de modification, en nanosecondes ; 0 si le système ne la donne pas.
    pub modified: u64,
}

fn modified_of(meta: &std::fs::Metadata) -> u64 {
    meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64)
}

fn walk(dir: &Path, prefix: &str, files: &mut Vec<RomFile>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let relative = format!("{prefix}{name}");
        // Un lien symbolique n'est pas suivi : pas de boucle possible
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            if !name.starts_with('.') {
                let folder = format!("{relative}/");
                walk(&entry.path(), &folder, files);
                files.push(RomFile { name: folder, size: 0, modified: 0 });
            }
        } else if has_rom_extension(&entry.path()) {
            let (size, modified) = entry.metadata().map_or((0, 0), |m| (m.len(), modified_of(&m)));
            files.push(RomFile { name: relative, size, modified });
        }
    }
}

/// Ce qui change quand le dossier change : les roms (chemin relatif, taille) et les sous-dossiers (`nom/`, 0), triés.
pub fn folder_stamp(dir: &Path) -> Vec<(String, u64)> {
    stamp_of(&folder_files(dir))
}

pub fn stamp_of(files: &[RomFile]) -> Vec<(String, u64)> {
    files.iter().map(|f| (f.name.clone(), f.size)).collect()
}

/// Les roms (sans les lire) et les sous-dossiers, triés.
pub fn folder_files(dir: &Path) -> Vec<RomFile> {
    let mut files = Vec::new();
    walk(dir, "", &mut files);
    files.sort();
    files
}

/// Les roms seules.
pub fn rom_files(files: &[RomFile]) -> Vec<RomFile> {
    files.iter().filter(|f| !f.name.ends_with('/')).cloned().collect()
}

/// Les sous-dossiers, chemins relatifs sans `/` à la fin.
pub fn folders_in(stamp: &[(String, u64)]) -> Vec<String> {
    stamp.iter().filter_map(|(name, _)| name.strip_suffix('/').map(str::to_string)).collect()
}

/// Les roms du dossier et de ses sous-dossiers, triées par titre (les fichiers illisibles sont ignorés).
pub fn scan_roms(dir: &Path) -> Vec<RomInfo> {
    let mut roms: Vec<RomInfo> = folder_stamp(dir)
        .iter()
        .filter(|(name, _)| !name.ends_with('/'))
        .filter_map(|(name, _)| {
            let mut info = read_rom(&dir.join(name)).ok()?;
            info.file = name.clone();
            Some(info)
        })
        .collect();
    roms.sort_by_key(|r| r.title.to_lowercase());
    roms
}

/// Le dossier d'une rom ou d'un dossier (chemin relatif) ; vide à la racine.
pub fn parent_of(relative: &str) -> &str {
    relative.rsplit_once('/').map_or("", |(parent, _)| parent)
}

/// Le dernier élément d'un chemin relatif.
pub fn last_name(relative: &str) -> &str {
    relative.rsplit('/').next().unwrap_or(relative)
}

fn join_relative(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.to_string() } else { format!("{folder}/{name}") }
}

/// Le chemin d'un sous-dossier (vide = le dossier des roms).
pub fn folder_path(dir: &Path, folder: &str) -> PathBuf {
    if folder.is_empty() { dir.to_path_buf() } else { dir.join(folder) }
}

/// Un nom qui reste un seul dossier sur tous les systèmes (les caractères interdits sous Windows sont refusés partout :
/// le dossier des roms peut changer de machine).
fn valid_folder_name(name: &str) -> bool {
    const MAX_NAME: usize = 64;
    !name.is_empty() && name.chars().count() <= MAX_NAME && !name.starts_with('.') && !name.ends_with('.') && !name.chars().any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
}

/// Crée un dossier de jeux dans `parent` ; rend son chemin relatif.
pub fn create_folder(dir: &Path, parent: &str, name: &str) -> Result<String, String> {
    let name = name.trim();
    if !valid_folder_name(name) {
        return Err(t!("Invalid folder name: {name}", "Nom de dossier invalide : {name}"));
    }
    let relative = join_relative(parent, name);
    let path = dir.join(&relative);
    if path.exists() {
        return Err(t!("{name} already exists", "{name} existe deja"));
    }
    std::fs::create_dir_all(&path).map_err(|e| format!("{name} : {e}"))?;
    Ok(relative)
}

/// Retire un dossier de jeux vide (jamais une rom).
pub fn remove_folder(dir: &Path, folder: &str) -> Result<(), String> {
    std::fs::remove_dir(dir.join(folder)).map_err(|e| format!("{folder} : {e}"))
}

/// Range une rom dans un dossier, sans jamais écraser un fichier ; rend son nouveau chemin relatif.
pub fn move_rom(dir: &Path, file: &str, folder: &str) -> Result<String, String> {
    let relative = join_relative(folder, last_name(file));
    if relative == file {
        return Ok(relative);
    }
    let target = dir.join(&relative);
    if target.exists() {
        return Err(t!("{relative} already exists", "{relative} existe deja"));
    }
    std::fs::rename(dir.join(file), &target).map_err(|e| format!("{file} : {e}"))?;
    Ok(relative)
}

/// Résultat de l'ajout d'une rom : son titre, et si elle était déjà dans le dossier.
#[derive(Debug, PartialEq)]
pub struct Imported {
    pub title: String,
    pub already: bool,
}

fn same_start(a: &Path, b: &Path) -> bool {
    let read = |path: &Path| -> Option<[u8; HEADER_SIZE]> {
        let mut bytes = [0u8; HEADER_SIZE];
        File::open(path).ok()?.read_exact(&mut bytes).ok()?;
        Some(bytes)
    };
    matches!((read(a), read(b)), (Some(x), Some(y)) if x == y)
}

/// La même rom rangée deux fois (un dossier trié et la collection complète) : même nom de fichier, même taille et même
/// contenu, lu par morceaux répartis dans tout le fichier. Une rom modifiée qui a gardé son nom reste donc à part. Gardé en
/// mémoire : la page d'un jeu est redessinée souvent.
pub fn same_copy(a: &RomInfo, b: &RomInfo) -> bool {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static SEEN: Mutex<Option<HashMap<(PathBuf, PathBuf), bool>>> = Mutex::new(None);
    if a.code != b.code || a.size != b.size || last_name(&a.file) != last_name(&b.file) {
        return false;
    }
    let key = (a.path.clone(), b.path.clone());
    if let Some(known) = SEEN.lock().unwrap().get_or_insert_default().get(&key) {
        return *known;
    }
    let same = same_samples(&a.path, &b.path, a.size).unwrap_or(false);
    SEEN.lock().unwrap().get_or_insert_default().insert(key, same);
    same
}

fn same_samples(a: &Path, b: &Path, size: u64) -> std::io::Result<bool> {
    // Peu de morceaux : chacun coûte un déplacement de tête sur un disque dur
    const SAMPLES: u64 = 16;
    const SAMPLE: usize = 0x10000;
    let (mut a, mut b) = (File::open(a)?, File::open(b)?);
    let (mut from_a, mut from_b) = (Vec::with_capacity(SAMPLE), Vec::with_capacity(SAMPLE));
    for i in 0..SAMPLES {
        for (file, bytes) in [(&mut a, &mut from_a), (&mut b, &mut from_b)] {
            bytes.clear();
            file.seek(SeekFrom::Start(size / SAMPLES * i))?;
            file.take(SAMPLE as u64).read_to_end(bytes)?;
        }
        if from_a != from_b {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Copie une rom dans le dossier (fichier temporaire puis renommage : jamais de rom à moitié écrite).
pub fn import_rom(source: &Path, dir: &Path) -> Result<Imported, String> {
    let info = read_rom(source)?;
    let name = source.file_name().ok_or(tr("invalid file name", "nom de fichier invalide"))?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{} : {e}", dir.display()))?;
    let mut target = dir.join(name);
    // Même nom mais autre rom (autre version du jeu) : les deux sont gardées
    let mut n = 2;
    while target.exists() {
        if target.metadata().is_ok_and(|m| m.len() == info.size) && same_start(source, &target) {
            return Ok(Imported { title: info.title, already: true });
        }
        let stem = source.file_stem().unwrap_or(name).to_string_lossy();
        let extension = source.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
        target = dir.join(format!("{stem}_{n}.{extension}"));
        n += 1;
    }
    let part = target.with_extension("part");
    std::fs::copy(source, &part).map_err(|e| t!("cannot copy: {e}", "copie impossible : {e}"))?;
    std::fs::rename(&part, &target).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        t!("cannot copy: {e}", "copie impossible : {e}")
    })?;
    Ok(Imported { title: info.title, already: false })
}

/// Vue de la liste des jeux.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LibraryView {
    #[default]
    Grid,
    List,
}

/// Ordre des jeux dans la vue.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortKey {
    #[default]
    Title,
    Publisher,
    Developer,
    Year,
    Genre,
    Tag,
    Region,
    Size,
    Decomp,
}

impl SortKey {
    pub const ALL: [SortKey; 9] = [SortKey::Title, SortKey::Publisher, SortKey::Developer, SortKey::Year, SortKey::Genre, SortKey::Tag, SortKey::Region, SortKey::Size, SortKey::Decomp];

    pub fn label(self) -> &'static str {
        match self {
            SortKey::Title => tr("Name", "Nom"),
            SortKey::Publisher => tr("Publisher", "Editeur"),
            SortKey::Developer => tr("Developer", "Developpeur"),
            SortKey::Year => tr("Year", "Annee"),
            SortKey::Genre => "Genre",
            SortKey::Tag => "Tag",
            SortKey::Region => "Region",
            SortKey::Size => tr("Size", "Taille"),
            SortKey::Decomp => "Decomp",
        }
    }

    /// Le plus récent, le plus gros, le plus avancé d'abord.
    pub fn starts_reversed(self) -> bool {
        matches!(self, SortKey::Year | SortKey::Size | SortKey::Decomp)
    }
}

/// Ce qu'on compare pour un jeu.
#[derive(Clone, Debug, PartialEq)]
pub enum SortCell {
    Number(f32),
    Text(String),
}

impl SortCell {
    fn compare(&self, other: &SortCell) -> Ordering {
        match (self, other) {
            (SortCell::Number(a), SortCell::Number(b)) => a.total_cmp(b),
            (SortCell::Text(a), SortCell::Text(b)) => a.cmp(b),
            (SortCell::Number(_), SortCell::Text(_)) => Ordering::Less,
            (SortCell::Text(_), SortCell::Number(_)) => Ordering::Greater,
        }
    }
}

/// Trie (valeur, titre plié, jeu). Sans valeur, un jeu reste à la fin dans les deux sens ; à égalité, l'ordre du titre.
pub fn sort_games<T>(mut games: Vec<(Option<SortCell>, String, T)>, reverse: bool) -> Vec<T> {
    games.sort_by(|a, b| {
        let by_value = match (&a.0, &b.0) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(x), Some(y)) if reverse => y.compare(x),
            (Some(x), Some(y)) => x.compare(y),
        };
        by_value.then_with(|| a.1.cmp(&b.1))
    });
    games.into_iter().map(|(_, _, game)| game).collect()
}

/// Minuscules sans accents : « Pokémon » se trouve en tapant « pokemon ». Le ™ et le ® ne comptent pas.
pub fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| !matches!(c, '™' | '®' | '©'))
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' | 'ē' => 'e',
            'ì' | 'í' | 'î' | 'ï' | 'ī' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ō' => 'o',
            'ù' | 'ú' | 'û' | 'ü' | 'ū' => 'u',
            'ý' | 'ÿ' => 'y',
            other => other,
        })
        .collect()
}

/// Tous les mots cherchés sont dans le texte, dans n'importe quel ordre. Les deux sont déjà pliés (`fold`).
pub fn matches_search(haystack: &str, query: &str) -> bool {
    query.split_whitespace().all(|word| haystack.contains(word))
}

const MAX_TAG: usize = 32;

/// Le nom d'un jeu sans sa version : « nintendogs - Dachshund & Friends » -> « nintendogs ».
pub fn base_title(title: &str) -> &str {
    title.split(" - ").next().unwrap_or(title).trim()
}

/// La version dans le titre (« Dachshund & Friends »), vide s'il n'y en a pas.
pub fn version_title(title: &str) -> &str {
    title.split_once(" - ").map_or("", |(_, rest)| rest.trim())
}

/// Le nom d'une version : celui du titre de la rom, sinon celui du nom de fichier (« 5347 - Nintendogs - Chihuahua &
/// Friends (Japan) (Rev 1).nds » -> « Chihuahua & Friends ») : les roms japonaises n'ont souvent que le nom du jeu.
pub fn version_name(title: &str, file: &str) -> String {
    let from_title = version_title(title);
    if !from_title.is_empty() {
        return from_title.to_string();
    }
    let name = last_name(file);
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    // Sans ce qui est entre parenthèses ou crochets (zone, langues, révision)
    let mut clean = String::new();
    let mut depth = 0;
    for c in stem.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth as i32 - 1).max(0) as usize,
            _ if depth == 0 => clean.push(c),
            _ => {}
        }
    }
    let base = fold(base_title(title));
    let parts: Vec<&str> = clean.split(" - ").map(str::trim).filter(|p| !p.is_empty() && !p.chars().all(|c| c.is_ascii_digit()) && fold(p) != base).collect();
    if parts.is_empty() { title.to_string() } else { parts.join(" - ") }
}

/// Les familles de jeux : les roms d'un même jeu en plusieurs versions (même nom avant « - », même éditeur, comme les
/// Nintendogs) ou plusieurs zones (mêmes 3 premières lettres du code). Entrée : (fichier, code, titre, éditeur) ;
/// sortie : fichier -> famille. Une zone prend le titre de sa première rom : les titres changent de langue d'une zone
/// à l'autre, le code non.
pub fn families(roms: &[(String, String, String, String)]) -> std::collections::HashMap<String, String> {
    let mut sorted: Vec<&(String, String, String, String)> = roms.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut by_code: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for (_, code, title, publisher) in &sorted {
        let game = code.get(..3).unwrap_or(code).to_string();
        by_code.entry(game.clone()).or_insert_with(|| {
            let base = fold(base_title(title));
            if base.is_empty() { format!("code:{game}") } else { format!("{base}|{}", fold(publisher)) }
        });
    }
    roms.iter().map(|(file, code, ..)| (file.clone(), by_code[code.get(..3).unwrap_or(code)].clone())).collect()
}

/// Préférences du launcher (`launcher.toml`, à part d'options.toml : réinitialiser les options ne
/// doit pas effacer les favoris).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryPrefs {
    /// Noms de fichier des roms, dans l'ordre où elles ont été ajoutées aux favoris.
    pub favorites: Vec<String>,
    pub view: LibraryView,
    /// Jaquettes des jeux installés : téléchargées depuis GameTDB et montrées à la place de l'icône.
    pub covers: bool,
    /// Mise à jour remise à plus tard : sa version, et jusqu'à quand (secondes depuis 1970).
    pub update_later: String,
    pub update_later_until: u64,
    pub sort: SortKey,
    pub sort_reverse: bool,
    /// Tags de l'utilisateur, par code de jeu : ils suivent le jeu d'un dossier à l'autre.
    pub tags: BTreeMap<String, Vec<String>>,
    /// Famille d'un jeu à plusieurs versions ou zones (`families`) -> la rom montrée dans la vue des jeux.
    pub chosen: BTreeMap<String, String>,
}

impl Default for LibraryPrefs {
    fn default() -> Self {
        LibraryPrefs { favorites: Vec::new(), view: LibraryView::default(), covers: true, update_later: String::new(), update_later_until: 0, sort: SortKey::default(), sort_reverse: false, tags: BTreeMap::new(), chosen: BTreeMap::new() }
    }
}

fn prefs_path() -> PathBuf {
    crate::save::data_dir().join("launcher.toml")
}

impl LibraryPrefs {
    pub fn load() -> Self {
        std::fs::read_to_string(prefs_path()).ok().and_then(|text| toml::from_str(&text).ok()).unwrap_or_default()
    }

    pub fn store(&self) {
        let text = toml::to_string_pretty(self).unwrap_or_default();
        if let Err(e) = crate::save::write_atomic(&prefs_path(), &text) {
            bevy::log::warn!("launcher.toml non enregistre : {e}");
        }
    }

    pub fn is_favorite(&self, file: &str) -> bool {
        self.favorites.iter().any(|f| f == file)
    }

    pub fn toggle_favorite(&mut self, file: &str) {
        if self.is_favorite(file) {
            self.favorites.retain(|f| f != file);
        } else {
            self.favorites.push(file.to_string());
        }
    }

    pub fn tags_of(&self, code: &str) -> &[String] {
        self.tags.get(code).map_or(&[], Vec::as_slice)
    }

    /// Tous les tags, sans doublon, triés.
    pub fn all_tags(&self) -> Vec<String> {
        let mut all: Vec<String> = self.tags.values().flatten().cloned().collect();
        all.sort_by_key(|tag| fold(tag));
        all.dedup();
        all
    }

    /// Le tag sous l'orthographe déjà utilisée ailleurs : « RPG » et « rpg » restent un seul tag.
    pub fn add_tag(&mut self, code: &str, tag: &str) -> Result<(), String> {
        let tag = tag.trim();
        if tag.is_empty() || tag.chars().count() > MAX_TAG || tag.chars().any(char::is_control) {
            return Err(t!("Invalid tag: {tag}", "Tag invalide : {tag}"));
        }
        let wanted = fold(tag);
        let name = self.all_tags().into_iter().find(|known| fold(known) == wanted).unwrap_or_else(|| tag.to_string());
        let tags = self.tags.entry(code.to_string()).or_default();
        if !tags.contains(&name) {
            tags.push(name);
            tags.sort_by_key(|tag| fold(tag));
        }
        Ok(())
    }

    pub fn remove_tag(&mut self, code: &str, tag: &str) {
        if let Some(tags) = self.tags.get_mut(code) {
            tags.retain(|t| t != tag);
            if tags.is_empty() {
                self.tags.remove(code);
            }
        }
    }
}

#[cfg(test)]
pub(crate) use tests::fake_rom;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rom_kept_twice_is_one_copy() {
        let dir = std::env::temp_dir().join(format!("ndsgs_copies_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("tout")).unwrap();
        std::fs::create_dir_all(dir.join("mods")).unwrap();
        let rom = fake_rom("Jeu\nEditeur");
        let mut modded = rom.clone();
        *modded.last_mut().unwrap() ^= 1;
        for (file, bytes) in [("jeu.nds", &rom), ("tout/jeu.nds", &rom), ("mods/jeu.nds", &modded), ("autre.nds", &rom)] {
            std::fs::write(dir.join(file), bytes).unwrap();
        }
        let roms = scan_roms(&dir);
        let of = |file: &str| roms.iter().find(|r| r.file == file).unwrap();
        assert!(same_copy(of("jeu.nds"), of("tout/jeu.nds")));
        assert!(!same_copy(of("jeu.nds"), of("mods/jeu.nds")), "contenu different");
        assert!(!same_copy(of("jeu.nds"), of("autre.nds")), "autre nom");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Une petite rom : en-tête + bannière (titre anglais et français, icône).
    pub(crate) fn fake_rom(title_fr: &str) -> Vec<u8> {
        let mut rom = vec![0u8; 0x1000];
        rom[0..4].copy_from_slice(b"TEST");
        rom[0x0C..0x10].copy_from_slice(b"ABCP");
        rom[0x15C..0x15E].copy_from_slice(&LOGO_CRC.to_le_bytes());
        rom[0x68..0x6C].copy_from_slice(&0x400u32.to_le_bytes());
        let banner = &mut rom[0x400..0x400 + BANNER_SIZE];
        banner[0x20] = 0x21; // pixel (0,0) = couleur 1, pixel (1,0) = couleur 2
        banner[0x222..0x224].copy_from_slice(&0x001Fu16.to_le_bytes()); // couleur 1 = rouge
        banner[0x224..0x226].copy_from_slice(&0x7C00u16.to_le_bytes()); // couleur 2 = bleu
        for (language, text) in [(1, "Title\nMaker"), (2, title_fr)] {
            for (i, unit) in text.encode_utf16().enumerate() {
                let at = 0x240 + language * 0x100 + i * 2;
                banner[at..at + 2].copy_from_slice(&unit.to_le_bytes());
            }
        }
        rom
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ndsgs-library-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_the_banner() {
        let dir = temp_dir("banner");
        let path = dir.join("jeu.nds");
        std::fs::write(&path, fake_rom("Le Jeu\nLa Suite\nEditeur")).unwrap();
        let info = read_rom(&path).unwrap();
        assert_eq!(info.title, "Le Jeu - La Suite");
        assert_eq!(info.publisher, "Editeur");
        assert_eq!(info.code, "ABCP");
        assert_eq!(info.region(), "Europe");
        assert_eq!(info.internal_name, "TEST");
        assert_eq!(&info.icon[..8], &[255, 0, 0, 255, 0, 0, 255, 255]);
        assert_eq!(info.icon[8 + 3], 0, "couleur 0 transparente");
    }

    #[test]
    fn refuses_what_is_not_a_rom() {
        let dir = temp_dir("refuse");
        let path = dir.join("photo.nds");
        std::fs::write(&path, vec![1u8; 0x400]).unwrap();
        assert!(read_rom(&path).is_err());
        std::fs::write(&path, [0u8; 4]).unwrap();
        assert!(read_rom(&path).is_err());
    }

    #[test]
    fn import_copies_once_and_keeps_other_versions() {
        let source_dir = temp_dir("import-source");
        let dir = temp_dir("import-target").join("rom");
        let source = source_dir.join("jeu.nds");
        std::fs::write(&source, fake_rom("Le Jeu\nEditeur")).unwrap();
        assert_eq!(import_rom(&source, &dir).unwrap(), Imported { title: "Le Jeu".into(), already: false });
        assert_eq!(import_rom(&source, &dir).unwrap(), Imported { title: "Le Jeu".into(), already: true });
        // Même nom, autre contenu : gardée à côté
        let mut other = fake_rom("Autre\nEditeur");
        other[0x0F] = b'E';
        std::fs::write(&source, other).unwrap();
        assert!(!import_rom(&source, &dir).unwrap().already);
        let names: Vec<String> = folder_stamp(&dir).into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["jeu.nds", "jeu_2.nds"]);
        assert_eq!(scan_roms(&dir)[0].title, "Autre");
    }

    #[test]
    fn roms_in_subfolders() {
        let dir = temp_dir("folders");
        std::fs::write(dir.join("a.nds"), fake_rom("A\nEditeur")).unwrap();
        assert_eq!(create_folder(&dir, "", "  Nintendo ").unwrap(), "Nintendo");
        assert_eq!(create_folder(&dir, "Nintendo", "Mario").unwrap(), "Nintendo/Mario");
        assert!(create_folder(&dir, "", "Nintendo").is_err(), "existe deja");
        for name in ["", "  ", "..", ".cache", "a/b", "a\\b", "a:b", "fin."] {
            assert!(create_folder(&dir, "", name).is_err(), "{name}");
        }
        std::fs::write(dir.join("Nintendo/Mario/b.nds"), fake_rom("B\nEditeur")).unwrap();
        std::fs::write(dir.join("Nintendo/photo.txt"), "pas une rom").unwrap();

        let stamp = folder_stamp(&dir);
        assert_eq!(folders_in(&stamp), ["Nintendo", "Nintendo/Mario"]);
        let files: Vec<String> = scan_roms(&dir).into_iter().map(|r| r.file).collect();
        assert_eq!(files, ["a.nds", "Nintendo/Mario/b.nds"]);
        assert_eq!(parent_of("Nintendo/Mario/b.nds"), "Nintendo/Mario");
        assert_eq!(parent_of("a.nds"), "");
        assert_eq!(last_name("Nintendo/Mario"), "Mario");

        assert_eq!(move_rom(&dir, "a.nds", "Nintendo").unwrap(), "Nintendo/a.nds");
        assert!(dir.join("Nintendo/a.nds").exists() && !dir.join("a.nds").exists());
        assert_eq!(move_rom(&dir, "Nintendo/a.nds", "Nintendo").unwrap(), "Nintendo/a.nds", "deja rangee");
        // Même nom ailleurs : refusé, rien n'est écrasé
        std::fs::write(dir.join("a.nds"), fake_rom("Autre\nEditeur")).unwrap();
        assert!(move_rom(&dir, "a.nds", "Nintendo").is_err());
        assert_eq!(read_rom(&dir.join("Nintendo/a.nds")).unwrap().title, "A");
        assert_eq!(move_rom(&dir, "Nintendo/Mario/b.nds", "").unwrap(), "b.nds");

        assert!(remove_folder(&dir, "Nintendo").is_err(), "pas vide");
        remove_folder(&dir, "Nintendo/Mario").unwrap();
        assert!(!dir.join("Nintendo/Mario").exists());
    }

    #[test]
    fn import_of_a_selection_reports_each_file() {
        let source_dir = temp_dir("selection-source");
        let dir = temp_dir("selection-target").join("rom");
        let (nds, dsi, photo) = (source_dir.join("jeu.nds"), source_dir.join("jeu.dsi"), source_dir.join("photo.nds"));
        std::fs::write(&nds, fake_rom("Le Jeu\nEditeur")).unwrap();
        std::fs::write(&dsi, fake_rom("Le Jeu DSi\nEditeur")).unwrap();
        std::fs::write(&photo, vec![1u8; 0x400]).unwrap();
        assert_eq!(import_rom(&nds, &dir).unwrap(), Imported { title: "Le Jeu".into(), already: false });
        assert_eq!(import_rom(&dsi, &dir).unwrap(), Imported { title: "Le Jeu DSi".into(), already: false });
        assert!(import_rom(&photo, &dir).is_err());
        let names: Vec<String> = folder_stamp(&dir).into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["jeu.dsi", "jeu.nds"]);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "aucun fichier temporaire ne reste");
    }

    #[test]
    fn versions_and_zones_are_one_family() {
        let rom = |file: &str, code: &str, title: &str| (file.to_string(), code.to_string(), title.to_string(), "Nintendo".to_string());
        let roms = [
            rom("a.nds", "ADGE", "nintendogs - Dachshund & Friends"),
            rom("b.nds", "ADGP", "nintendogs - Teckel & ses amis"),
            rom("c.nds", "AJLE", "nintendogs - Lab & Friends"),
            rom("d.nds", "APDE", "Pokemon Dash"),
            rom("e.nds", "AXYE", "Pokemon Ranger - Something"),
        ];
        let families = families(&roms);
        assert_eq!(families["a.nds"], families["b.nds"]);
        assert_eq!(families["a.nds"], families["c.nds"]);
        assert_ne!(families["a.nds"], families["d.nds"]);
        assert_ne!(families["d.nds"], families["e.nds"]);
        assert_eq!(base_title("nintendogs - Lab & Friends"), "nintendogs");
        assert_eq!(version_title("nintendogs - Lab & Friends"), "Lab & Friends");
        assert_eq!(version_title("Pokemon Dash"), "");
        assert_eq!(version_name("nintendogs", "jp/5347 - Nintendogs - Chihuahua & Friends (Japan) (Rev 1).nds"), "Chihuahua & Friends");
        assert_eq!(version_name("nintendogs - Lab & Friends", "x.nds"), "Lab & Friends");
        assert_eq!(version_name("Pokemon Dash", "Pokemon Dash (USA).nds"), "Pokemon Dash");
    }

    #[test]
    fn sorting_keeps_unknown_values_last() {
        let games = || vec![(None, "a".to_string(), "sans"), (Some(SortCell::Number(2006.0)), "b".to_string(), "2006"), (Some(SortCell::Number(2010.0)), "c".to_string(), "2010"), (Some(SortCell::Number(2006.0)), "a".to_string(), "2006 a")];
        assert_eq!(sort_games(games(), false), ["2006 a", "2006", "2010", "sans"]);
        assert_eq!(sort_games(games(), true), ["2010", "2006 a", "2006", "sans"]);
    }

    #[test]
    fn search_ignores_case_accents_and_word_order() {
        assert_eq!(fold("Pokémon™ Noir"), "pokemon noir");
        let game = fold("LEGO Star Wars II  LucasArts 2006 Action");
        assert!(matches_search(&game, &fold("star LUCASARTS")));
        assert!(matches_search(&game, &fold("2006")));
        assert!(matches_search(&game, ""));
        assert!(!matches_search(&game, &fold("star trek")));
        assert!(matches_search(&fold("ポケモン"), &fold("ポケ")));
    }

    #[test]
    fn tags_stay_one_spelling() {
        let mut prefs = LibraryPrefs::default();
        prefs.add_tag("AAAE", " RPG ").unwrap();
        prefs.add_tag("BBBE", "rpg").unwrap();
        prefs.add_tag("BBBE", "Enfance").unwrap();
        prefs.add_tag("BBBE", "RPG").unwrap();
        assert_eq!(prefs.tags_of("BBBE"), ["Enfance", "RPG"]);
        assert_eq!(prefs.all_tags(), ["Enfance", "RPG"]);
        for bad in ["", "  ", "a\nb", &"x".repeat(MAX_TAG + 1)] {
            assert!(prefs.add_tag("AAAE", bad).is_err(), "{bad}");
        }
        prefs.remove_tag("BBBE", "RPG");
        prefs.remove_tag("AAAE", "RPG");
        assert!(prefs.tags_of("AAAE").is_empty());
        assert_eq!(prefs.all_tags(), ["Enfance"]);
    }

    #[test]
    fn prefs_round_trip_and_favorites() {
        let mut prefs = LibraryPrefs { favorites: vec![], view: LibraryView::List, covers: true, sort: SortKey::Year, sort_reverse: true, ..Default::default() };
        prefs.add_tag("AL7E", "Lego").unwrap();
        prefs.toggle_favorite("a.nds");
        prefs.toggle_favorite("b.nds");
        prefs.toggle_favorite("a.nds");
        assert_eq!(prefs.favorites, ["b.nds"]);
        let text = toml::to_string_pretty(&prefs).unwrap();
        assert_eq!(toml::from_str::<LibraryPrefs>(&text).unwrap(), prefs);
        assert_eq!(toml::from_str::<LibraryPrefs>("").unwrap(), LibraryPrefs::default());
        // Un launcher.toml d'avant les jaquettes les active ; un « non » choisi reste un non
        assert!(toml::from_str::<LibraryPrefs>("view = \"grid\"").unwrap().covers);
        assert!(!toml::from_str::<LibraryPrefs>("covers = false").unwrap().covers);
    }
}
