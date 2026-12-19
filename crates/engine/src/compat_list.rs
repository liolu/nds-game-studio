//! La liste de tous les jeux DS, page « Jeux compatibles » du launcher : chaque jeu, ses versions (zones, révisions, démos), celles que le
//! launcher fait tourner en natif et les mods qui vont avec.
//!
//! Les jeux viennent de `ds_catalog.tsv` (`tools/ds_catalog.py`, liste No-Intro avec le code de chaque version). Ce qui tourne vient de
//! l'index des jeux natifs (`native_game`), téléchargé au démarrage : un jeu qui devient compatible y apparaît sans nouveau launcher. Les mods
//! viennent du dépôt de base ([`crate::mod_packs::BASE_REPOSITORY`]), lus seulement quand la page s'ouvre, et des mods installés.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::i18n::{lang, tr, Lang};

const CATALOG: &str = include_str!("ds_catalog.tsv");
/// Les fichiers du dépôt de base, lus sans git ni archive.
const BASE_RAW: &str = "https://raw.githubusercontent.com/liolu/nds-game-studio-mods/HEAD";
const CACHE: &str = "liste-depot-de-base.json";
const TIMEOUT_SECS: u64 = 20;
const MAX_FILE: u64 = 1 << 20;

pub struct Version {
    /// Numéro de sortie No-Intro (`0553`).
    pub number: String,
    pub regions: Vec<String>,
    pub langs: String,
    pub revision: String,
    pub flags: Vec<String>,
    /// `jeu`, `demo` ou `unl`.
    pub kind: String,
    /// Code du jeu (`AL7E`), vide s'il n'est pas connu.
    pub code: String,
}

pub struct Game {
    pub title: String,
    pub versions: Vec<Version>,
    /// Titre, codes et zones en minuscules, pour la recherche.
    pub search: String,
}

/// Les jeux, dans l'ordre du catalogue (A à Z), puis ceux de l'index des jeux natifs qu'il ne connaît pas.
pub fn catalog() -> &'static [Game] {
    static GAMES: OnceLock<Vec<Game>> = OnceLock::new();
    GAMES.get_or_init(|| {
        let mut games: Vec<Game> = Vec::new();
        let mut known = std::collections::HashSet::new();
        for line in CATALOG.lines() {
            let cells: Vec<&str> = line.split('\t').collect();
            if cells.len() < 8 {
                continue;
            }
            let list = |text: &str| text.split(',').filter(|s| !s.is_empty()).map(str::to_string).collect::<Vec<_>>();
            let version = Version { number: cells[1].into(), regions: list(cells[2]), langs: cells[3].into(), revision: cells[4].into(), flags: list(cells[5]), kind: cells[6].into(), code: cells[7].into() };
            known.insert(version.code.clone());
            match games.last_mut() {
                Some(game) if game.title == cells[0] => game.versions.push(version),
                _ => games.push(Game { title: cells[0].into(), versions: vec![version], search: String::new() }),
            }
        }
        for code in crate::native_game::indexed_codes() {
            if !known.contains(&code) {
                let version = Version { number: String::new(), regions: Vec::new(), langs: String::new(), revision: String::new(), flags: Vec::new(), kind: "jeu".into(), code: code.clone() };
                games.push(Game { title: code, versions: vec![version], search: String::new() });
            }
        }
        for game in &mut games {
            let mut search = game.title.to_lowercase();
            for v in &game.versions {
                search.push(' ');
                search.push_str(&v.code.to_lowercase());
                search.push(' ');
                search.push_str(&v.number);
                for region in &v.regions {
                    search.push(' ');
                    search.push_str(&region.to_lowercase());
                    search.push(' ');
                    search.push_str(&region_name(region).to_lowercase());
                }
            }
            game.search = search;
        }
        games
    })
}

/// Nom d'une zone No-Intro dans la langue du launcher.
pub fn region_name(region: &str) -> &str {
    match region {
        "Japan" => tr("Japan", "Japon"),
        "Korea" => tr("Korea", "Coree"),
        "China" => tr("China", "Chine"),
        "Australia" => tr("Australia", "Australie"),
        "World" => tr("World", "Monde"),
        "Germany" => tr("Germany", "Allemagne"),
        "Italy" => tr("Italy", "Italie"),
        "Spain" => tr("Spain", "Espagne"),
        "Netherlands" => tr("Netherlands", "Pays-Bas"),
        "Norway" => tr("Norway", "Norvege"),
        "Denmark" => tr("Denmark", "Danemark"),
        "Finland" => tr("Finland", "Finlande"),
        "Russia" => tr("Russia", "Russie"),
        "Sweden" => tr("Sweden", "Suede"),
        other => other,
    }
}

/// Ce que le launcher fait d'une version.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Support {
    /// Essayée jusqu'en jeu.
    Playable,
    /// Se lance, pas encore jusqu'en jeu (option « jeux expérimentaux »).
    Experimental,
    None,
}

/// Le runtime qui fait tourner ce jeu : (dépôt, version) quand il a le sien, `None` pour la boîte à outils commune.
pub fn runtime(code: &str) -> Option<(String, u32)> {
    crate::native_game::runtime_source(code)
}

pub fn support(code: &str) -> Support {
    if code.is_empty() || crate::native_game::game_state(code).is_none() {
        Support::None
    } else if crate::native_game::is_experimental(code) {
        Support::Experimental
    } else {
        Support::Playable
    }
}

// ------------------------------------------------------------------ mods du dépôt de base

/// `"games"` d'un manifeste : une liste de codes, ou un objet code → SHA-1 des roms.
#[derive(Serialize, Deserialize, Clone)]
#[serde(untagged)]
enum Games {
    List(Vec<String>),
    Roms(BTreeMap<String, Vec<String>>),
}

impl Default for Games {
    fn default() -> Self {
        Games::List(Vec::new())
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct BaseManifest {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    name_fr: String,
    #[serde(default)]
    games: Games,
}

impl BaseManifest {
    fn shown_name(&self) -> String {
        match (lang(), self.name_fr.is_empty(), self.name.is_empty()) {
            (Lang::Fr, false, _) => self.name_fr.clone(),
            (_, _, false) => self.name.clone(),
            _ => self.id.clone(),
        }
    }

    fn codes(&self) -> Vec<String> {
        match &self.games {
            Games::List(list) => list.clone(),
            Games::Roms(map) => map.keys().cloned().collect(),
        }
    }
}

static BASE: Mutex<Option<Vec<BaseManifest>>> = Mutex::new(None);
static BASE_REVISION: AtomicU64 = AtomicU64::new(0);
static BASE_ASKED: AtomicBool = AtomicBool::new(false);
static BASE_FAILED: AtomicBool = AtomicBool::new(false);

/// Change quand la liste des mods de base arrive : la page se refait.
pub fn base_revision() -> u64 {
    BASE_REVISION.load(Ordering::Relaxed)
}

/// La liste n'a pas pu être lue (pas de réseau) et rien n'est gardé.
pub fn base_failed() -> bool {
    BASE_FAILED.load(Ordering::Relaxed) && BASE.lock().unwrap().is_none()
}

fn cache_path() -> std::path::PathBuf {
    crate::save::data_dir().join("mods").join(CACHE)
}

/// Une fois par lancement, quand la page s'ouvre : la liste gardée tout de suite, puis celle du dépôt. Rien si l'option des mods de base
/// est coupée (Options > Launcher).
pub fn fetch_base_mods() {
    if !crate::mod_packs::base_enabled() || BASE_ASKED.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        let saved = std::fs::read(cache_path()).ok().and_then(|bytes| serde_json::from_slice::<Vec<BaseManifest>>(&bytes).ok());
        if saved.is_some() {
            *BASE.lock().unwrap() = saved;
            BASE_REVISION.fetch_add(1, Ordering::Relaxed);
        }
        match download_base() {
            Ok(list) => {
                if let Ok(text) = serde_json::to_string_pretty(&list) {
                    let _ = std::fs::create_dir_all(cache_path().parent().unwrap_or(std::path::Path::new(".")));
                    let _ = crate::save::write_atomic(&cache_path(), &text);
                }
                bevy::log::info!("liste des jeux : {} mods dans le depot de base", list.len());
                *BASE.lock().unwrap() = Some(list);
            }
            Err(e) => {
                bevy::log::warn!("liste des jeux : depot de base non lu : {e}");
                BASE_FAILED.store(true, Ordering::Relaxed);
            }
        }
        BASE_REVISION.fetch_add(1, Ordering::Relaxed);
    });
}

fn download_base() -> Result<Vec<BaseManifest>, String> {
    let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build();
    let config = ureq::Agent::config_builder().tls_config(tls).timeout_global(Some(Duration::from_secs(TIMEOUT_SECS))).build();
    let agent = ureq::Agent::new_with_config(config);
    let get = |path: &str| -> Result<Vec<u8>, String> {
        let mut response = agent.get(format!("{BASE_RAW}/{path}")).call().map_err(|e| e.to_string())?;
        response.body_mut().with_config().limit(MAX_FILE).read_to_vec().map_err(|e| e.to_string())
    };
    #[derive(Deserialize)]
    struct List {
        #[serde(default)]
        mods: Vec<String>,
    }
    let list: List = serde_json::from_slice(&get("nds-mods.json")?).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for dir in list.mods {
        if dir.contains("..") || dir.starts_with('/') {
            continue;
        }
        match get(&format!("{dir}/nds-mod.json")).and_then(|bytes| serde_json::from_slice::<BaseManifest>(&bytes).map_err(|e| e.to_string())) {
            Ok(mut manifest) => {
                if manifest.id.is_empty() {
                    manifest.id = dir;
                }
                out.push(manifest);
            }
            Err(e) => bevy::log::warn!("liste des jeux : {dir}/nds-mod.json : {e}"),
        }
    }
    Ok(out)
}

/// Les mods connus : code du jeu (majuscules) → noms, et les mods qui vont avec tout jeu. Les mods installés d'un jeu de la bibliothèque
/// s'ajoutent à ceux du dépôt de base.
pub struct ModMap {
    pub by_code: HashMap<String, Vec<String>>,
    pub any_game: Vec<String>,
}

impl ModMap {
    pub fn of(&self, code: &str) -> &[String] {
        self.by_code.get(&code.to_uppercase()).map_or(&[], |v| v.as_slice())
    }
}

pub fn mod_map<'a>(owned_codes: impl Iterator<Item = &'a str>) -> ModMap {
    let mut by_code: HashMap<String, Vec<String>> = HashMap::new();
    let mut any_game = Vec::new();
    let mut add = |code: &str, name: String| {
        let names = by_code.entry(code.to_uppercase()).or_default();
        if !names.contains(&name) {
            names.push(name);
        }
    };
    if let Some(list) = BASE.lock().unwrap().as_ref() {
        for manifest in list {
            let codes = manifest.codes();
            if codes.is_empty() {
                any_game.push(manifest.shown_name());
            }
            for code in codes {
                add(&code, manifest.shown_name());
            }
        }
    }
    for code in owned_codes {
        for pack in crate::mod_packs::list(code) {
            add(code, pack.name);
        }
    }
    ModMap { by_code, any_game }
}
