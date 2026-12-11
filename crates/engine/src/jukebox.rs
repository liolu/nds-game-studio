//! Le jukebox du launcher : les musiques des jeux de la bibliothèque, jouées en fond pendant qu'on est dans le launcher.
//!
//! Les morceaux sont lus dans les roms par `asset_scan` (le même décodage que la fenêtre Assets) : séquences `SSEQ` jouées avec les
//! instruments de leur archive de son, et flux (`STRM`, sadl...). Les bruitages sont laissés de côté : séquences trop courtes ou dont le nom
//! dit que c'en est un (`SE_`), sons courts. Les jeux du moteur Amaze (Lego, Les Sims 2, Spyro) n'ont que des bruitages dans
//! `SoundData.rom` : leur musique est dans un format que le studio ne lit pas encore. La liste d'un jeu se garde dans
//! `jukebox/<code>.json` (refaite quand la rom change) ; un morceau se décode au moment de le jouer, dans un fil à part.
//!
//! Choix du joueur, dans `jukebox.json` : les jeux du mix, les favoris, les playlists perso, ce qui joue (mix, favoris, un album =
//! un jeu, une playlist), l'ordre aléatoire, le volume et l'égaliseur de volume. La musique s'arrête quand un jeu démarre.
//!
//! Égaliseur de volume : chaque morceau est mesuré au décodage (puissance moyenne hors silences) et ramené au même niveau
//! (`TARGET_RMS`), un limiteur doux empêchant les pointes de saturer. Les jeux mixent leurs musiques très différemment ; sans
//! lui, un morceau peut être deux fois plus fort que le précédent.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use bevy::audio::{AudioSink, AudioSinkPlayback, Volume};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::asset_scan::{self, Decoded, Entry};
use crate::studio::StudioState;
use nds_nitro::Kind;

const PREFS: &str = "jukebox.json";
const LISTS: &str = "jukebox";
/// Version des listes gardées : à augmenter quand le choix des morceaux change.
const LIST_VERSION: u32 = 2;
/// Une séquence plus courte est un bruitage ou un jingle de quelques notes.
const MIN_SEQUENCE: usize = 1500;
/// Un son plus court est un bruitage ou une voix.
const MIN_STREAM: usize = 100_000;
/// Les débuts de nom qui disent qu'une séquence est un bruitage ou une voix.
const EFFECT_PREFIXES: [&str; 5] = ["SE_", "SEQ_SE", "SFX", "VOICE", "VO_"];
/// Niveau visé par l'égaliseur de volume : puissance moyenne d'environ -18 dB.
const TARGET_RMS: f32 = 0.125;
/// Un passage plus faible (environ -50 dB) est un silence : il ne compte pas dans la mesure.
const SILENCE_RMS: f32 = 0.003;
/// Gain de l'égaliseur, au plus et au moins (un morceau presque muet n'est pas poussé à l'infini).
const MAX_GAIN: f32 = 6.0;
const MIN_GAIN: f32 = 0.125;
/// Au-dessus, le limiteur arrondit les pointes au lieu de les couper.
const LIMIT_KNEE: f32 = 0.85;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Track {
    /// Chemin du fichier dans la rom (`sound_data.sdat#12`) : l'identifiant du morceau.
    pub id: String,
    pub name: String,
}

/// Un jeu de la bibliothèque : (code, titre, rom).
#[derive(Clone, PartialEq)]
pub struct LibraryGame {
    pub code: String,
    pub title: String,
    pub rom: PathBuf,
}

/// Ce que joue le jukebox, ou ce que montre sa page.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
pub enum Source {
    /// Les morceaux de tous les jeux du mix.
    #[default]
    Mix,
    Favorites,
    /// Un album : les morceaux d'un jeu (son code).
    Game(String),
    /// Une playlist perso (son numéro, qui ne change pas).
    Playlist(u64),
}

/// Une playlist faite par le joueur.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Playlist {
    pub id: u64,
    pub name: String,
    /// `CODE|id`, dans l'ordre d'ajout.
    pub tracks: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Prefs {
    /// `CODE|id`.
    pub favorites: Vec<String>,
    /// Jeux dont on ne veut pas les musiques dans le mix (tous les autres y sont).
    pub games_off: Vec<String>,
    pub shuffle: bool,
    /// Ancien choix « favoris seulement » : lu une fois, devient `source = Favorites`.
    #[serde(skip_serializing)]
    pub favorites_only: bool,
    /// 0 à 1.
    pub volume: f32,
    /// Coupé (le volume est gardé).
    pub muted: bool,
    /// Égaliseur de volume : tous les morceaux au même niveau.
    pub normalize: bool,
    pub playlists: Vec<Playlist>,
    /// Ce qui joue.
    pub source: Source,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { favorites: Vec::new(), games_off: Vec::new(), shuffle: true, favorites_only: false, volume: 0.6, muted: false, normalize: true, playlists: Vec::new(), source: Source::Mix }
    }
}

impl Prefs {
    /// Le volume vraiment joué.
    pub fn output_volume(&self) -> f32 {
        if self.muted { 0.0 } else { self.volume }
    }
}

fn prefs_path() -> PathBuf {
    crate::save::data_dir().join(PREFS)
}

fn favorite_key(code: &str, id: &str) -> String {
    format!("{code}|{id}")
}

/// `CODE|id` -> (code, id).
fn parse_key(key: &str) -> Option<TrackRef> {
    key.split_once('|').map(|(code, id)| (code.to_string(), id.to_string()))
}

/// La liste gardée d'un jeu, valable tant que la rom ne change pas.
#[derive(Serialize, Deserialize)]
struct SavedList {
    version: u32,
    size: u64,
    modified: u64,
    tracks: Vec<Track>,
}

fn list_path(code: &str) -> PathBuf {
    crate::save::data_dir().join(LISTS).join(format!("{code}.json"))
}

fn rom_stamp(rom: &Path) -> (u64, u64) {
    let meta = std::fs::metadata(rom).ok();
    let size = meta.as_ref().map_or(0, |m| m.len());
    let modified = meta.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    (size, modified)
}

fn saved_list(code: &str, rom: &Path) -> Option<Vec<Track>> {
    let saved: SavedList = serde_json::from_slice(&std::fs::read(list_path(code)).ok()?).ok()?;
    let (size, modified) = rom_stamp(rom);
    (saved.version == LIST_VERSION && saved.size == size && saved.modified == modified).then_some(saved.tracks)
}

fn save_list(code: &str, rom: &Path, tracks: &[Track]) {
    let (size, modified) = rom_stamp(rom);
    let saved = SavedList { version: LIST_VERSION, size, modified, tracks: tracks.to_vec() };
    if let Ok(text) = serde_json::to_string_pretty(&saved) {
        let _ = std::fs::create_dir_all(list_path(code).parent().unwrap_or(Path::new(".")));
        let _ = crate::save::write_atomic(&list_path(code), &text);
    }
}

/// Les fichiers lus d'une rom, gardés pour décoder ses morceaux sans la relire.
fn entries_of(rom: &Path) -> Arc<Vec<Entry>> {
    static READ: Mutex<Option<(PathBuf, Arc<Vec<Entry>>)>> = Mutex::new(None);
    if let Some((path, entries)) = READ.lock().unwrap().as_ref() {
        if path == rom {
            return entries.clone();
        }
    }
    let entries = Arc::new(asset_scan::scan(rom));
    *READ.lock().unwrap() = Some((rom.to_path_buf(), entries.clone()));
    entries
}

fn display_name(entry: &Entry, number: usize) -> String {
    let name = entry.member_name.clone().unwrap_or_else(|| entry.path.rsplit('/').next().unwrap_or(&entry.path).to_string());
    let stem = name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem);
    if stem.is_empty() || stem.chars().all(|c| c.is_ascii_digit()) {
        crate::i18n::t!("Track {number}", "Morceau {number}")
    } else {
        stem.to_string()
    }
}

/// Les musiques d'une rom, dans l'ordre de ses fichiers.
pub fn music_of(entries: &[Entry]) -> Vec<Track> {
    let is_effect = |e: &Entry| e.member_name.as_deref().is_some_and(|n| EFFECT_PREFIXES.iter().any(|p| n.to_uppercase().starts_with(p)));
    let mut tracks = Vec::new();
    for entry in entries {
        let keep = match entry.kind {
            Kind::Sequence => entry.size >= MIN_SEQUENCE && !is_effect(entry),
            Kind::Audio => entry.size >= MIN_STREAM && entry.format() != "swav",
            _ => false,
        };
        if keep {
            tracks.push(Track { id: entry.path.clone(), name: display_name(entry, tracks.len() + 1) });
        }
    }
    tracks
}

/// Le morceau en WAV.
pub fn decode_track(rom: &Path, id: &str) -> Result<Vec<u8>, String> {
    let entries = entries_of(rom);
    let index = entries.iter().position(|e| e.path == id).ok_or_else(|| crate::i18n::tr("track not found in the rom", "morceau introuvable dans la rom").to_string())?;
    let mut choices = asset_scan::choices_for(&entries, index);
    match asset_scan::decode(&entries, index, &mut choices)? {
        Decoded::Audio { wav, .. } => Ok(wav),
        _ => Err(crate::i18n::tr("this file is not played", "ce fichier n'est pas joue").to_string()),
    }
}

// ------------------------------------------------------------------ égaliseur de volume

/// Les échantillons d'un WAV 16 bits : (début, longueur en octets, voies, fréquence). `None` pour un autre format.
fn pcm16(wav: &[u8]) -> Option<(usize, usize, u16, u32)> {
    if wav.len() < 12 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return None;
    }
    let (mut at, mut format) = (12, None);
    while at + 8 <= wav.len() {
        let size = u32::from_le_bytes(wav[at + 4..at + 8].try_into().ok()?) as usize;
        let body = at + 8;
        match &wav[at..at + 4] {
            b"fmt " if size >= 16 && body + 16 <= wav.len() => {
                let tag = u16::from_le_bytes([wav[body], wav[body + 1]]);
                let channels = u16::from_le_bytes([wav[body + 2], wav[body + 3]]);
                let rate = u32::from_le_bytes(wav[body + 4..body + 8].try_into().ok()?);
                let bits = u16::from_le_bytes([wav[body + 14], wav[body + 15]]);
                format = (tag == 1 && bits == 16 && channels > 0).then_some((channels, rate));
            }
            b"data" => {
                let (channels, rate) = format?;
                let len = size.min(wav.len() - body) & !1;
                return Some((body, len, channels, rate));
            }
            _ => {}
        }
        at = body + size + (size & 1);
    }
    None
}

/// La durée du morceau.
pub fn wav_duration(wav: &[u8]) -> Option<Duration> {
    let (_, len, channels, rate) = pcm16(wav)?;
    (rate > 0).then(|| Duration::from_secs_f64(len as f64 / 2.0 / channels as f64 / rate as f64))
}

/// Le gain qui amène le morceau au niveau visé : puissance moyenne des passages de 50 ms qui ne sont pas des silences.
pub fn loudness_gain(wav: &[u8]) -> Option<f32> {
    let (start, len, channels, rate) = pcm16(wav)?;
    let block = ((rate as usize / 20) * channels as usize).max(1);
    let samples = wav[start..start + len].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0);
    let (mut power, mut blocks, mut sum, mut count) = (0.0f64, 0usize, 0.0f64, 0usize);
    let mut close = |sum: f64, count: usize| {
        if count > 0 {
            let mean = sum / count as f64;
            if mean.sqrt() as f32 >= SILENCE_RMS {
                power += mean;
                blocks += 1;
            }
        }
    };
    for sample in samples {
        sum += (sample * sample) as f64;
        count += 1;
        if count == block {
            close(sum, count);
            sum = 0.0;
            count = 0;
        }
    }
    close(sum, count);
    if blocks == 0 {
        return None;
    }
    let rms = (power / blocks as f64).sqrt() as f32;
    Some((TARGET_RMS / rms).clamp(MIN_GAIN, MAX_GAIN))
}

/// Le morceau avec ce gain ; les pointes au-dessus de `LIMIT_KNEE` sont arrondies et ne saturent jamais.
pub fn apply_gain(wav: &[u8], gain: f32) -> Vec<u8> {
    let mut out = wav.to_vec();
    let Some((start, len, _, _)) = pcm16(wav) else { return out };
    for pair in out[start..start + len].chunks_exact_mut(2) {
        let x = i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32768.0 * gain;
        let magnitude = x.abs();
        let y = if magnitude > LIMIT_KNEE { x.signum() * (LIMIT_KNEE + (1.0 - LIMIT_KNEE) * ((magnitude - LIMIT_KNEE) / (1.0 - LIMIT_KNEE)).tanh()) } else { x };
        pair.copy_from_slice(&((y * 32767.0).round().clamp(-32768.0, 32767.0) as i16).to_le_bytes());
    }
    out
}

/// En décibels, pour l'afficher.
pub fn gain_db(gain: f32) -> f32 {
    20.0 * gain.max(1e-6).log10()
}

/// Un morceau décodé : le son tel que lu dans la rom, et le gain de l'égaliseur.
#[derive(Clone)]
struct Decoded16 {
    wav: Arc<Vec<u8>>,
    gain: Option<f32>,
}

impl Decoded16 {
    fn new(wav: Vec<u8>) -> Self {
        let gain = loudness_gain(&wav);
        Decoded16 { wav: Arc::new(wav), gain }
    }

    /// Ce qui est joué : égalisé ou non.
    fn output(&self, normalize: bool) -> Vec<u8> {
        match self.gain {
            Some(gain) if normalize && (gain - 1.0).abs() > 0.01 => apply_gain(&self.wav, gain),
            _ => self.wav.to_vec(),
        }
    }
}

// ------------------------------------------------------------------ état

/// Le morceau joué ou demandé : (code du jeu, id).
pub type TrackRef = (String, String);

#[derive(Resource, Default)]
pub struct Jukebox {
    pub prefs: Prefs,
    /// Jeux de la bibliothèque, dans l'ordre du launcher.
    pub library: Vec<LibraryGame>,
    /// Les morceaux connus de chaque jeu.
    pub tracks: BTreeMap<String, Vec<Track>>,
    /// Le jeu dont la liste se lit, et ceux qui attendent.
    scanning: Option<(String, Arc<Mutex<Option<Vec<Track>>>>)>,
    /// La lecture est voulue (Lecture) ; `paused` : en pause.
    pub on: bool,
    pub paused: bool,
    pub current: Option<TrackRef>,
    /// Le morceau en train de se décoder.
    pub loading: Option<TrackRef>,
    decoding: Option<(TrackRef, Arc<Mutex<Option<Result<(Decoded16, Vec<u8>), String>>>>)>,
    sound: Option<Entity>,
    /// Le morceau joué, pour le rejouer autrement (égaliseur changé) sans le redécoder.
    playing: Option<Decoded16>,
    /// L'égaliseur a changé : le morceau repart, égalisé ou non, là où il en était.
    respawn: bool,
    /// Position à retrouver dans le nouveau son.
    seek_to: Option<Duration>,
    /// Durée du morceau joué.
    pub duration: Option<Duration>,
    /// Ordre de lecture, et la place du morceau joué dedans.
    queue: Vec<TrackRef>,
    position: usize,
    /// Morceaux qui n'ont pas pu se décoder : sautés.
    broken: HashSet<TrackRef>,
    pub last_error: Option<String>,
    /// Change à chaque nouveauté (morceau, liste) : le launcher se refait.
    pub revision: u64,
    loaded: bool,
    seed: u64,
    /// Le jukebox a servi depuis le démarrage (page ouverte) : avant, aucune rom n'est lue.
    pub wanted: bool,
    /// Un album ouvert dans la page, à lire avant les autres (même hors du mix).
    priority: Option<String>,
}

impl Jukebox {
    fn load(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        self.prefs = std::fs::read(prefs_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        if std::mem::take(&mut self.prefs.favorites_only) {
            self.prefs.source = Source::Favorites;
        }
        self.seed = std::time::SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1;
    }

    pub fn store(&self) {
        if let Ok(text) = serde_json::to_string_pretty(&self.prefs) {
            let _ = crate::save::write_atomic(&prefs_path(), &text);
        }
    }

    /// La bibliothèque du launcher : les listes gardées se lisent tout de suite, les autres plus tard (`scan_missing`).
    pub fn set_library(&mut self, library: Vec<LibraryGame>) {
        self.load();
        if library == self.library {
            return;
        }
        for game in &library {
            if !self.tracks.contains_key(&game.code) {
                if let Some(tracks) = saved_list(&game.code, &game.rom) {
                    self.tracks.insert(game.code.clone(), tracks);
                }
            }
        }
        self.library = library;
        self.revision += 1;
    }

    /// L'album de ce jeu est ouvert : sa liste se lit en premier, même s'il n'est pas dans le mix.
    pub fn ask(&mut self, code: &str) {
        if !self.tracks.contains_key(code) {
            self.priority = Some(code.to_string());
        }
    }

    /// Le son qui joue.
    pub fn sound_entity(&self) -> Option<Entity> {
        self.sound
    }

    pub fn game_on(&self, code: &str) -> bool {
        !self.prefs.games_off.iter().any(|c| c == code)
    }

    pub fn set_game_on(&mut self, code: &str, on: bool) {
        self.prefs.games_off.retain(|c| c != code);
        if !on {
            self.prefs.games_off.push(code.to_string());
        }
        self.store();
        self.requeue();
    }

    pub fn set_all_games(&mut self, on: bool) {
        self.prefs.games_off = if on { Vec::new() } else { self.library.iter().map(|g| g.code.clone()).collect() };
        self.store();
        self.requeue();
    }

    pub fn is_favorite(&self, code: &str, id: &str) -> bool {
        self.prefs.favorites.contains(&favorite_key(code, id))
    }

    pub fn toggle_favorite(&mut self, code: &str, id: &str) {
        let key = favorite_key(code, id);
        if let Some(at) = self.prefs.favorites.iter().position(|f| *f == key) {
            self.prefs.favorites.remove(at);
        } else {
            self.prefs.favorites.push(key);
        }
        self.store();
        if self.prefs.favorites_only {
            self.requeue();
        }
        self.revision += 1;
    }

    pub fn set_shuffle(&mut self, on: bool) {
        self.prefs.shuffle = on;
        self.store();
        self.requeue();
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.prefs.volume = volume.clamp(0.0, 1.0);
        self.prefs.muted = false;
        self.store();
        self.revision += 1;
    }

    pub fn toggle_mute(&mut self) {
        self.prefs.muted = !self.prefs.muted;
        self.store();
        self.revision += 1;
    }

    /// Égaliseur de volume : le morceau joué repart tout de suite, au même endroit.
    pub fn set_normalize(&mut self, on: bool) {
        self.prefs.normalize = on;
        self.store();
        self.respawn = self.playing.is_some();
        self.revision += 1;
    }

    /// Le gain de l'égaliseur sur le morceau joué, quand il est appliqué.
    pub fn current_gain(&self) -> Option<f32> {
        self.playing.as_ref().and_then(|p| p.gain).filter(|_| self.prefs.normalize)
    }

    // ------------------------------------------------------------ playlists

    pub fn playlist(&self, id: u64) -> Option<&Playlist> {
        self.prefs.playlists.iter().find(|p| p.id == id)
    }

    /// Une nouvelle playlist (avec ce morceau s'il y en a un) ; rend son numéro.
    pub fn create_playlist(&mut self, first: Option<&TrackRef>) -> u64 {
        let id = self.prefs.playlists.iter().map(|p| p.id).max().unwrap_or(0) + 1;
        let name = crate::i18n::t!("My playlist {}", "Ma playlist {}", self.prefs.playlists.len() + 1);
        let tracks = first.map(|(code, track)| vec![favorite_key(code, track)]).unwrap_or_default();
        self.prefs.playlists.push(Playlist { id, name, tracks });
        self.store();
        self.revision += 1;
        id
    }

    pub fn rename_playlist(&mut self, id: u64, name: &str) {
        let name = name.trim();
        if let Some(list) = self.prefs.playlists.iter_mut().find(|p| p.id == id).filter(|_| !name.is_empty()) {
            list.name = name.to_string();
            self.store();
        }
        self.revision += 1;
    }

    pub fn delete_playlist(&mut self, id: u64) {
        self.prefs.playlists.retain(|p| p.id != id);
        if self.prefs.source == Source::Playlist(id) {
            self.prefs.source = Source::Mix;
            self.requeue();
        }
        self.store();
        self.revision += 1;
    }

    pub fn in_playlist(&self, id: u64, track: &TrackRef) -> bool {
        let key = favorite_key(&track.0, &track.1);
        self.playlist(id).is_some_and(|p| p.tracks.contains(&key))
    }

    /// Ajoute le morceau (une fois) ou l'enlève.
    pub fn toggle_in_playlist(&mut self, id: u64, track: &TrackRef) {
        let key = favorite_key(&track.0, &track.1);
        let Some(list) = self.prefs.playlists.iter_mut().find(|p| p.id == id) else { return };
        if let Some(at) = list.tracks.iter().position(|k| *k == key) {
            list.tracks.remove(at);
        } else {
            list.tracks.push(key);
        }
        self.store();
        if self.prefs.source == Source::Playlist(id) {
            self.requeue();
        }
        self.revision += 1;
    }

    pub fn title_of(&self, code: &str) -> String {
        self.library.iter().find(|g| g.code == code).map_or_else(|| code.to_string(), |g| g.title.clone())
    }

    pub fn track_name(&self, track: &TrackRef) -> String {
        self.tracks.get(&track.0).and_then(|list| list.iter().find(|t| t.id == track.1)).map_or_else(|| track.1.clone(), |t| t.name.clone())
    }

    /// Les jeux choisis dont la liste n'est pas encore lue.
    pub fn waiting_games(&self) -> usize {
        self.library.iter().filter(|g| self.game_on(&g.code) && !self.tracks.contains_key(&g.code)).count()
    }

    pub fn scanning_title(&self) -> Option<String> {
        self.scanning.as_ref().map(|(code, _)| self.title_of(code))
    }

    fn in_library(&self, code: &str) -> bool {
        self.library.iter().any(|g| g.code == code)
    }

    /// Les morceaux d'une source, dans l'ordre.
    pub fn tracks_of(&self, source: &Source) -> Vec<TrackRef> {
        let keys = |keys: &[String]| keys.iter().filter_map(|k| parse_key(k)).filter(|(code, _)| self.in_library(code)).collect();
        match source {
            Source::Mix => {
                let mut seen = HashSet::new();
                let mut out = Vec::new();
                for game in &self.library {
                    if !self.game_on(&game.code) || !seen.insert(game.code.as_str()) {
                        continue;
                    }
                    out.extend(self.tracks.get(&game.code).into_iter().flatten().map(|t| (game.code.clone(), t.id.clone())));
                }
                out
            }
            Source::Favorites => keys(&self.prefs.favorites),
            Source::Game(code) => self.tracks.get(code).into_iter().flatten().map(|t| (code.clone(), t.id.clone())).collect(),
            Source::Playlist(id) => self.playlist(*id).map(|p| keys(&p.tracks)).unwrap_or_default(),
        }
    }

    /// Ce que joue le jukebox, dans l'ordre.
    pub fn queue_source(&self) -> Vec<TrackRef> {
        self.tracks_of(&self.prefs.source)
    }

    /// Joue une source : depuis ce morceau, ou depuis son début (au hasard en aléatoire).
    pub fn play_from(&mut self, source: Source, track: Option<TrackRef>) {
        self.wanted = true;
        if self.prefs.source != source {
            self.prefs.source = source;
            self.store();
        }
        self.on = true;
        self.paused = false;
        self.current = track;
        self.requeue();
        let first = self.queue.first().cloned();
        self.start(first);
    }

    fn random(&mut self) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed
    }

    /// Refait l'ordre de lecture ; le morceau joué reste le premier.
    fn requeue(&mut self) {
        let mut queue = self.queue_source();
        if self.prefs.shuffle {
            for i in (1..queue.len()).rev() {
                let j = (self.random() % (i as u64 + 1)) as usize;
                queue.swap(i, j);
            }
        }
        if let Some(current) = &self.current {
            if let Some(at) = queue.iter().position(|t| t == current) {
                let track = queue.remove(at);
                queue.insert(0, track);
            }
        }
        self.queue = queue;
        self.position = 0;
        self.revision += 1;
    }

    /// Lecture / pause.
    pub fn toggle(&mut self) {
        self.wanted = true;
        if !self.on {
            self.on = true;
            self.paused = false;
            if self.queue.is_empty() {
                self.requeue();
            }
        } else {
            self.paused = !self.paused;
        }
        self.revision += 1;
    }

    pub fn stop(&mut self) {
        self.on = false;
        self.paused = false;
        self.current = None;
        self.playing = None;
        self.duration = None;
        self.revision += 1;
    }

    pub fn next(&mut self) {
        self.step(1);
    }

    pub fn previous(&mut self) {
        self.step(-1);
    }

    fn step(&mut self, by: isize) {
        if self.queue.is_empty() {
            self.requeue();
        }
        if self.queue.is_empty() {
            return;
        }
        let len = self.queue.len() as isize;
        // Les morceaux qui ne se décodent pas sont sautés, sans tourner en rond
        for _ in 0..len {
            self.position = ((self.position as isize + by).rem_euclid(len)) as usize;
            if !self.broken.contains(&self.queue[self.position]) {
                break;
            }
        }
        self.on = true;
        self.paused = false;
        let track = self.queue.get(self.position).cloned();
        self.start(track);
    }

    fn start(&mut self, track: Option<TrackRef>) {
        let Some(track) = track else { return };
        let Some(rom) = self.library.iter().find(|g| g.code == track.0).map(|g| g.rom.clone()) else { return };
        info!("jukebox : {} {} ({})", track.0, self.track_name(&track), track.1);
        let slot: Arc<Mutex<Option<Result<(Decoded16, Vec<u8>), String>>>> = Arc::default();
        let out = slot.clone();
        let id = track.1.clone();
        let normalize = self.prefs.normalize;
        // Décodage, mesure et égalisation dans le fil : le launcher ne s'arrête pas
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(|| {
                decode_track(&rom, &id).map(|wav| {
                    let decoded = Decoded16::new(wav);
                    let output = decoded.output(normalize);
                    (decoded, output)
                })
            })
            .unwrap_or_else(|_| Err("decodage plante".to_string()));
            *out.lock().unwrap() = Some(result);
        });
        self.current = Some(track.clone());
        self.loading = Some(track.clone());
        self.decoding = Some((track, slot));
        self.revision += 1;
    }
}

/// Le son du jukebox (pour lire sa position).
#[derive(Component)]
pub struct JukeboxSound;

pub struct JukeboxPlugin;

impl Plugin for JukeboxPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Jukebox>().add_systems(Update, (scan_missing, play).run_if(in_state(StudioState::Menu))).add_systems(OnExit(StudioState::Menu), stop_for_game);
    }
}

/// Une liste à la fois : un jeu choisi pas encore lu.
fn scan_missing(mut jukebox: ResMut<Jukebox>) {
    // Le démarrage du launcher ne lit aucune rom
    if !jukebox.wanted {
        return;
    }
    if let Some((code, slot)) = &jukebox.scanning {
        let Some(tracks) = slot.lock().unwrap().take() else { return };
        let code = code.clone();
        info!("jukebox : {} morceaux dans {code}", tracks.len());
        jukebox.tracks.insert(code, tracks);
        jukebox.scanning = None;
        jukebox.requeue();
        return;
    }
    let asked = jukebox.priority.take().and_then(|code| jukebox.library.iter().find(|g| g.code == code && !jukebox.tracks.contains_key(&g.code)).cloned());
    let Some(game) = asked.or_else(|| jukebox.library.iter().find(|g| jukebox.game_on(&g.code) && !jukebox.tracks.contains_key(&g.code)).cloned()) else { return };
    let slot: Arc<Mutex<Option<Vec<Track>>>> = Arc::default();
    let out = slot.clone();
    let code = game.code.clone();
    std::thread::spawn(move || {
        let tracks = std::panic::catch_unwind(|| music_of(&entries_of(&game.rom))).unwrap_or_default();
        save_list(&game.code, &game.rom, &tracks);
        *out.lock().unwrap() = Some(tracks);
    });
    jukebox.scanning = Some((code, slot));
    jukebox.revision += 1;
}

fn play(mut commands: Commands, mut jukebox: ResMut<Jukebox>, mut sounds: ResMut<Assets<bevy::audio::AudioSource>>, mut sinks: Query<&mut AudioSink, With<JukeboxSound>>, alive: Query<(), With<JukeboxSound>>) {
    // Un morceau décodé : il remplace celui qui joue
    let finished = jukebox.decoding.as_ref().and_then(|(track, slot)| Some((track.clone(), slot.lock().unwrap().take()?)));
    if let Some((track, result)) = finished {
        jukebox.decoding = None;
        jukebox.loading = None;
        if let Some(old) = jukebox.sound.take() {
            commands.entity(old).try_despawn();
        }
        match result {
            Ok((decoded, wav)) if jukebox.on => {
                if let Some(gain) = decoded.gain {
                    info!("jukebox : egaliseur {:+.1} dB", gain_db(gain));
                }
                jukebox.duration = wav_duration(&decoded.wav);
                jukebox.playing = Some(decoded);
                jukebox.respawn = false;
                jukebox.seek_to = None;
                let sound = spawn_sound(&mut commands, &mut sounds, &jukebox, wav);
                jukebox.sound = Some(sound);
                jukebox.last_error = None;
            }
            Ok(_) => {}
            Err(e) => {
                warn!("jukebox : {} {} non joue : {e}", track.0, track.1);
                jukebox.last_error = Some(format!("{} : {e}", jukebox.track_name(&track)));
                jukebox.broken.insert(track);
                jukebox.next();
            }
        }
        jukebox.revision += 1;
        return;
    }
    if !jukebox.on {
        if let Some(old) = jukebox.sound.take() {
            commands.entity(old).try_despawn();
        }
        return;
    }
    // Égaliseur changé : le même morceau, égalisé ou non, repris où il en était
    if std::mem::take(&mut jukebox.respawn) {
        if let (Some(old), Some(decoded)) = (jukebox.sound, jukebox.playing.clone()) {
            if alive.get(old).is_ok() {
                jukebox.seek_to = sinks.get(old).ok().map(|sink| sink.position());
                commands.entity(old).try_despawn();
                let wav = decoded.output(jukebox.prefs.normalize);
                let sound = spawn_sound(&mut commands, &mut sounds, &jukebox, wav);
                jukebox.sound = Some(sound);
                return;
            }
        }
    }
    match jukebox.sound {
        // Fin du morceau (l'entité part d'elle-même) : le suivant
        Some(entity) if alive.get(entity).is_err() && jukebox.decoding.is_none() => {
            jukebox.sound = None;
            jukebox.next();
        }
        Some(entity) => {
            let volume = jukebox.prefs.output_volume();
            let seek = jukebox.seek_to;
            if let Ok(mut sink) = sinks.get_mut(entity) {
                if let Some(at) = seek {
                    let _ = sink.try_seek(at);
                }
                if sink.is_paused() != jukebox.paused {
                    if jukebox.paused { sink.pause() } else { sink.play() }
                }
                if (sink.volume().to_linear() - volume).abs() > 0.001 {
                    sink.set_volume(Volume::Linear(volume));
                }
                if seek.is_some() {
                    jukebox.seek_to = None;
                }
            }
        }
        // Lecture demandée, rien ne joue ni ne se décode : le premier morceau
        None if jukebox.decoding.is_none() => {
            if jukebox.queue.is_empty() {
                jukebox.requeue();
            }
            if !jukebox.queue.is_empty() {
                let first = jukebox.current.clone().filter(|c| jukebox.queue.contains(c)).or_else(|| jukebox.queue.first().cloned());
                jukebox.start(first);
            }
        }
        None => {}
    }
}

fn spawn_sound(commands: &mut Commands, sounds: &mut Assets<bevy::audio::AudioSource>, jukebox: &Jukebox, wav: Vec<u8>) -> Entity {
    let handle = sounds.add(bevy::audio::AudioSource { bytes: wav.into() });
    let settings = PlaybackSettings { volume: Volume::Linear(jukebox.prefs.output_volume()), paused: jukebox.paused, ..PlaybackSettings::DESPAWN };
    commands.spawn((AudioPlayer::new(handle), settings, JukeboxSound)).id()
}

/// Un jeu démarre : sa musique à lui.
fn stop_for_game(mut commands: Commands, mut jukebox: ResMut<Jukebox>) {
    if let Some(old) = jukebox.sound.take() {
        commands.entity(old).try_despawn();
    }
    if jukebox.on {
        jukebox.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav_of(samples: &[i16], channels: u16, rate: u32) -> Vec<u8> {
        let sound = nds_nitro::sadl::Sound { samples: samples.to_vec(), channels, rate };
        sound.wav()
    }

    fn sine(amplitude: f32, seconds: f32) -> Vec<i16> {
        (0..(32000.0 * seconds) as usize).map(|i| ((i as f32 * 0.05).sin() * amplitude * 32767.0) as i16).collect()
    }

    #[test]
    fn quiet_and_loud_tracks_end_at_the_same_level() {
        let quiet = wav_of(&sine(0.05, 2.0), 1, 32000);
        let loud = wav_of(&sine(0.6, 2.0), 1, 32000);
        let level = |wav: &[u8]| {
            let out = apply_gain(wav, loudness_gain(wav).unwrap());
            TARGET_RMS / loudness_gain(&out).unwrap()
        };
        let (a, b) = (level(&quiet), level(&loud));
        assert!((a - b).abs() / a < 0.1, "{a} {b}");
        assert!(loudness_gain(&quiet).unwrap() > 1.0 && loudness_gain(&loud).unwrap() < 1.0);
    }

    #[test]
    fn silence_does_not_lower_the_measure() {
        let mut samples = sine(0.1, 1.0);
        samples.extend(std::iter::repeat_n(0, 64000));
        let with_silence = loudness_gain(&wav_of(&samples, 1, 32000)).unwrap();
        let without = loudness_gain(&wav_of(&sine(0.1, 1.0), 1, 32000)).unwrap();
        assert!((with_silence - without).abs() < 0.05);
    }

    #[test]
    fn the_limiter_never_clips() {
        let wav = wav_of(&sine(0.9, 0.5), 2, 32000);
        let out = apply_gain(&wav, MAX_GAIN);
        let (start, len, _, _) = pcm16(&out).unwrap();
        assert!(out[start..start + len].chunks_exact(2).all(|b| i16::from_le_bytes([b[0], b[1]]) > -32768));
        // 16 000 échantillons en stéréo à 32 kHz
        assert_eq!(wav_duration(&wav), Some(Duration::from_millis(250)));
    }
}
