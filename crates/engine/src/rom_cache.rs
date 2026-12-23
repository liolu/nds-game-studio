//! Ce qu'on a déjà lu des roms, gardé dans `roms.cache` du dossier des données : en-tête et bannière bruts, avec la taille
//! et la date du fichier. Une collection de milliers de roms sur un disque dur prend des minutes à relire ; ici seules les
//! roms nouvelles ou changées le sont, dans des fils à part, et le launcher s'ouvre tout de suite.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::library::{self, RomFile, RomInfo};

const MAGIC: &[u8] = b"NDSROMS1";
/// Peu de fils : au-delà, un disque dur passe son temps à se déplacer.
const THREADS: usize = 8;

#[derive(Clone)]
struct Known {
    size: u64,
    modified: u64,
    /// `None` : ce fichier n'est pas une rom lisible, inutile d'y revenir.
    head: Option<Arc<[u8]>>,
}

#[derive(Default)]
pub struct RomCache {
    dir: PathBuf,
    known: HashMap<String, Known>,
}

pub struct Read {
    file: RomFile,
    head: Option<Arc<[u8]>>,
}

/// Où en est une lecture : regardé par le launcher à chaque image.
#[derive(Default)]
pub struct Reading {
    pub total: usize,
    pub done: usize,
    pub arrived: Vec<Read>,
}

fn cache_path() -> PathBuf {
    crate::save::data_dir().join("roms.cache")
}

fn read(dir: &Path, file: RomFile) -> Read {
    let head = library::read_head(&dir.join(&file.name)).ok().map(Arc::from);
    Read { file, head }
}

impl RomCache {
    /// Prend le cache de ce dossier de roms (lu une fois ; un autre dossier repart de zéro).
    pub fn open(&mut self, dir: &Path) {
        if self.dir != dir {
            self.dir = dir.to_path_buf();
            self.known = std::fs::read(cache_path()).ok().and_then(|bytes| decode(&bytes, dir)).unwrap_or_default();
        }
    }

    /// Les fichiers jamais lus, ou changés depuis.
    pub fn missing(&self, files: &[RomFile]) -> Vec<RomFile> {
        files.iter().filter(|f| !self.known.get(&f.name).is_some_and(|k| k.size == f.size && k.modified == f.modified)).cloned().collect()
    }

    pub fn read_now(&mut self, files: Vec<RomFile>) {
        let dir = self.dir.clone();
        self.insert(files.into_iter().map(|f| read(&dir, f)).collect());
    }

    pub fn insert(&mut self, reads: Vec<Read>) {
        for Read { file, head } in reads {
            self.known.insert(file.name, Known { size: file.size, modified: file.modified, head });
        }
    }

    /// Les roms de ces fichiers déjà lues, triées par titre.
    pub fn roms(&self, files: &[RomFile]) -> Vec<RomInfo> {
        let mut roms: Vec<RomInfo> = files
            .iter()
            .filter_map(|f| {
                let known = self.known.get(&f.name).filter(|k| k.size == f.size && k.modified == f.modified)?;
                Some(library::rom_from_head(&f.name, &self.dir.join(&f.name), known.head.as_ref()?, f.size))
            })
            .collect();
        roms.sort_by_cached_key(|r| r.title.to_lowercase());
        roms
    }

    /// Écrit le cache dans un fil à part, sans les fichiers qui ne sont plus là.
    pub fn store(&mut self, files: &[RomFile]) {
        static WRITING: Mutex<()> = Mutex::new(());
        let names: std::collections::HashSet<&str> = files.iter().map(|f| f.name.as_str()).collect();
        self.known.retain(|name, _| names.contains(name.as_str()));
        let (dir, known) = (self.dir.clone(), self.known.clone());
        std::thread::spawn(move || {
            let _one = WRITING.lock();
            if let Err(e) = crate::save::write_atomic_bytes(&cache_path(), &encode(&dir, &known)) {
                bevy::log::warn!("roms.cache : {e}");
            }
        });
    }
}

/// Lit ces fichiers dans des fils à part.
pub fn start(dir: &Path, files: Vec<RomFile>) -> Arc<Mutex<Reading>> {
    let progress = Arc::new(Mutex::new(Reading { total: files.len(), ..Default::default() }));
    let queue = Arc::new(Mutex::new(VecDeque::from(files)));
    for _ in 0..THREADS {
        let (queue, progress, dir) = (queue.clone(), progress.clone(), dir.to_path_buf());
        std::thread::spawn(move || {
            loop {
                let Some(file) = queue.lock().unwrap().pop_front() else { break };
                let read = read(&dir, file);
                let mut p = progress.lock().unwrap();
                p.done += 1;
                p.arrived.push(read);
            }
        });
    }
    progress
}

fn encode(dir: &Path, known: &HashMap<String, Known>) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    let put = |out: &mut Vec<u8>, bytes: &[u8]| {
        out.extend((bytes.len() as u32).to_le_bytes());
        out.extend(bytes);
    };
    put(&mut out, dir.to_string_lossy().as_bytes());
    for (name, k) in known {
        put(&mut out, name.as_bytes());
        out.extend(k.size.to_le_bytes());
        out.extend(k.modified.to_le_bytes());
        put(&mut out, k.head.as_deref().unwrap_or_default());
    }
    out
}

/// `None` si le fichier est abîmé, d'une autre version ou d'un autre dossier : tout se relit.
fn decode(bytes: &[u8], dir: &Path) -> Option<HashMap<String, Known>> {
    fn take<'a>(rest: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
        let (head, tail) = rest.split_at_checked(n)?;
        *rest = tail;
        Some(head)
    }
    fn block<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
        let n = u32::from_le_bytes(take(rest, 4)?.try_into().ok()?);
        take(rest, n as usize)
    }
    let mut rest = bytes.strip_prefix(MAGIC)?;
    if block(&mut rest)? != dir.to_string_lossy().as_bytes() {
        return None;
    }
    let mut known = HashMap::new();
    while !rest.is_empty() {
        let name = std::str::from_utf8(block(&mut rest)?).ok()?.to_string();
        let size = u64::from_le_bytes(take(&mut rest, 8)?.try_into().ok()?);
        let modified = u64::from_le_bytes(take(&mut rest, 8)?.try_into().ok()?);
        let head = match block(&mut rest)? {
            [] => None,
            head if library::is_head(head) => Some(Arc::from(head)),
            _ => return None,
        };
        known.insert(name, Known { size, modified, head });
    }
    Some(known)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_new_or_changed_roms_are_read_again() {
        let dir = std::env::temp_dir().join(format!("ndsgs_rom_cache_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.nds"), library::fake_rom("Un\nEditeur")).unwrap();
        std::fs::write(dir.join("faux.nds"), b"pas une rom").unwrap();
        let files = library::rom_files(&library::folder_files(&dir));
        let mut cache = RomCache { dir: dir.clone(), ..Default::default() };
        assert_eq!(cache.missing(&files).len(), 2);
        cache.read_now(cache.missing(&files));
        assert!(cache.missing(&files).is_empty(), "un fichier illisible n'est pas relu non plus");

        let again = RomCache { dir: dir.clone(), known: decode(&encode(&dir, &cache.known), &dir).unwrap() };
        assert!(again.missing(&files).is_empty());
        let roms = again.roms(&files);
        let direct = library::read_rom(&dir.join("a.nds")).unwrap();
        assert_eq!(roms.len(), 1);
        assert_eq!((&roms[0].title, &roms[0].code, &roms[0].icon, roms[0].size), (&direct.title, &direct.code, &direct.icon, direct.size));

        let mut changed = files.clone();
        changed[0].modified += 1;
        assert_eq!(again.missing(&changed).len(), 1);

        let bytes = encode(&dir, &cache.known);
        assert!(decode(&bytes[..bytes.len() - 1], &dir).is_none(), "fichier coupe");
        assert!(decode(&bytes, Path::new("ailleurs")).is_none(), "autre dossier");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
