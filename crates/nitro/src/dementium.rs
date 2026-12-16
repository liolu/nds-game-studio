//! Formats maison de Dementium II (Renegade Kid) : textures `.tex`, modèles `.msh` (os + listes GX), animations
//! d'os `.anm`, niveaux `.scn` et collisions `.col` (LZ77), animations de textures `.uva` et de couleurs `.msa`.
//!
//! Les noms de fichiers rangés dans les modèles et les niveaux (textures) sont codés en base 40 sur 64 bits
//! (voir `packed_name`).

use nds_nitro::model3d::{AnimOut, MaterialOut, ModelOut, Part};
use nds_nitro::Rgba;

fn u16_at(b: &[u8], off: usize) -> Option<u16> {
    b.get(off..off.checked_add(2)?).map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn i16_at(b: &[u8], off: usize) -> Option<i16> {
    u16_at(b, off).map(|v| v as i16)
}

fn u32_at(b: &[u8], off: usize) -> Option<u32> {
    b.get(off..off.checked_add(4)?).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn i32_at(b: &[u8], off: usize) -> Option<i32> {
    u32_at(b, off).map(|v| v as i32)
}

fn bgr555(c: u16) -> [u8; 4] {
    let ch = |v: u16| ((v & 31) as u32 * 255 / 31) as u8;
    [ch(c), ch(c >> 5), ch(c >> 10), 255]
}

/// Un nom de fichier rangé en base 40 dans un entier de 64 bits (code du jeu en 0x020F546C) : 12 chiffres, le
/// dernier caractère en unités. 0 = rien, 1-26 = a-z, 27-36 = 0-9, 37 = espace, 38 = point, 39 = `_`.
pub fn packed_name(mut value: u64) -> String {
    let mut chars = Vec::new();
    for _ in 0..12 {
        let d = (value % 40) as u8;
        value /= 40;
        match d {
            0 => {}
            1..=26 => chars.push((b'a' + d - 1) as char),
            27..=36 => chars.push((b'0' + d - 27) as char),
            37 => chars.push(' '),
            38 => chars.push('.'),
            _ => chars.push('_'),
        }
    }
    chars.iter().rev().collect()
}

fn packed_name_at(b: &[u8], off: usize) -> Option<String> {
    let lo = u32_at(b, off)? as u64;
    let hi = u32_at(b, off + 4)? as u64;
    Some(packed_name(hi << 32 | lo))
}

// ---------------------------------------------------------------- textures

/// L'en-tête d'une texture `.tex` : le mot TEXIMAGE_PARAM de la DS.
#[derive(Clone, Copy, Debug)]
pub struct TexInfo {
    pub width: u32,
    pub height: u32,
    /// Format DS : 1 A3I5, 2 4 couleurs, 3 16 couleurs, 4 256 couleurs, 6 A5I3, 7 direct.
    pub format: u32,
    pub repeat_s: bool,
    pub repeat_t: bool,
    pub mirror_s: bool,
    pub mirror_t: bool,
    /// La couleur 0 de la palette est transparente.
    pub transparent0: bool,
}

/// Lit l'en-tête d'un `.tex` : u32 TEXIMAGE_PARAM (bits 16-19 répétition/miroir, 20-22 largeur 8 << n,
/// 23-25 hauteur, 26-28 format, 29 couleur 0 transparente), puis les texels, puis la palette BGR555 (32, 4, 16,
/// 256 ou 8 couleurs selon le format). `None` si la taille du fichier ne colle pas.
pub fn tex_info(file: &[u8]) -> Option<TexInfo> {
    let p = u32_at(file, 0)?;
    let info = TexInfo {
        width: 8 << ((p >> 20) & 7),
        height: 8 << ((p >> 23) & 7),
        format: (p >> 26) & 7,
        repeat_s: p & (1 << 16) != 0,
        repeat_t: p & (1 << 17) != 0,
        mirror_s: p & (1 << 18) != 0,
        mirror_t: p & (1 << 19) != 0,
        transparent0: p & (1 << 29) != 0,
    };
    let (texels, colors) = tex_sizes(&info)?;
    (file.len() == 4 + texels + colors * 2).then_some(info)
}

/// (octets de texels, couleurs de palette)
fn tex_sizes(info: &TexInfo) -> Option<(usize, usize)> {
    let count = (info.width * info.height) as usize;
    Some(match info.format {
        1 => (count, 32),
        2 => (count / 4, 4),
        3 => (count / 2, 16),
        4 => (count, 256),
        6 => (count, 8),
        7 => (count * 2, 0),
        _ => return None,
    })
}

/// Une texture `.tex` en image (voir `tex_info` pour la disposition).
pub fn read_tex(file: &[u8]) -> Option<Rgba> {
    let info = tex_info(file)?;
    let (texel_bytes, colors) = tex_sizes(&info)?;
    let data = file.get(4..4 + texel_bytes)?;
    let pal_at = 4 + texel_bytes;
    let palette: Vec<[u8; 4]> = (0..colors).map(|i| u16_at(file, pal_at + i * 2).map(bgr555).unwrap_or([0; 4])).collect();
    let count = (info.width * info.height) as usize;
    let mut out = vec![0u8; count * 4];
    let indexed = |index: usize| -> [u8; 4] {
        if index == 0 && info.transparent0 {
            [0; 4]
        } else {
            palette.get(index).copied().unwrap_or([255, 0, 255, 255])
        }
    };
    for i in 0..count {
        let c = match info.format {
            1 | 6 => {
                let b = data[i];
                let (bits, max) = if info.format == 1 { (5, 7u32) } else { (3, 31u32) };
                let mut c = palette.get((b & ((1 << bits) - 1)) as usize).copied().unwrap_or([0; 4]);
                c[3] = ((b >> bits) as u32 * 255 / max) as u8;
                c
            }
            2 => indexed(((data[i / 4] >> ((i % 4) * 2)) & 3) as usize),
            3 => indexed(((data[i / 2] >> ((i % 2) * 4)) & 15) as usize),
            4 => indexed(data[i] as usize),
            _ => {
                let v = u16::from_le_bytes([data[i * 2], data[i * 2 + 1]]);
                let mut c = bgr555(v);
                c[3] = if v & 0x8000 != 0 { 255 } else { 0 };
                c
            }
        };
        out[i * 4..i * 4 + 4].copy_from_slice(&c);
    }
    Some(Rgba { width: info.width, height: info.height, data: out })
}

// ---------------------------------------------------------------- listes GX

#[derive(Clone, Copy)]
struct Vert {
    pos: [f32; 3],
    normal: [f32; 3],
    /// En texels
    st: [f32; 2],
    color: [f32; 4],
    /// Matrice reprise par MTX_RESTORE (n° de case de la pile)
    slot: Option<u8>,
}

struct RawPart {
    material: usize,
    verts: Vec<Vert>,
    indices: Vec<u32>,
    lit: bool,
}

fn params_of(op: u8) -> Option<usize> {
    Some(match op {
        0x00 | 0x11 | 0x15 | 0x41 => 0,
        0x23 | 0x71 => 2,
        0x10 | 0x12 | 0x13 | 0x14 | 0x20..=0x2b | 0x30..=0x33 | 0x40 | 0x50 | 0x60 | 0x72 => 1,
        0x16 | 0x18 => 16,
        0x17 | 0x19 => 12,
        0x1a => 9,
        0x1b | 0x1c | 0x70 => 3,
        0x34 => 32,
        _ => return None,
    })
}

fn triangles(prim: u32, first: u32, end: u32, out: &mut Vec<u32>) {
    let n = end.saturating_sub(first);
    match prim {
        0 => (0..n / 3).for_each(|i| out.extend([first + 3 * i, first + 3 * i + 1, first + 3 * i + 2])),
        1 => (0..n / 4).for_each(|i| {
            let b = first + 4 * i;
            out.extend([b, b + 1, b + 2, b, b + 2, b + 3]);
        }),
        2 => (0..n.saturating_sub(2)).for_each(|i| {
            let b = first + i;
            if i % 2 == 0 { out.extend([b, b + 1, b + 2]) } else { out.extend([b + 1, b, b + 2]) }
        }),
        _ => (0..n.saturating_sub(2) / 2).for_each(|i| {
            let b = first + 2 * i;
            out.extend([b, b + 1, b + 3, b, b + 3, b + 2]);
        }),
    }
}

/// Joue une liste de commandes GX (forme compacte : 4 codes par mot puis leurs paramètres).
fn run_list(cmds: &[u8], material: usize) -> RawPart {
    let words: Vec<u32> = cmds.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut part = RawPart { material, verts: Vec::new(), indices: Vec::new(), lit: false };
    let mut cur = Vert { pos: [0.0; 3], normal: [0.0; 3], st: [0.0; 2], color: [1.0; 4], slot: None };
    let mut raw = [0i32; 3];
    let (mut prim, mut first) = (0u32, 0u32);
    let mut i = 0;
    'outer: while i < words.len() {
        let packed = words[i];
        i += 1;
        for k in 0..4 {
            let op = (packed >> (8 * k)) as u8;
            let Some(n) = params_of(op) else { break 'outer };
            if op == 0 {
                continue;
            }
            let Some(p) = words.get(i..i + n) else { break 'outer };
            i += n;
            let s10 = |v: u32| ((v << 22) as i32) >> 22;
            let mut vertex = false;
            match op {
                0x14 => cur.slot = Some((p[0] & 31) as u8),
                0x20 => {
                    let c = bgr555(p[0] as u16);
                    cur.color = [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0];
                }
                0x21 => {
                    cur.normal = [s10(p[0]) as f32 / 512.0, s10(p[0] >> 10) as f32 / 512.0, s10(p[0] >> 20) as f32 / 512.0];
                    part.lit = true;
                }
                0x22 => cur.st = [(p[0] as u16 as i16) as f32 / 16.0, ((p[0] >> 16) as u16 as i16) as f32 / 16.0],
                0x23 => {
                    raw = [p[0] as u16 as i16 as i32, (p[0] >> 16) as u16 as i16 as i32, p[1] as u16 as i16 as i32];
                    vertex = true;
                }
                0x24 => {
                    raw = [s10(p[0]) << 6, s10(p[0] >> 10) << 6, s10(p[0] >> 20) << 6];
                    vertex = true;
                }
                0x25 => {
                    raw[0] = p[0] as u16 as i16 as i32;
                    raw[1] = (p[0] >> 16) as u16 as i16 as i32;
                    vertex = true;
                }
                0x26 => {
                    raw[0] = p[0] as u16 as i16 as i32;
                    raw[2] = (p[0] >> 16) as u16 as i16 as i32;
                    vertex = true;
                }
                0x27 => {
                    raw[1] = p[0] as u16 as i16 as i32;
                    raw[2] = (p[0] >> 16) as u16 as i16 as i32;
                    vertex = true;
                }
                0x28 => {
                    raw[0] += s10(p[0]);
                    raw[1] += s10(p[0] >> 10);
                    raw[2] += s10(p[0] >> 20);
                    vertex = true;
                }
                0x40 => {
                    triangles(prim, first, part.verts.len() as u32, &mut part.indices);
                    prim = p[0] & 3;
                    first = part.verts.len() as u32;
                }
                0x41 => {
                    triangles(prim, first, part.verts.len() as u32, &mut part.indices);
                    first = part.verts.len() as u32;
                }
                _ => {}
            }
            if vertex {
                cur.pos = raw.map(|v| v as f32 / 4096.0);
                part.verts.push(cur);
            }
        }
    }
    triangles(prim, first, part.verts.len() as u32, &mut part.indices);
    part
}

/// Matrice affine DS (vecteurs en ligne) : 3 lignes de rotation puis la translation.
type Mat = [[f32; 3]; 4];

const IDENTITY: Mat = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 0.0]];

fn apply(m: &Mat, v: [f32; 3]) -> [f32; 3] {
    let mut out = m[3];
    for c in 0..3 {
        out[c] += v[0] * m[0][c] + v[1] * m[1][c] + v[2] * m[2][c];
    }
    out
}

fn apply_dir(m: &Mat, v: [f32; 3]) -> [f32; 3] {
    let mut out = [0.0; 3];
    for c in 0..3 {
        out[c] = v[0] * m[0][c] + v[1] * m[1][c] + v[2] * m[2][c];
    }
    let len = (out[0] * out[0] + out[1] * out[1] + out[2] * out[2]).sqrt();
    if len > 1e-6 { out.map(|x| x / len) } else { out }
}

/// Matériau (24 octets) : nom de texture en base 40 (8 octets), POLYGON_ATTR, DIF_AMB, SPE_EMI, 4 octets.
struct Material {
    texture: String,
    poly_attr: u32,
}

fn read_materials(b: &[u8], at: usize, count: usize) -> Option<Vec<Material>> {
    if count > 256 {
        return None;
    }
    (0..count)
        .map(|i| {
            let o = at + 24 * i;
            Some(Material { texture: packed_name_at(b, o)?, poly_attr: u32_at(b, o + 8)? })
        })
        .collect()
}

/// Construit le modèle vu, chaque sommet passé par `place(sommet) -> (position, normale)`.
fn build_model(
    name: &str,
    raw: &[RawPart],
    materials: &[Material],
    texture_of: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    place: &dyn Fn(&Vert) -> ([f32; 3], [f32; 3]),
) -> Result<ModelOut, String> {
    let mut mats = Vec::new();
    let mut warnings = Vec::new();
    let mut sizes = Vec::new();
    for m in materials {
        let file = texture_of(&m.texture);
        let info = file.as_deref().and_then(tex_info);
        let texture = file.as_deref().and_then(read_tex);
        if texture.is_none() {
            warnings.push(format!("texture {} introuvable", m.texture));
        }
        sizes.push(info.map_or((1.0, 1.0), |i| (i.width as f32, i.height as f32)));
        mats.push(MaterialOut {
            name: m.texture.trim_end_matches(".tex").to_string(),
            texture,
            texture_name: Some(m.texture.clone()),
            repeat_s: info.map_or(true, |i| i.repeat_s),
            repeat_t: info.map_or(true, |i| i.repeat_t),
            mirror_s: info.is_some_and(|i| i.mirror_s),
            mirror_t: info.is_some_and(|i| i.mirror_t),
            alpha: ((m.poly_attr >> 16) & 31) as f32 / 31.0,
            cull_back: m.poly_attr & 0x40 == 0,
        });
    }
    let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
    let mut parts = Vec::new();
    let (mut vertex_count, mut triangle_count) = (0, 0);
    for r in raw {
        if r.indices.is_empty() {
            continue;
        }
        let (w, h) = sizes.get(r.material).copied().unwrap_or((1.0, 1.0));
        let mut part = Part { positions: Vec::new(), normals: Vec::new(), uvs: Vec::new(), colors: Vec::new(), indices: r.indices.clone(), material: r.material.min(mats.len().saturating_sub(1)), lit: r.lit };
        for v in &r.verts {
            let (p, n) = place(v);
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
            part.positions.push(p);
            part.normals.push(n);
            part.uvs.push([v.st[0] / w, v.st[1] / h]);
            part.colors.push(v.color);
        }
        vertex_count += part.positions.len();
        triangle_count += part.indices.len() / 3;
        parts.push(part);
    }
    if parts.is_empty() {
        return Err("aucun triangle".into());
    }
    if mats.is_empty() {
        mats.push(MaterialOut { name: name.into(), texture: None, texture_name: None, repeat_s: true, repeat_t: true, mirror_s: false, mirror_t: false, alpha: 1.0, cull_back: false });
    }
    warnings.sort();
    warnings.dedup();
    Ok(ModelOut { name: name.into(), parts, materials: mats, min, max, vertex_count, triangle_count, warnings })
}

// ---------------------------------------------------------------- modèles .msh

/// Un os d'un `.msh`.
#[derive(Clone, Debug)]
pub struct Bone {
    /// Matrice de l'os dans le repère du modèle (pose de repos ; vecteurs en ligne : rotation 3x3 puis translation,
    /// en unités). Pas besoin de composer avec les parents : elle est déjà absolue.
    pub matrix: [[f32; 3]; 4],
    pub parent: Option<usize>,
    /// N° rangé par le jeu (négatif pour les os sans nom)
    pub id: i32,
    /// Longueur (?) de l'os
    pub length: i32,
}

/// Un modèle `.msh` lu.
pub struct Mesh {
    pub bones: Vec<Bone>,
    /// Noms des textures, un par matériau (`w_hand.tex`...), à chercher dans `tex/`.
    pub textures: Vec<String>,
    materials: Vec<Material>,
    parts: Vec<RawPart>,
}

/// Lit un `.msh`. Disposition (entiers 32 bits, nombres à virgule fixe 1/4096) :
/// 0x00 nombre d'os N, 0x04 masque des os, 0x08 position de la table des os, 0x0C centre (x, y, z) et rayon,
/// 0x1C boîte min, 0x28 boîte max, 0x34 position de la première liste, 0x38 nombre de matériaux M, 0x3C M matériaux
/// de 24 octets (nom de texture en base 40, POLYGON_ATTR, DIF_AMB, SPE_EMI, ?). Table des os : N fiches de 68 octets
/// (rotation 3x3 et translation de l'os dans le repère du modèle, déjà composées avec les parents ; n°, longueur,
/// puis positions dans le fichier du parent, du frère suivant et du premier enfant, 0 = aucun). Puis M listes GX
/// (nombre de mots u32 puis la liste), une par matériau. Les sommets sont dans le repère de leur os : la liste
/// choisit l'os i par MTX_RESTORE n° 30 - i (le jeu range les matrices des os en partant du haut de la pile).
pub fn read_mesh(file: &[u8]) -> Option<Mesh> {
    let n = u32_at(file, 0)? as usize;
    let table = u32_at(file, 8)? as usize;
    let first_list = u32_at(file, 0x34)? as usize;
    let m = u32_at(file, 0x38)? as usize;
    if n == 0 || n > 31 || table != 0x3c + 24 * m || first_list != table + 68 * n {
        return None;
    }
    let materials = read_materials(file, 0x3c, m)?;
    let mut bones = Vec::new();
    for i in 0..n {
        let o = table + 68 * i;
        let f = |k: usize| i32_at(file, o + 4 * k).map(|v| v as f32 / 4096.0);
        let mut matrix = [[0.0; 3]; 4];
        for (k, row) in matrix.iter_mut().enumerate() {
            for (c, v) in row.iter_mut().enumerate() {
                *v = f(k * 3 + c)?;
            }
        }
        let parent_at = u32_at(file, o + 56)? as usize;
        let parent = (parent_at != 0).then(|| (parent_at.wrapping_sub(table)) / 68).filter(|&p| p < n && p != i);
        bones.push(Bone { matrix, parent, id: i32_at(file, o + 48)?, length: i32_at(file, o + 52)? });
    }
    let mut parts = Vec::new();
    let mut at = first_list;
    for k in 0..m {
        let words = u32_at(file, at)? as usize;
        let list = file.get(at + 4..at + 4 + words.checked_mul(4)?)?;
        parts.push(run_list(list, k));
        at += 4 + words * 4;
    }
    let textures = materials.iter().map(|m| m.texture.clone()).collect();
    Some(Mesh { bones, textures, materials, parts })
}

impl Mesh {
    fn placer(&self, world: Vec<Mat>) -> impl Fn(&Vert) -> ([f32; 3], [f32; 3]) {
        let n = self.bones.len() as i32;
        move |v: &Vert| {
            let bone = v.slot.map(|s| 30 - s as i32).filter(|&b| b >= 0 && b < n);
            match bone {
                Some(b) => (apply(&world[b as usize], v.pos), apply_dir(&world[b as usize], v.normal)),
                None => (v.pos, v.normal),
            }
        }
    }

    /// Le modèle en pose de repos. `texture_of(nom)` rend le fichier `.tex` du nom (dossier `tex/`).
    pub fn model(&self, name: &str, texture_of: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Result<ModelOut, String> {
        let place = self.placer(self.bones.iter().map(|b| b.matrix).collect());
        build_model(name, &self.parts, &self.materials, texture_of, &place)
    }

    /// Positions et normales de chaque morceau de `model` (mêmes morceaux, même ordre), les os placés par
    /// `matrices` (repère du modèle).
    pub fn pose(&self, matrices: &[[[f32; 3]; 4]]) -> Vec<(Vec<[f32; 3]>, Vec<[f32; 3]>)> {
        let mut all: Vec<Mat> = matrices.to_vec();
        all.resize(self.bones.len(), IDENTITY);
        let place = self.placer(all);
        self.parts
            .iter()
            .filter(|p| !p.indices.is_empty())
            .map(|p| p.verts.iter().map(&place).unzip())
            .collect()
    }
}

/// Lit un `.msh` et rend le modèle texturé en pose de repos (voir `read_mesh`).
pub fn read_msh(file: &[u8], name: &str, texture_of: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Result<ModelOut, String> {
    read_mesh(file).ok_or_else(|| "msh illisible".to_string())?.model(name, texture_of)
}

// ---------------------------------------------------------------- animations .anm

/// Une animation d'os `.anm` : en-tête (u32 dernière image, u32 réglage : bit 2 = nombres sur 16 bits), puis pour
/// chaque image et chaque os du `.msh` : quaternion (x, y, z, w) en 1/4096 et translation (x, y, z) en 1/4096, en
/// i16 (14 octets, réglages 5 et 6) ou en i32 (28 octets, réglages 1 et 2) : la place de l'os dans le repère du
/// modèle (comme la matrice des os du `.msh`, pas relative au parent). Le nombre d'images vient de la taille.
/// Le modèle à utiliser : même préfixe (`zm_walk.anm` -> `enemy_zm.msh`, `357_fire.anm` -> `357.msh`,
/// `ng_` -> `nailgun.msh`..., voir `anm_model_name`), avec le même nombre d'os.
pub fn anm_frames(anm: &[u8], bones: usize) -> Option<Vec<Vec<Mat>>> {
    if bones == 0 || anm.len() < 8 {
        return None;
    }
    let wide = u32_at(anm, 4)? & 4 == 0;
    let size = if wide { 4 } else { 2 };
    let record = 7 * size;
    let frames = (anm.len() - 8) / (record * bones);
    if frames == 0 || (anm.len() - 8) - frames * record * bones >= record {
        return None;
    }
    let mut out = Vec::new();
    for f in 0..frames {
        let mut mats = Vec::new();
        for b in 0..bones {
            let o = 8 + (f * bones + b) * record;
            let v = |k: usize| if wide { i32_at(anm, o + 4 * k).map(|x| x as f32 / 4096.0) } else { i16_at(anm, o + 2 * k).map(|x| x as f32 / 4096.0) };
            let (x, y, z, w) = (v(0)?, v(1)?, v(2)?, v(3)?);
            let len = (x * x + y * y + z * z + w * w).sqrt().max(1e-6);
            let (x, y, z, w) = (x / len, y / len, z / len, w / len);
            // Matrice du quaternion transposée (vecteurs en ligne, comme les os du .msh)
            let r = [
                [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
                [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
                [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
                [v(4)?, v(5)?, v(6)?],
            ];
            mats.push(r);
        }
        out.push(mats);
    }
    Some(out)
}

/// L'animation `.anm` jouée sur le modèle `msh` (voir `anm_frames`) : positions et normales de chaque morceau du
/// modèle rendu par `read_msh`, image par image (le jeu en joue une par 1/60 s environ : `step` = 1).
/// `None` si le nombre d'os ne colle pas.
pub fn read_anm(anm: &[u8], msh: &[u8], name: &str) -> Option<AnimOut> {
    let mesh = read_mesh(msh)?;
    let frames = anm_frames(anm, mesh.bones.len())?;
    let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
    let mut out = Vec::new();
    for locals in &frames {
        let pose = mesh.pose(locals);
        for (positions, _) in &pose {
            for p in positions {
                for i in 0..3 {
                    min[i] = min[i].min(p[i]);
                    max[i] = max[i].max(p[i]);
                }
            }
        }
        out.push(pose);
    }
    if min[0] > max[0] {
        return None;
    }
    Some(AnimOut { name: name.into(), frames: out, step: 1, min, max })
}

/// Le nom du `.msh` d'une animation, d'après son préfixe (tables du jeu dans l'ARM9 : `enemy_zm.msh` puis ses
/// `zm_*.anm`, etc.). À vérifier par le nombre d'os (`anm_frames`).
pub fn anm_model_name(anm_name: &str) -> Vec<String> {
    let stem = anm_name.rsplit('/').next().unwrap_or(anm_name).trim_end_matches(".anm");
    let prefix = stem.split('_').next().unwrap_or(stem);
    let fixed: &[(&str, &str)] = &[
        ("bs", "buzzsaw"),
        ("fl", "flashlig"),
        ("ft", "flamethrower"),
        ("ng", "nailgun"),
        ("rl", "relic"),
        ("sg", "shotgun"),
        ("sh", "shank"),
        ("sl", "sledge"),
        ("sr", "sniper"),
        ("kane", "enemy_go"),
    ];
    let mut out = Vec::new();
    if let Some((_, m)) = fixed.iter().find(|(p, _)| *p == prefix) {
        out.push(format!("{m}.msh"));
    }
    out.push(format!("{prefix}.msh"));
    out.push(format!("enemy_{prefix}.msh"));
    out.push(format!("{stem}.msh"));
    out
}

// ---------------------------------------------------------------- niveaux .scn

/// Lit un niveau `.scn` (compressé LZ77, déjà décompressé ici). En-tête : paires (nombre, position) des tables
/// d'objets du niveau (0x00 entités, ...), puis en 0x7C le nombre de morceaux, 0x8C/0x9C/0xAC l'échelle x, y, z
/// (1/4096), 0xBC le nombre de groupes G, 0xC0 la position de la table des groupes, 0xC4 le nombre de matériaux M,
/// 0xC8 les M matériaux de 24 octets (comme dans `.msh`). Table des groupes : G fiches (position, 0, 0) vers M
/// positions (0 = matériau absent) de listes GX (u32 nombre de mots puis la liste). Les sommets sont multipliés par
/// l'échelle. `texture_of(nom)` rend le fichier `.tex` du nom (dossier `tex/`).
pub fn read_scn(data: &[u8], name: &str, texture_of: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Result<ModelOut, String> {
    let bad = || "scn illisible".to_string();
    let groups = u32_at(data, 0xbc).ok_or_else(bad)? as usize;
    let table = u32_at(data, 0xc0).ok_or_else(bad)? as usize;
    let m = u32_at(data, 0xc4).ok_or_else(bad)? as usize;
    if groups == 0 || groups > 1024 || m == 0 || m > 256 {
        return Err(bad());
    }
    let scale = [0x8c, 0x9c, 0xac].map(|o| i32_at(data, o).unwrap_or(4096) as f32 / 4096.0);
    let materials = read_materials(data, 0xc8, m).ok_or_else(bad)?;
    let mut raw = Vec::new();
    for g in 0..groups {
        let lists = u32_at(data, table + 12 * g).ok_or_else(bad)? as usize;
        for k in 0..m {
            let at = u32_at(data, lists + 4 * k).ok_or_else(bad)? as usize;
            if at == 0 {
                continue;
            }
            let words = u32_at(data, at).ok_or_else(bad)? as usize;
            let list = data.get(at + 4..at + 4 + words.saturating_mul(4)).ok_or_else(bad)?;
            raw.push(run_list(list, k));
        }
    }
    let place = move |v: &Vert| ([v.pos[0] * scale[0], v.pos[1] * scale[1], v.pos[2] * scale[2]], v.normal);
    build_model(name, &raw, &materials, texture_of, &place)
}

/// Les entités d'un niveau `.scn` décompressé, en texte : table en (0x00 nombre, 0x04 position), fiches de 48 octets
/// (nom en base 40, type, n°, rotation ?, position x, y, z en 1/4096...).
pub fn scn_summary(data: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let groups = u32_at(data, 0xbc).unwrap_or(0);
    let m = u32_at(data, 0xc4).unwrap_or(0) as usize;
    out.push(format!("Niveau : {groups} groupe(s) de listes GX, {m} matériau(x)"));
    for k in 0..m.min(256) {
        if let Some(n) = packed_name_at(data, 0xc8 + 24 * k) {
            out.push(format!("  matériau {k} : {n}"));
        }
    }
    let count = u32_at(data, 0).unwrap_or(0) as usize;
    let at = u32_at(data, 4).unwrap_or(0) as usize;
    if count > 0 && count < 4096 {
        out.push(format!("{count} entité(s) :"));
        for i in 0..count {
            let o = at + 48 * i;
            let (Some(n), Some(kind), Some(id)) = (packed_name_at(data, o), i32_at(data, o + 8), i32_at(data, o + 12)) else { break };
            let p = |k: usize| i32_at(data, o + 32 + 4 * k).map_or(0.0, |v| v as f32 / 4096.0);
            out.push(format!("  {n:<14} type {kind:>6}  n° {id:>4}  pos ({:.2}, {:.2}, {:.2})", p(0), p(1), p(2)));
        }
    }
    out
}

// ---------------------------------------------------------------- collisions .col

/// Lit une collision `.col` (compressée LZ77, déjà décompressée ici) en modèle sans texture : en-tête u32 0, taille,
/// position de l'arbre, position de la grille, boîte (min, max ; 1/4096, pas toujours celle des polygones), 0 ;
/// puis dès 0x2C les polygones jusqu'à la grille : u16 0, u16 code (plan ?), u16 (nombre de sommets << 8 | sorte
/// de sol), sommets (i16 x, y, z en 1/2048 : posés ainsi, ils tombent sur le modèle du `.scn` de même nom).
/// Chaque sorte de sol a sa couleur. La grille et l'arbre (recherche rapide) ne sont pas lus.
pub fn read_col(data: &[u8], name: &str) -> Result<ModelOut, String> {
    let bad = || "col illisible".to_string();
    let size = u32_at(data, 4).ok_or_else(bad)? as usize;
    let grid = u32_at(data, 12).ok_or_else(bad)? as usize;
    if size != data.len() || grid > data.len() || grid < 0x2e {
        return Err(bad());
    }
    const COLORS: [[f32; 4]; 10] = [
        [0.8, 0.8, 0.8, 1.0],
        [0.9, 0.6, 0.3, 1.0],
        [0.4, 0.8, 0.4, 1.0],
        [0.4, 0.6, 0.9, 1.0],
        [0.9, 0.9, 0.4, 1.0],
        [0.8, 0.4, 0.8, 1.0],
        [0.4, 0.9, 0.9, 1.0],
        [0.9, 0.4, 0.4, 1.0],
        [0.6, 0.6, 0.9, 1.0],
        [0.7, 0.9, 0.6, 1.0],
    ];
    let mut part = Part { positions: Vec::new(), normals: Vec::new(), uvs: Vec::new(), colors: Vec::new(), indices: Vec::new(), material: 0, lit: true };
    let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
    let mut at = 0x2e;
    while at + 4 <= grid {
        let info = u16_at(data, at + 2).ok_or_else(bad)?;
        let count = (info >> 8) as usize;
        if count < 3 {
            break;
        }
        let color = COLORS[(info & 0xff) as usize % COLORS.len()];
        let first = part.positions.len() as u32;
        let mut pts = Vec::new();
        for k in 0..count {
            let o = at + 4 + 6 * k;
            let v = [i16_at(data, o), i16_at(data, o + 2), i16_at(data, o + 4)];
            let [Some(x), Some(y), Some(z)] = v else { return Err(bad()) };
            pts.push([x as f32 / 2048.0, y as f32 / 2048.0, z as f32 / 2048.0]);
        }
        let (a, b, c) = (pts[0], pts[1], pts[2]);
        let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
        let mut n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len > 1e-9 {
            n = n.map(|x| x / len);
        }
        for p in pts {
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
            part.positions.push(p);
            part.normals.push(n);
            part.uvs.push([0.0; 2]);
            part.colors.push(color);
        }
        for k in 1..count as u32 - 1 {
            part.indices.extend([first, first + k, first + k + 1]);
        }
        at += 4 + 6 * count + 2;
    }
    if part.indices.is_empty() {
        return Err("aucun polygone".into());
    }
    let (vertex_count, triangle_count) = (part.positions.len(), part.indices.len() / 3);
    let material = MaterialOut { name: "collision".into(), texture: None, texture_name: None, repeat_s: false, repeat_t: false, mirror_s: false, mirror_t: false, alpha: 1.0, cull_back: false };
    Ok(ModelOut { name: name.into(), parts: vec![part], materials: vec![material], min, max, vertex_count, triangle_count, warnings: Vec::new() })
}

// ---------------------------------------------------------------- .uva / .msa

/// Noms des pistes d'une `.uva`, bit par bit du masque (4 rotation ? 8 U, 16 V, 32 et 64 échelle U et V ?).
const UVA_TRACKS: [(u32, &str); 5] = [(4, "rotation?"), (8, "U"), (16, "V"), (32, "échelle U?"), (64, "échelle V?")];

/// Animation de coordonnées de texture `.uva` (même nom que sa `.tex`) en texte : en-tête u32 images N, mode
/// (0/1/2, boucle ?), masque des pistes fixes, masque des pistes animées (bits : voir `UVA_TRACKS`) ; puis une valeur
/// i32 (1/4096) par piste fixe, puis N + 1 lignes d'une valeur par piste animée.
pub fn uva_lines(file: &[u8]) -> Option<Vec<String>> {
    let frames = u32_at(file, 0)? as usize;
    let mode = u32_at(file, 4)?;
    let fixed = u32_at(file, 8)?;
    let animated = u32_at(file, 12)?;
    if frames == 0 || frames > 100_000 || (fixed | animated) & !0x7c != 0 {
        return None;
    }
    let names = |mask: u32| UVA_TRACKS.iter().filter(|(bit, _)| mask & bit != 0).map(|(_, n)| *n).collect::<Vec<_>>();
    let (fixed_names, anim_names) = (names(fixed), names(animated));
    if file.len() != 16 + 4 * (fixed_names.len() + anim_names.len() * (frames + 1)) {
        return None;
    }
    let value = |w: usize| i32_at(file, 16 + 4 * w).map_or(0.0, |v| v as f32 / 4096.0);
    let mut out = vec![format!("Animation de texture : {frames} images, mode {mode}")];
    for (i, n) in fixed_names.iter().enumerate() {
        out.push(format!("  {n} fixe : {:.3}", value(i)));
    }
    if !anim_names.is_empty() {
        out.push(format!("  image : {}", anim_names.iter().map(|n| format!("{n:>10}")).collect::<Vec<_>>().join(" ")));
        for f in 0..=frames {
            let row: Vec<String> = (0..anim_names.len()).map(|t| format!("{:10.3}", value(fixed_names.len() + f * anim_names.len() + t))).collect();
            out.push(format!("  {f:>5} : {}", row.join(" ")));
        }
    }
    Some(out)
}

/// Animation de couleur de matériau `.msa` (même nom que sa `.tex`) en texte : en-tête u32 images N, mode, 2,
/// réglage ; puis N mots : u16 0, u16 couleur BGR555 (couleur diffuse/émise du matériau à chaque image).
pub fn msa_lines(file: &[u8]) -> Option<Vec<String>> {
    let frames = u32_at(file, 0)? as usize;
    if frames == 0 || frames > 100_000 || file.len() != 16 + 4 * frames {
        return None;
    }
    let mut out = vec![format!(
        "Animation de couleur : {frames} images, mode {}, {}, réglage {:#x}",
        u32_at(file, 4)?,
        u32_at(file, 8)?,
        u32_at(file, 12)?
    )];
    for f in 0..frames {
        let lo = u16_at(file, 16 + 4 * f)?;
        let c = u16_at(file, 18 + 4 * f)?;
        let [r, g, b, _] = bgr555(c);
        out.push(format!("  image {f:>4} : #{r:02x}{g:02x}{b:02x}{}", if lo != 0 { format!("  ({lo:#06x})") } else { String::new() }));
    }
    Some(out)
}

/// Une animation `.msa` en images : une bande de la couleur de chaque image (1/60 s chacune).
pub fn msa_frames(file: &[u8]) -> Option<Vec<(Rgba, u16)>> {
    let frames = u32_at(file, 0)? as usize;
    if frames == 0 || frames > 100_000 || file.len() != 16 + 4 * frames {
        return None;
    }
    (0..frames)
        .map(|f| {
            let c = bgr555(u16_at(file, 18 + 4 * f)?);
            Some((Rgba { width: 32, height: 32, data: c.repeat(32 * 32) }, 1))
        })
        .collect()
}
