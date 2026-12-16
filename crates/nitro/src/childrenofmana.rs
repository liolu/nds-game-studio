//! Children of Mana (ASEE) : textures sans en-tête `.ntft` / `.ntfp` / `.npap` / `.nst`, et animations 3D
//! `.nsbtp` (BTP0), `.nsbma` (BMA0), `.nsbva` (BVA0) jouées sur le modèle `.nsbmd` de même nom.
//!
//! Les tailles des `.ntft` ne sont pas dans le fichier : le jeu les prend dans deux tables,
//! `EffectParameter.dpk` (noms des fichiers de chaque effet) et `MultiEffectParameter.dpk` (format et taille
//! de la texture de chaque effet), lues au démarrage par la fonction 0x020c2ba8 du programme principal.

use nds_nitro::g2d::{self, Texel};
use nds_nitro::model3d::{self, MaterialOut, ModelOut, Part};
use nds_nitro::Rgba;

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    b.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Format et taille d'une texture de la DS (formats 1 A3I5, 2 4 couleurs, 3 16 couleurs, 4 256 couleurs,
/// 6 A5I3, 7 direct).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TexInfo {
    pub format: u32,
    pub width: u32,
    pub height: u32,
}

/// Bits par pixel d'un format de texture (0 si inconnu ou 4x4 compressé).
pub fn bits_per_pixel(format: u32) -> usize {
    match format {
        1 | 4 | 6 => 8,
        2 => 2,
        3 => 4,
        7 => 16,
        _ => 0,
    }
}

/// Nombre de couleurs d'une palette pour ce format.
pub fn palette_colors(format: u32) -> usize {
    match format {
        1 => 32,
        2 => 4,
        3 => 16,
        4 => 256,
        6 => 8,
        _ => 0,
    }
}

/// Table `.dpk` : `u32` nombre de sections (1), `u32` 0, `u32` taille de la section ; la section : `u32` nombre
/// de fiches, `u32` taille d'une fiche, les fiches ; puis les chaînes (terminées par 0), auxquelles les champs
/// « chaîne » des fiches renvoient par leur position comptée depuis le début des chaînes.
pub struct Dpk<'a> {
    pub records: Vec<&'a [u8]>,
    pub strings: &'a [u8],
}

/// Lit une table `.dpk` (voir `Dpk`). `None` si les tailles ne tombent pas juste.
pub fn read_dpk(file: &[u8]) -> Option<Dpk<'_>> {
    let section_size = u32_at(file, 8)? as usize;
    let count = u32_at(file, 12)? as usize;
    let size = u32_at(file, 16)? as usize;
    if size == 0 || size > 4096 || count.checked_mul(size)?.checked_add(8)? > section_size {
        return None;
    }
    let records = (0..count).map(|i| file.get(20 + i * size..20 + (i + 1) * size)).collect::<Option<Vec<_>>>()?;
    let strings = file.get(12 + section_size..).unwrap_or(&[]);
    Some(Dpk { records, strings })
}

fn dpk_string(strings: &[u8], offset: usize) -> String {
    let s = strings.get(offset..).unwrap_or(&[]);
    let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf8_lossy(&s[..end]).into_owned()
}

/// Une texture d'effet, telle que les deux tables la décrivent.
#[derive(Clone, Debug)]
pub struct EffectTexture {
    /// Nom des fichiers sans extension : `<texture>.ntft`, `<palette>.ntfp`, `<palette_anim>.npap`.
    pub texture: String,
    pub palette: String,
    pub palette_anim: String,
    pub info: TexInfo,
    /// Rectangle du sprite dans la texture (u0, v0, u1, v1) et sa taille à l'écran.
    pub rect: [i16; 4],
    pub size: [i16; 2],
    /// Répétition et miroir en s / t (bits 0 et 1).
    pub repeat: u8,
    pub flip: u8,
}

/// Les textures des effets, d'après `EffectParameter.dpk` et `MultiEffectParameter.dpk` (dossier racine).
///
/// `EffectParameter.dpk` : 372 fiches de 46 octets, dix chaînes (`u32`) = noms de `.nsbmd`, `.nsbtx`, `.nsbca`,
/// `.nsbma`, `.nsbtp`, `.nsbta`, `.nsbva`, `.ntft`, `.ntfp`, `.npap`, puis `u8`, `u8`, `u16` n° de fiche dans
/// `MultiEffectParameter.dpk`, `u16`. `MultiEffectParameter.dpk` : fiches de 29 octets, `u8` format, `u8` taille s
/// (8 << s), `u8` taille t, `u8` répétition, `u8` miroir, `u8`, six `i16` (u0, v0, u1, v1, largeur, hauteur du
/// sprite), trois `u8` et huit octets d'images d'animation. Les mêmes noms reviennent plusieurs fois : toutes les
/// fiches sont rendues.
pub fn effect_textures(effect_dpk: &[u8], multi_dpk: &[u8]) -> Vec<EffectTexture> {
    let (Some(effects), Some(multi)) = (read_dpk(effect_dpk), read_dpk(multi_dpk)) else { return Vec::new() };
    let mut out = Vec::new();
    for r in &effects.records {
        if r.len() < 46 {
            continue;
        }
        let name = |i: usize| u32_at(r, i * 4).map(|o| dpk_string(effects.strings, o as usize)).unwrap_or_default();
        let texture = name(7);
        if texture.is_empty() {
            continue;
        }
        let index = u16_at(r, 42).unwrap_or(0) as usize;
        let Some(m) = multi.records.get(index).filter(|m| m.len() >= 18) else { continue };
        let s16 = |o: usize| u16_at(m, o).unwrap_or(0) as i16;
        let info = TexInfo { format: m[0] as u32, width: 8 << (m[1] & 7), height: 8 << (m[2] & 7) };
        out.push(EffectTexture {
            texture,
            palette: name(8),
            palette_anim: name(9),
            info,
            rect: [s16(6), s16(8), s16(10), s16(12)],
            size: [s16(14), s16(16)],
            repeat: m[3],
            flip: m[4],
        });
    }
    out
}

/// Choisit la taille d'un `.ntft` parmi les fiches d'effet qui le nomment : celle dont la taille tombe juste ;
/// sinon le format et la largeur de la première fiche, la hauteur tirée de la taille du fichier (bandes d'images
/// plus longues que la fiche : `hit`, `sand_storm`), ou la largeur du rectangle du sprite (`snow01`).
pub fn effect_info(texture: &str, ntft_len: usize, table: &[EffectTexture]) -> Option<TexInfo> {
    let named: Vec<&EffectTexture> = table.iter().filter(|e| e.texture.eq_ignore_ascii_case(texture)).collect();
    if let Some(e) = named.iter().find(|e| bytes_for(&e.info) == ntft_len) {
        return Some(e.info);
    }
    let first = named.first()?;
    let bpp = bits_per_pixel(first.info.format);
    if bpp == 0 {
        return None;
    }
    let pixels = ntft_len * 8 / bpp;
    let mut widths = vec![first.info.width];
    widths.extend(named.iter().map(|e| (e.rect[2].max(e.size[0]).max(8) as u32).next_power_of_two()));
    widths.into_iter().find(|&w| pixels % w as usize == 0 && pixels / w as usize >= 8).map(|width| TexInfo { format: first.info.format, width, height: (pixels / width as usize) as u32 })
}

fn bytes_for(info: &TexInfo) -> usize {
    info.width as usize * info.height as usize * bits_per_pixel(info.format) / 8
}

/// Taille et format d'un `.nst` : `"NST "`, `u32` taille des pixels, `u16` largeur, `u16` hauteur, `u16` format,
/// `u16` 0, puis les pixels (les mêmes que le `.ntft` de même nom quand il existe). La palette est le `.ntfp` de
/// même nom.
pub fn nst_info(nst: &[u8]) -> Option<(TexInfo, &[u8])> {
    if nst.get(0..4) != Some(b"NST ") {
        return None;
    }
    let size = u32_at(nst, 4)? as usize;
    let info = TexInfo { format: u16_at(nst, 12)? as u32, width: u16_at(nst, 8)? as u32, height: u16_at(nst, 10)? as u32 };
    let data = nst.get(16..16 + size)?;
    Some((info, data))
}

/// Taille devinée quand aucune table ne connaît le `.ntft` : format d'après le nombre de couleurs de la palette
/// (1 à 8 : A5I3, jusqu'à 16 : 16 couleurs, jusqu'à 32 : A3I5, plus : 256 couleurs), image carrée sinon deux
/// fois plus large. Les palettes `.ntfp` sont coupées après la dernière couleur utilisée, d'où ce choix.
pub fn guess_info(ntft_len: usize, ntfp_len: usize) -> TexInfo {
    let colors = ntfp_len / 2;
    let format = match colors {
        0..=8 => 6,
        9..=16 => 3,
        17..=32 => 1,
        _ => 4,
    };
    let pixels = (ntft_len * 8 / bits_per_pixel(format)).max(1);
    let mut width = 8u32;
    while (width as usize) * (width as usize) < pixels {
        width *= 2;
    }
    TexInfo { format, width, height: (pixels / width as usize).max(1) as u32 }
}

/// Dessine des pixels `.ntft` avec leur palette `.ntfp` (BGR555, coupée), au format et à la taille donnés.
/// La couleur 0 est transparente (formats à palette).
pub fn render_ntft(ntft: &[u8], ntfp: &[u8], info: TexInfo) -> Result<Rgba, String> {
    let need = bytes_for(&info);
    if need == 0 || info.width == 0 || info.height == 0 || info.width > 1024 || info.height > 1024 {
        return Err(format!("taille impossible : {info:?}"));
    }
    if ntft.len() < need {
        return Err(format!("{} octets pour {info:?} ({need} attendus)", ntft.len()));
    }
    let palette = g2d::raw_palette(ntfp);
    let texel = Texel::new(info.format, info.width, info.height, &ntft[..need]);
    g2d::render_texel(&texel, &palette).map_err(|e| e.to_string())
}

/// Les palettes successives d'un `.npap` (animation de palette) : `n` couleurs BGR555 par image, `n` étant le
/// nombre de couleurs du format de la texture (8 pour A5I3). Chaque palette est rendue sur les mêmes pixels ;
/// la durée de chaque image n'est pas dans le fichier (4/60 s ici).
pub fn render_npap(ntft: &[u8], npap: &[u8], info: TexInfo) -> Result<Vec<(Rgba, u16)>, String> {
    let colors = palette_colors(info.format).max(1);
    let frames: Vec<&[u8]> = npap.chunks_exact(colors * 2).collect();
    if frames.is_empty() {
        return Err("animation de palette vide".into());
    }
    frames.into_iter().map(|p| render_ntft(ntft, p, info).map(|img| (img, 4))).collect()
}

/// Ce qu'il faut pour dessiner un `.ntft` : d'abord le `.nst` de même nom, puis les tables d'effets, puis les
/// morceaux de carte (`WorldMap/WMS_*` : 64 x 64, 256 couleurs) et les textures que le code charge à part,
/// sinon une taille devinée (`guess_info`). Le booléen dit si la taille est connue (pas devinée).
pub fn ntft_info(stem: &str, ntft_len: usize, ntfp_len: usize, nst: Option<&[u8]>, table: &[EffectTexture]) -> (TexInfo, bool) {
    if let Some((info, _)) = nst.and_then(nst_info) {
        if bytes_for(&info) <= ntft_len {
            return (info, true);
        }
    }
    if let Some(info) = effect_info(stem, ntft_len, table) {
        return (info, true);
    }
    if let Some(info) = world_map_info(stem, ntft_len, ntfp_len).or_else(|| code_info(stem)) {
        if bytes_for(&info) == ntft_len {
            return (info, true);
        }
    }
    (guess_info(ntft_len, ntfp_len), false)
}

/// Textures que le programme charge lui-même, sans table (polices, chiffres, tornade de 0x020be2fc...) :
/// tailles vérifiées à l'œil, faute d'avoir suivi le code jusqu'aux réglages.
fn code_info(stem: &str) -> Option<TexInfo> {
    let name = stem.rsplit('/').next().unwrap_or(stem).to_ascii_lowercase();
    let (format, width, height) = match name.as_str() {
        "8font" => (3, 128, 128),
        "battle_num_h" => (3, 128, 32),
        "event_font_staffroll" => (1, 256, 256),
        "gmef_05" => (3, 16, 64),
        "ev46_fog" => (6, 64, 32),
        "fire_b" => (6, 64, 64),
        "fire_b1" | "fire_z" | "tornado1" => (if name == "tornado1" { 1 } else { 6 }, 128, 64),
        "tornado2" => (1, 64, 32),
        _ => return None,
    };
    Some(TexInfo { format, width, height })
}

/// Morceaux de la carte du monde (`WorldMap/WMS_*.ntft`, 4096 octets, palette de 256 couleurs) : 64 x 64 en
/// 256 couleurs.
fn world_map_info(stem: &str, ntft_len: usize, ntfp_len: usize) -> Option<TexInfo> {
    let name = stem.rsplit('/').next().unwrap_or(stem);
    (name.starts_with("WMS_") && ntft_len == 4096 && ntfp_len == 512).then_some(TexInfo { format: 4, width: 64, height: 64 })
}

// ---------------------------------------------------------------------------------------------------------------
// Animations 3D

/// Le premier bloc d'une section Nitro (« info block ») : `u8` 0, `u8` nombre, `u16` taille, `u16`, `u16`, `u32`,
/// `u32` par entrée, `u16` taille d'une donnée, `u16`, les données, puis un nom de 16 octets par entrée.
fn info_block(b: &[u8], at: usize) -> Option<Vec<(&[u8], String)>> {
    let count = *b.get(at + 1)? as usize;
    let data_head = at + 12 + 4 * count;
    let size = u16_at(b, data_head)? as usize;
    let data = data_head + 4;
    let names = data + size * count;
    (0..count)
        .map(|i| {
            let d = b.get(data + i * size..data + (i + 1) * size)?;
            let n = b.get(names + i * 16..names + (i + 1) * 16)?;
            let end = n.iter().position(|&c| c == 0).unwrap_or(16);
            Some((d, String::from_utf8_lossy(&n[..end]).into_owned()))
        })
        .collect()
}

/// Les animations d'un fichier Nitro à une section (BMA0 / BVA0) : (position de l'animation, nom).
fn nitro_anims(file: &[u8], stamp: &[u8; 4], section: &[u8; 4]) -> Option<Vec<(usize, String)>> {
    if file.get(0..4)? != stamp {
        return None;
    }
    let sec = u32_at(file, 16)? as usize;
    if file.get(sec..sec + 4)? != section {
        return None;
    }
    let entries = info_block(file, sec + 8)?;
    entries.into_iter().map(|(d, name)| Some((sec + u32_at(d, 0)? as usize, name))).collect()
}

/// Piste de couleur d'une animation de matériau : une valeur fixe ou une valeur par image.
#[derive(Clone, Debug)]
pub enum MatTrack {
    Constant(u16),
    Frames(Vec<u16>),
}

impl MatTrack {
    fn at(&self, frame: usize) -> u16 {
        match self {
            MatTrack::Constant(v) => *v,
            MatTrack::Frames(v) => v.get(frame.min(v.len().saturating_sub(1))).copied().unwrap_or(0),
        }
    }
}

/// Animation de matériaux (BMA0) d'un matériau : diffuse, ambiante, spéculaire, émission (BGR555) et alpha (0-31).
#[derive(Clone, Debug)]
pub struct MatColorAnim {
    pub material: String,
    pub tracks: [MatTrack; 5],
}

pub struct MaterialColors {
    pub name: String,
    pub frames: usize,
    pub materials: Vec<MatColorAnim>,
}

/// Lit un `.nsbma` : en-tête `BMA0`, section `MAT0` (bloc d'infos -> animations) ; une animation : `"M\0AM"`,
/// `u16` nombre d'images, `u16`, bloc d'infos des matériaux, chacun cinq pistes de 4 octets `u16` a, `u16` b :
/// si b & 0x2000 la valeur a est fixe, sinon a est la position (depuis `"M\0AM"`) d'une valeur par image,
/// `u16` pour les couleurs, `u8` pour l'alpha (piste 5).
pub fn read_bma(file: &[u8]) -> Result<Vec<MaterialColors>, String> {
    let anims = nitro_anims(file, b"BMA0", b"MAT0").ok_or("pas un BMA0 lisible")?;
    let mut out = Vec::new();
    for (at, name) in anims {
        if file.get(at..at + 4) != Some(b"M\0AM") {
            return Err(format!("{name} : pas d'en-tête M AM"));
        }
        let frames = u16_at(file, at + 4).ok_or("court")? as usize;
        let mats = info_block(file, at + 8).ok_or("bloc des matériaux illisible")?;
        let mut materials = Vec::new();
        for (d, material) in mats {
            let mut tracks: Vec<MatTrack> = Vec::new();
            for k in 0..5 {
                let (a, b) = (u16_at(d, k * 4).unwrap_or(0), u16_at(d, k * 4 + 2).unwrap_or(0x2000));
                tracks.push(if b & 0x2000 != 0 || frames == 0 {
                    MatTrack::Constant(a)
                } else {
                    let base = at + a as usize;
                    let values: Option<Vec<u16>> = if k == 4 {
                        file.get(base..base + frames).map(|s| s.iter().map(|&v| v as u16).collect())
                    } else {
                        (0..frames).map(|i| u16_at(file, base + i * 2)).collect()
                    };
                    MatTrack::Frames(values.ok_or_else(|| format!("{material} : piste {k} hors du fichier"))?)
                });
            }
            let tracks: [MatTrack; 5] = tracks.try_into().map_err(|_| "pistes")?;
            materials.push(MatColorAnim { material, tracks });
        }
        out.push(MaterialColors { name, frames, materials });
    }
    Ok(out)
}

/// Animation de visibilité (BVA0) : pour chaque image, un bit par nœud du modèle.
pub struct Visibility {
    pub name: String,
    pub frames: usize,
    pub nodes: usize,
    /// `visible[frame][node]`
    pub visible: Vec<Vec<bool>>,
}

/// Lit un `.nsbva` : en-tête `BVA0`, section `VIS0` ; une animation : `"V\0AV"`, `u16` nombre d'images, `u16`
/// nombre de nœuds, `u32` taille, puis les bits (mots de 32 bits, bit de poids faible d'abord), le bit
/// `image * nœuds + nœud` à 1 si le nœud se voit.
pub fn read_bva(file: &[u8]) -> Result<Vec<Visibility>, String> {
    let anims = nitro_anims(file, b"BVA0", b"VIS0").ok_or("pas un BVA0 lisible")?;
    let mut out = Vec::new();
    for (at, name) in anims {
        if file.get(at..at + 4) != Some(b"V\0AV") {
            return Err(format!("{name} : pas d'en-tête V AV"));
        }
        let frames = u16_at(file, at + 4).ok_or("court")? as usize;
        let nodes = u16_at(file, at + 6).ok_or("court")? as usize;
        let bits = file.get(at + 12..).unwrap_or(&[]);
        if bits.len() * 8 < frames * nodes {
            return Err(format!("{name} : {frames} images x {nodes} nœuds, {} octets", bits.len()));
        }
        let visible = (0..frames).map(|f| (0..nodes).map(|n| (bits[(f * nodes + n) / 8] >> ((f * nodes + n) % 8)) & 1 == 1).collect()).collect();
        out.push(Visibility { name, frames, nodes, visible });
    }
    Ok(out)
}

/// Texte des pistes d'un `.nsbma` (quand il n'y a pas de modèle).
pub fn bma_text(file: &[u8]) -> Vec<String> {
    let anims = match read_bma(file) {
        Ok(a) => a,
        Err(e) => return vec![format!("BMA0 illisible : {e}")],
    };
    let mut lines = Vec::new();
    let labels = ["diffuse", "ambiante", "spéculaire", "émission", "alpha"];
    for a in anims {
        lines.push(format!("Animation de matériaux « {} », {} images", a.name, a.frames));
        for m in a.materials {
            lines.push(format!("  matériau {}", m.material));
            for (k, t) in m.tracks.iter().enumerate() {
                lines.push(match t {
                    MatTrack::Constant(v) if k == 4 => format!("    {} : {v}", labels[k]),
                    MatTrack::Constant(v) => format!("    {} : #{:06x}", labels[k], rgb_hex(*v)),
                    MatTrack::Frames(v) if k == 4 => format!("    {} : {:?}", labels[k], v),
                    MatTrack::Frames(v) => format!("    {} : {} valeurs, #{:06x} -> #{:06x}", labels[k], v.len(), rgb_hex(v[0]), rgb_hex(*v.last().unwrap_or(&0))),
                });
            }
        }
    }
    lines
}

/// Texte d'un `.nsbva` : une ligne par nœud, un caractère par image (`#` visible, `.` caché).
pub fn bva_text(file: &[u8]) -> Vec<String> {
    match read_bva(file) {
        Err(e) => vec![format!("BVA0 illisible : {e}")],
        Ok(anims) => anims
            .into_iter()
            .flat_map(|a| {
                let mut lines = vec![format!("Animation de visibilité « {} », {} images, {} nœuds", a.name, a.frames, a.nodes)];
                for n in 0..a.nodes {
                    lines.push(format!("  nœud {n:2} : {}", a.visible.iter().map(|f| if f[n] { '#' } else { '.' }).collect::<String>()));
                }
                lines
            })
            .collect(),
    }
}

fn rgb_hex(v: u16) -> u32 {
    let c = |s: u16| (s & 31) as u32 * 255 / 31;
    (c(v) << 16) | (c(v >> 5) << 8) | c(v >> 10)
}

fn rgb(v: u16) -> [f32; 3] {
    [(v & 31) as f32 / 31.0, ((v >> 5) & 31) as f32 / 31.0, ((v >> 10) & 31) as f32 / 31.0]
}

/// Images gardées d'une animation de `frames` images : au plus `max`, et la durée de chacune (1/60 s).
fn sample_frames(frames: usize, max: usize) -> Vec<(usize, u16)> {
    let step = frames.div_ceil(max.max(1)).max(1);
    (0..frames.max(1)).step_by(step).map(|f| (f, step as u16)).collect()
}

fn copy_model(m: &ModelOut) -> ModelOut {
    ModelOut {
        name: m.name.clone(),
        parts: m
            .parts
            .iter()
            .map(|p| Part { positions: p.positions.clone(), normals: p.normals.clone(), uvs: p.uvs.clone(), colors: p.colors.clone(), indices: p.indices.clone(), material: p.material, lit: p.lit })
            .collect(),
        materials: m
            .materials
            .iter()
            .map(|t| MaterialOut {
                name: t.name.clone(),
                texture: t.texture.clone(),
                texture_name: t.texture_name.clone(),
                repeat_s: t.repeat_s,
                repeat_t: t.repeat_t,
                mirror_s: t.mirror_s,
                mirror_t: t.mirror_t,
                alpha: t.alpha,
                cull_back: t.cull_back,
            })
            .collect(),
        min: m.min,
        max: m.max,
        vertex_count: m.vertex_count,
        triangle_count: m.triangle_count,
        warnings: m.warnings.clone(),
    }
}

/// Le premier modèle d'un `.nsbmd`, avec les textures des fichiers donnés : le `.nsbtx` de même nom, puis,
/// pour les textures encore introuvables (`missing_textures`), les `.nsbtx` du jeu qui portent ce nom.
pub fn build_model(nsbmd: &[u8], textures: &[&[u8]]) -> Result<ModelOut, String> {
    let own = model3d::read(nsbmd).map_err(|e| e.to_string())?;
    let others: Vec<_> = textures.iter().filter_map(|t| model3d::read(t).ok()).collect();
    model3d::build_models(&own, &others).into_iter().next().ok_or_else(|| "pas de modèle".to_string())
}

/// Noms des textures que le modèle n'a pas trouvées avec ces fichiers.
pub fn missing_textures(nsbmd: &[u8], textures: &[&[u8]]) -> Vec<String> {
    build_model(nsbmd, textures).map(|m| m.materials.iter().filter(|t| t.texture.is_none()).filter_map(|t| t.texture_name.clone()).collect()).unwrap_or_default()
}

/// Joue un `.nsbma` sur son modèle (`.nsbmd` de même nom, textures dans le `.nsbtx` de même nom) : pour chaque
/// image gardée (au plus `max_frames`), les couleurs des sommets des matériaux animés sont multipliées par
/// diffuse(image) / diffuse(0), et par alpha / 31 (fond noir) ; alpha 0 = morceau caché. Vue de
/// `render_thumbnail`.
pub fn render_bma(bma: &[u8], nsbmd: &[u8], textures: &[&[u8]], size: u32, max_frames: usize) -> Result<Vec<(Rgba, u16)>, String> {
    let anims = read_bma(bma)?;
    let anim = anims.first().ok_or("aucune animation")?;
    let model = build_model(nsbmd, textures)?;
    let mut out = Vec::new();
    for (frame, duration) in sample_frames(anim.frames, max_frames) {
        let mut m = copy_model(&model);
        for track in &anim.materials {
            let Some(mat) = m.materials.iter().position(|x| x.name == track.material) else { continue };
            let (d0, d) = (rgb(track.tracks[0].at(0)), rgb(track.tracks[0].at(frame)));
            let alpha = (track.tracks[4].at(frame) & 31) as f32 / 31.0;
            for part in m.parts.iter_mut().filter(|p| p.material == mat) {
                if alpha <= 0.0 {
                    part.indices.clear();
                    continue;
                }
                for c in part.colors.iter_mut() {
                    for i in 0..3 {
                        let scale = if d0[i] > 0.0 { d[i] / d0[i] } else { d[i] };
                        c[i] = (c[i] * scale * alpha).clamp(0.0, 1.0);
                    }
                }
            }
        }
        out.push((model3d::render_thumbnail(&m, None, model.min, model.max, size), duration));
    }
    Ok(out)
}

/// Nœud de chaque morceau dessiné du premier modèle d'un `.nsbmd`, dans l'ordre des commandes de dessin :
/// d'après les commandes du modèle (0x02 = nœud courant et sa visibilité, 0x06 = matrice d'un nœud, 0x05 =
/// dessin). Le nœud est celui du dernier 0x02, sinon du dernier 0x06.
pub fn draw_nodes(nsbmd: &[u8]) -> Option<Vec<usize>> {
    let sec = (0..u16_at(nsbmd, 14)? as usize).map(|i| u32_at(nsbmd, 16 + i * 4)).find_map(|o| o.map(|o| o as usize).filter(|&o| nsbmd.get(o..o + 4) == Some(b"MDL0")))?;
    let (d, _) = info_block(nsbmd, sec + 8)?.into_iter().next()?;
    let model = sec + u32_at(d, 0)? as usize;
    let mut at = model + u32_at(nsbmd, model + 4)? as usize;
    let (mut node02, mut node06) = (None, None);
    let mut out = Vec::new();
    for _ in 0..100_000 {
        let op = *nsbmd.get(at)?;
        let len = match op {
            0x00 | 0x01 | 0x0b | 0x2b | 0x40 | 0x80 => 0,
            0x02 | 0x0c | 0x0d | 0x47 => 2,
            0x03 | 0x04 | 0x05 | 0x07 | 0x08 | 0x24 | 0x44 => 1,
            0x06 => 3,
            0x26 | 0x46 => 4,
            0x66 => 5,
            0x09 => 2 + 3 * *nsbmd.get(at + 2)? as usize,
            _ => return None,
        };
        let p = nsbmd.get(at + 1..at + 1 + len)?;
        match op {
            0x01 => return Some(out),
            0x02 => node02 = Some(p[0] as usize),
            0x06 | 0x26 | 0x46 | 0x66 => node06 = Some(p[0] as usize),
            0x05 => out.push(node02.or(node06).unwrap_or(0)),
            _ => {}
        }
        at += 1 + len;
    }
    None
}

/// Joue un `.nsbva` sur son modèle : une image par changement de visibilité (au plus `max_frames`, sinon à pas
/// réguliers), chacune montrant seulement les morceaux des nœuds visibles.
/// Les morceaux du modèle (`build_model`) suivent l'ordre des commandes de dessin, sans ceux qui ne
/// dessinent rien.
pub fn render_bva(bva: &[u8], nsbmd: &[u8], textures: &[&[u8]], size: u32, max_frames: usize) -> Result<Vec<(Rgba, u16)>, String> {
    let anims = read_bva(bva)?;
    let anim = anims.first().ok_or("aucune animation")?;
    let model = build_model(nsbmd, textures)?;
    let nodes = draw_nodes(nsbmd).ok_or("commandes du modèle illisibles")?;
    let part_nodes = part_draw_nodes(nsbmd, &nodes).ok_or("morceaux et commandes ne se suivent pas")?;
    let mut out = Vec::new();
    // Une image à chaque changement de visibilité (durée = jusqu'au changement suivant), sinon pas réguliers
    let mut changes: Vec<usize> = (0..anim.frames).filter(|&f| f == 0 || anim.visible[f] != anim.visible[f - 1]).collect();
    let samples: Vec<(usize, u16)> = if changes.len() <= max_frames {
        changes.push(anim.frames);
        changes.windows(2).map(|w| (w[0], (w[1] - w[0]).min(u16::MAX as usize) as u16)).collect()
    } else {
        sample_frames(anim.frames, max_frames)
    };
    for (frame, duration) in samples {
        let mut m = copy_model(&model);
        for (part, node) in m.parts.iter_mut().zip(&part_nodes) {
            if !anim.visible[frame].get(*node).copied().unwrap_or(true) {
                part.indices.clear();
            }
        }
        out.push((model3d::render_thumbnail(&m, None, model.min, model.max, size), duration));
    }
    Ok(out)
}

/// Le nœud de chaque morceau de `build_model` : `build_model` saute les dessins vides, on refait la même liste.
fn part_draw_nodes(nsbmd: &[u8], nodes: &[usize]) -> Option<Vec<usize>> {
    use nds_nitro::primitives::{DynamicState, PolyType, Primitives};
    let cont = model3d::read(nsbmd).ok()?;
    let model = cont.models.first()?;
    let objects: Vec<_> = model.objects.iter().map(|o| o.matrix).collect();
    let uv_mats: Vec<_> = model.materials.iter().map(|m| m.texture_mat).collect();
    let prims = Primitives::build(model, PolyType::Tris, DynamicState { objects: &objects, uv_mats: &uv_mats });
    if prims.draw_calls.len() != nodes.len() {
        return None;
    }
    Some(prims.draw_calls.iter().zip(nodes).filter(|(c, _)| !(c.vertex_range.is_empty() || c.index_range.is_empty())).map(|(_, &n)| n).collect())
}

/// Joue un `.nsbtp` (BTP0) avec les textures du `.nsbtx` de même nom (sinon celles du `.nsbmd`) : pour chaque
/// changement d'image d'une piste, la texture et la palette choisies, côte à côte s'il y a plusieurs
/// matériaux animés ; durée = images jusqu'au changement suivant.
pub fn render_btp(btp: &[u8], textures: &[&[u8]]) -> Result<Vec<(Rgba, u16)>, String> {
    let cont = model3d::read(btp).map_err(|e| e.to_string())?;
    let pattern = cont.patterns.first().ok_or("pas de PAT0")?;
    let libs: Vec<_> = textures.iter().filter_map(|t| model3d::read(t).ok()).collect();
    let decode = |tex: &nds_nitro::nitro::Name, pal: &nds_nitro::nitro::Name| -> Option<Rgba> {
        for lib in &libs {
            let Some(t) = lib.textures.iter().find(|t| t.name == *tex) else { continue };
            let needs = t.params.format().desc().requires_palette;
            let p = lib.palettes.iter().find(|p| p.name == *pal);
            if needs && p.is_none() {
                continue;
            }
            let rgba = nds_nitro::nds::decode_texture(t, if needs { p } else { None }).ok()?;
            let (width, height) = t.params.dim();
            return Some(Rgba { width, height, data: rgba.0 });
        }
        None
    };
    let mut times: Vec<u16> = pattern.material_tracks.iter().flat_map(|t| t.keyframes.iter().map(|k| k.frame)).filter(|&f| f < pattern.num_frames.max(1)).collect();
    times.push(0);
    times.sort_unstable();
    times.dedup();
    let mut out = Vec::new();
    let mut missing = Vec::new();
    for (i, &frame) in times.iter().enumerate() {
        let end = times.get(i + 1).copied().unwrap_or(pattern.num_frames.max(frame + 1));
        let mut images = Vec::new();
        for track in &pattern.material_tracks {
            if track.keyframes.is_empty() {
                continue;
            }
            let (ti, pi) = track.sample(frame);
            let (Some(tn), Some(pn)) = (pattern.texture_names.get(ti as usize), pattern.palette_names.get(pi as usize)) else { continue };
            match decode(tn, pn) {
                Some(img) => images.push(img),
                None => missing.push(format!("{tn} / {pn}")),
            }
        }
        if images.is_empty() {
            continue;
        }
        out.push((side_by_side(&images), (end - frame).max(1)));
    }
    if out.is_empty() {
        missing.sort();
        missing.dedup();
        return Err(format!("textures introuvables : {}", missing.join(", ")));
    }
    Ok(out)
}

/// Noms des textures qu'un `.nsbtp` demande : quand le `.nsbtx` / `.nsbmd` de même nom ne les a pas (37 des 98
/// fichiers : `star3.1`, `smoke.1`, `dry.4`...), elles sont dans un autre `.nsbtx` du jeu, à chercher par nom
/// (`texture_names`).
pub fn btp_texture_names(btp: &[u8]) -> Vec<String> {
    model3d::read(btp).map(|c| c.patterns.iter().flat_map(|p| p.texture_names.iter().map(|n| n.to_string())).collect()).unwrap_or_default()
}

/// Noms des textures d'un `.nsbtx` / `.nsbmd` (pour l'index ci-dessus).
pub fn texture_names(file: &[u8]) -> Vec<String> {
    model3d::read(file).map(|c| c.textures.iter().map(|t| t.name.to_string()).collect()).unwrap_or_default()
}

/// Pistes d'un `.nsbtp` en texte.
pub fn btp_text(btp: &[u8]) -> Vec<String> {
    let cont = match model3d::read(btp) {
        Ok(c) => c,
        Err(e) => return vec![format!("BTP0 illisible : {e}")],
    };
    let mut lines = Vec::new();
    for p in &cont.patterns {
        lines.push(format!("Animation de textures « {} », {} images", p.name, p.num_frames));
        for t in &p.material_tracks {
            let keys: Vec<String> = t.keyframes.iter().map(|k| format!("{}:{}/{}", k.frame, p.texture_names[k.texture_idx as usize], p.palette_names[k.palette_idx as usize])).collect();
            lines.push(format!("  matériau {} : {}", t.name, keys.join(" ")));
        }
    }
    lines
}

fn side_by_side(images: &[Rgba]) -> Rgba {
    let width: u32 = images.iter().map(|i| i.width).sum::<u32>() + 2 * (images.len() as u32 - 1);
    let height = images.iter().map(|i| i.height).max().unwrap_or(1);
    let mut out = Rgba { width, height, data: vec![0; (width * height * 4) as usize] };
    let mut x0 = 0;
    for img in images {
        for y in 0..img.height {
            let src = (y * img.width * 4) as usize;
            let dst = ((y * width + x0) * 4) as usize;
            out.data[dst..dst + (img.width * 4) as usize].copy_from_slice(&img.data[src..src + (img.width * 4) as usize]);
        }
        x0 += img.width + 2;
    }
    out
}
