//! Le jukebox du launcher : les musiques des jeux de la bibliothèque, jouées en fond pendant qu'on est dans le launcher.
//!
//! Les morceaux sont lus dans les roms par `asset_scan` (le même décodage que la fenêtre Assets) : séquences `SSEQ` jouées avec les
//! instruments de leur archive de son, et flux (`STRM`, sadl...). Les bruitages sont laissés de côté : séquences trop courtes ou dont le nom
//! dit que c'en est un (`SE_`), sons courts. Les jeux du moteur Amaze (Lego, Les Sims 2, Spyro) n'ont que des bruitages dans
//! `SoundData.rom` : leur musique est dans un format que le studio ne lit pas encore. La liste d'un jeu se garde dans
//! `jukebox/<code>.json` (refaite quand la rom change) ; un morceau se décode au moment de le jouer, dans un fil à part.
//!
//! Choix du joueur, dans `jukebox.json` : les jeux dont on veut les musiques, les favoris, « favoris seulement », l'ordre aléatoire et
//! le volume. La musique s'arrête quand un jeu démarre.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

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

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Prefs {
    /// `CODE|id`.
    pub favorites: Vec<String>,
    /// Jeux dont on ne veut pas les musiques (tous les autres jouent).
    pub games_off: Vec<String>,
    pub shuffle: bool,
    pub favorites_only: bool,
    /// 0 à 1.
    pub volume: f32,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { favorites: Vec::new(), games_off: Vec::new(), shuffle: true, favorites_only: false, volume: 0.6 }
    }
}

fn prefs_path() -> PathBuf {
    crate::save::data_dir().join(PREFS)
}

fn favorite_key(code: &str, id: &str) -> String {
    format!("{code}|{id}")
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
    decoding: Option<(TrackRef, Arc<Mutex<Option<Result<Vec<u8>, String>>>>)>,
    sound: Option<Entity>,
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
}

impl Jukebox {
    fn load(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        self.prefs = std::fs::read(prefs_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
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

    pub fn set_favorites_only(&mut self, on: bool) {
        self.prefs.favorites_only = on;
        self.store();
        self.requeue();
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.prefs.volume = volume.clamp(0.0, 1.0);
        self.store();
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

    /// Ce que joue le jukebox, dans l'ordre : morceaux des jeux choisis, ou favoris seulement.
    pub fn playlist(&self) -> Vec<TrackRef> {
        let mut out = Vec::new();
        for game in &self.library {
            if !self.game_on(&game.code) {
                continue;
            }
            for track in self.tracks.get(&game.code).into_iter().flatten() {
                if !self.prefs.favorites_only || self.is_favorite(&game.code, &track.id) {
                    out.push((game.code.clone(), track.id.clone()));
                }
            }
        }
        out
    }

    fn random(&mut self) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed
    }

    /// Refait l'ordre de lecture ; le morceau joué reste le premier.
    fn requeue(&mut self) {
        let mut queue = self.playlist();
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
        self.revision += 1;
    }

    /// Joue ce morceau maintenant ; la suite reprend après lui.
    pub fn play(&mut self, track: TrackRef) {
        self.on = true;
        self.paused = false;
        self.current = Some(track);
        self.requeue();
        self.start(self.queue.first().cloned().or_else(|| self.current.clone()));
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
        let slot: Arc<Mutex<Option<Result<Vec<u8>, String>>>> = Arc::default();
        let out = slot.clone();
        let id = track.1.clone();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(|| decode_track(&rom, &id)).unwrap_or_else(|_| Err("decodage plante".to_string()));
            *out.lock().unwrap() = Some(result);
        });
        self.current = Some(track.clone());
        self.loading = Some(track.clone());
        self.decoding = Some((track, slot));
        self.revision += 1;
    }
}

#[derive(Component)]
struct JukeboxSound;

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
    let Some(game) = jukebox.library.iter().find(|g| jukebox.game_on(&g.code) && !jukebox.tracks.contains_key(&g.code)).cloned() else { return };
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
            Ok(wav) if jukebox.on => {
                let handle = sounds.add(bevy::audio::AudioSource { bytes: wav.into() });
                let settings = PlaybackSettings { volume: Volume::Linear(jukebox.prefs.volume), paused: jukebox.paused, ..PlaybackSettings::DESPAWN };
                jukebox.sound = Some(commands.spawn((AudioPlayer::new(handle), settings, JukeboxSound)).id());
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
    match jukebox.sound {
        // Fin du morceau (l'entité part d'elle-même) : le suivant
        Some(entity) if alive.get(entity).is_err() && jukebox.decoding.is_none() => {
            jukebox.sound = None;
            jukebox.next();
        }
        Some(_) => {
            for mut sink in &mut sinks {
                if sink.is_paused() != jukebox.paused {
                    if jukebox.paused { sink.pause() } else { sink.play() }
                }
                if (sink.volume().to_linear() - jukebox.prefs.volume).abs() > 0.001 {
                    sink.set_volume(Volume::Linear(jukebox.prefs.volume));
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

/// Un jeu démarre : sa musique à lui.
fn stop_for_game(mut commands: Commands, mut jukebox: ResMut<Jukebox>) {
    if let Some(old) = jukebox.sound.take() {
        commands.entity(old).try_despawn();
    }
    if jukebox.on {
        jukebox.stop();
    }
}

/// Pour la page : les jeux de la bibliothèque et leurs morceaux, dans l'ordre du launcher.
pub fn games_with_tracks(jukebox: &Jukebox) -> Vec<(&LibraryGame, Option<&Vec<Track>>)> {
    jukebox.library.iter().map(|g| (g, jukebox.tracks.get(&g.code))).collect()
}
