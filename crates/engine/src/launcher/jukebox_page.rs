//! La page du jukebox, façon lecteur de musique : à gauche la bibliothèque (le mix, les titres favoris, les playlists perso,
//! puis un album par jeu, avec sa jaquette), au milieu ce qui est choisi (pochette, Lecture, morceaux), en bas le lecteur
//! (morceau joué, commandes, avancement, égaliseur de volume, volume).

use std::time::Duration;

use bevy::audio::{AudioSink, AudioSinkPlayback};

use super::*;
use crate::jukebox::{JukeboxSound, Source, Track, TrackRef};

/// Morceaux montrés au plus dans la page : une grosse bibliothèque en a des milliers.
const JUKEBOX_ROWS: usize = 600;
/// Largeur de la bibliothèque du jukebox.
const LIBRARY_W: f32 = 270.0;
const PLAYER_H: f32 = 92.0;
const FAVORITES_ART: Color = Color::srgb(0.33, 0.27, 0.72);
const PLAYING: Color = Color::srgb(0.35, 0.85, 0.5);
const VOLUME_STEPS: usize = 10;

/// La bibliothèque du jukebox, dont on garde la position.
#[derive(Component)]
pub(super) struct JukeboxSide;

/// Le temps écoulé du morceau, et la barre d'avancement.
#[derive(Component)]
pub(super) struct JukeboxElapsed;

#[derive(Component)]
pub(super) struct JukeboxFill;

pub(super) fn open_jukebox(_: On<Activate>, mut lau: ResMut<Launcher>, mut jukebox: ResMut<Jukebox>) {
    jukebox.wanted = true;
    // Ce qui joue est montré en ouvrant
    if jukebox.on {
        lau.jukebox_view = jukebox.prefs.source.clone();
    }
    if let Source::Game(code) = &lau.jukebox_view {
        jukebox.ask(code);
    }
    lau.jukebox_page = true;
    lau.compat = false;
    lau.open = None;
    lau.search_focus = false;
    lau.scroll_reset = true;
    lau.dirty = true;
}

/// La bibliothèque du launcher passe au jukebox.
pub(super) fn sync_jukebox(lau: Res<Launcher>, mut jukebox: ResMut<Jukebox>) {
    if !lau.is_changed() {
        return;
    }
    let library = lau.roms.iter().map(|r| crate::jukebox::LibraryGame { code: r.info.code.clone(), title: r.info.title.clone(), rom: r.info.path.clone() }).collect();
    jukebox.set_library(library);
}

/// Le jukebox a changé : sa page se refait ; ailleurs, seulement quand le morceau ou la lecture changent (lecteur de la barre).
pub(super) fn poll_jukebox(mut lau: ResMut<Launcher>, jukebox: Res<Jukebox>, mut seen: Local<u64>, mut shown: Local<(Option<TrackRef>, bool, bool, bool)>) {
    if jukebox.revision == *seen {
        return;
    }
    *seen = jukebox.revision;
    let now = (jukebox.current.clone(), jukebox.on, jukebox.paused, jukebox.loading.is_some());
    if (lau.jukebox_page && lau.open.is_none()) || now != *shown {
        lau.dirty = true;
    }
    *shown = now;
}

/// Le nom d'une playlist : Entrée le garde, Échap annule, Ctrl+V colle.
pub(super) fn type_playlist_name(mut typed: MessageReader<KeyboardInput>, mut lau: ResMut<Launcher>, mut jukebox: ResMut<Jukebox>, keys: Res<ButtonInput<KeyCode>>, mut clipboard: ResMut<bevy::clipboard::Clipboard>, screens: Res<DsScreens>) {
    let main = screens.main_window();
    let command = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight, KeyCode::SuperLeft, KeyCode::SuperRight]);
    for key in typed.read() {
        if lau.jukebox_naming.is_none() || key.window != main || !key.state.is_pressed() {
            continue;
        }
        match &key.logical_key {
            Key::Enter => {
                if let Some((id, name)) = lau.jukebox_naming.take() {
                    jukebox.rename_playlist(id, &name);
                }
            }
            Key::Escape => lau.jukebox_naming = None,
            _ => {
                if let Some((_, name)) = &mut lau.jukebox_naming {
                    edit_field(key, name, command, &mut clipboard);
                }
            }
        }
        lau.dirty = true;
    }
}

/// L'avancement du morceau, à chaque image, sans refaire la page.
pub(super) fn jukebox_progress(jukebox: Res<Jukebox>, sinks: Query<&AudioSink, With<JukeboxSound>>, mut texts: Query<&mut Text, With<JukeboxElapsed>>, mut fills: Query<&mut Node, With<JukeboxFill>>) {
    if texts.is_empty() && fills.is_empty() {
        return;
    }
    let elapsed = jukebox.sound_entity().and_then(|e| sinks.get(e).ok()).map(|sink| sink.position()).filter(|_| jukebox.loading.is_none());
    let label = match (elapsed, jukebox.duration) {
        (Some(at), Some(total)) => format!("{} / {}", clock(at.min(total)), clock(total)),
        _ => "-:-- / -:--".to_string(),
    };
    let share = match (elapsed, jukebox.duration) {
        (Some(at), Some(total)) if !total.is_zero() => (at.as_secs_f32() / total.as_secs_f32()).clamp(0.0, 1.0),
        _ => 0.0,
    };
    for mut text in &mut texts {
        if text.0 != label {
            text.0 = label.clone();
        }
    }
    for mut node in &mut fills {
        let width = percent(share * 100.0);
        if node.width != width {
            node.width = width;
        }
    }
}

fn clock(d: Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

fn rom_of<'a>(lau: &'a Launcher, code: &str) -> Option<&'a Rom> {
    lau.roms.iter().find(|r| r.info.code == code)
}

/// Les jeux dont la pochette se montre pour une source (une mosaïque de 4 quand il y en a assez).
fn art_codes(jukebox: &Jukebox, source: &Source) -> Vec<String> {
    let mut codes: Vec<String> = Vec::new();
    let tracks = match source {
        Source::Game(code) => return vec![code.clone()],
        Source::Mix => jukebox.library.iter().filter(|g| jukebox.game_on(&g.code) && jukebox.tracks.get(&g.code).is_some_and(|t| !t.is_empty())).map(|g| (g.code.clone(), String::new())).collect(),
        _ => jukebox.tracks_of(source),
    };
    for (code, _) in tracks {
        if !codes.contains(&code) {
            codes.push(code);
        }
    }
    codes
}

/// La pochette d'une source : la jaquette du jeu, une mosaïque de jaquettes, ou l'étoile des favoris.
fn spawn_art(c: &mut ChildSpawnerCommands, lau: &Launcher, jukebox: &Jukebox, source: &Source, size: f32) {
    let square = |color: Color| (Node { width: px(size), height: px(size), flex_shrink: 0.0, justify_content: JustifyContent::Center, align_items: AlignItems::Center, border_radius: BorderRadius::all(px((size / 10.0).min(8.0))), ..default() }, BackgroundColor(color));
    if *source == Source::Favorites {
        c.spawn(square(FAVORITES_ART)).with_child((ImageNode::new(lau.star.clone()).with_color(TEXT), Node { width: px(size * 0.45), height: px(size * 0.45), ..default() }));
        return;
    }
    let codes = art_codes(jukebox, source);
    let roms: Vec<&Rom> = codes.iter().filter_map(|code| rom_of(lau, code)).take(4).collect();
    if roms.len() == 4 {
        c.spawn((Node { width: px(size), height: px(size), flex_shrink: 0.0, flex_wrap: FlexWrap::Wrap, overflow: Overflow::clip(), border_radius: BorderRadius::all(px((size / 10.0).min(8.0))), ..default() }, BackgroundColor(ITEM))).with_children(|grid| {
            for rom in roms {
                cover(grid, rom, size / 2.0);
            }
        });
    } else if let Some(rom) = roms.first() {
        cover(c, rom, size);
    } else {
        let label = if matches!(source, Source::Mix) { "MIX" } else { "+" };
        c.spawn(square(ITEM)).with_child(text(&lau.font, label, size * 0.3, DIM));
    }
}

fn source_name(jukebox: &Jukebox, source: &Source) -> String {
    match source {
        Source::Mix => tr("Mix", "Mix").to_string(),
        Source::Favorites => tr("Liked tracks", "Titres favoris").to_string(),
        Source::Game(code) => jukebox.title_of(code),
        Source::Playlist(id) => jukebox.playlist(*id).map_or_else(|| tr("Playlist", "Playlist").to_string(), |p| p.name.clone()),
    }
}

fn tracks_label(count: usize) -> String {
    if count == 1 { tr("1 track", "1 morceau").to_string() } else { t!("{count} tracks", "{count} morceaux") }
}

fn select_view(source: Source) -> impl FnMut(On<Activate>, ResMut<Launcher>, ResMut<Jukebox>) {
    move |_, mut lau, mut jukebox| {
        if let Source::Game(code) = &source {
            jukebox.ask(code);
        }
        lau.jukebox_view = source.clone();
        lau.jukebox_adding = None;
        lau.jukebox_confirm_delete = None;
        lau.scroll_reset = true;
        lau.dirty = true;
    }
}

/// Le petit lecteur sous le bouton Jukebox de la barre de gauche.
pub(super) fn spawn_mini_player(side: &mut ChildSpawnerCommands, lau: &Launcher, jukebox: &Jukebox) {
    if !jukebox.on {
        return;
    }
    let font = &lau.font;
    let name = match (&jukebox.current, &jukebox.loading) {
        (_, Some(_)) => tr("Loading...", "Chargement...").to_string(),
        (Some(track), None) => jukebox.track_name(track),
        (None, None) => tr("Reading the music...", "Lecture des musiques...").to_string(),
    };
    side.spawn(Node { width: percent(100), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: px(4), padding: UiRect::horizontal(px(8)), ..default() }).with_children(|player| {
        if let Some(rom) = jukebox.current.as_ref().and_then(|(code, _)| rom_of(lau, code)) {
            cover(player, rom, 48.0);
        }
        player.spawn((text(font, shorten(&name, 22), 11.0, DIM), Node { max_width: px(SIDEBAR_W - 16.0), ..default() }));
        player.spawn(Node { flex_direction: FlexDirection::Row, column_gap: px(4), ..default() }).with_children(|row| {
            let small = |row: &mut ChildSpawnerCommands, label: &str, action: fn(&mut Jukebox)| {
                button(row, Node { padding: UiRect::axes(px(7), px(3)), ..button_node() }, ITEM, ITEM_HOVER)
                    .observe(move |_: On<Activate>, mut jukebox: ResMut<Jukebox>| action(&mut jukebox))
                    .with_child(text(font, label.to_string(), 11.0, TEXT));
            };
            small(row, "<<", Jukebox::previous);
            small(row, if jukebox.paused { ">" } else { "||" }, Jukebox::toggle);
            small(row, ">>", Jukebox::next);
        });
    });
}

fn small_button(c: &mut ChildSpawnerCommands, font: &Fonts, label: &str, size: f32, on: bool, action: impl FnMut(On<Activate>, ResMut<Jukebox>) + Send + Sync + 'static) {
    let (normal, hover) = if on { (ITEM_ON, ITEM_ON) } else { (ITEM, ITEM_HOVER) };
    button(c, Node { padding: UiRect::axes(px(10), px(5)), ..button_node() }, normal, hover).observe(action).with_child(text(font, label.to_string(), size, TEXT));
}

pub(super) fn spawn_jukebox(main: &mut ChildSpawnerCommands, lau: &Launcher, jukebox: &Jukebox) {
    let font = &lau.font;
    if lau.roms.is_empty() {
        main.spawn((text(font, tr("Add games to the launcher: their music plays here.", "Ajoutez des jeux au launcher : leurs musiques se jouent ici."), 16.0, DIM), Node { margin: UiRect::all(px(MAIN_PAD)), ..default() }));
        return;
    }
    main.spawn(Node { flex_grow: 1.0, flex_basis: px(0), min_height: px(0), width: percent(100), flex_direction: FlexDirection::Row, ..default() }).with_children(|body| {
        spawn_library_column(body, lau, jukebox);
        spawn_view(body, lau, jukebox);
    });
    spawn_player_bar(main, lau, jukebox);
}

// ─────────────────────────────────────────────────────────────────────────
//  La bibliothèque : mix, favoris, playlists, albums
// ─────────────────────────────────────────────────────────────────────────

fn spawn_library_column(body: &mut ChildSpawnerCommands, lau: &Launcher, jukebox: &Jukebox) {
    let font = &lau.font;
    let query = lau.search.trim().to_lowercase();
    body.spawn((
        Node { width: px(LIBRARY_W), flex_shrink: 0.0, height: percent(100), flex_direction: FlexDirection::Column, overflow: Overflow::scroll_y(), padding: UiRect::new(px(10), px(10), px(14), px(14)), row_gap: px(2), ..default() },
        BackgroundColor(Color::srgb(0.075, 0.08, 0.1)),
        ScrollPosition(Vec2::new(0.0, lau.jukebox_side_scroll)),
        Hovered::default(),
        Scrollable,
        JukeboxSide,
    ))
    .with_children(|side| {
        side.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, flex_shrink: 0.0, padding: UiRect::new(px(6), px(0), px(0), px(8)), ..default() }).with_children(|head| {
            head.spawn((text(font, tr("Your library", "Bibliotheque"), 16.0, TEXT), Node { flex_grow: 1.0, ..default() }));
            button(head, Node { padding: UiRect::axes(px(9), px(4)), ..button_node() }, ITEM, ITEM_HOVER)
                .observe(|_: On<Activate>, mut lau: ResMut<Launcher>, mut jukebox: ResMut<Jukebox>| {
                    let id = jukebox.create_playlist(None);
                    lau.jukebox_view = Source::Playlist(id);
                    lau.jukebox_naming = Some((id, String::new()));
                    lau.search_focus = false;
                    lau.scroll_reset = true;
                    lau.dirty = true;
                })
                .with_child(text(font, tr("+ Playlist", "+ Playlist"), 13.0, TEXT));
        });
        if let Some(title) = jukebox.scanning_title() {
            side.spawn((text(font, t!("Reading {title}... ({} left)", "Lecture de {title}... ({} restants)", jukebox.waiting_games()), 11.0, DIM), Node { flex_shrink: 0.0, margin: UiRect::new(px(6), px(0), px(0), px(6)), ..default() }));
        }
        let mix_count = jukebox.tracks_of(&Source::Mix).len();
        library_entry(side, lau, jukebox, Source::Mix, t!("Mix - {}", "Mix - {}", tracks_label(mix_count)));
        library_entry(side, lau, jukebox, Source::Favorites, t!("Playlist - {}", "Playlist - {}", tracks_label(jukebox.tracks_of(&Source::Favorites).len())));
        for list in &jukebox.prefs.playlists {
            let source = Source::Playlist(list.id);
            if let Some((id, typed)) = lau.jukebox_naming.as_ref().filter(|(id, _)| *id == list.id) {
                naming_field(side, font, *id, typed, &list.name);
            } else {
                library_entry(side, lau, jukebox, source.clone(), t!("Playlist - {}", "Playlist - {}", tracks_label(jukebox.tracks_of(&source).len())));
            }
        }
        side.spawn((text(font, tr("Albums", "Albums"), 13.0, DIM), Node { flex_shrink: 0.0, margin: UiRect::new(px(6), px(0), px(12), px(4)), ..default() }));
        let mut seen = std::collections::HashSet::new();
        for game in &jukebox.library {
            if !seen.insert(game.code.as_str()) {
                continue;
            }
            if !query.is_empty() && !game.title.to_lowercase().contains(&query) && !game.code.to_lowercase().contains(&query) {
                continue;
            }
            let detail = match jukebox.tracks.get(&game.code) {
                Some(list) if list.is_empty() => tr("no music found", "aucune musique trouvee").to_string(),
                Some(list) => tracks_label(list.len()),
                None if jukebox.game_on(&game.code) => tr("reading...", "lecture...").to_string(),
                None => tr("not read yet", "pas encore lu").to_string(),
            };
            let detail = if jukebox.game_on(&game.code) { t!("Album - {detail}", "Album - {detail}") } else { t!("Out of the mix - {detail}", "Hors du mix - {detail}") };
            library_entry(side, lau, jukebox, Source::Game(game.code.clone()), detail);
        }
    });
}

fn library_entry(side: &mut ChildSpawnerCommands, lau: &Launcher, jukebox: &Jukebox, source: Source, detail: String) {
    let font = &lau.font;
    let selected = lau.jukebox_view == source;
    let playing = jukebox.on && jukebox.prefs.source == source;
    let (normal, hover) = if selected { (ITEM, ITEM) } else { (Color::NONE, PANEL) };
    let name = source_name(jukebox, &source);
    let dim = matches!(&source, Source::Game(code) if !jukebox.game_on(code));
    button(side, Node { flex_shrink: 0.0, width: percent(100), justify_content: JustifyContent::FlexStart, column_gap: px(10), padding: UiRect::all(px(6)), ..button_node() }, normal, hover)
        .observe(select_view(source.clone()))
        .with_children(|row| {
            spawn_art(row, lau, jukebox, &source, 44.0);
            row.spawn(Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, flex_basis: px(0), min_width: px(0), row_gap: px(2), ..default() }).with_children(|col| {
                let color = if playing { PLAYING } else if dim { DIM } else { TEXT };
                col.spawn(text(font, shorten(&name, 26), 13.0, color));
                col.spawn(text(font, shorten(&detail, 30), 11.0, DIM));
            });
            if playing && !jukebox.paused {
                row.spawn(text(font, ">", 13.0, PLAYING));
            }
        });
}

fn naming_field(side: &mut ChildSpawnerCommands, font: &Fonts, id: u64, typed: &str, current: &str) {
    side.spawn((Node { flex_shrink: 0.0, flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: px(6), padding: UiRect::all(px(6)), border: UiRect::all(px(2)), border_radius: BorderRadius::all(px(6)), ..default() }, BorderColor::all(ITEM_ON), BackgroundColor(PANEL))).with_children(|row| {
        let (shown, color) = if typed.is_empty() { (format!("{current}_"), DIM) } else { (format!("{typed}_"), TEXT) };
        row.spawn((text(font, shown, 13.0, color), Node { flex_grow: 1.0, flex_basis: px(0), min_width: px(0), ..default() }));
        button(row, Node { padding: UiRect::axes(px(8), px(3)), ..button_node() }, PLAY, PLAY_HOVER)
            .observe(move |_: On<Activate>, mut lau: ResMut<Launcher>, mut jukebox: ResMut<Jukebox>| {
                if let Some((_, name)) = lau.jukebox_naming.take() {
                    jukebox.rename_playlist(id, &name);
                }
                lau.dirty = true;
            })
            .with_child(text(font, "OK", 12.0, TEXT));
    });
}

// ─────────────────────────────────────────────────────────────────────────
//  Ce qui est choisi : pochette, Lecture, morceaux
// ─────────────────────────────────────────────────────────────────────────

fn spawn_view(body: &mut ChildSpawnerCommands, lau: &Launcher, jukebox: &Jukebox) {
    let font = &lau.font;
    let view = lau.jukebox_view.clone();
    let tracks = jukebox.tracks_of(&view);
    let query = lau.search.trim().to_lowercase();
    body.spawn((
        Node { flex_grow: 1.0, flex_basis: px(0), min_width: px(0), height: percent(100), overflow: Overflow::scroll_y(), ..default() },
        ScrollPosition(Vec2::new(0.0, lau.grid_scroll)),
        Hovered::default(),
        Scrollable,
        GridScroll,
    ))
    .with_children(|area| {
        area.spawn(Node { width: percent(100), height: auto(), flex_direction: FlexDirection::Column, row_gap: px(4), padding: UiRect::new(px(MAIN_PAD), px(MAIN_PAD), px(18), px(24)), ..default() }).with_children(|page| {
            spawn_header(page, lau, jukebox, &view, &tracks);
            spawn_search(page, lau);
            if tracks.is_empty() {
                let empty = match &view {
                    Source::Favorites => tr("No liked tracks yet: click the star of a track.", "Pas encore de favoris : cliquez l'etoile d'un morceau."),
                    Source::Playlist(_) => tr("Empty playlist: add tracks with the + button of a track.", "Playlist vide : ajoutez des morceaux avec le bouton + d'un morceau."),
                    Source::Game(code) if jukebox.tracks.get(code).is_some() => tr("No music found in this game (its sound format is not read yet).", "Aucune musique trouvee dans ce jeu (son format de son n'est pas encore lu)."),
                    Source::Game(_) => tr("Reading the music of this game...", "Lecture des musiques de ce jeu..."),
                    Source::Mix => tr("No music in the mix yet: choose albums (In the mix).", "Pas encore de musique dans le mix : choisissez des albums (Dans le mix)."),
                };
                page.spawn((text(font, empty, 14.0, DIM), Node { margin: UiRect::top(px(10)), ..default() }));
                return;
            }
            let mut rows = 0;
            for (number, reference) in tracks.iter().enumerate() {
                let Some(track) = jukebox.tracks.get(&reference.0).and_then(|list| list.iter().find(|t| t.id == reference.1)) else { continue };
                let game_title = jukebox.title_of(&reference.0);
                if !query.is_empty() && !track.name.to_lowercase().contains(&query) && !game_title.to_lowercase().contains(&query) {
                    continue;
                }
                if rows >= JUKEBOX_ROWS {
                    page.spawn(text(font, t!("Only the first {JUKEBOX_ROWS} tracks are shown: search to find the others.", "Seuls les {JUKEBOX_ROWS} premiers morceaux sont montres : cherchez pour trouver les autres."), 13.0, DIM));
                    break;
                }
                rows += 1;
                spawn_track_row(page, lau, jukebox, &view, number + 1, reference, track, &game_title);
            }
        });
    });
}

fn spawn_header(page: &mut ChildSpawnerCommands, lau: &Launcher, jukebox: &Jukebox, view: &Source, tracks: &[TrackRef]) {
    let font = &lau.font;
    page.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::FlexEnd, column_gap: px(22), margin: UiRect::bottom(px(14)), ..default() }).with_children(|head| {
        spawn_art(head, lau, jukebox, view, 190.0);
        head.spawn(Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, flex_basis: px(0), min_width: px(0), row_gap: px(8), ..default() }).with_children(|col| {
            let kind = match view {
                Source::Mix => tr("MIX", "MIX"),
                Source::Game(_) => tr("ALBUM", "ALBUM"),
                Source::Favorites | Source::Playlist(_) => tr("PLAYLIST", "PLAYLIST"),
            };
            col.spawn(text(font, kind, 12.0, DIM));
            col.spawn(text(font, source_name(jukebox, view), 30.0, TEXT));
            let mut detail = vec![tracks_label(tracks.len())];
            match view {
                Source::Game(code) => {
                    if let Some(rom) = rom_of(lau, code) {
                        let publisher = publisher_of(rom);
                        if !publisher.is_empty() {
                            detail.insert(0, publisher.to_string());
                        }
                    }
                }
                Source::Mix => {
                    let albums = art_codes(jukebox, view).len();
                    detail.insert(0, if albums == 1 { tr("1 album", "1 album").to_string() } else { t!("{albums} albums", "{albums} albums") });
                }
                _ => {}
            }
            col.spawn(text(font, detail.join("  -  "), 13.0, DIM));
            // Lecture, aléatoire, et ce qui est propre à la source
            col.spawn(Node { flex_direction: FlexDirection::Row, flex_wrap: FlexWrap::Wrap, align_items: AlignItems::Center, column_gap: px(8), row_gap: px(6), margin: UiRect::top(px(6)), ..default() }).with_children(|row| {
                let this_plays = jukebox.on && jukebox.prefs.source == *view;
                let label = if this_plays && !jukebox.paused { tr("Pause", "Pause") } else { tr("Play", "Lecture") };
                let source = view.clone();
                button(row, Node { padding: UiRect::axes(px(26), px(10)), border_radius: BorderRadius::all(px(22)), ..button_node() }, PLAY, PLAY_HOVER)
                    .observe(move |_: On<Activate>, mut j: ResMut<Jukebox>| {
                        if this_plays {
                            j.toggle();
                        } else {
                            j.play_from(source.clone(), None);
                        }
                    })
                    .with_child(text(font, label, 16.0, TEXT));
                let shuffle = jukebox.prefs.shuffle;
                small_button(row, font, tr("Shuffle", "Aleatoire"), 13.0, shuffle, move |_, mut j| j.set_shuffle(!shuffle));
                match view {
                    Source::Game(code) => {
                        let on = jukebox.game_on(code);
                        let code = code.clone();
                        small_button(row, font, if on { tr("In the mix", "Dans le mix") } else { tr("Add to the mix", "Ajouter au mix") }, 13.0, on, move |_, mut j| j.set_game_on(&code, !on));
                    }
                    Source::Mix => {
                        small_button(row, font, tr("All albums", "Tous les albums"), 13.0, false, |_, mut j| j.set_all_games(true));
                        small_button(row, font, tr("No album", "Aucun album"), 13.0, false, |_, mut j| j.set_all_games(false));
                    }
                    Source::Playlist(id) => {
                        let id = *id;
                        button(row, Node { padding: UiRect::axes(px(10), px(5)), ..button_node() }, ITEM, ITEM_HOVER)
                            .observe(move |_: On<Activate>, mut lau: ResMut<Launcher>| {
                                lau.jukebox_naming = Some((id, String::new()));
                                lau.search_focus = false;
                                lau.dirty = true;
                            })
                            .with_child(text(font, tr("Rename", "Renommer"), 13.0, TEXT));
                        let confirm = lau.jukebox_confirm_delete == Some(id);
                        let (normal, hover) = if confirm { (DANGER, DANGER_HOVER) } else { (ITEM, ITEM_HOVER) };
                        button(row, Node { padding: UiRect::axes(px(10), px(5)), ..button_node() }, normal, hover)
                            .observe(move |_: On<Activate>, mut lau: ResMut<Launcher>, mut j: ResMut<Jukebox>| {
                                if lau.jukebox_confirm_delete == Some(id) {
                                    j.delete_playlist(id);
                                    lau.jukebox_confirm_delete = None;
                                    lau.jukebox_view = Source::Mix;
                                    lau.scroll_reset = true;
                                } else {
                                    lau.jukebox_confirm_delete = Some(id);
                                }
                                lau.dirty = true;
                            })
                            .with_child(text(font, if confirm { tr("Click again to delete", "Cliquez encore pour supprimer") } else { tr("Delete", "Supprimer") }, 13.0, TEXT));
                    }
                    Source::Favorites => {}
                }
            });
            if let Some(error) = &jukebox.last_error {
                col.spawn(text(font, t!("Skipped: {error}", "Saute : {error}"), 12.0, BAD));
            }
        });
    });
}

fn spawn_search(page: &mut ChildSpawnerCommands, lau: &Launcher) {
    let font = &lau.font;
    page.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: px(8), margin: UiRect::bottom(px(8)), ..default() }).with_children(|row| {
        let (border, shown_text, color) = match (lau.search_focus, lau.search.is_empty()) {
            (true, _) => (ITEM_ON, format!("{}_", lau.search), TEXT),
            (false, false) => (BORDER, lau.search.clone(), TEXT),
            (false, true) => (BORDER, tr("Search a game or a track (Ctrl+F)", "Rechercher un jeu ou un morceau (Ctrl+F)").to_string(), DIM),
        };
        button(row, Node { flex_grow: 1.0, flex_basis: px(0), min_width: px(0), max_width: px(520), justify_content: JustifyContent::FlexStart, padding: UiRect::axes(px(12), px(7)), border: UiRect::all(px(2)), border_radius: BorderRadius::all(px(6)), ..default() }, PANEL, PANEL)
            .insert((BorderColor::all(border), SearchBox))
            .observe(|_: On<Activate>, mut lau: ResMut<Launcher>| {
                lau.search_focus = true;
                lau.dirty = true;
            })
            .with_child(text(font, shown_text, 14.0, color));
        if !lau.search.is_empty() {
            button(row, button_node(), ITEM, ITEM_HOVER)
                .observe(|_: On<Activate>, mut lau: ResMut<Launcher>| {
                    lau.search.clear();
                    lau.search_focus = false;
                    lau.dirty = true;
                })
                .with_child(text(font, tr("Clear", "Effacer"), 14.0, TEXT));
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn spawn_track_row(page: &mut ChildSpawnerCommands, lau: &Launcher, jukebox: &Jukebox, view: &Source, number: usize, reference: &TrackRef, track: &Track, game_title: &str) {
    let font = &lau.font;
    let playing = jukebox.on && jukebox.current.as_ref() == Some(reference);
    let favorite = jukebox.is_favorite(&reference.0, &reference.1);
    let adding = lau.jukebox_adding.as_ref() == Some(reference);
    let (normal, hover) = if playing { (PANEL, ITEM_HOVER) } else { (Color::NONE, PANEL) };
    let target = reference.clone();
    let source = view.clone();
    button(page, Node { flex_direction: FlexDirection::Row, flex_shrink: 0.0, justify_content: JustifyContent::FlexStart, column_gap: px(10), padding: UiRect::axes(px(8), px(5)), ..button_node() }, normal, hover)
        .observe(move |_: On<Activate>, mut j: ResMut<Jukebox>| j.play_from(source.clone(), Some(target.clone())))
        .with_children(|row| {
            let mark = if playing { ">".to_string() } else { number.to_string() };
            row.spawn((text(font, mark, 13.0, if playing { PLAYING } else { DIM }), Node { width: px(34), justify_content: JustifyContent::FlexEnd, ..default() }));
            // Pochette de l'album hors de sa page
            if !matches!(view, Source::Game(_)) {
                if let Some(rom) = rom_of(lau, &reference.0) {
                    cover(row, rom, 36.0);
                }
            }
            row.spawn(Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, flex_basis: px(0), min_width: px(0), row_gap: px(1), ..default() }).with_children(|col| {
                col.spawn(text(font, track.name.clone(), 14.0, if playing { PLAYING } else { TEXT }));
                if !matches!(view, Source::Game(_)) {
                    col.spawn(text(font, game_title.to_string(), 11.0, DIM));
                }
            });
            let (code, id) = reference.clone();
            button(row, Node { padding: UiRect::all(px(4)), ..button_node() }, Color::NONE, ITEM_HOVER)
                .observe(move |_: On<Activate>, mut j: ResMut<Jukebox>| {
                    j.toggle_favorite(&code, &id);
                })
                .with_child((ImageNode::new(lau.star.clone()).with_color(if favorite { GOLD } else { Color::srgb(0.38, 0.4, 0.46) }), Node { width: px(16), height: px(16), ..default() }));
            let target = reference.clone();
            let (normal, hover) = if adding { (ITEM_ON, ITEM_ON) } else { (Color::NONE, ITEM_HOVER) };
            button(row, Node { padding: UiRect::axes(px(8), px(2)), ..button_node() }, normal, hover)
                .observe(move |_: On<Activate>, mut lau: ResMut<Launcher>| {
                    lau.jukebox_adding = if lau.jukebox_adding.as_ref() == Some(&target) { None } else { Some(target.clone()) };
                    lau.dirty = true;
                })
                .with_child(text(font, "+", 15.0, TEXT));
            if let Source::Playlist(list) = view {
                let (list, target) = (*list, reference.clone());
                button(row, Node { padding: UiRect::axes(px(8), px(2)), ..button_node() }, Color::NONE, DANGER_HOVER)
                    .observe(move |_: On<Activate>, mut j: ResMut<Jukebox>| {
                        j.toggle_in_playlist(list, &target);
                    })
                    .with_child(text(font, "x", 14.0, DIM));
            }
        });
    if adding {
        spawn_add_menu(page, lau, jukebox, reference);
    }
}

/// Sous un morceau : ses playlists (cliquer ajoute ou enlève), et une nouvelle.
fn spawn_add_menu(page: &mut ChildSpawnerCommands, lau: &Launcher, jukebox: &Jukebox, reference: &TrackRef) {
    let font = &lau.font;
    page.spawn((Node { flex_shrink: 0.0, flex_direction: FlexDirection::Row, flex_wrap: FlexWrap::Wrap, align_items: AlignItems::Center, column_gap: px(6), row_gap: px(6), margin: UiRect::new(px(52), px(0), px(0), px(6)), padding: UiRect::all(px(8)), border_radius: BorderRadius::all(px(6)), ..default() }, BackgroundColor(PANEL))).with_children(|menu| {
        menu.spawn(text(font, tr("Add to:", "Ajouter a :"), 13.0, DIM));
        for list in &jukebox.prefs.playlists {
            let inside = jukebox.in_playlist(list.id, reference);
            let (id, target) = (list.id, reference.clone());
            let label = list.name.clone();
            small_button(menu, font, &label, 13.0, inside, move |_, mut j| j.toggle_in_playlist(id, &target));
        }
        let target = reference.clone();
        button(menu, Node { padding: UiRect::axes(px(10), px(5)), ..button_node() }, PLAY, PLAY_HOVER)
            .observe(move |_: On<Activate>, mut lau: ResMut<Launcher>, mut j: ResMut<Jukebox>| {
                let id = j.create_playlist(Some(&target));
                lau.jukebox_naming = Some((id, String::new()));
                lau.search_focus = false;
                lau.dirty = true;
            })
            .with_child(text(font, tr("+ New playlist", "+ Nouvelle playlist"), 13.0, TEXT));
        button(menu, Node { padding: UiRect::axes(px(10), px(5)), ..button_node() }, ITEM, ITEM_HOVER)
            .observe(|_: On<Activate>, mut lau: ResMut<Launcher>| {
                lau.jukebox_adding = None;
                lau.dirty = true;
            })
            .with_child(text(font, tr("Done", "Fini"), 13.0, TEXT));
    });
}

// ─────────────────────────────────────────────────────────────────────────
//  Le lecteur du bas
// ─────────────────────────────────────────────────────────────────────────

fn spawn_player_bar(main: &mut ChildSpawnerCommands, lau: &Launcher, jukebox: &Jukebox) {
    let font = &lau.font;
    main.spawn((
        Node { width: percent(100), height: px(PLAYER_H), flex_shrink: 0.0, flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: px(16), padding: UiRect::axes(px(16), px(10)), border: UiRect::top(px(1)), ..default() },
        BackgroundColor(SIDEBAR),
        BorderColor::all(BORDER),
    ))
    .with_children(|bar| {
        // Le morceau
        bar.spawn(Node { flex_grow: 1.0, flex_basis: px(0), min_width: px(0), flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: px(12), ..default() }).with_children(|now| {
            let current = jukebox.current.clone().filter(|_| jukebox.on);
            match current.as_ref().and_then(|(code, _)| rom_of(lau, code)) {
                Some(rom) => cover(now, rom, 60.0),
                None => {
                    now.spawn((Node { width: px(60), height: px(60), flex_shrink: 0.0, border_radius: BorderRadius::all(px(6)), ..default() }, BackgroundColor(PANEL)));
                }
            }
            now.spawn(Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, flex_basis: px(0), min_width: px(0), row_gap: px(3), ..default() }).with_children(|col| {
                match &current {
                    Some(track) => {
                        let name = if jukebox.loading.is_some() { tr("Loading...", "Chargement...").to_string() } else { jukebox.track_name(track) };
                        col.spawn(text(font, shorten(&name, 34), 14.0, TEXT));
                        col.spawn(text(font, shorten(&jukebox.title_of(&track.0), 40), 12.0, DIM));
                        if let Some(gain) = jukebox.current_gain() {
                            col.spawn(text(font, t!("Equalizer {:+.1} dB", "Egaliseur {:+.1} dB", crate::jukebox::gain_db(gain)), 10.0, DIM));
                        }
                    }
                    None => {
                        col.spawn(text(font, tr("Nothing playing", "Rien en lecture"), 14.0, DIM));
                        col.spawn(text(font, tr("Music stops when a game starts.", "La musique s'arrete quand un jeu demarre."), 11.0, DIM));
                    }
                }
            });
            if let Some((code, id)) = current {
                let favorite = jukebox.is_favorite(&code, &id);
                button(now, Node { padding: UiRect::all(px(4)), ..button_node() }, Color::NONE, ITEM_HOVER)
                    .observe(move |_: On<Activate>, mut j: ResMut<Jukebox>| j.toggle_favorite(&code, &id))
                    .with_child((ImageNode::new(lau.star.clone()).with_color(if favorite { GOLD } else { Color::srgb(0.38, 0.4, 0.46) }), Node { width: px(18), height: px(18), ..default() }));
            }
        });
        // Les commandes et l'avancement
        bar.spawn(Node { flex_shrink: 0.0, flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: px(6), ..default() }).with_children(|center| {
            center.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: px(8), ..default() }).with_children(|row| {
                let shuffle = jukebox.prefs.shuffle;
                small_button(row, font, tr("Shuffle", "Aleatoire"), 12.0, shuffle, move |_, mut j| j.set_shuffle(!shuffle));
                small_button(row, font, "<<", 13.0, false, |_, mut j| j.previous());
                let label = if jukebox.on && !jukebox.paused { "||" } else { ">" };
                button(row, Node { width: px(42), height: px(42), border_radius: BorderRadius::all(px(21)), ..button_node() }, TEXT, Color::srgb(1.0, 1.0, 1.0))
                    .observe(|_: On<Activate>, mut j: ResMut<Jukebox>| j.toggle())
                    .with_child(text(font, label, 16.0, BG));
                small_button(row, font, ">>", 13.0, false, |_, mut j| j.next());
                small_button(row, font, tr("Stop", "Arreter"), 12.0, false, |_, mut j| j.stop());
            });
            center.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: px(10), ..default() }).with_children(|row| {
                row.spawn((Node { width: px(220), height: px(4), border_radius: BorderRadius::all(px(2)), overflow: Overflow::clip(), ..default() }, BackgroundColor(ITEM)))
                    .with_child((Node { width: percent(0), height: percent(100), ..default() }, BackgroundColor(TEXT), JukeboxFill));
                row.spawn((text(font, "-:-- / -:--", 11.0, DIM), Node { min_width: px(72), ..default() }, JukeboxElapsed));
            });
        });
        // Égaliseur de volume au-dessus, volume en dessous (cliquer le pourcentage coupe le son)
        bar.spawn(Node { flex_grow: 1.0, flex_basis: px(0), min_width: px(0), flex_direction: FlexDirection::Column, align_items: AlignItems::FlexEnd, row_gap: px(6), ..default() }).with_children(|right| {
            let normalize = jukebox.prefs.normalize;
            small_button(right, font, tr("Same volume", "Volume egal"), 12.0, normalize, move |_, mut j| j.set_normalize(!normalize));
            let muted = jukebox.prefs.muted;
            right.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: px(6), ..default() }).with_children(|volume| {
                volume.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::FlexEnd, column_gap: px(2), ..default() }).with_children(|steps| {
                    let lit = if muted { 0 } else { (jukebox.prefs.volume * VOLUME_STEPS as f32).round() as usize };
                    for step in 0..VOLUME_STEPS {
                        let color = if step < lit { TEXT } else { ITEM };
                        let height = 6.0 + step as f32 * 1.4;
                        let level = (step + 1) as f32 / VOLUME_STEPS as f32;
                        // Zone de clic plus haute que le trait
                        button(steps, Node { width: px(9), height: px(22), padding: UiRect::all(px(0)), align_items: AlignItems::FlexEnd, justify_content: JustifyContent::Center, border_radius: BorderRadius::all(px(0)), ..default() }, Color::NONE, Color::NONE)
                            .observe(move |_: On<Activate>, mut j: ResMut<Jukebox>| j.set_volume(level))
                            .with_child((Node { width: px(7), height: px(height), border_radius: BorderRadius::all(px(1)), ..default() }, BackgroundColor(color)));
                    }
                });
                let label = if muted { tr("Muted", "Muet").to_string() } else { format!("{:.0} %", jukebox.prefs.volume * 100.0) };
                let (normal, hover) = if muted { (ITEM_ON, ITEM_ON) } else { (Color::NONE, ITEM_HOVER) };
                button(volume, Node { min_width: px(46), padding: UiRect::axes(px(6), px(3)), ..button_node() }, normal, hover)
                    .observe(|_: On<Activate>, mut j: ResMut<Jukebox>| j.toggle_mute())
                    .with_child(text(font, label, 12.0, TEXT));
            });
        });
    });
}
