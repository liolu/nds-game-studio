//! Formats propres à un jeu : le code du jeu (en-tête de la rom) choisit son module de `nds_nitro`, qui dit la sorte de
//! chaque fichier (`classify`) et le décode (`decode`). Les sortes `House*` ne servent qu'ici : une devinette pour un jeu
//! ne change jamais les autres jeux.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use nds_nitro::{callofduty as cod, castlevania, childrenofmana as com, decompress_any, dementium as dem, disgaea as dsg, etrian, fairytail as ft, harvestmoon as hm, ratatouille as rat, ratatouille_hsa as hsa, Kind};

use super::{read_entry, sheet_wide, Choices, Decoded, Entry};
use crate::i18n::{t, tr};

/// Le code de jeu d'une rom (4 lettres à 0x0C).
pub fn game_code(rom: &[u8]) -> String {
    rom.get(0x0C..0x10).map(|c| String::from_utf8_lossy(c).into_owned()).unwrap_or_default()
}

fn code_of_file(rom: &Path) -> String {
    use std::io::Read;
    let mut head = [0u8; 16];
    match std::fs::File::open(rom).and_then(|mut f| f.read_exact(&mut head)) {
        Ok(()) => game_code(&head),
        Err(_) => String::new(),
    }
}

/// Castlevania: Order of Ecclesia, toutes régions.
fn is_ecclesia(code: &str) -> bool {
    code.starts_with("YR9")
}

/// Children of Mana, toutes régions.
fn is_children_of_mana(code: &str) -> bool {
    code.starts_with("ASE")
}

/// Ratatouille, toutes régions.
fn is_ratatouille(code: &str) -> bool {
    code.starts_with("ALW")
}

/// Harvest Moon DS, toutes régions.
fn is_harvest_moon(code: &str) -> bool {
    code.starts_with("ABC")
}

/// Les fichiers de sprites de Harvest Moon DS (blocs mis bout à bout, `hm::chara_sets`).
const HM_SPRITES: [&str; 6] = ["chara/character.bin", "chara/animal.bin", "chara/enemy.bin", "chara/boy.bin", "chara/extrachar.bin", "item/break.bin"];
/// Les paquets à table d'adresses dont on sait lire les éléments.
const HM_PACKS: [&str; 8] = ["cons_bg", "cons_obj", "farm_build", "sconmap", "title", "television", "font.bin", "mapextra"];

/// Ce que contient un fichier de Harvest Moon DS : (début, fin) de chaque morceau et sa sorte ; vide sinon.
fn hm_members(path: &str, data: &[u8]) -> Vec<(usize, usize, Kind)> {
    let lower = path.to_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    if HM_SPRITES.contains(&lower.as_str()) {
        return hm::chara_sets(data).into_iter().map(|(a, b)| (a, b, Kind::HouseFrames)).collect();
    }
    if lower == "console/face.bin" {
        let n = hm::face_count(data);
        return (0..n).map(|i| (i, i + 1, Kind::HouseImage)).collect();
    }
    if lower == "map/map.bin" {
        // Une carte par élément ; l'adresse 0 marque un élément vide
        return (0..hm::map_count(data))
            .map(|i| (0, data.len(), if data.get(4 * i..4 * i + 4).is_some_and(|w| w != [0; 4]) { Kind::HouseImage } else { Kind::EmptySlot }))
            .collect();
    }
    if HM_PACKS.iter().any(|p| name.starts_with(p)) {
        if let Some(members) = hm::pack_members(data) {
            // Un élément dont on ne sait pas encore assembler les parties reste en octets
            return members.iter().enumerate().map(|(i, parts)| (parts.first().map_or(0, |p| p.0), parts.last().map_or(0, |p| p.1), if hm::pack_images(data, i).is_some() { Kind::HouseImage } else { Kind::Other })).collect();
        }
    }
    Vec::new()
}

/// Dementium II, toutes régions.
fn is_dementium(code: &str) -> bool {
    code.starts_with("BDE")
}

/// La sorte des fichiers propres au jeu ; les autres gardent la leur. `rom` : toute la rom, pour découper des fichiers
/// en morceaux.
pub fn classify(code: &str, rom: &[u8], entries: &mut Vec<Entry>) {
    if is_cod_defiance(code) {
        cod_classify(entries);
    }
    if is_disgaea(code) {
        disgaea_classify(entries);
    }
    if is_fairy_tail(code) {
        fairy_classify(entries);
    }
    if is_etrian3(code) {
        etrian_classify(entries);
    }
    if is_dementium(code) {
        // Les textures traduites (panneaux) sont dans les mini-roms de langue `en.srl`, `fr.srl`... : elles comptent aussi
        for e in entries.iter_mut() {
            e.kind = match e.format().as_str() {
                "tex" => Kind::HouseImage,
                "msh" | "anm" | "scn" | "col" if e.member.is_none() => Kind::HouseModel,
                "msa" if e.member.is_none() => Kind::HouseFrames,
                "uva" if e.member.is_none() => Kind::HouseData,
                _ => continue,
            };
        }
    }
    if is_harvest_moon(code) {
        let mut added = Vec::new();
        let mut split = Vec::new();
        for e in entries.iter_mut().filter(|e| e.member.is_none()) {
            let lower = e.path.to_lowercase();
            if lower.ends_with(".sadl") {
                e.kind = Kind::HouseSound;
                continue;
            }
            if lower.ends_with(".sarc") || lower == "map/dropdata.bin" || (lower.starts_with("message/itemmsg") && lower.ends_with(".bin")) {
                e.kind = Kind::HouseText;
                continue;
            }
            if lower == "effect/effect.bin" || lower == "item/item.bin" {
                e.kind = Kind::HouseImage;
                continue;
            }
            let Some(data) = rom.get(e.span.0..e.span.1) else { continue };
            let members = hm_members(&e.path, data);
            if members.is_empty() {
                continue;
            }
            e.kind = Kind::HouseText;
            split.push(e.path.clone());
            for (n, (start, end, kind)) in members.into_iter().enumerate() {
                // Les visages se lisent dans tout le fichier : le morceau ne sert qu'à le compter
                let member = if lower == "console/face.bin" { (0, data.len()) } else { (start, end) };
                added.push(Entry { path: format!("{}#{n}", e.path), member_name: Some(format!("{n:03}.bin")), rom: e.rom.clone(), span: e.span, member: Some(member), kind, size: member.1 - member.0, dir: e.path.clone(), stem: String::new(), rom_index: None });
            }
        }
        // Les anciens morceaux devinés de ces fichiers (« palette + tuiles ») étaient faux ; dans les autres fichiers
        // du jeu cette devinette ne donne que du bruit aussi
        entries.retain(|e| e.member.is_none() || !split.contains(&e.dir));
        for e in entries.iter_mut().filter(|e| e.kind == Kind::PaletteTiles) {
            e.kind = Kind::Other;
        }
        entries.extend(added);
    }
    if is_ratatouille(code) {
        let textures: std::collections::HashSet<String> = entries.iter().filter(|e| e.format() == "tex").map(|e| e.path.to_lowercase()).collect();
        for e in entries.iter_mut().filter(|e| e.member.is_none()) {
            e.kind = match e.format().as_str() {
                "tex" => Kind::HouseImage,
                // Une palette se montre sur sa texture ; celles des polices `.sts` restent des palettes
                "pal" if ratatouille_texture(&e.path, &textures).is_some() => Kind::HouseImage,
                "hsg" => Kind::HouseModel,
                "brs" | "bts" => Kind::HouseImage,
                "ani" | "hsa" => Kind::HouseFrames,
                "fnt" | "sts" => Kind::HouseImage,
                "hat" => Kind::HouseText,
                "ass" => Kind::HouseText,
                "tc" => Kind::HouseData,
                "bin" if read_entry(e).ok().and_then(|b| rat::strtab_text(&b)).is_some() => Kind::HouseText,
                _ => continue,
            };
        }
    }
    if is_children_of_mana(code) {
        for e in entries.iter_mut().filter(|e| e.member.is_none()) {
            e.kind = match e.format().as_str() {
                "ntft" | "nst" => Kind::HouseImage,
                "npap" | "nsbtp" | "nsbma" | "nsbva" => Kind::HouseFrames,
                _ => continue,
            };
        }
    }
    if is_ecclesia(code) {
        for e in entries.iter_mut().filter(|e| e.member.is_none()) {
            let path = e.path.to_lowercase();
            let top = path.split('/').next().unwrap_or("");
            e.kind = match (top, e.format().as_str()) {
                ("sc" | "sc2" | "bc", "dat") => Kind::HouseImage,
                ("so", "dat") => Kind::HouseFrames,
                ("jnt", "jnt") => Kind::HouseFrames,
                _ => continue,
            };
        }
    }
}

/// L'index de Castlevania (pages, palettes, sprites trouvés dans le programme), lu une fois par rom.
fn ecclesia_index(rom: &Path) -> Result<Arc<castlevania::CvIndex>, String> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Arc<castlevania::CvIndex>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(index) = cache.lock().unwrap().get(rom) {
        return Ok(index.clone());
    }
    let bytes = std::fs::read(rom).map_err(|e| e.to_string())?;
    let index = Arc::new(castlevania::index(&bytes).ok_or(tr("the game's file table was not found", "table des fichiers du jeu introuvable"))?);
    cache.lock().unwrap().insert(rom.to_path_buf(), index.clone());
    Ok(index)
}

/// Un autre fichier du NitroFS de la même rom, par son chemin.
fn load_by_path(entries: &[Entry], path: &str) -> Option<Vec<u8>> {
    let wanted = path.trim_start_matches('/');
    let e = entries.iter().find(|e| e.member.is_none() && e.path.eq_ignore_ascii_case(wanted))?;
    read_entry(e).ok()
}

pub fn decode(entries: &[Entry], sel: usize, _c: &mut Choices, bytes: &[u8]) -> Result<Decoded, String> {
    let entry = &entries[sel];
    let code = code_of_file(&entry.rom);
    let unknown = || t!("no reader for this file in game {}", "pas de lecteur pour ce fichier dans le jeu {}", code);
    // Règles générales, tous les jeux : image TGA, bannière de jeu DS
    if entry.kind == Kind::HouseImage {
        if let Some(rgba) = nds_nitro::generic::tga(bytes) {
            return Ok(Decoded::Image { info: t!("TGA image {}x{}", "image TGA {}x{}", rgba.width, rgba.height), rgba });
        }
        if let Some((rgba, titles)) = nds_nitro::generic::banner(bytes) {
            let title = titles.first().map(|t| t.replace('\n', " ")).unwrap_or_default();
            return Ok(Decoded::Image { info: t!("DS banner: {}", "banniere DS : {}", title), rgba });
        }
    }
    if is_etrian3(&code) {
        return etrian_decode(entries, sel, bytes);
    }
    if is_cod_defiance(&code) {
        return cod_decode(entries, sel, bytes);
    }
    if is_fairy_tail(&code) {
        return fairy_decode(entries, sel, _c, bytes);
    }
    if is_disgaea(&code) {
        return disgaea_decode(entries, sel, _c, bytes);
    }
    if is_dementium(&code) {
        return dementium_decode(entries, sel, bytes);
    }
    if is_harvest_moon(&code) {
        return hm_decode(entries, sel, _c);
    }
    if is_children_of_mana(&code) {
        return mana_decode(entries, sel, bytes);
    }
    if is_ratatouille(&code) {
        return ratatouille_decode(entries, sel, bytes);
    }
    if is_ecclesia(&code) {
        let path = entry.path.as_str();
        if entry.format() == "jnt" {
            let lines = castlevania::skeleton_text(bytes).unwrap_or_default();
            return match castlevania::skeleton_frames(bytes) {
                Some(frames) => Ok(Decoded::Frames { info: t!("boss skeleton, {} poses (joints only)", "squelette de boss, {} poses (articulations seules)", frames.len()), frames }),
                None if !lines.is_empty() => Ok(Decoded::Text { lines, info: tr("boss skeleton", "squelette de boss").into() }),
                None => Err(tr("unreadable skeleton", "squelette illisible").into()),
            };
        }
        let index = ecclesia_index(&entry.rom)?;
        if entry.kind == Kind::HouseFrames {
            let frames = castlevania::sprite_frames(&index, path, bytes, &|p| load_by_path(entries, p)).ok_or(tr("unreadable sprite", "sprite illisible"))?;
            let colored = index.sprites.get(path).is_some_and(|s| s.colors.is_some());
            let info = t!("sprite, {} frames{}", "sprite, {} images{}", frames.len(), if colored { "" } else { tr(", palette not found: grey", ", palette introuvable : gris") });
            return Ok(Decoded::Frames { frames, info });
        }
        let rgba = castlevania::render_page(&index, path, bytes).ok_or(tr("page not in the game's table", "page absente de la table du jeu"))?;
        let colored = index.palettes.contains_key(path);
        let info = t!("graphics page {}x{}{}", "page graphique {}x{}{}", rgba.width, rgba.height, if colored { "" } else { tr(", palette not found: grey", ", palette introuvable : gris") });
        return Ok(Decoded::Image { rgba, info });
    }
    Err(unknown())
}

/// Children of Mana : les tables d'effets (taille et format des `.ntft`) et, pour chaque nom de texture, les
/// `.nsbtx` / `.nsbmd` qui l'ont ; lus une fois par rom.
struct ManaIndex {
    effects: Vec<com::EffectTexture>,
    textures: HashMap<String, Vec<String>>,
}

fn mana_index(entries: &[Entry]) -> Arc<ManaIndex> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Arc<ManaIndex>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let rom = entries.first().map(|e| e.rom.clone()).unwrap_or_default();
    if let Some(index) = cache.lock().unwrap().get(&rom) {
        return index.clone();
    }
    let effects = com::effect_textures(&load_by_path(entries, "EffectParameter.dpk").unwrap_or_default(), &load_by_path(entries, "MultiEffectParameter.dpk").unwrap_or_default());
    let mut textures: HashMap<String, Vec<String>> = HashMap::new();
    for e in entries.iter().filter(|e| e.member.is_none() && matches!(e.format().as_str(), "nsbtx" | "nsbmd")) {
        if let Ok(bytes) = read_entry(e) {
            for name in com::texture_names(&bytes) {
                textures.entry(name).or_default().push(e.path.clone());
            }
        }
    }
    let index = Arc::new(ManaIndex { effects, textures });
    cache.lock().unwrap().insert(rom, index.clone());
    index
}

fn mana_decode(entries: &[Entry], sel: usize, bytes: &[u8]) -> Result<Decoded, String> {
    let entry = &entries[sel];
    let index = mana_index(entries);
    let path = entry.path.as_str();
    let stem = path.rsplit_once('.').map_or(path, |(s, _)| s);
    let name = stem.rsplit('/').next().unwrap_or(stem);
    let get = |p: &str| load_by_path(entries, p);
    let effect = |f: &dyn Fn(&com::EffectTexture) -> bool| index.effects.iter().find(|e| f(e)).cloned();
    match entry.format().as_str() {
        "ntft" => {
            let palette_name = effect(&|e| e.texture.eq_ignore_ascii_case(name) && !e.palette.is_empty()).map(|e| e.palette);
            let palette = get(&format!("{stem}.ntfp")).or_else(|| palette_name.and_then(|p| get(&format!("{p}.ntfp"))));
            let (info, known) = com::ntft_info(stem, bytes.len(), palette.as_ref().map_or(0, Vec::len), get(&format!("{stem}.nst")).as_deref(), &index.effects);
            let rgba = match palette {
                Some(p) => com::render_ntft(bytes, &p, info)?,
                None => {
                    let anim = effect(&|e| e.texture.eq_ignore_ascii_case(name) && !e.palette_anim.is_empty()).and_then(|e| get(&format!("{}.npap", e.palette_anim)));
                    let frames = com::render_npap(bytes, &anim.ok_or(tr("no palette found", "aucune palette trouvee"))?, info)?;
                    frames.into_iter().next().map(|f| f.0).ok_or(tr("no palette found", "aucune palette trouvee"))?
                }
            };
            let how = if known { tr("size from the game's tables", "taille donnee par les tables du jeu") } else { tr("size guessed", "taille devinee") };
            Ok(Decoded::Image { info: format!("{}x{}, format {}, {how}", info.width, info.height, info.format), rgba })
        }
        "nst" => {
            let (info, data) = com::nst_info(bytes).ok_or(tr("unreadable header", "en-tete illisible"))?;
            let palette = get(&format!("{stem}.ntfp")).ok_or(tr("no palette (.ntfp) found", "aucune palette (.ntfp) trouvee"))?;
            let rgba = com::render_ntft(data, &palette, info)?;
            Ok(Decoded::Image { info: format!("{}x{}, format {}", info.width, info.height, info.format), rgba })
        }
        "npap" => {
            let e = effect(&|e| e.palette_anim.eq_ignore_ascii_case(name)).ok_or(tr("no texture uses this palette animation", "aucune texture n'utilise cette animation de palette"))?;
            let ntft = get(&format!("{}.ntft", e.texture)).ok_or(tr("its texture is missing", "sa texture manque"))?;
            let info = com::effect_info(&e.texture, ntft.len(), &index.effects).unwrap_or(e.info);
            let frames = com::render_npap(&ntft, bytes, info)?;
            Ok(Decoded::Frames { info: t!("palette animation of {}, {} palettes", "animation de palette de {}, {} palettes", e.texture, frames.len()), frames })
        }
        format => {
            // Animations Nitro : textures (BTP0), couleurs (BMA0) ou visibilité (BVA0), jouées sur le modèle du même nom
            let model = get(&format!("{stem}.nsbmd"));
            let own_textures = get(&format!("{stem}.nsbtx"));
            let borrowed = |names: Vec<String>, skip: &str| -> Vec<Vec<u8>> {
                let mut paths: Vec<String> = names.iter().filter_map(|n| index.textures.get(n).and_then(|v| v.iter().find(|p| !p.eq_ignore_ascii_case(skip)).cloned())).collect();
                paths.sort();
                paths.dedup();
                paths.iter().filter_map(|p| get(p)).collect()
            };
            let (frames, lines) = if format == "nsbtp" {
                let mut libs: Vec<Vec<u8>> = own_textures.into_iter().chain(model).collect();
                let own: Vec<String> = libs.iter().flat_map(|l| com::texture_names(l)).collect();
                libs.extend(borrowed(com::btp_texture_names(bytes).into_iter().filter(|n| !own.contains(n)).collect(), ""));
                let refs: Vec<&[u8]> = libs.iter().map(Vec::as_slice).collect();
                (com::render_btp(bytes, &refs), com::btp_text(bytes))
            } else {
                let model = model.ok_or(tr("no model (.nsbmd) with the same name", "aucun modele (.nsbmd) du meme nom"))?;
                let mut libs: Vec<Vec<u8>> = own_textures.into_iter().collect();
                let refs: Vec<&[u8]> = libs.iter().map(Vec::as_slice).collect();
                let missing = com::missing_textures(&model, &refs);
                libs.extend(borrowed(missing, &format!("{stem}.nsbmd")));
                let refs: Vec<&[u8]> = libs.iter().map(Vec::as_slice).collect();
                if format == "nsbma" {
                    (com::render_bma(bytes, &model, &refs, 256, 24), com::bma_text(bytes))
                } else {
                    (com::render_bva(bytes, &model, &refs, 256, 24), com::bva_text(bytes))
                }
            };
            match frames {
                Ok(frames) if !frames.is_empty() => Ok(Decoded::Frames { info: t!("{} frames played on the model", "{} images jouees sur le modele", frames.len()), frames }),
                _ if !lines.is_empty() => Ok(Decoded::Text { lines, info: tr("animation tracks", "pistes de l'animation").into() }),
                Ok(_) => Err(tr("empty animation", "animation vide").into()),
                Err(e) => Err(e),
            }
        }
    }
}

/// La texture d'une palette de Ratatouille (même nom, ou palette de rechange d'une texture du dossier).
fn ratatouille_texture(pal_path: &str, textures: &std::collections::HashSet<String>) -> Option<String> {
    let dir = pal_path.rsplit_once('/').map_or("", |(d, _)| d).to_lowercase();
    let names: Vec<&str> = textures.iter().filter_map(|t| t.strip_prefix(&format!("{dir}/"))).filter(|n| !n.contains('/')).collect();
    rat::texture_for_palette(&pal_path.to_lowercase(), &names).filter(|t| textures.contains(&t.to_lowercase()))
}

fn ratatouille_decode(entries: &[Entry], sel: usize, bytes: &[u8]) -> Result<Decoded, String> {
    let entry = &entries[sel];
    let path = entry.path.as_str();
    let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
    let get = |p: &str| load_by_path(entries, p);
    let text = |lines: Option<Vec<String>>, info: String| lines.filter(|l| !l.is_empty()).map(|lines| Decoded::Text { lines, info }).ok_or_else(|| tr("unreadable file", "fichier illisible").to_string());
    match entry.format().as_str() {
        "tex" => {
            let palette = rat::palette_paths(path).iter().find_map(|p| get(p));
            let rgba = rat::render_tex(bytes, palette.as_deref()).ok_or(tr("unreadable texture", "texture illisible"))?;
            let format = rat::tex_info(&rat::unpack(bytes)).map_or(0, |i| i.format);
            let grey = if palette.is_none() { tr(", no palette: grey", ", sans palette : gris") } else { "" };
            Ok(Decoded::Image { info: t!("texture {}x{}, DS format {}{grey}", "texture {}x{}, format DS {}{grey}", rgba.width, rgba.height, format), rgba })
        }
        "pal" => {
            let textures: std::collections::HashSet<String> = entries.iter().filter(|e| e.format() == "tex").map(|e| e.path.to_lowercase()).collect();
            let texture = ratatouille_texture(path, &textures).ok_or(tr("no texture for this palette", "aucune texture pour cette palette"))?;
            let tex = get(&texture).ok_or(tr("texture missing", "texture absente"))?;
            let rgba = rat::render_tex(&tex, Some(bytes)).ok_or(tr("unreadable texture", "texture illisible"))?;
            let name = texture.rsplit('/').next().unwrap_or(&texture).to_string();
            Ok(Decoded::Image { info: t!("palette shown on {}", "palette montree sur {}", name), rgba })
        }
        "hsg" => {
            let name = path.rsplit('/').next().unwrap_or(path);
            let mut textured = 0;
            let model = rat::read_hsg(bytes, name, |tex, pal| {
                // Une texture animée (.ani) : sa première image
                let image = if tex.to_lowercase().ends_with(".ani") { rat::ani_texture(&get(&format!("{dir}/{tex}"))?) } else { rat::render_tex(&get(&format!("{dir}/{tex}"))?, get(&format!("{dir}/{pal}")).as_deref()) };
                textured += usize::from(image.is_some());
                image
            })
            .ok_or(tr("unreadable scene", "scene illisible"))?;
            Ok(Decoded::Model { model, own_textures: textured })
        }
        "brs" => {
            let tiles = rat::brs_tiles_paths(path, bytes).iter().find_map(|p| get(p)).ok_or(tr("its .bts (brushes) was not found", "son .bts (pinceaux) est introuvable"))?;
            if let Some(frames) = rat::brs_frames(bytes, &tiles).filter(|f| !f.is_empty()) {
                return Ok(Decoded::Frames { info: t!("animated screen built from brushes, {} images", "ecran anime fait de pinceaux, {} images", frames.len()), frames });
            }
            let rgba = rat::render_brs(bytes, &tiles).ok_or(tr("this screen layout is not read yet", "cette disposition d'ecran n'est pas encore lue"))?;
            Ok(Decoded::Image { info: t!("screen {}x{} built from brushes", "ecran {}x{} fait de pinceaux", rgba.width, rgba.height), rgba })
        }
        "bts" => {
            // Les couleurs sont dans un .brs du même dossier qui se sert de ces pinceaux
            let me = path.to_lowercase();
            let brs = entries.iter().filter(|e| e.member.is_none() && e.format() == "brs" && e.dir == entry.dir).find_map(|e| {
                let b = read_entry(e).ok()?;
                rat::brs_tiles_paths(&e.path, &b).iter().any(|p| p.trim_start_matches('/').eq_ignore_ascii_case(&me)).then_some(b)
            });
            let rgba = rat::render_bts(bytes, brs.as_deref()).ok_or(tr("this brush bank is not read yet", "cette reserve de pinceaux n'est pas encore lue"))?;
            let grey = if brs.is_none() { tr(", no screen uses it here: grey", ", aucun ecran ne s'en sert ici : gris") } else { "" };
            Ok(Decoded::Image { info: t!("brushes (64x64 pieces of screens){grey}", "pinceaux (morceaux d'ecran 64x64){grey}"), rgba })
        }
        "hsa" => {
            let paths: Vec<&str> = entries.iter().filter(|e| e.member.is_none() && e.dir == entry.dir).map(|e| e.path.as_str()).collect();
            let (hat_path, hsg_path) = hsa::hsa_companions(path, &paths, |p| get(p)).ok_or(tr("no .hat lists this animation", "aucun .hat ne liste cette animation"))?;
            let (hat, hsg) = (get(&hat_path).unwrap_or_default(), get(&hsg_path).ok_or(tr("its model (.hsg) is missing", "son modele (.hsg) est absent"))?);
            let name = hsg_path.rsplit('/').next().unwrap_or(&hsg_path).to_string();
            let frames = hsa::hsa_frames(bytes, &hat, &hsg, &name, |tex, pal| {
                if tex.to_lowercase().ends_with(".ani") { rat::ani_texture(&get(&format!("{dir}/{tex}"))?) } else { rat::render_tex(&get(&format!("{dir}/{tex}"))?, get(&format!("{dir}/{pal}")).as_deref()) }
            }, 256)
            .filter(|f| !f.is_empty())
            .ok_or(tr("unreadable animation", "animation illisible"))?;
            Ok(Decoded::Frames { info: t!("skeleton animation of {}, {} images", "animation de squelette de {}, {} images", name, frames.len()), frames })
        }
        "fnt" => {
            let rgba = rat::fnt_sheet(bytes, &|p: &str| get(p)).ok_or(tr("unreadable font", "police illisible"))?;
            let n = rat::fnt_text(bytes).map_or(0, |l| l.len());
            Ok(Decoded::Image { info: t!("font, {} lines of metrics", "police, {} lignes de mesures", n), rgba })
        }
        "sts" => {
            // Les tuiles d'une police se montrent rangées comme dans la police ; sinon en vrac
            let font = rat::sts_fnt_path(path).and_then(|p| get(&p));
            if let Some(rgba) = font.as_deref().and_then(|f| rat::fnt_sheet(f, &|p: &str| get(p))) {
                return Ok(Decoded::Image { info: tr("font tiles, arranged as in their .fnt", "tuiles de police, rangees comme dans leur .fnt").into(), rgba });
            }
            let rgba = rat::render_sts(bytes, None).ok_or(tr("unreadable tiles", "tuiles illisibles"))?;
            Ok(Decoded::Image { info: tr("tiles, no palette: grey", "tuiles, sans palette : gris").into(), rgba })
        }
        "hat" => text(hsa::hat_text(bytes), tr("list of a model's animations and bones", "liste des animations et des os d'un modele").into()),
        "ani" => {
            let frames = rat::ani_frames(bytes, &|p: &str| get(p)).filter(|f| !f.is_empty()).ok_or(tr("unreadable animation", "animation illisible"))?;
            Ok(Decoded::Frames { info: t!("2D animation, {} images", "animation 2D, {} images", frames.len()), frames })
        }
        "ass" => text(rat::ass_text(bytes), tr("list of the level's assets", "liste des ressources du niveau").into()),
        "tc" => text(rat::tc_text(bytes), tr("collision: its counts (tables not decoded)", "collision : ses comptes (tables non decodees)").into()),
        _ => text(rat::strtab_text(bytes), tr("string table", "table de textes").into()),
    }
}

/// Le fichier entier d'où vient un morceau (tel que dans la rom).
fn whole_file(entry: &Entry) -> Result<Vec<u8>, String> {
    super::read_span(&entry.rom, entry.span)
}

fn member_index(entry: &Entry) -> usize {
    entry.path.rsplit_once('#').and_then(|(_, n)| n.parse().ok()).unwrap_or(0)
}

/// Les couleurs des sprites de Harvest Moon DS, prises dans cinq fichiers ; lues une fois par rom.
fn hm_colors(entries: &[Entry]) -> Arc<hm::ObjColors> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Arc<hm::ObjColors>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let rom = entries.first().map(|e| e.rom.clone()).unwrap_or_default();
    if let Some(colors) = cache.lock().unwrap().get(&rom) {
        return colors.clone();
    }
    let get = |p: &str| load_by_path(entries, p).unwrap_or_default();
    let colors = Arc::new(hm::obj_palettes(&get("chara/animal.bin"), &get("chara/character.bin"), &get("chara/enemy.bin"), &get("item/break.bin"), &get("effect/effect.bin")));
    cache.lock().unwrap().insert(rom, colors.clone());
    colors
}

fn hm_decode(entries: &[Entry], sel: usize, c: &mut Choices) -> Result<Decoded, String> {
    let entry = &entries[sel];
    let file = whole_file(entry)?;
    let lower = entry.path.to_lowercase();
    if entry.member.is_none() {
        if lower.ends_with(".sadl") {
            // Chaque nom de la liste désigne un son de sound_data.sdat : on joue celui choisi
            let sdat = super::unpacked(&load_by_path(entries, "sound/sound_data.sdat").unwrap_or_default());
            let playable = super::sdat_playable(&sdat);
            let named: Vec<(String, usize)> = hm::sadl_entries(&file, &sdat).into_iter().filter_map(|s| Some((s.name, s.play?))).collect();
            if !named.is_empty() {
                c.anims = named.len();
                c.anim = c.anim.min(c.anims - 1);
                let (name, n) = &named[c.anim];
                let extra = t!("{} ({} of {}), ", "{} ({} sur {}), ", name, c.anim + 1, c.anims);
                let sound = playable.get(*n).and_then(|f| super::sdat_sound(&sdat, f)).ok_or(tr("sound not playable", "son non jouable"))?;
                return Ok(super::audio(sound, extra));
            }
        }
        if lower == "effect/effect.bin" {
            let frames = hm::effect_frames(&file, &hm_colors(entries)).filter(|f| !f.is_empty()).ok_or(tr("unreadable effects", "effets illisibles"))?;
            return Ok(Decoded::Image { info: t!("{} effect images", "{} images d'effets", frames.len()), rgba: sheet_wide(&frames, 256) });
        }
        if lower == "item/item.bin" {
            let icons = hm::item_icons(&file).filter(|f| !f.is_empty()).ok_or(tr("unreadable icons", "icones illisibles"))?;
            return Ok(Decoded::Image { info: t!("{} item icons", "{} icones d'objets", icons.len()), rgba: sheet_wide(&icons, 256) });
        }
        if lower == "map/dropdata.bin" {
            let lines = hm::dropdata_lines(&file).ok_or(tr("unreadable table", "table illisible"))?;
            return Ok(Decoded::Text { lines, info: tr("where debris appears on the farm (zones and tables)", "ou les debris apparaissent sur la ferme (zones et tables)").into() });
        }
        if lower.ends_with(".sadl") || lower.ends_with(".sarc") {
            return Ok(Decoded::Text { lines: hm::sound_text(&file), info: tr("sound list used to build sound_data.sdat (text)", "liste des sons qui a servi a fabriquer sound_data.sdat (texte)").into() });
        }
        if lower.starts_with("message/itemmsg") {
            let lines = hm::message_lines(&file).ok_or(tr("unreadable message table", "table de messages illisible"))?;
            return Ok(Decoded::Text { info: t!("{} item texts", "{} textes d'objets", lines.len()), lines });
        }
        // Un fichier découpé : la liste de ses morceaux
        let parts: Vec<&Entry> = entries.iter().filter(|e| e.dir == entry.path).collect();
        let mut lines = vec![t!("{} parts, each one viewable in the list:", "{} morceaux, chacun regardable dans la liste :", parts.len())];
        lines.extend(parts.iter().map(|e| format!("  {}  {}", e.member_name.as_deref().unwrap_or(""), super::kind_text(e.kind))));
        return Ok(Decoded::Text { lines, info: tr("file cut into parts", "fichier decoupe en morceaux").into() });
    }
    let n = member_index(entry);
    let dir = entry.dir.to_lowercase();
    if HM_SPRITES.contains(&dir.as_str()) {
        let colors = if dir == "chara/boy.bin" {
            // Les couleurs du héros sont dans le programme du jeu (ARM9) : on ne lit que le début de la rom
            let header = super::read_span(&entry.rom, (0, 0x200))?;
            let word = |at: usize| header.get(at..at + 4).map_or(0, |w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]) as usize);
            let head = super::read_span(&entry.rom, (0, word(0x20) + word(0x2C)))?;
            hm::chara_colors_rom(&file, &hm_colors(entries), &head)
        } else {
            hm::chara_colors(&file, &hm_colors(entries))
        };
        let mut animations = hm::chara_animations(&file, n, &colors).ok_or(tr("unreadable sprite", "sprite illisible"))?;
        animations.retain(|a| !a.is_empty());
        if animations.is_empty() {
            let frames: Vec<(nds_nitro::Rgba, u16)> = hm::chara_frames(&file, n, &colors).unwrap_or_default().into_iter().map(|f| (f, 10)).collect();
            if frames.is_empty() {
                return Err(tr("sprite without image", "sprite sans image").into());
            }
            return Ok(Decoded::Frames { info: t!("sprite, {} images", "sprite, {} images", frames.len()), frames });
        }
        c.anims = animations.len();
        c.anim = c.anim.min(c.anims - 1);
        let frames = animations.swap_remove(c.anim);
        return Ok(Decoded::Frames { info: t!("sprite, {} animations, {} steps in this one", "sprite, {} animations, {} etapes dans celle-ci", c.anims, frames.len()), frames });
    }
    if dir == "map/map.bin" {
        let get = |p: &str| load_by_path(entries, p).unwrap_or_default();
        let rgba = hm::map_image(&file, n, &get("map/ground.bin"), &get("map/mapextra.bin")).ok_or(tr("unreadable map", "carte illisible"))?;
        let season = if n < 10 { tr(", outdoors (spring)", ", exterieur (printemps)") } else if n >= 79 { tr(", outdoors (winter)", ", exterieur (hiver)") } else { "" };
        return Ok(Decoded::Image { info: t!("map {}x{}{season}", "carte {}x{}{season}", rgba.width, rgba.height), rgba });
    }
    let images = if dir == "console/face.bin" { hm::face_images(&file, n) } else { hm::pack_images(&file, n) }.ok_or(tr("no image in this part", "aucune image dans ce morceau"))?;
    let info = if dir == "console/face.bin" { t!("face: its 6 expressions", "visage : ses 6 expressions") } else { t!("{} images", "{} images", images.len()) };
    Ok(Decoded::Image { rgba: sheet_wide(&images, 256), info })
}

/// Le fichier `tex/<nom>` de Dementium II : dans la rom, sinon dans la mini-rom de langue anglaise (`en.srl`).
fn dementium_texture(entries: &[Entry], name: &str) -> Option<Vec<u8>> {
    let path = format!("tex/{name}");
    if let Some(bytes) = load_by_path(entries, &path) {
        return Some(bytes);
    }
    let in_srl = |srl: &str| entries.iter().find(|e| e.dir.eq_ignore_ascii_case(srl) && e.member_name.as_deref().is_some_and(|n| n.trim_start_matches('/').eq_ignore_ascii_case(&path)));
    let e = in_srl("en.srl").or_else(|| entries.iter().find(|e| e.dir.to_lowercase().ends_with(".srl") && e.member_name.as_deref().is_some_and(|n| n.trim_start_matches('/').eq_ignore_ascii_case(&path))))?;
    read_entry(e).ok()
}

fn dementium_decode(entries: &[Entry], sel: usize, bytes: &[u8]) -> Result<Decoded, String> {
    let entry = &entries[sel];
    let name = entry.short_name().to_string();
    let mut texture = |n: &str| dementium_texture(entries, n);
    let model = |model: Result<nds_nitro::model3d::ModelOut, String>| model.map(|model| Decoded::Model { own_textures: model.materials.iter().filter(|m| m.texture.is_some()).count(), model });
    match entry.format().as_str() {
        "tex" => {
            let rgba = dem::read_tex(bytes).ok_or(tr("unreadable texture", "texture illisible"))?;
            Ok(Decoded::Image { info: format!("texture {}x{}", rgba.width, rgba.height), rgba })
        }
        "msh" => model(dem::read_msh(bytes, &name, &mut texture)),
        "scn" => model(dem::read_scn(&decompress_any(bytes).unwrap_or_else(|| bytes.to_vec()), &name, &mut texture)),
        "col" => model(dem::read_col(&decompress_any(bytes).unwrap_or_else(|| bytes.to_vec()), &name)),
        "anm" => {
            // Jouée sur le modèle que donnent les tables du jeu (même nombre d'os)
            for model_name in dem::anm_model_name(&name) {
                let Some(msh) = load_by_path(entries, &model_name) else { continue };
                let Some(animation) = dem::read_anm(bytes, &msh, &name) else { continue };
                let model = dem::read_msh(&msh, &model_name, &mut texture)?;
                return Ok(Decoded::Animated { model, animation });
            }
            Err(tr("no model with this skeleton found", "aucun modele avec ce squelette trouve").into())
        }
        "msa" => {
            let frames = dem::msa_frames(bytes).filter(|f| !f.is_empty()).ok_or(tr("unreadable colour animation", "animation de couleur illisible"))?;
            Ok(Decoded::Frames { info: t!("colour animation of the texture {}, {} frames", "animation de couleur de la texture {}, {} images", name.replace(".msa", ".tex"), frames.len()), frames })
        }
        _ => {
            let lines = dem::uva_lines(bytes).ok_or(tr("unreadable file", "fichier illisible"))?;
            Ok(Decoded::Text { lines, info: t!("texture scrolling of {} (values per frame)", "defilement de la texture {} (valeurs par image)", name.replace(".uva", ".tex")) })
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Disgaea DS
// ---------------------------------------------------------------------------------------------------------------

/// Disgaea DS, toutes régions.
fn is_disgaea(code: &str) -> bool {
    code.starts_with("CDG")
}

/// La sorte d'un fichier de Disgaea d'après son contenu (`table` : rangé dans `table.dat`).
fn disgaea_kind(data: &[u8], table: bool) -> Kind {
    if data.starts_with(b"IMY\0") || data.starts_with(b"MAP") {
        return Kind::HouseImage;
    }
    let kind = nds_nitro::sniff(data);
    if kind != Kind::Other {
        return kind;
    }
    // Fiches de `table.dat` et fichiers texte (démos de `demoDbg.dat`) ; les cartes et scripts binaires restent en octets
    let text = data.iter().filter(|&&b| b == b'\n' || b == b'\r' || b == b'\t' || (0x20..0x7f).contains(&b)).count();
    let lines = || if table { dsg::table_lines(data).unwrap_or_else(|| dsg::text_lines(data)) } else { Vec::new() };
    if (!data.is_empty() && text * 10 >= data.len() * 9) || !lines().is_empty() {
        return Kind::HouseText;
    }
    Kind::Other
}

/// Les archives `DSARC` (`.dat`) sont découpées en leurs fichiers ; personnages, images, tables et textes.
fn disgaea_classify(entries: &mut Vec<Entry>) {
    let mut added = Vec::new();
    for e in entries.iter_mut().filter(|e| e.member.is_none()) {
        let format = e.format();
        let Ok(data) = read_entry(e) else { continue };
        e.kind = match format.as_str() {
            "imy" | "mpb" => Kind::HouseImage,
            "amd" => Kind::HouseFrames,
            "amt" | "tbl" | "lst" => Kind::HouseText,
            "bin" if e.path.eq_ignore_ascii_case("chclut.bin") => Kind::HouseImage,
            // Banques d'images des personnages : montrées par les `.amd`
            "bin" if e.path.eq_ignore_ascii_case("sprts.bin") || e.path.eq_ignore_ascii_case("chtex.bin") => Kind::HouseData,
            "bin" | "fnt" if !dsg::text_lines(&data).is_empty() => Kind::HouseText,
            "dat" => match dsg::dsarc_entries(&data) {
                Some(members) => {
                    let table = e.path.eq_ignore_ascii_case("table.dat");
                    for (n, m) in members.iter().enumerate() {
                        let inner = decompress_any(&data[m.start..m.end]).unwrap_or_else(|| data[m.start..m.end].to_vec());
                        let stem = m.name.rsplit_once('.').map_or(m.name.as_str(), |(s, _)| s).to_string();
                        added.push(Entry { path: format!("{}#{n}", e.path), member_name: Some(m.name.clone()), rom: e.rom.clone(), span: e.span, member: Some((m.start, m.end)), kind: disgaea_kind(&inner, table), size: m.end - m.start, dir: e.path.clone(), stem, rom_index: None });
                    }
                    Kind::TableArchive
                }
                None if !dsg::text_lines(&data).is_empty() => Kind::HouseText,
                None => continue,
            },
            _ => continue,
        };
    }
    // Les anciens morceaux devinés dans les archives sont remplacés par leurs vrais fichiers
    let split: std::collections::HashSet<String> = added.iter().map(|e: &Entry| e.dir.clone()).collect();
    entries.retain(|e| e.member.is_none() || !split.contains(&e.dir));
    entries.extend(added);
}

fn disgaea_decode(entries: &[Entry], sel: usize, c: &mut Choices, bytes: &[u8]) -> Result<Decoded, String> {
    let entry = &entries[sel];
    let format = entry.format();
    if entry.kind == Kind::HouseData {
        let lines = vec![tr("Picture bank of the characters: each .amd (with its .amt) shows its animations with these pictures.", "Banque d'images des personnages : chaque .amd (avec son .amt) montre ses animations avec ces images.").to_string(), t!("{} bytes", "{} octets", bytes.len())];
        return Ok(Decoded::Text { lines, info: tr("character picture bank", "banque d'images des personnages").into() });
    }
    if entry.kind == Kind::HouseImage && format == "bin" {
        // chclut.bin : palettes de 16 couleurs, 16 par ligne
        let colors: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let (cell, per_row) = (4usize, 256usize);
        let (width, height) = (per_row * cell, colors.len().div_ceil(per_row) * cell);
        let mut data = vec![0u8; width * height * 4];
        for (i, &c) in colors.iter().enumerate() {
            let rgb = [(c & 31) * 255 / 31, (c >> 5 & 31) * 255 / 31, (c >> 10 & 31) * 255 / 31];
            let (x0, y0) = ((i % per_row) * cell, (i / per_row) * cell);
            for y in y0..y0 + cell {
                for x in x0..x0 + cell {
                    let d = (y * width + x) * 4;
                    data[d..d + 4].copy_from_slice(&[rgb[0] as u8, rgb[1] as u8, rgb[2] as u8, 255]);
                }
            }
        }
        let rgba = nds_nitro::Rgba { width: width as u32, height: height as u32, data };
        return Ok(Decoded::Image { rgba, info: t!("{} palettes of 16 colors, 16 per row", "{} palettes de 16 couleurs, 16 par ligne", colors.len() / 16) });
    }
    if entry.kind == Kind::HouseImage {
        let rgba = if bytes.starts_with(b"MAP") { dsg::read_mpb(bytes) } else { dsg::read_imy(bytes) };
        let rgba = rgba.ok_or(tr("unreadable image", "image illisible"))?;
        return Ok(Decoded::Image { info: t!("image {}x{}", "image {}x{}", rgba.width, rgba.height), rgba });
    }
    if format == "amd" {
        let stem = entry.path.trim_end_matches(".amd");
        let amt = load_by_path(entries, &format!("{stem}.amt")).ok_or(tr("no .amt with the same name", "pas de .amt du meme nom"))?;
        let sprts = load_by_path(entries, "sprts.bin").ok_or(tr("sprts.bin not found", "sprts.bin introuvable"))?;
        c.anims = dsg::amt_entries(&amt).map_or(0, |v| v.len());
        if c.anims == 0 {
            return Err(tr("character without animation", "personnage sans animation").into());
        }
        c.anim = c.anim.min(c.anims - 1);
        // L'animation 0 est souvent l'image « NO DATA » du jeu : on ouvre sur la première qui dessine quelque chose
        let index = if c.anim == 0 { dsg::chara_first_animation(bytes, &amt) } else { c.anim };
        let chtex = load_by_path(entries, "chtex.bin").unwrap_or_default();
        let chclut = load_by_path(entries, "chclut.bin").unwrap_or_default();
        let (id, frames, stats) = dsg::chara_animation_full(bytes, &amt, &sprts, &chtex, &chclut, index, None).ok_or(tr("unreadable animation", "animation illisible"))?;
        if frames.is_empty() {
            return Err(t!("animation {} has nothing to draw", "l'animation {} n'a rien a dessiner", id));
        }
        let note = if stats.skipped > 0 { t!(", {} parts not drawn", ", {} morceaux non dessines", stats.skipped) } else { String::new() };
        return Ok(Decoded::Frames { info: t!("character, {} animations, n° {} : {} steps{note}", "personnage, {} animations, n° {} : {} etapes{note}", c.anims, id, frames.len()), frames });
    }
    if format == "amt" {
        let list = dsg::amt_entries(bytes).ok_or(tr("unreadable animation index", "index d'animations illisible"))?;
        let mut lines = vec![t!("{} animations (the pictures are in the .amd of the same name)", "{} animations (les images sont dans le .amd du meme nom)", list.len())];
        lines.extend(list.iter().map(|a| format!("  n° {:5}  {:6} {}", a.id, a.size, tr("bytes", "octets"))));
        return Ok(Decoded::Text { lines, info: tr("animation index", "index d'animations").into() });
    }
    if format == "tbl" {
        let archive = load_by_path(entries, entry.path.trim_end_matches(".tbl"));
        let lines = dsg::tbl_lines(bytes, archive.as_deref()).ok_or(tr("unreadable table", "table illisible"))?;
        return Ok(Decoded::Text { lines, info: tr("sound number table", "table des n° de sons").into() });
    }
    let plain = bytes.iter().filter(|&&b| b == b'\n' || b == b'\r' || b == b'\t' || (0x20..0x7f).contains(&b)).count();
    if !bytes.is_empty() && plain * 10 >= bytes.len() * 9 {
        let lines: Vec<String> = String::from_utf8_lossy(bytes).lines().map(str::to_string).collect();
        return Ok(Decoded::Text { info: t!("text file, {} lines", "fichier texte, {} lignes", lines.len()), lines });
    }
    let lines = if entry.dir.eq_ignore_ascii_case("table.dat") { dsg::table_lines(bytes).unwrap_or_else(|| dsg::text_lines(bytes)) } else { dsg::text_lines(bytes) };
    if lines.is_empty() {
        return Err(tr("no readable text", "aucun texte lisible").into());
    }
    Ok(Decoded::Text { info: t!("{} lines of text", "{} lignes de texte", lines.len()), lines })
}

// ---------------------------------------------------------------------------------------------------------------
// Fairy Tail (Gekitotsu! Kardia Daiseidou)
// ---------------------------------------------------------------------------------------------------------------

/// Fairy Tail : Gekitotsu! Kardia Daiseidou (Japon).
fn is_fairy_tail(code: &str) -> bool {
    code.starts_with("TFT")
}

/// La sorte maison d'un membre d'archive de Fairy Tail d'après son étiquette.
fn fairy_kind(k: ft::Kind) -> Kind {
    match k {
        ft::Kind::Plt | ft::Kind::Img | ft::Kind::Scr | ft::Kind::Attr | ft::Kind::Font12 => Kind::HouseImage,
        ft::Kind::Pat | ft::Kind::Tim | ft::Kind::Ton => Kind::HouseFrames,
        ft::Kind::Data => Kind::HouseData,
        ft::Kind::End => Kind::EmptySlot,
    }
}

/// L'étiquette d'un membre, retrouvée par l'extension de son nom (`0012.img`).
fn fairy_tag(e: &Entry) -> ft::Kind {
    match e.format().as_str() {
        "plt" => ft::Kind::Plt,
        "img" => ft::Kind::Img,
        "scr" => ft::Kind::Scr,
        "pat" => ft::Kind::Pat,
        "tim" => ft::Kind::Tim,
        "ton" => ft::Kind::Ton,
        "attr" => ft::Kind::Attr,
        "fnt" => ft::Kind::Font12,
        "end" => ft::Kind::End,
        _ => ft::Kind::Data,
    }
}

/// Les archives `data/arcNNdat.bin` sont découpées en leurs membres (déballés de l'ECD), nommés par leur étiquette.
fn fairy_classify(entries: &mut Vec<Entry>) {
    let mut added = Vec::new();
    let mut split = std::collections::HashSet::new();
    for e in entries.iter_mut().filter(|e| e.member.is_none()) {
        let lower = e.path.to_lowercase();
        if lower == "izmfont.bin" {
            e.kind = Kind::HouseImage;
            continue;
        }
        if lower.starts_with("nds_") && lower.ends_with(".bin") {
            e.kind = Kind::HouseData;
            continue;
        }
        if !(lower.starts_with("data/arc") && lower.ends_with("dat.bin")) {
            continue;
        }
        let Ok(data) = whole_file(e) else { continue };
        let Some(ranges) = ft::split_arc(&data) else { continue };
        e.kind = Kind::TableArchive;
        split.insert(e.path.clone());
        for (n, &(start, end)) in ranges.iter().enumerate() {
            let tag = ft::kind(&ft::member_data(&data[start..end]));
            added.push(Entry { path: format!("{}#{n}", e.path), member_name: Some(format!("{n:04}.{}", tag.ext())), rom: e.rom.clone(), span: e.span, member: Some((start, end)), kind: fairy_kind(tag), size: end - start, dir: e.path.clone(), stem: String::new(), rom_index: None });
        }
    }
    entries.retain(|e| e.member.is_none() || !split.contains(&e.dir));
    entries.extend(added);
}

/// Police 16x16 de `izmfont.bin` : fiches de 34 octets = code EUC-JP (u16) puis 16 lignes de u16 (bit 15 = pixel de
/// gauche). Planche de 64 caractères par ligne.
fn fairy_font16(d: &[u8]) -> Option<nds_nitro::Rgba> {
    const CELL: usize = 17;
    let glyphs: Vec<&[u8]> = d.chunks_exact(34).collect();
    if glyphs.is_empty() {
        return None;
    }
    let (width, height) = (64 * CELL, glyphs.len().div_ceil(64) * CELL);
    let mut data = vec![40u8; width * height * 4];
    data.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    for (i, g) in glyphs.iter().enumerate() {
        let (x0, y0) = ((i % 64) * CELL, (i / 64) * CELL);
        for y in 0..16 {
            let row = u16::from_le_bytes([g[2 + 2 * y], g[3 + 2 * y]]);
            for x in 0..16 {
                if row >> (15 - x) & 1 != 0 {
                    let at = ((y0 + y) * width + x0 + x) * 4;
                    data[at..at + 3].copy_from_slice(&[240, 240, 240]);
                }
            }
        }
    }
    Some(nds_nitro::Rgba { width: width as u32, height: height as u32, data })
}

fn fairy_decode(entries: &[Entry], sel: usize, c: &mut Choices, bytes: &[u8]) -> Result<Decoded, String> {
    let entry = &entries[sel];
    if entry.member.is_none() && entry.kind == Kind::HouseImage {
        let rgba = fairy_font16(bytes).ok_or(tr("unreadable font", "police illisible"))?;
        return Ok(Decoded::Image { info: t!("16x16 font, {} characters", "police 16x16, {} caracteres", bytes.len() / 34), rgba });
    }
    if entry.member.is_none() && entry.kind == Kind::HouseData {
        let lines = vec![tr("Character table of the game (maybe for handwriting recognition); its layout is not decoded.", "Table de caracteres du jeu (peut-etre pour reconnaitre l'ecriture) ; sa disposition n'est pas decodee.").to_string(), t!("{} bytes", "{} octets", bytes.len())];
        return Ok(Decoded::Text { lines, info: tr("game data", "donnees du jeu").into() });
    }
    let data = ft::member_data(bytes);
    // Les membres de la même archive, dans l'ordre : leurs étiquettes trouvent les voisins (palette, images, cellules)
    let siblings: Vec<&Entry> = entries.iter().filter(|e| e.member.is_some() && e.dir == entry.dir).collect();
    let tags: Vec<ft::Kind> = siblings.iter().map(|e| fairy_tag(e)).collect();
    let me = member_index(entry);
    let get = |j: usize| siblings.get(j).and_then(|e| read_entry(e).ok()).map(|b| ft::member_data(&b));
    let comp = ft::companions(&tags, me);
    let plt = comp.plt.and_then(get);
    let grey = if plt.is_none() { tr(", palette not found: grey", ", palette introuvable : gris") } else { "" };
    let image = |rgba: Option<nds_nitro::Rgba>, what: &str| -> Result<Decoded, String> {
        let rgba = rgba.ok_or(t!("unreadable {}", "{} illisible", what))?;
        Ok(Decoded::Image { info: t!("{} {}x{}{}", "{} {}x{}{}", what, rgba.width, rgba.height, grey), rgba })
    };
    // Mémoire d'objets d'un sprite : toutes les images du bloc, chacune avec sa palette
    let vram = || {
        let imgs: Vec<Vec<u8>> = comp.imgs.iter().filter_map(|&j| get(j)).collect();
        let plts: Vec<Option<Vec<u8>>> = comp.img_plts.iter().map(|p| p.and_then(get)).collect();
        let img_refs: Vec<&[u8]> = imgs.iter().map(Vec::as_slice).collect();
        let plt_refs: Vec<Option<&[u8]>> = plts.iter().map(|p| p.as_deref()).collect();
        ft::make_vram(&img_refs, &plt_refs).ok_or(tr("sprite pictures not found", "images du sprite introuvables"))
    };
    match ft::kind(&data) {
        ft::Kind::Plt => {
            let colors = ft::read_palette(&data).ok_or(tr("unreadable palette", "palette illisible"))?;
            let count = colors.len();
            Ok(Decoded::Image { rgba: nds_nitro::g2d::Palette { colors }.swatches(), info: t!("{} colors", "{} couleurs", count) })
        }
        ft::Kind::Img => image(ft::render_img(&data, plt.as_deref(), 0), tr("picture", "image")),
        ft::Kind::Scr => {
            let img = comp.imgs.first().and_then(|&j| get(j)).ok_or(tr("picture of the screen not found", "image de l'ecran introuvable"))?;
            let plt = plt.clone().ok_or(tr("palette of the screen not found", "palette de l'ecran introuvable"))?;
            image(ft::render_screen(&data, &img, &plt), tr("background", "fond"))
        }
        ft::Kind::Attr => image(ft::render_attr(&data), tr("attribute grid", "grille d'attributs")),
        ft::Kind::Font12 => image(ft::render_font12(&data), tr("12x12 font", "police 12x12")),
        ft::Kind::Pat => {
            let cells = ft::read_cells(&data).ok_or(tr("unreadable cells", "cellules illisibles"))?;
            let vram = vram()?;
            let frames: Vec<(nds_nitro::Rgba, u16)> = cells.iter().filter_map(|o| ft::render_cell(o, &vram)).map(|c| (c.image, 20)).collect();
            if frames.is_empty() {
                return Err(tr("no cell to draw", "aucune cellule a dessiner").into());
            }
            Ok(Decoded::Frames { info: t!("{} sprite cells, one after the other", "{} cellules de sprite, l'une apres l'autre", frames.len()), frames })
        }
        ft::Kind::Tim => {
            let anims = ft::read_anims(&data).ok_or(tr("unreadable animations", "animations illisibles"))?;
            let cells = comp.pat.and_then(get).and_then(|p| ft::read_cells(&p)).ok_or(tr("sprite cells not found", "cellules du sprite introuvables"))?;
            let vram = vram()?;
            c.anims = anims.len();
            if c.anims == 0 {
                return Err(tr("no animation", "aucune animation").into());
            }
            c.anim = c.anim.min(c.anims - 1);
            let frames = ft::render_anim(&anims[c.anim], &cells, &vram);
            if frames.is_empty() {
                return Err(tr("empty animation", "animation vide").into());
            }
            Ok(Decoded::Frames { info: t!("sprite, {} animations, {} steps in this one", "sprite, {} animations, {} etapes dans celle-ci", c.anims, frames.len()), frames })
        }
        ft::Kind::Ton => {
            let plt = (0..me).rev().find(|&j| tags[j] == ft::Kind::Plt).and_then(get).or(plt);
            if let Some(frames) = plt.and_then(|p| ft::ton_frames(&data, &p)).filter(|f| !f.is_empty()) {
                return Ok(Decoded::Frames { info: t!("palette animation, {} steps", "animation de palette, {} etapes", frames.len()), frames });
            }
            let lines = ft::ton_text(&data).ok_or(tr("unreadable palette animation", "animation de palette illisible"))?;
            Ok(Decoded::Text { lines, info: tr("palette animation", "animation de palette").into() })
        }
        ft::Kind::Data => Ok(Decoded::Text { lines: ft::data_text(&data, 2000), info: tr("game data table (numbers, layout not decoded)", "table de donnees du jeu (nombres, disposition non decodee)").into() }),
        ft::Kind::End => Err(tr("end of the archive", "fin de l'archive").into()),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Etrian Odyssey III
// ---------------------------------------------------------------------------------------------------------------

/// Etrian Odyssey III : The Drowned City, toutes régions.
fn is_etrian3(code: &str) -> bool {
    code.starts_with("BJ3")
}

/// `Data/Target.bin` est découpé en ses fichiers, avec leurs vrais noms (`Target.ndx` + `Target.idx`).
fn etrian_classify(entries: &mut Vec<Entry>) {
    let ndx = load_by_path(entries, "Data/Target.ndx");
    let idx = load_by_path(entries, "Data/Target.idx");
    let (Some(ndx), Some(idx)) = (ndx, idx) else { return };
    let Some(bin) = entries.iter().position(|e| e.member.is_none() && e.path.eq_ignore_ascii_case("Data/Target.bin")) else { return };
    let Ok(data) = whole_file(&entries[bin]) else { return };
    let Some(files) = etrian::list_files(&ndx, &idx, data.len()) else { return };
    let (parent_path, parent_rom, parent_span) = (entries[bin].path.clone(), entries[bin].rom.clone(), entries[bin].span);
    let mut added = Vec::with_capacity(files.len());
    for (n, f) in files.iter().enumerate() {
        let (start, end) = (f.offset as usize, f.offset as usize + f.size as usize);
        let raw = &data[start..end];
        let inner = decompress_any(raw);
        let name = f.path.rsplit('/').next().unwrap_or(&f.path);
        let kind = super::by_extension(nds_nitro::sniff(inner.as_deref().unwrap_or(raw)), name);
        // Le nom garde ses dossiers (sans le « Data/ » commun) : la liste les range par dossier
        let member_name = f.path.strip_prefix("Data/").unwrap_or(&f.path).to_string();
        let parts = etrian_fbin(raw);
        // Les paquets 2D (sprites, textures, palettes) se dessinent en planche, et chacune de leurs parties aussi
        let drawn = etrian::bin_kind(&member_name).is_some();
        let kind = if drawn { Kind::HouseImage } else if parts.is_empty() { kind } else { Kind::HouseText };
        added.push(Entry { path: format!("{parent_path}#{n}"), member_name: Some(member_name.clone()), rom: parent_rom.clone(), span: parent_span, member: Some((start, end)), kind, size: f.size as usize, dir: parent_path.clone(), stem: super::stem_of(name), rom_index: None });
        // Les paquets `.nsdat` (FBIN) : modèle, animations, textures du même nom, à la suite
        for (k, (a, b, ext)) in parts.into_iter().enumerate() {
            let stem = super::stem_of(name);
            let sub = format!("{}/{stem}.{ext}", member_name);
            added.push(Entry { path: format!("{parent_path}#{n}.{k}"), member_name: Some(sub), rom: parent_rom.clone(), span: parent_span, member: Some((start + a, start + b)), kind: if drawn { Kind::HouseImage } else { nds_nitro::sniff(&raw[a..b]) }, size: b - a, dir: parent_path.clone(), stem, rom_index: None });
        }
    }
    entries.retain(|e| e.member.is_none() || e.dir != parent_path);
    for e in entries.iter_mut().filter(|e| e.member.is_none()) {
        if e.path.eq_ignore_ascii_case("Data/Target.ndx") || e.path.eq_ignore_ascii_case("Data/Target.idx") {
            e.kind = Kind::HouseText;
        }
    }
    entries.extend(added);
}

/// Un paquet `FBIN` (`.nsdat`) : nombre (u32), taille de l'en-tête (u32), puis la taille de chaque fichier ; les
/// fichiers se suivent après l'en-tête. Renvoie (début, fin, extension) de chacun ; vide si ce n'en est pas un.
fn etrian_fbin(d: &[u8]) -> Vec<(usize, usize, &'static str)> {
    let u32_at = |o: usize| d.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    if d.get(..4) != Some(b"FBIN") {
        return Vec::new();
    }
    let (Some(n), Some(mut at)) = (u32_at(4), u32_at(8)) else { return Vec::new() };
    let mut out = Vec::new();
    for i in 0..n.min(65536) {
        let Some(size) = u32_at(12 + 4 * i) else { return Vec::new() };
        let Some(magic) = d.get(at..at + 4) else { return Vec::new() };
        let ext = match magic {
            b"BMD0" => "nsbmd",
            b"BCA0" => "nsbca",
            b"BMA0" => "nsbma",
            b"BTA0" => "nsbta",
            b"BTP0" => "nsbtp",
            b"BTX0" => "nsbtx",
            b"BVA0" => "nsbva",
            _ => "bin",
        };
        if at + size > d.len() {
            return Vec::new();
        }
        out.push((at, at + size, ext));
        at += size;
    }
    out
}

fn etrian_decode(entries: &[Entry], sel: usize, bytes: &[u8]) -> Result<Decoded, String> {
    let entry = &entries[sel];
    if entry.kind == Kind::HouseImage {
        // Un paquet 2D, ou une de ses parties (n° après le point) : il faut le paquet entier et sa palette
        let name = entry.member_name.as_deref().unwrap_or("");
        let (pack_name, part) = match entry.path.rsplit_once('#').and_then(|(_, n)| n.split_once('.')) {
            Some((_, k)) => (name.rsplit_once('/').map_or(name, |(p, _)| p), k.parse::<usize>().ok()),
            None => (name, None),
        };
        let by_name = |n: &str| entries.iter().find(|e| e.member_name.as_deref() == Some(n)).and_then(|e| read_entry(e).ok());
        let pack = if part.is_some() { by_name(pack_name).ok_or(tr("its pack was not found", "son paquet est introuvable"))? } else { bytes.to_vec() };
        let pal = etrian::palette_companion(pack_name).and_then(|p| by_name(&p));
        let rgba = etrian::bin_image(pack_name, &pack, pal.as_deref(), part).ok_or(tr("unreadable image", "image illisible"))?;
        let what = match etrian::bin_kind(pack_name) {
            Some(etrian::BinKind::Palettes) => tr("palettes", "palettes"),
            Some(etrian::BinKind::Textures) => tr("texture", "texture"),
            _ => tr("sprite", "sprite"),
        };
        let info = if part.is_some() { t!("{} {}x{}", "{} {}x{}", what, rgba.width, rgba.height) } else { t!("pack of {} parts ({}), all of them", "paquet de {} parties ({}), toutes", etrian_fbin(&pack).len(), what) };
        return Ok(Decoded::Image { rgba, info });
    }
    if entry.member.is_some() {
        let parts = etrian_fbin(bytes);
        let mut lines = vec![t!("{} files, each one viewable in the list:", "{} fichiers, chacun regardable dans la liste :", parts.len())];
        let me = entry.member_name.as_deref().unwrap_or("");
        lines.extend(entries.iter().filter(|e| e.member_name.as_deref().is_some_and(|n| n.len() > me.len() && n.starts_with(me) && n[me.len()..].starts_with('/'))).map(|e| format!("  {}  {}  {}", e.member_name.as_deref().unwrap_or(""), super::kind_text(e.kind), super::size_text(e.size))));
        return Ok(Decoded::Text { lines, info: tr("pack of a model and its animations", "paquet d'un modele et de ses animations").into() });
    }
    let lines = if entry.format() == "ndx" {
        etrian::ndx_text(bytes, load_by_path(entries, "Data/Target.idx").as_deref())
    } else {
        etrian::idx_text(bytes, load_by_path(entries, "Data/Target.ndx").as_deref())
    };
    let lines = lines.ok_or(tr("unreadable file table", "table des fichiers illisible"))?;
    let info = if entry.format() == "ndx" { tr("names of the files in Target.bin (folders)", "noms des fichiers de Target.bin (dossiers)") } else { tr("place of each file in Target.bin (hash table)", "place de chaque fichier dans Target.bin (table de hachage)") };
    Ok(Decoded::Text { lines, info: info.into() })
}

/// Call of Duty: Modern Warfare 3 - Defiance.
fn is_cod_defiance(code: &str) -> bool {
    code.starts_with("B5B")
}

/// Le fichier de Call of Duty dont le nom (dossiers compris) est `name`, déballé.
fn cod_file(entries: &[Entry], name: &str) -> Option<Vec<u8>> {
    entries.iter().find(|e| e.member.is_some() && e.member_name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(name))).and_then(|e| read_entry(e).ok()).map(|b| cod::unpack(&b))
}

/// `FileData.bin` est découpé en ses 2 685 fichiers avec leurs vrais noms (`FileInfo.bin` + `FileNames.bin`).
fn cod_classify(entries: &mut Vec<Entry>) {
    let (Some(info), Some(names)) = (load_by_path(entries, "FileInfo.bin"), load_by_path(entries, "FileNames.bin")) else { return };
    let Some(pack) = entries.iter().position(|e| e.member.is_none() && e.path.eq_ignore_ascii_case("FileData.bin")) else { return };
    let Ok(data) = whole_file(&entries[pack]) else { return };
    let Some(files) = cod::files(&info, &names, data.len()) else { return };
    let (parent_path, parent_rom, parent_span) = (entries[pack].path.clone(), entries[pack].rom.clone(), entries[pack].span);
    entries.retain(|e| e.member.is_none() || e.dir != parent_path);
    for e in entries.iter_mut().filter(|e| e.member.is_none() && (e.path.eq_ignore_ascii_case("FileInfo.bin") || e.path.eq_ignore_ascii_case("FileNames.bin"))) {
        e.kind = Kind::HouseText;
    }
    for (n, f) in files.iter().enumerate() {
        let Some(raw) = data.get(f.start..f.end) else { continue };
        let inner = cod::unpack(raw);
        let shown = cod::display_name(&f.path);
        let name = shown.rsplit('/').next().unwrap_or(&shown).to_string();
        let ext = name.rsplit_once('.').map_or("", |(_, e)| e).to_lowercase();
        let kind = match ext.as_str() {
            "nsbmd" if inner.starts_with(b"BDL0") => Kind::HouseModel,
            "cvhm" => Kind::HouseModel,
            "nsbtc" if name.to_lowercase().ends_with("-hdr.nsbtc") => Kind::HouseImage,
            "nsbtc" => Kind::HouseData,
            "nscr" => Kind::HouseImage,
            "sd" | "smb" | "strl" | "crdb" | "roo" | "nslbc_dbg" | "lpc" | "cpsb" | "nslbcc" | "crtc" => Kind::HouseText,
            "lvl" => Kind::PlainText,
            _ => super::by_extension(nds_nitro::sniff(&inner), &name),
        };
        entries.push(Entry { path: format!("{parent_path}#{n}"), member_name: Some(shown.clone()), rom: parent_rom.clone(), span: parent_span, member: Some((f.start, f.end)), kind, size: inner.len(), dir: parent_path.clone(), stem: super::stem_of(&name), rom_index: None });
    }
}

/// Les textures d'un niveau, rassemblées depuis les morceaux `roomset1-*.nsbtc` de son dossier.
fn cod_level_btx(entries: &[Entry], folder: &str) -> Option<Vec<u8>> {
    let part = |n: &str| cod_file(entries, &format!("{folder}/roomset1-{n}.nsbtc"));
    cod::level_btx0(&part("hdr")?, part("tex").as_deref(), part("tex4").as_deref(), part("tex4pltt").as_deref(), part("pltt").as_deref())
}

fn cod_decode(entries: &[Entry], sel: usize, bytes: &[u8]) -> Result<Decoded, String> {
    let entry = &entries[sel];
    let full = entry.member_name.clone().unwrap_or_else(|| entry.path.clone());
    let (folder, name) = full.rsplit_once('/').unwrap_or(("", &full));
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e).to_lowercase();
    let text = |lines: Option<Vec<String>>, info: String| lines.filter(|l| !l.is_empty()).map(|lines| Decoded::Text { lines, info }).ok_or_else(|| tr("unreadable file", "fichier illisible").to_string());
    match ext.as_str() {
        "nsbmd" => {
            let btx = cod_level_btx(entries, folder);
            let model = cod::bdl_model(bytes, btx.as_deref(), name).ok_or(tr("unreadable level piece", "morceau de niveau illisible"))?;
            let own_textures = model.materials.iter().filter(|m| m.texture.is_some()).count();
            Ok(Decoded::Model { model, own_textures })
        }
        "cvhm" => {
            let model = cod::cvhm_model(bytes, name).ok_or(tr("unreadable collision", "collision illisible"))?;
            Ok(Decoded::Model { model, own_textures: 0 })
        }
        "nsbtc" => {
            let btx = cod_level_btx(entries, folder).ok_or(tr("textures of this level not complete", "textures de ce niveau incompletes"))?;
            let cont = nds_nitro::model3d::read(&btx).map_err(|e| e.to_string())?;
            let images: Vec<nds_nitro::Rgba> = nds_nitro::model3d::texture_sheet(&cont).into_iter().filter_map(|(_, r)| r.ok()).collect();
            if images.is_empty() {
                return Err(tr("no texture", "aucune texture").into());
            }
            Ok(Decoded::Image { info: t!("{} textures of the level (rebuilt from its roomset1 parts)", "{} textures du niveau (rassemblees depuis ses morceaux roomset1)", images.len()), rgba: sheet_wide(&images, 512) })
        }
        "nscr" => {
            use nds_nitro::g2d;
            let screen = g2d::read_screen(bytes).map_err(|e| e.to_string())?;
            let stem = name.trim_end_matches(".nscr");
            let tiles = cod_file(entries, &format!("{folder}/{stem}.ncgr")).ok_or(tr("its .ncgr was not found", "son .ncgr est introuvable"))?;
            let tiles = g2d::read_tiles(&tiles).map_err(|e| e.to_string())?;
            // Les palettes ne sont nommées nulle part : on prend celle du même nom, sinon la plus proche
            let pals: Vec<(&str, g2d::Palette)> = entries.iter().filter(|e| e.member.is_some() && e.dir == entry.dir && e.format() == "nclr").filter_map(|e| Some((e.member_name.as_deref()?, g2d::read_palette(&read_entry(e).ok()?).ok()?))).collect();
            let names: Vec<&str> = pals.iter().map(|(n, _)| n.rsplit('/').next().unwrap_or(n)).collect();
            let palettes: Vec<g2d::Palette> = pals.iter().map(|(_, p)| p.clone()).collect();
            let i = cod::palette_for(name, &names, &screen, &tiles, &palettes).ok_or(tr("no palette", "aucune palette"))?;
            let rgba = cod::render_screen_ext(&screen, &tiles, &palettes[i]);
            Ok(Decoded::Image { info: t!("screen {}x{}, palette {} (guessed)", "ecran {}x{}, palette {} (devinee)", rgba.width, rgba.height, names[i]), rgba })
        }
        "sd" => text(cod::sd_lines(bytes), tr("sound settings (hash, number in sound_all.sdat, volume)", "reglages des sons (hachage, numero dans sound_all.sdat, volume)").into()),
        "smb" => text(cod::smb_lines(bytes), tr("music table", "table des musiques").into()),
        "strl" => text(cod::strl_lines(bytes), tr("game texts (Italian, Spanish)", "textes du jeu (italien, espagnol)").into()),
        "crdb" => text(cod::crdb_lines(bytes, &cod_file(entries, "strings.strl").unwrap_or_default()), tr("credits", "generique").into()),
        "roo" => text(cod::roo_lines(bytes), tr("rooms of the level (boxes and names)", "pieces du niveau (boites et noms)").into()),
        _ => {
            let lines = cod::strings_lines(&cod::unpack(bytes));
            if lines.is_empty() {
                // Des fiches sans texte (scripts compilés, cases de bande dessinée) : on en montre les octets
                return Ok(Decoded::Text { lines: super::text_lines(bytes), info: tr("game data without text, layout not decoded", "donnees du jeu sans texte, disposition non decodee").into() });
            }
            text(Some(lines), tr("readable strings only (layout not decoded)", "textes lisibles seulement (disposition non decodee)").into())
        }
    }
}
