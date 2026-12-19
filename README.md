<div align="center">

# Nds Game Studio

**English** · [Français](README.fr.md)

**DS games, running natively on PC. No emulator.**

Decompilation + runtime: the game's code is translated for the PC and runs as a real program,<br>
in full resolution, on two screens you can keep together or pull apart.

[![Release](https://img.shields.io/github/v/release/liolu/nds-game-studio?label=version&color=3b5ba5)](https://github.com/liolu/nds-game-studio/releases/latest)
[![Experimental](https://img.shields.io/github/actions/workflow/status/liolu/nds-game-studio/experimental.yml?branch=experimental&label=experimental)](https://github.com/liolu/nds-game-studio/releases/tag/experimental)
![Windows | macOS | Linux](https://img.shields.io/badge/Windows%20%7C%20macOS%20%7C%20Linux-2b2f3a)
![Rust](https://img.shields.io/badge/Rust-Bevy%200.20-b7410e?logo=rust)

<img src="docs/media/native-grid.gif" alt="Ten DS games running natively" width="100%">

<sub>Super Mario 64 DS, Tom and Jerry Tales, Lego Star Wars II, Zoo Keeper, The Sims 2, WarioWare D.I.Y.,
Rayman Raving Rabbids, Dragon Quest Monsters Joker 2 Pro, Pokémon Mystery Dungeon: all native, no emulator.</sub>

[Download](#download) · [What it does](#what-it-does) · [Controls](#controls) · [Documentation](#documentation)

</div>

---

## What it does

<table>
<tr>
<td width="50%" valign="top">

### Play natively

One click on **Play**: the launcher builds the game's native module from **your** rom, then runs it in its
window. No emulation: the game's ARM code is translated to C and runs on the nitro-pc runtime.

<img src="docs/media/play-native-in-app.gif" alt="Launching WarioWare D.I.Y. natively from the launcher">

</td>
<td width="50%" valign="top">

### A polished library

Box art, folders, favorites, search (Ctrl+F) by name, publisher, year, genre, tags...
One-click sorting, grid or list view, and the decompilation progress of every game.

<img src="docs/media/library.gif" alt="The game library">

</td>
</tr>
<tr>
<td width="50%" valign="top">

### The jukebox

All the music of your games, read straight from the roms: one album per game, a mix,
liked tracks, playlists, and an equalizer that plays every track at the same volume.

<img src="docs/media/jukebox.gif" alt="The jukebox">

</td>
<td width="50%" valign="top">

### 3D assets (F6)

Models, textures, sprites, animations, sounds, videos, texts: hundreds of formats read from the rom,
nothing to extract. 3D models turn with the mouse, animations play.

<img src="docs/media/assets-3d.gif" alt="The 3D models of Dragon Quest Monsters Joker 2 Pro">

</td>
</tr>
</table>

And also:

- **Two screens, your way**: together in one window, or the bottom screen detached (Alt + drag);
  DS 4:3, 16:9, 16:10 or fill; HD rendering (MSAA x4) or pixel.
- **Controllers**: Xbox, PlayStation, Switch Pro, Joy-Con, 8BitDo..., with a drawing of the controller that lights up.
- **Mods**: the Modding page of each game, export/import of the game's images, sounds, videos and texts.
- **Saves** per game, written safely (temporary file + `.bak`), listed in Options.
- **Live code** (F5): edit, and the studio rebuilds and restarts in the same place.
- Built-in **updates**, stable or experimental channel.

## Download

1. Get the installer for your system from the [latest release](https://github.com/liolu/nds-game-studio/releases/latest)
   (or the [experimental](https://github.com/liolu/nds-game-studio/releases/tag/experimental) pre-release for the
   latest changes). On Mac, see [Installing on macOS](#installing-on-macos).
2. Drag your DS roms (`.nds`, `.dsi`) into the window, or pick them with **Add games**.
3. Open a game, **Play**.

> **No rom is provided** and native modules are never published: they are built on your PC,
> from your own rom. The list of games that start is in [native/GAMES.md](native/GAMES.md);
> most of them are still **experimental** (they may crash or show nothing).

### Installing on macOS

The studio is not notarized by Apple: macOS blocks the first launch.

1. Download `nds-game-studio-installer-macos.zip` from the
   [latest release](https://github.com/liolu/nds-game-studio/releases/latest), then open it.
2. macOS refuses to open the installer. Go to System Settings > Privacy & Security, then
   "Open Anyway". Before macOS 15: right-click the application, then Open.
3. The installer puts the studio in `~/Games/Nds Game Studio` and creates `Nds Game Studio` in
   `~/Applications`. Roms go into the `rom` folder of that folder.

With the `...-macos.zip` zip instead of the installer, keep `NdsGameStudio.app` in its folder and
remove the quarantine first, otherwise macOS moves the application away from its files:

```bash
xattr -dr com.apple.quarantine "<zip folder>"
```

On Mac:

- native games are also built on Mac (Apple Silicon and Intel), but **this is experimental**: the launcher translates
  the rom with `clang`, which comes with the Xcode command line tools. If they are missing, the game page says so;
  install them with `xcode-select --install` (Xcode itself is not needed). The first module takes 30 s to
  1 min 30. Only Lego Star Wars II (AL7E) has been tried up to its title screen, without a window: the full path
  up to the launcher screen is not verified yet. Details in [native/README.md](native/README.md) (French);
- F1, F5, F6, F8 and F9 need the `fn` key, unless "Use F1, F2, etc. keys as standard function
  keys" is turned on in the keyboard settings;
- if something goes wrong, the log is `log/launcher.log` in the studio folder.

## Controls

| | Keyboard | Controller |
| --- | --- | --- |
| A / B / X / Y | X / Z / S / A | East / South / North / West |
| L / R | Q / W | shoulder buttons |
| Start / Select | Enter / Right Shift or Backspace | Start / Select |
| D-pad | arrow keys | D-pad or left stick |
| Stylus | left click on the bottom screen | |
| Back to the launcher | Esc | Start + Select |

QWERTY positions (on AZERTY: the same place). Shortcuts: **F1** Options, **F5** Code, **F6** Assets,
**F8** screen format, **F9** merge / split the screens.

---

## Documentation

<details>
<summary><b>Language</b></summary>

The interface is in English by default. **Options > Launcher > Language** switches it to French, right
away and without restarting; the choice is kept in `options.toml` (`language = "fr"`). The update window
follows this choice; the installer is in English, since no choice exists yet at that point.
A text is written where it is used, both languages side by side: `tr("Play", "Jouer")` or
`t!("{n} games", "{n} jeux")` (see `crates/engine/src/i18n.rs`).

</details>

<details>
<summary><b>The launcher</b></summary>

The studio window opens on the launcher, the user's game library.

- **Add a game**: drag a DS rom (`.nds`, `.dsi`) into the window, or pick one or more with the
  "Add games" button (the Windows, macOS or Linux file browser). It is copied into the `rom` folder,
  next to the launcher (dropping it into that folder yourself works too). The name, publisher and
  icon come from the rom. Without a rom, no game is shown: only a message that explains it.
- **Log**: `log/launcher.log`, next to the launcher (the previous run in `launcher.old.log`);
  attach it when something does not work.
- **On the left**: the logo, the 4-squares button (the view of all games) and the favorite games.
- **Games view**: grid, or list with the details (publisher, code, region, size).
  - **Folders**: drag a game onto a folder (or onto Back) to put it there.
  - **Search** (Ctrl+F): in every folder, by name, publisher, developer, year, genre, tags,
    region and code, ignoring accents.
  - **Sort**: name, publisher, developer, year, genre, tag, region, size, decompilation; a second click reverses.
    Year, genre and developer come from GameTDB, with the box art (same option). Tags are the user's own,
    set in the game's Settings.
- **Game page**: its picture, its name, the favorite star and four buttons for the lower area:
  - **Play**: builds and runs the game's native module from the rom (decompilation + runtime, no emulation).
    The page says how far the game goes (playability) and the decompilation progress;
  - **Modding**: the Assets window (F6) on this game's rom, the Code window (F5) and the mod tools;
  - **Description**: what the rom says;
  - **Settings**: the rom file, the roms folder, removing the game (two clicks, deletes the file).
- **Options**, always at the bottom right: the Options window (F1), with a Launcher page (view, roms
  folder, versions). Esc goes back to the games view.
- Favorites and view are kept in `%APPDATA%\Nds Game Studio\launcher.toml`.

</details>

<details>
<summary><b>The two screens</b></summary>

The screens are set while a game is running (the launcher fits in a single window).

- **Merged** (at startup): a single window shows the top screen and the bottom screen one
  under the other. It is a normal window: move it, snap it to half the screen,
  resize it from any edge, minimize it.
- **Split**: Alt + left click (or middle click) on the bottom screen, then drag. The bottom
  screen moves into its own window, which follows the mouse.
- **Merge**: drop the bottom screen window right under the top screen.
- **Merge button** in the title bar, next to "minimize": merges or splits. The title bar is
  drawn by the studio (drag to move, double-click to maximize, edges to resize).
- **F9** also merges or splits. **F8** changes the format: fill the window, 4:3 (DS), 16:9, 16:10.
  In wide formats, games show more on the sides.
- Closing one of the windows quits the studio.

</details>

<details>
<summary><b>Options (F1)</b></summary>

**F1**, the launcher's Options button or the three-lines button of the title bar opens the Options window:

- **Launcher**: games view, roms folder, version choice and updates.
- **Display**: format (fill, 4:3, 16:9, 16:10), merged or split screens, full screen,
  HD or pixel rendering.
- **Controllers**: the connected controllers and the recognized model, a drop-down list with every
  model (Xbox One/Series, Xbox 360, PS5 DualSense, PS4 DualShock 4, PS3 DualShock 3, Switch Pro,
  Joy-Con, 8BitDo SN30 Pro, generic) and a drawing of the chosen controller. A button pressed on the
  real controller lights up on the drawing (the sticks move) and its name is shown with the DS button
  it controls; clicking a button of the drawing shows it too.
- **Keyboard**: the keyboard key and controller button of each DS button.
- **Development**: automatic rebuild on / off, Code window.

Adding a controller: a `crates/engine/controllers/<id>.toml` file (format in
[FORMAT.md](crates/engine/controllers/FORMAT.md)), then add it to the list in `controllers.rs`.

</details>

<details>
<summary><b>Saves</b></summary>

- **Options**: kept from one run to the next in `%APPDATA%\Nds Game Studio\options.toml`
  (format, merge, full screen, rendering, automatic rebuild, chosen controller model, window
  position and size). "Reset options" button in Options > Display.
- **Games**: each game saves what it wants with the `GameSaves` resource
  (`saves.save("record", &value)`, `saves.load("record")`), in
  `%APPDATA%\Nds Game Studio\saves\<game>\<slot>.json`. Writing is safe (temporary file then
  rename) and the previous version is kept as `.bak`, read back if the file is damaged.
- **Options > Saves** lists the saves of every game (size, date), deletes them (two clicks)
  and opens the folder.

</details>

<details>
<summary><b>Live code editing</b></summary>

- **F5** opens the "Code" window: an editor for the files of the running game (one tab per
  file, mouse wheel to scroll, click to place the cursor, copy-paste). **Ctrl+S** (Cmd+S on Mac) saves.
  While typing, the game's keys do not react. A file changed by another editor is reloaded
  if there is no unsaved change.
- **Saving a file** of the game or the engine (in the Code window or another editor): the studio
  rebuilds in the background then restarts by itself on the same game, with the windows in the same
  place and the Code window reopened. If there is an error, it shows in red in the Code window
  and the game keeps running the old code.
- Works with the repository on the PC (local build), not in an installed version.

</details>

<details>
<summary><b>Game assets (F6)</b></summary>

**F6** (or Options > Development, or the Modding tab of a game) opens the "Assets" window: the
game files, to look at their 3D models and pictures and name the game's objects.

- The games are the launcher's roms (`rom` folder): everything is read **from the rom**, with no
  extraction and no working folder.
- The list gives the **path of each file in NitroFS** (the one the game code loads;
  `archive.narc#n` = n-th file of a NARC archive). Files are recognized by their signature (also when
  LZ77 compressed). Typing filters, Backspace / Esc clears, the mouse wheel scrolls. "Copy the path"
  puts it in the clipboard (to link it to the game's functions in DS Decomp Studio).
- **Grid**: the "Grid" button shows thumbnails instead of the list, drawn in the background. `.nanr` and
  `.nsbca` animations play in their thumbnail. Click = preview on the right, mouse wheel = scroll.
- **Animations**: `.nsbca` played on a model of the game with the same skeleton (arrows to change it; without a
  readable model in the rom, its details), `.nanr` played with their cells, tiles and palette.
- **Sounds**: `.sad` / `sadl` (IMA and Procyon ADPCM), and in `.sdat` archives the `STRM` music and `SWAR` sound
  banks (listed `sound_data.sdat#n` with their name): waveform and a button to listen. `SSEQ` / `SSAR` music and sound effects play
  through a small synthesizer with their `SBNK` instruments (a preview: no portamento nor volume modulation).
- **Videos** `.vx` (Actimagine), `.mods` (Mobiclip) and `.bik` (Bink): picture and sound, with the play button, and
  an animated thumbnail in the grid. A Bink without pictures (the Viva Piñata music) shows as a sound.
  The playback code is in `crates/video`, a port of FFmpeg and mobipeg, under LGPL 2.1 or later.
- **Fonts** `.nftr` (character sheet), **messages** `.bmg` (the game's texts).
- **Raw files** without a header, recognized by their extension: tiles `.nbfc`, palettes `.nbfp` / `.ntfp` / `.pal`,
  screens `.nbfs` / `.scr`. NITRO-CHARACTER source files `.ncg`, `.ncl`, `.nsc` open like the other pictures.
- **In-house engine** of Rayman Raving Rabbids 2, Battle of Giants and both Star Wars games (files without an
  extension): `LXET` / `TXET` textures with the palette they name, `TTLP` palettes, ` PMB` pictures, `GNAL` texts,
  3D models `GEOM` (without texture) and `MESH` (with).
- **Compression**: any file compressed by the DS BIOS (LZ77, RLE, Huffman) is decompressed, even when it is
  called `.bin`; a Nitro file inside opens normally. MySims: `NCG`, `NCL`, `NSC` open too.
- **Material animations** `.nsbta`, `.nsbtp`, `.nsbma`, `.nsbva`: their content.
- **`.z`** (Tom and Jerry): pictures, screens, textures and world meshes (with their textures, listed by the `.xof`);
  the rest (fonts, collisions) shows its bytes.
- **Tile sheets**: assembled by their screen when it is known (`.nscr` with the same name, LINK block, or the next
  screen in an archive without names); the Screen control goes back to the sheet. In an archive without names, the
  palette of an 8-bit sheet is the one that colors most of its pixels.
- **Raw `.bin`**: `*Tiles.bin`, `*Palette.bin` and the `.bin` of a `bg` folder are read as tiles and palettes, in
  gray if no palette has a close name.
- **Other pictures**: `.bmp`, `.bstga` (MySims), `.ntft` with its `.ntfp` palette (guessed size), `.plb` palettes.
- **Archives** `.zip`: the list of their files.
- **Others**: CRI `.adx` sounds; `.txt`, `.ini`... texts; `.lz` and `.cat` decompressed (their texts and bytes);
  `.srl` mini-roms (icon, title, and their files listed `game.srl#n`).
- **Nintendogs**: `.bncd` (cells) and `.bncl` (layout on the screen).
- **Offset tables**: a `.dat` or `.bin` that starts with a table is split into `file.dat#n`.
- **In-house files** (`.dat`, `.bnd`...): the Nitro files packed inside are listed `file.dat#n`. Any
  file that cannot be decoded (`.sb`, `.scripb`, `.pu`...) shows its texts (ASCII and Shift-JIS) and
  its bytes; the mouse wheel scrolls.
- **Formats of one game** (Harvest Moon DS, Castlevania, Children of Mana, Disgaea...) are read by a reader
  tied to that game, recognized by the rom code: other games are not affected. The list is in
  [PATCHNOTES.md](PATCHNOTES.md).
- Standard Nintendo formats: `.nsbmd` models in 3D (drag = rotate, right click = move,
  mouse wheel = zoom) with their textures (the file's own, or the `.nsbtx` that gives the most),
  `.nsbtx` textures, `.nclr` palettes, `.ncgr` / `.ncbr` tiles, `.nscr` screens, `.ncer` cells.
  The matching palette and tiles are guessed (same folder, closest name) and can be changed with the
  `<` `>` arrows.
- **rom.bin** (Lego Star Wars II, The Sims 2...): the files of the numbered archive, read and
  unpacked from the rom, are listed `rom.bin#n` ("rom.bin" filter). "Copy the path" then copies
  the number n alone, the DS Decomp Studio key (Data tab, "Archive (rom.bin)"). A model
  without textures takes the `.nsbtx` with the closest number that has them (arrows to change it, or
  "the model's own" = no texture). The coder specific to these games (kind 6) is rewritten in Rust
  (`crates/nitro/src/romarc.rs`), nothing to run.
- **Games menu**: top to bottom, with a search (type text, Enter = first result,
  Esc = close) and two percentages. *Extracted* = share of the data bytes readable file by
  file: not counted as extracted are a `rom.bin` that is not a file table, an unreadable `.narc`, and any
  big file (4 MB and more) with an unknown signature, like `Glob.bin`; sound and videos do not
  count. *Viewable* = share of the files (archive members included) the app can show.
- **Formats menu**: every extension of the games, with a mark: `[x]` viewable, `[~]` partly,
  `[!]` the test failed, `[ ]` not in the app. One file of each format of each game is
  really decoded to tell. Click = list only this format in the open game.
- These figures are computed in the background (once per rom) and kept in
  `assets_index.json`; a game is redone when its rom changes. Windowless test:
  `cargo run --release -p nds-engine --example asset_audit -- <roms folder> <output.tsv> [--fresh]`.
- Launch directly: `nds-game-studio --assets=<rom or title> --asset=<path>`.
- Format reading: the `crates/nitro` crate (the 3D reuses the code of
  [apicula](https://github.com/scurest/apicula), 0BSD license).

</details>

<details>
<summary><b>One engine for different games</b></summary>

Each game has a `game.toml` that says what it expects from the console:

| Key | Role |
| --- | --- |
| `game_code` | rom code of this game (`AQIE`): the launcher's Play button starts this game for that rom, which it receives in `ActiveRom` |
| `screens.main` | screen of the main engine (`top` / `bottom`), swappable in game |
| `screens.render` | `hd` (default, maximum quality) or `pixel` (256x192 scaled up, retro look) |
| `screens.main_mode` / `sub_mode` | `2d` or `3d` for each engine (3D with 2D on top) |
| `screens.aspect` | forced format (`4:3`, `16:9`, `16:10`, `fill`); without it, the one chosen with F8 |
| `screens.scale`, `screens.gap` | forced window size (otherwise the player's), gap between merged screens |
| `screens.main_clear` / `sub_clear` | background color |
| `input.touch`, `input.keys` | stylus used, remapped keys |
| `timing.fps` | logic rate (`FixedUpdate`) |

Adding a game module: a folder in `app/src/games/` with `game.toml` and a plugin that calls
`app.add_ds_game(include_str!("game.toml"), setup)`, then add it in `main.rs`.

</details>

<details>
<summary><b>Build and run</b></summary>

```bash
build.cmd
```

```bash
run.cmd
```

`run.cmd <id>` starts a registered game directly. On Linux/macOS: `./run.sh`.

</details>

<details>
<summary><b>Versions and updates</b></summary>

The update system comes from SpaceSpore: `tools/launcher` (egui window), `tools/updater`,
`tools/installer`, `tools/common`. If there is nothing to install, `tools/launcher` opens the
studio right away; to choose a version: Options > Launcher (it reopens with `--versions`).

- **`experimental`** branch: work happens here. Every push builds Windows/Linux/macOS and updates
  the `experimental` pre-release (build number). The launcher offers it in "Experimental" mode.
- **`stable`** branch: to publish, merge `experimental` into `stable`. CI creates the
  `vX.Y.Z` release (zips, installers, `version.json`).
- Version number: only `[workspace.package] version` in `Cargo.toml`. If that version
  already exists, CI bumps the last digit.

</details>

<details>
<summary><b>Coming later</b></summary>

The [future/](future/README.md) folder (French) lists the planned features, for example
[multiplayer](future/multijoueur.md) over local network and the Internet, like in SpaceSpore.

</details>
