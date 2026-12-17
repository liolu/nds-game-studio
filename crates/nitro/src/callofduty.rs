//! Call of Duty: Modern Warfare 3 - Defiance (n-Space) : le paquet `FileData.bin` / `FileInfo.bin` /
//! `FileNames.bin`, les textures de niveau coupées en morceaux (`roomset1-*.nsbtc`), les pièces de niveau
//! `BDL0` (extension `.nsbmd`), les textes (`strings.strl`, `global.lvl`, scripts...).

use nds_nitro::model3d::{MaterialOut, ModelOut, Part};
use nds_nitro::Rgba;

fn u16_at(b: &[u8], off: usize) -> Option<usize> {
    b.get(off..off.checked_add(2)?).map(|s| u16::from_le_bytes([s[0], s[1]]) as usize)
}

fn u32_at(b: &[u8], off: usize) -> Option<usize> {
    b.get(off..off.checked_add(4)?).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
}

fn i32_at(b: &[u8], off: usize) -> Option<i32> {
    b.get(off..off.checked_add(4)?).map(|s| i32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn cstr(b: &[u8], off: usize, max: usize) -> Option<String> {
    let rest = b.get(off..)?;
    let rest = &rest[..rest.len().min(max)];
    let end = rest.iter().position(|c| *c == 0).unwrap_or(rest.len());
    Some(String::from_utf8_lossy(&rest[..end]).into_owned())
}

/// Un fichier du paquet : `FileData.bin[start..end]`. `compressed` : LZ77 0x10 du BIOS (à passer à [`unpack`]).
#[derive(Clone, Debug)]
pub struct CodFile {
    pub path: String,
    pub start: usize,
    pub end: usize,
    pub compressed: bool,
}

/// Extensions toujours compressées en LZ77 0x10 dans ce jeu (`.ncgr_` = NCGR compressé).
const PACKED_EXT: [&str; 5] = ["ncgr_", "nsbtc", "nslbcc", "lpc", "crtc"];

/// La liste des fichiers du paquet.
///
/// `FileInfo.bin` : `"NRF0"`, u16 version (2), u16 nombre de dossiers D ; puis N entrées de 12 octets
/// (N = nombre de noms de `FileNames.bin`). Entrée 0..D = dossiers : u32 empreinte du nom, u16 premier
/// sous-dossier, u16 nombre de sous-dossiers, u16 premier fichier, u16 nombre de fichiers (le dossier 0 est la
/// racine). Entrée D + f = fichier f : u32 empreinte, u32 début dans `FileData.bin`, u32 taille.
/// `FileNames.bin` : N u32 = position de chaque nom (même n° que l'entrée), puis les noms terminés par 0.
pub fn files(info: &[u8], names: &[u8], data_len: usize) -> Option<Vec<CodFile>> {
    if info.get(0..4)? != b"NRF0" {
        return None;
    }
    let dirs = u16_at(info, 6)?;
    let count = info.len().saturating_sub(8) / 12;
    if dirs == 0 || dirs > count {
        return None;
    }
    let name = |i: usize| -> Option<String> {
        let at = u32_at(names, i * 4)?;
        cstr(names, at, 256)
    };
    let mut out = Vec::new();
    // Parcours en profondeur, sans récursion, avec garde contre les boucles
    let mut stack = vec![(0usize, String::new())];
    let mut seen = vec![false; dirs];
    while let Some((dir, path)) = stack.pop() {
        if dir >= dirs || seen[dir] {
            continue;
        }
        seen[dir] = true;
        let rec = 8 + dir * 12;
        let (sub_first, sub_count, file_first, file_count) = (u16_at(info, rec + 4)?, u16_at(info, rec + 6)?, u16_at(info, rec + 8)?, u16_at(info, rec + 10)?);
        for f in file_first..file_first + file_count {
            let rec = 8 + (dirs + f) * 12;
            let (Some(start), Some(size)) = (u32_at(info, rec + 4), u32_at(info, rec + 8)) else { continue };
            let end = start.checked_add(size)?;
            if end > data_len {
                continue;
            }
            let file_name = name(dirs + f).unwrap_or_else(|| format!("{f:04}.bin"));
            let compressed = PACKED_EXT.iter().any(|e| file_name.ends_with(&format!(".{e}")));
            out.push(CodFile { path: format!("{path}{file_name}"), start, end, compressed });
        }
        for s in (sub_first..sub_first + sub_count).rev() {
            let Some(n) = name(s) else { continue };
            stack.push((s, format!("{path}{n}/")));
        }
    }
    out.sort_by_key(|f| f.start);
    Some(out)
}

/// Décompresse un membre s'il commence par une en-tête LZ77 0x10/0x11 valide ; sinon le rend tel quel.
pub fn unpack(member: &[u8]) -> Vec<u8> {
    if matches!(member.first(), Some(0x10 | 0x11)) {
        if let Some(out) = nds_nitro::decompress_any(member) {
            return out;
        }
    }
    member.to_vec()
}

/// Le nom à montrer pour un fichier : `.ncgr_` (NCGR compressé) devient `.ncgr`.
pub fn display_name(path: &str) -> String {
    path.strip_suffix('_').map(str::to_string).unwrap_or_else(|| path.to_string())
}

/// Reconstitue un `.nsbtx` (BTX0) à partir des morceaux d'un dossier de niveau (déjà décompressés) :
/// `roomset1-hdr` = le bloc TEX0 sans ses données (en-tête + dictionnaires, ses décalages comptent les données
/// absentes), `roomset1-tex` = textures ordinaires, `roomset1-tex4` + `roomset1-tex4pltt` = textures 4x4
/// compressées et leurs index de palette, `roomset1-pltt` = palettes. Un morceau absent est rempli de zéros.
pub fn level_btx0(hdr: &[u8], tex: Option<&[u8]>, tex4: Option<&[u8]>, tex4pltt: Option<&[u8]>, pltt: Option<&[u8]>) -> Option<Vec<u8>> {
    if hdr.get(0..4)? != b"TEX0" {
        return None;
    }
    let block = u32_at(hdr, 4)?;
    if block < hdr.len() || block > 64 << 20 {
        return None;
    }
    let mut tex0 = vec![0u8; block];
    tex0[..hdr.len()].copy_from_slice(hdr);
    let tex_size = u16_at(hdr, 0x0c)? << 3;
    let tex_at = u32_at(hdr, 0x14)?;
    let t4_size = u16_at(hdr, 0x1c)? << 3;
    let t4_at = u32_at(hdr, 0x24)?;
    let t4p_at = u32_at(hdr, 0x28)?;
    let pl_size = u32_at(hdr, 0x30)? << 3;
    let pl_at = u32_at(hdr, 0x38)?;
    let mut put = |part: Option<&[u8]>, at: usize, size: usize| {
        if let Some(p) = part {
            let n = p.len().min(size).min(block.saturating_sub(at));
            if at < block {
                tex0[at..at + n].copy_from_slice(&p[..n]);
            }
        }
    };
    put(tex, tex_at, tex_size);
    put(tex4, t4_at, t4_size);
    put(tex4pltt, t4p_at, t4_size / 2);
    put(pltt, pl_at, pl_size);
    let mut out = Vec::with_capacity(block + 0x14);
    out.extend_from_slice(b"BTX0");
    out.extend_from_slice(&[0xff, 0xfe, 0x01, 0x00]);
    out.extend_from_slice(&((block + 0x14) as u32).to_le_bytes());
    out.extend_from_slice(&[0x10, 0x00, 0x01, 0x00]);
    out.extend_from_slice(&0x14u32.to_le_bytes());
    out.extend_from_slice(&tex0);
    Some(out)
}

/// Une texture du `.nsbtx` (BTX0) par son nom et celui de sa palette.
fn find_texture(btx: &nds_nitro::nitro::Container, tex: &str, pal: Option<&str>) -> Option<Rgba> {
    let t = btx.textures.iter().find(|t| t.name.to_string() == tex)?;
    let needs = t.params.format().desc().requires_palette;
    let p = if needs {
        Some(pal.and_then(|n| btx.palettes.iter().find(|p| p.name.to_string() == n)).or(btx.palettes.first())?)
    } else {
        None
    };
    let rgba = nds_nitro::nds::decode_texture(t, p).ok()?;
    let (width, height) = t.params.dim();
    Some(Rgba { width, height, data: rgba.0 })
}

/// Nombre de paramètres (mots de 32 bits) de chaque commande GX.
fn gx_params(cmd: u8) -> Option<usize> {
    Some(match cmd {
        0x00 | 0x11 | 0x15 | 0x41 => 0,
        0x23 | 0x71 => 2,
        0x10 | 0x12 | 0x13 | 0x14 | 0x20..=0x22 | 0x24..=0x2b | 0x30..=0x33 | 0x40 | 0x50 | 0x60 | 0x72 => 1,
        0x16 | 0x18 => 16,
        0x17 | 0x19 => 12,
        0x1a => 9,
        0x1b | 0x1c | 0x70 => 3,

        0x34 => 32,
        _ => return None,
    })
}

type Mat = [[f32; 4]; 3]; // 3 lignes x (3 colonnes + translation)

const IDENT: Mat = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];

/// `m` puis `n` (n s'applique d'abord au point, comme MTX_MULT sur la console).
fn mul(m: &Mat, n: &Mat) -> Mat {
    let mut o = [[0.0; 4]; 3];
    for r in 0..3 {
        for c in 0..4 {
            o[r][c] = (0..3).map(|k| m[r][k] * n[k][c]).sum::<f32>() + if c == 3 { m[r][3] } else { 0.0 };
        }
    }
    o
}

fn apply(m: &Mat, p: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2] + m[r][3])
}

fn rotate(m: &Mat, p: [f32; 3]) -> [f32; 3] {
    let v = [0, 1, 2].map(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2]);
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 0.0 { v.map(|x| x / l) } else { v }
}

fn fx(v: u32) -> f32 {
    v as i32 as f32 / 4096.0
}

fn s10(v: u32, shift: u32) -> f32 {
    (((v >> shift) & 0x3ff) as i32 - if (v >> shift) & 0x200 != 0 { 0x400 } else { 0 }) as f32
}

fn rgb555(c: u32) -> [f32; 4] {
    [(c & 31) as f32 / 31.0, ((c >> 5) & 31) as f32 / 31.0, ((c >> 10) & 31) as f32 / 31.0, 1.0]
}

/// Ce que lit le parcours d'une liste GX : un morceau par matériau.
struct GxState {
    parts: Vec<Part>,
    cur: usize,
    mtx: Mat,
    stack: Vec<Mat>,
    uv: [f32; 2],
    normal: [f32; 3],
    color: [f32; 4],
    prim: u32,
    first: u32,
    last: [i32; 3],
}

impl GxState {
    fn part(&mut self, material: usize) -> &mut Part {
        while self.parts.len() <= material {
            let m = self.parts.len();
            self.parts.push(Part { positions: vec![], normals: vec![], uvs: vec![], colors: vec![], indices: vec![], material: m, lit: false });
        }
        &mut self.parts[material]
    }

    fn close(&mut self) {
        let (prim, first, cur) = (self.prim, self.first, self.cur);
        let part = self.part(cur);
        let end = part.positions.len() as u32;
        triangles(prim, first, end, &mut part.indices);
        self.first = end;
    }

    fn vertex(&mut self, raw: [i32; 3]) {
        self.last = raw;
        let p = apply(&self.mtx, raw.map(|v| v as f32 / 4096.0));
        let (uv, normal, color, cur) = (self.uv, self.normal, self.color, self.cur);
        let part = self.part(cur);
        part.positions.push(p);
        part.uvs.push(uv);
        part.normals.push(normal);
        part.colors.push(color);
    }
}

fn triangles(prim: u32, first: u32, end: u32, out: &mut Vec<u32>) {
    if end <= first {
        return;
    }
    let n = end - first;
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
        3 => (0..n.saturating_sub(2) / 2).for_each(|i| {
            let b = first + 2 * i;
            out.extend([b, b + 1, b + 3, b, b + 3, b + 2]);
        }),
        _ => {}
    }
}

/// Une pièce de niveau `BDL0` (fichiers `levels/*/r_*.nsbmd`, `ro*.nsbmd`), avec ses textures prises dans le
/// `.nsbtx` reconstitué par [`level_btx0`] (`btx`, facultatif).
///
/// En-tête Nitro `"BDL0"` (u16 BOM, u16 version 2, u32 taille, u16 0x10, u16 3 blocs) puis 3 décalages de bloc ;
/// seul le premier sert : u32 nombre de modèles (1), u32 décalage du modèle (relatif au bloc). Le modèle (base B) :
/// u32 empreinte du nom, u8 objets, u8 matériaux, u8 textures, u8 palettes, u16 ?, u16 taille de la liste en mots,
/// stats, boîte englobante, puis en B+0x2c six u32 relatifs à B : objets, matériaux, noms de texture, noms de
/// palette, en-tête de liste, liste GX. Objet = empreinte, drapeaux, matrice 3x4 et échelle (fx32). Matériau =
/// 0x30 octets : empreinte, u16 ?, u16 ?, u32 (relatif à B) vers son u16 = position (en mots) de ses
/// commandes dans la liste GX, DIF_AMB, SPE_EMI, POLYGON_ATTR, masque, TEXIMAGE_PARAM (répétition), ?, u16 largeur,
/// u16 hauteur, échelles s/t. Noms de texture/palette : 16 octets + u16 nombre de matériaux + u16 décalage (depuis l'entrée) de
/// leur liste d'index (u8). La liste GX est la vraie liste de la console (matrices, couleurs, sommets) ; les
/// adresses de texture y sont à 0 (remplies au chargement) : on passe au matériau i quand la lecture arrive à
/// sa position.
pub fn bdl_model(bdl: &[u8], btx: Option<&[u8]>, name: &str) -> Option<ModelOut> {
    if bdl.get(0..4)? != b"BDL0" {
        return None;
    }
    let block = u32_at(bdl, 0x10)?;
    let b = block + u32_at(bdl, block + 4)?;
    let n_mat = *bdl.get(b + 5)? as usize;
    let at = |i: usize| -> Option<usize> { Some(b + u32_at(bdl, b + 0x2c + i * 4)?) };
    let (mat_at, tex_at, pal_at, dl_at) = (at(1)?, at(2)?, at(3)?, at(5)?);
    let n_tex = *bdl.get(b + 6)? as usize;
    let n_pal = *bdl.get(b + 7)? as usize;
    let dl_words = u16_at(bdl, at(4)? + 6)?;
    let dl = bdl.get(dl_at..(dl_at + dl_words * 4).min(bdl.len()))?;

    // Texture et palette de chaque matériau
    let mut tex_of = vec![None; n_mat];
    let mut pal_of = vec![None; n_mat];
    for (list_at, count, slot) in [(tex_at, n_tex, &mut tex_of), (pal_at, n_pal, &mut pal_of)] {
        for t in 0..count {
            let e = list_at + t * 20;
            let Some(n) = cstr(bdl, e, 16) else { continue };
            let (Some(k), Some(off)) = (u16_at(bdl, e + 16), u16_at(bdl, e + 18)) else { continue };
            for j in 0..k {
                if let Some(&m) = bdl.get(e + off + j) {
                    if let Some(s) = slot.get_mut(m as usize) {
                        *s = Some(n.clone());
                    }
                }
            }
        }
    }
    let container = btx.and_then(|x| nds_nitro::model3d::read(x).ok());
    let mut warnings = Vec::new();
    let mut materials = Vec::new();
    let mut starts = std::collections::HashMap::new();
    for i in 0..n_mat {
        let m = mat_at + i * 0x30;
        if let Some(pos) = u32_at(bdl, m + 8).and_then(|p| u16_at(bdl, b + p)) {
            starts.insert(pos, i);
        }
        let poly = u32_at(bdl, m + 0x14).unwrap_or(0);
        let param = u32_at(bdl, m + 0x1c).unwrap_or(0);
        let texture = match (&container, &tex_of[i]) {
            (Some(c), Some(t)) => {
                let found = find_texture(c, t, pal_of[i].as_deref());
                if found.is_none() {
                    warnings.push(format!("texture introuvable : {t}"));
                }
                found
            }
            _ => None,
        };
        materials.push(MaterialOut {
            name: tex_of[i].clone().unwrap_or_else(|| format!("mat{i}")),
            texture,
            texture_name: tex_of[i].clone(),
            repeat_s: param & (1 << 16) != 0,
            repeat_t: param & (1 << 17) != 0,
            mirror_s: param & (1 << 18) != 0,
            mirror_t: param & (1 << 19) != 0,
            alpha: ((poly >> 16) & 31) as f32 / 31.0,
            cull_back: poly & 0x40 == 0,
        });
    }
    // Taille en texels de chaque matériau (pour les UV en 1/16 de texel)
    let sizes: Vec<(f32, f32)> = (0..n_mat)
        .map(|i| {
            let m = mat_at + i * 0x30;
            let tw = materials[i].texture.as_ref().map(|t| t.width as f32);
            let th = materials[i].texture.as_ref().map(|t| t.height as f32);
            (tw.or(u16_at(bdl, m + 0x24).map(|v| v as f32)).unwrap_or(1.0).max(1.0), th.or(u16_at(bdl, m + 0x26).map(|v| v as f32)).unwrap_or(1.0).max(1.0))
        })
        .collect();

    let mut st = GxState { parts: vec![], cur: 0, mtx: IDENT, stack: vec![IDENT; 32], uv: [0.0; 2], normal: [0.0; 3], color: [1.0; 4], prim: 0, first: 0, last: [0; 3] };
    let mut stored = vec![IDENT; 32];
    let word = |w: usize| u32_at(dl, w * 4).map(|v| v as u32);
    let mut w = 0usize;
    let total = dl.len() / 4;
    'outer: while w < total {
        if let Some(&m) = starts.get(&w) {
            if m != st.cur {
                st.close();
                st.cur = m;
                st.first = st.part(m).positions.len() as u32;
            }
        }
        let packet = word(w)?;
        w += 1;
        let cmds = packet.to_le_bytes();
        // Dans un paquet, les commandes 0 de fin ne comptent pas
        let used = 4 - cmds.iter().rev().take_while(|c| **c == 0).count();
        for &c in &cmds[..used.max(1)] {
            let Some(n) = gx_params(c) else { break 'outer };
            if w + n > total {
                break 'outer;
            }
            let p: Vec<u32> = (0..n).map(|k| word(w + k).unwrap_or(0)).collect();
            w += n;
            match c {
                0x11 => st.stack.push(st.mtx),
                0x12 => st.mtx = st.stack.pop().unwrap_or(IDENT),
                0x13 => stored[(p[0] & 31) as usize] = st.mtx,
                0x14 => st.mtx = stored[(p[0] & 31) as usize],
                0x15 => st.mtx = IDENT,
                0x17 | 0x19 => {
                    let v: Vec<f32> = p.iter().map(|x| fx(*x)).collect();
                    // 4 lignes de 3 (lignes = vecteurs de base, puis translation), transposées
                    let n: Mat = [[v[0], v[3], v[6], v[9]], [v[1], v[4], v[7], v[10]], [v[2], v[5], v[8], v[11]]];
                    st.mtx = if c == 0x17 { n } else { mul(&st.mtx, &n) };
                }
                0x1a => {
                    let v: Vec<f32> = p.iter().map(|x| fx(*x)).collect();
                    let n: Mat = [[v[0], v[3], v[6], 0.0], [v[1], v[4], v[7], 0.0], [v[2], v[5], v[8], 0.0]];
                    st.mtx = mul(&st.mtx, &n);
                }
                0x1b => {
                    let n: Mat = [[fx(p[0]), 0.0, 0.0, 0.0], [0.0, fx(p[1]), 0.0, 0.0], [0.0, 0.0, fx(p[2]), 0.0]];
                    st.mtx = mul(&st.mtx, &n);
                }
                0x1c => {
                    let n: Mat = [[1.0, 0.0, 0.0, fx(p[0])], [0.0, 1.0, 0.0, fx(p[1])], [0.0, 0.0, 1.0, fx(p[2])]];
                    st.mtx = mul(&st.mtx, &n);
                }
                0x20 => {
                    st.color = rgb555(p[0]);
                }
                0x21 => {
                    let n = [s10(p[0], 0) / 512.0, s10(p[0], 10) / 512.0, s10(p[0], 20) / 512.0];
                    st.normal = rotate(&st.mtx, n);
                    let cur = st.cur;
                    st.part(cur).lit = true;
                }
                0x22 => {
                    let (sw, sh) = sizes.get(st.cur).copied().unwrap_or((1.0, 1.0));
                    let s = (p[0] & 0xffff) as u16 as i16 as f32 / 16.0;
                    let t = (p[0] >> 16) as u16 as i16 as f32 / 16.0;
                    st.uv = [s / sw, t / sh];
                }
                0x23 => st.vertex([(p[0] & 0xffff) as u16 as i16 as i32, (p[0] >> 16) as u16 as i16 as i32, (p[1] & 0xffff) as u16 as i16 as i32]),
                0x24 => st.vertex([s10(p[0], 0) as i32 * 64, s10(p[0], 10) as i32 * 64, s10(p[0], 20) as i32 * 64]),
                0x25 => st.vertex([(p[0] & 0xffff) as u16 as i16 as i32, (p[0] >> 16) as u16 as i16 as i32, st.last[2]]),
                0x26 => st.vertex([(p[0] & 0xffff) as u16 as i16 as i32, st.last[1], (p[0] >> 16) as u16 as i16 as i32]),
                0x27 => st.vertex([st.last[0], (p[0] & 0xffff) as u16 as i16 as i32, (p[0] >> 16) as u16 as i16 as i32]),
                0x28 => {
                    let d = [s10(p[0], 0) as i32, s10(p[0], 10) as i32, s10(p[0], 20) as i32];
                    st.vertex([st.last[0] + d[0], st.last[1] + d[1], st.last[2] + d[2]]);
                }
                0x30 => {
                    // Couleur diffuse utilisée comme couleur de sommet (bit 15)
                    if p[0] & 0x8000 != 0 {
                        st.color = rgb555(p[0]);
                    }
                }
                0x40 => {
                    st.close();
                    st.prim = p[0] & 3;
                    let cur = st.cur;
                    st.first = st.part(cur).positions.len() as u32;
                }
                0x41 => st.close(),
                _ => {}
            }
        }
    }
    st.close();
    let mut parts: Vec<Part> = st.parts.into_iter().filter(|p| !p.indices.is_empty()).collect();
    if parts.is_empty() {
        return None;
    }
    while materials.len() < parts.iter().map(|p| p.material + 1).max().unwrap_or(0) {
        let i = materials.len();
        materials.push(MaterialOut { name: format!("mat{i}"), texture: None, texture_name: None, repeat_s: true, repeat_t: true, mirror_s: false, mirror_t: false, alpha: 1.0, cull_back: false });
    }
    let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
    let (mut vc, mut tc) = (0, 0);
    for p in &mut parts {
        for v in &p.positions {
            for k in 0..3 {
                min[k] = min[k].min(v[k]);
                max[k] = max[k].max(v[k]);
            }
        }
        vc += p.positions.len();
        tc += p.indices.len() / 3;
    }

    Some(ModelOut { name: name.to_string(), parts, materials, min, max, vertex_count: vc, triangle_count: tc, warnings })
}

/// Les textes du jeu (`strings.strl`), une ligne par texte : `[langue] n° empreinte : texte`.
///
/// En-tête : BOM UTF-8 + 0, u32 ?, u32 nombre de langues L ; 0x0C : 12 empreintes de langue ; 0x3C : 12 nombres
/// de textes ; 0x68 : 17 u32 = nombre de symboles par longueur de code (0..16 bits) ; 0xAC : 17 u32 = fin (position
/// dans le fichier) des symboles de chaque longueur ; 0xEC : 17 u32 = fin des codes de chaque longueur (un octet par
/// symbole, même ordre) ; 0x12C (partagé avec la dernière fin) : 12 u32 = table des textes de chaque langue ; 0x15C : 12 u32 = début des données.
/// Table des textes : 12 octets par texte (u32 empreinte, u32 taille en octets, u32 décalage dans les données).
/// Chaque texte est un code de Huffman canonique (bits de poids fort d'abord) d'octets UTF-8, fini par l'octet 0.
pub fn strl_lines(file: &[u8]) -> Option<Vec<String>> {
    Some(strl_texts(file)?.into_iter().map(|(lang, i, hash, text)| format!("[{lang}] {i} {hash:08x} : {}", text.replace('\n', "\\n"))).collect())
}

/// Les textes de `strings.strl` : (langue, n°, empreinte, texte). Voir [`strl_lines`] pour le format.
pub fn strl_texts(file: &[u8]) -> Option<Vec<(usize, usize, u32, String)>> {
    if file.get(0..3)? != [0xef, 0xbb, 0xbf] {
        return None;
    }
    let langs = u32_at(file, 8)?.min(12);
    // (longueur, code) -> octet
    let mut table = std::collections::HashMap::new();
    for len in 1..=16usize {
        let count = u32_at(file, 0x68 + len * 4)?;
        let sym_end = u32_at(file, 0xac + len * 4)?;
        let code_end = u32_at(file, 0xec + len * 4)?;
        for k in 0..count {
            let sym = *file.get((sym_end + k).checked_sub(count)?)?;
            let code = *file.get((code_end + k).checked_sub(count)?)? as u32;
            table.insert((len, code), sym);
        }
    }
    if table.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for lang in 0..langs {
        let n = u32_at(file, 0x3c + lang * 4)?.min(100_000);
        let (tab, data) = (u32_at(file, 0x12c + lang * 4)?, u32_at(file, 0x15c + lang * 4)?);
        for i in 0..n {
            let e = tab + i * 12;
            let (Some(hash), Some(size), Some(off)) = (u32_at(file, e), u32_at(file, e + 4), u32_at(file, e + 8)) else { break };
            let Some(bits) = file.get(data + off..data + off + size) else { continue };
            let mut text = Vec::new();
            let (mut code, mut len) = (0u32, 0usize);
            'bits: for byte in bits {
                for j in (0..8).rev() {
                    code = code << 1 | ((byte >> j) & 1) as u32;
                    len += 1;
                    if let Some(&c) = table.get(&(len, code)) {
                        if c == 0 {
                            break 'bits;
                        }
                        text.push(c);
                        (code, len) = (0, 0);
                    } else if len > 16 {
                        break 'bits;
                    }
                }
            }
            out.push((lang, i, hash as u32, String::from_utf8_lossy(&text).into_owned()));
        }
    }
    Some(out)
}

/// Une collision `.cvhm` en modèle 3D (une couleur par type de surface).
///
/// En-tête : u8 version (6), u8 nombre de blocs B, u8 nombre de types de surface - 1, puis en 0x18 B blocs de
/// 0x28 octets : i16 parent (-1), u16 sommets, u16 triangles, u16 nœuds, ..., 3 i32 (centre ?), en +0x24 0x1000.
/// Puis pour chaque bloc : sommets (3 i32, 1/4096), triangles (3 u16 n° de sommet du bloc + u16 type de surface),
/// nœuds d'arbre de boîtes (28 octets : u16, u16, boîte min/max en 6 i32). À la fin : empreintes des types de
/// surface, u16, nom (ex. `H_DINE`).
pub fn cvhm_model(file: &[u8], name: &str) -> Option<ModelOut> {
    if *file.first()? != 6 {
        return None;
    }
    let blocks = *file.get(1)? as usize;
    let mut at = 0x18 + blocks * 0x28;
    let colors = [[0.75, 0.75, 0.75, 1.0], [0.85, 0.55, 0.35, 1.0], [0.45, 0.75, 0.45, 1.0], [0.45, 0.6, 0.9, 1.0], [0.9, 0.85, 0.4, 1.0], [0.8, 0.45, 0.8, 1.0], [0.5, 0.85, 0.85, 1.0], [0.9, 0.4, 0.4, 1.0]];
    let mut part = Part { positions: vec![], normals: vec![], uvs: vec![], colors: vec![], indices: vec![], material: 0, lit: true };
    let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
    for b in 0..blocks {
        let h = 0x18 + b * 0x28;
        let (nv, nt, nn) = (u16_at(file, h + 2)?, u16_at(file, h + 4)?, u16_at(file, h + 6)?);
        let verts = at;
        let tris = verts + nv * 12;
        at = tris + nt * 8 + nn * 28;
        if at > file.len() {
            return None;
        }
        let vertex = |i: usize| -> Option<[f32; 3]> {
            if i >= nv {
                return None;
            }
            Some([0, 1, 2].map(|k| i32_at(file, verts + i * 12 + k * 4).unwrap_or(0) as f32 / 4096.0))
        };
        for t in 0..nt {
            let e = tris + t * 8;
            let (Some(a), Some(bb), Some(c)) = (vertex(u16_at(file, e)?), vertex(u16_at(file, e + 2)?), vertex(u16_at(file, e + 4)?)) else { continue };
            let kind = u16_at(file, e + 6)?;
            let u = [bb[0] - a[0], bb[1] - a[1], bb[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-9);
            let n = n.map(|x| x / l);
            for p in [a, bb, c] {
                for k in 0..3 {
                    min[k] = min[k].min(p[k]);
                    max[k] = max[k].max(p[k]);
                }
                part.indices.push(part.positions.len() as u32);
                part.positions.push(p);
                part.normals.push(n);
                part.uvs.push([0.0, 0.0]);
                part.colors.push(colors[kind % colors.len()]);
            }
        }
    }
    if part.indices.is_empty() {
        return None;
    }
    let (vertex_count, triangle_count) = (part.positions.len(), part.indices.len() / 3);
    let material = MaterialOut { name: name.to_string(), texture: None, texture_name: None, repeat_s: false, repeat_t: false, mirror_s: false, mirror_t: false, alpha: 1.0, cull_back: false };
    Some(ModelOut { name: name.to_string(), parts: vec![part], materials: vec![material], min, max, vertex_count, triangle_count, warnings: vec![] })
}

/// Les pièces d'un niveau (`global.roo`) en texte. u16 version (4), u16 nombre de pièces P, u16 ?, u16 ? ;
/// par pièce 32 octets : boîte (6 i32, 1/4096), u16 début et u8 nombre (+24, +27) dans une table de liens qui
/// suit les pièces (non décodée), u32 ? ; à la fin, P noms terminés par 0 (le nom de la collision `H_*`, la pièce
/// dessinée correspondante est `r_*.nsbmd` dans le même dossier).
pub fn roo_lines(file: &[u8]) -> Option<Vec<String>> {
    let rooms = u16_at(file, 2)?;
    if 8 + rooms * 32 > file.len() || rooms == 0 {
        return None;
    }
    // Les noms : les P dernières chaînes du fichier
    let body = file.strip_suffix(&[0u8])?;
    let names: Vec<String> = body.rsplitn(rooms + 1, |c| *c == 0).take(rooms).map(|n| String::from_utf8_lossy(n).into_owned()).collect::<Vec<_>>().into_iter().rev().collect();
    let mut out = vec![format!("{rooms} pièces")];
    for r in 0..rooms {
        let e = 8 + r * 32;
        let v: Vec<f32> = (0..6).map(|k| i32_at(file, e + k * 4).unwrap_or(0) as f32 / 4096.0).collect();
        out.push(format!(
            "{r} {} : boîte ({:.1}, {:.1}, {:.1}) / ({:.1}, {:.1}, {:.1}), liens {} x{}",
            names.get(r).map(String::as_str).unwrap_or("?"),
            v[0], v[1], v[2], v[3], v[4], v[5],
            u16_at(file, e + 24).unwrap_or(0),
            file.get(e + 27).copied().unwrap_or(0)
        ));
    }
    Some(out)
}

/// `sound_all.sd` en texte : u32 2, u32 nombre N, puis N entrées de 36 octets : u32 empreinte du nom du son,
/// u16 n° du son dans `sound_all.sdat`, u16 0xCCCC, puis réglages (volume 0x7F...).
pub fn sd_lines(file: &[u8]) -> Option<Vec<String>> {
    let n = u32_at(file, 4)?;
    if 8 + n * 36 > file.len() {
        return None;
    }
    Some((0..n).map(|i| {
        let e = 8 + i * 36;
        let rest: Vec<String> = (0..7).map(|k| u32_at(file, e + 8 + k * 4).unwrap_or(0).to_string()).collect();
        format!("{i} {:08x} -> son {} ({})", u32_at(file, e).unwrap_or(0), u16_at(file, e + 4).unwrap_or(0), rest.join(" "))
    }).collect())
}

/// `digitalmusic.smb` en texte : u32 2, u32 nombre de musiques M, u32 nombre de liens K ; M entrées de 20 octets
/// (u32 empreinte, u32 n°, u32, u32, u32 volume) puis K paires de u32.
pub fn smb_lines(file: &[u8]) -> Option<Vec<String>> {
    let (m, k) = (u32_at(file, 4)?, u32_at(file, 8)?);
    if 12 + m * 20 + k * 8 > file.len() {
        return None;
    }
    let mut out: Vec<String> = (0..m)
        .map(|i| {
            let e = 12 + i * 20;
            let v: Vec<usize> = (0..5).map(|j| u32_at(file, e + j * 4).unwrap_or(0)).collect();
            format!("musique {i} {:08x} : n° {} {} {} volume {}", v[0], v[1], v[2], v[3], v[4])
        })
        .collect();
    let b = 12 + m * 20;
    out.extend((0..k).map(|i| format!("lien {i} : {} {}", u32_at(file, b + i * 8).unwrap_or(0), u32_at(file, b + i * 8 + 4).unwrap_or(0))));
    Some(out)
}

/// Les chaînes lisibles d'un fichier (noms d'objets, d'événements...) : pour `script.nslbc_dbg` (u32 1, u32
/// taille, puis les noms des étiquettes du script `script.nslbcc`), `objects.lpc`, `cpsb`, etc.
pub fn strings_lines(file: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = Vec::new();
    for (i, &c) in file.iter().enumerate() {
        if (0x20..0x7f).contains(&c) {
            cur.push(c);
        } else {
            if cur.len() >= 4 && c == 0 {
                out.push(format!("{:#07x} {}", i - cur.len(), String::from_utf8_lossy(&cur)));
            }
            cur.clear();
        }
    }
    out
}

/// Le générique (`credits.crdb`) en texte, avec les textes de `strings.strl` (1re langue). u32 1, u32 nombre N,
/// 8 octets à 0, puis N enregistrements de 12 octets (u32 commande/style, u32 empreinte du texte ou valeur, u32) :
/// chaque empreinte connue de `strings.strl` est remplacée par son texte.
pub fn crdb_lines(crdb: &[u8], strl: &[u8]) -> Option<Vec<String>> {
    let n = u32_at(crdb, 4)?;
    if 16 + n * 12 > crdb.len() {
        return None;
    }
    let texts: std::collections::HashMap<u32, String> = strl_texts(strl)?.into_iter().filter(|t| t.0 == 0).map(|t| (t.2, t.3)).collect();
    let mut out = Vec::new();
    for i in 0..n {
        let e = 16 + i * 12;
        let v: Vec<u32> = (0..3).map(|k| u32_at(crdb, e + k * 4).unwrap_or(0) as u32).collect();
        match texts.get(&v[1]) {
            Some(t) => out.push(format!("{:08x} {}  ({})", v[0], t, v[2])),
            None => out.push(format!("{:08x} {:08x} {:08x}", v[0], v[1], v[2])),
        }
    }
    Some(out)
}

/// Un écran (NSCR) en 256 couleurs avec palettes étendues : les `.nclr` 8 bits du jeu ont 16 palettes de
/// 256 couleurs (0x2000 octets) et le n° de palette de chaque case de l'écran choisit l'une d'elles (couleur =
/// palette * 256 + index). En 16 couleurs, ou sans palettes étendues, c'est le rendu ordinaire.
pub fn render_screen_ext(screen: &nds_nitro::g2d::Screen, tiles: &nds_nitro::g2d::Tiles, palette: &nds_nitro::g2d::Palette) -> Rgba {
    if !tiles.bpp8 || tiles.linear || palette.colors.len() <= 256 {
        return nds_nitro::g2d::render_screen(screen, tiles, palette);
    }
    let (wt, ht) = (screen.width / 8, screen.height / 8);
    let mut out = Rgba { width: screen.width, height: screen.height, data: vec![0; (screen.width * screen.height * 4) as usize] };
    for ty in 0..ht {
        for tx in 0..wt {
            let Some(&e) = screen.entries.get((ty * wt + tx) as usize) else { continue };
            let (tile, bank) = ((e & 0x3ff) as usize, (e >> 12) as usize);
            for y in 0..8usize {
                for x in 0..8usize {
                    let sx = if e & 0x400 != 0 { 7 - x } else { x };
                    let sy = if e & 0x800 != 0 { 7 - y } else { y };
                    let index = tiles.pixels.get(tile * 64 + sy * 8 + sx).copied().unwrap_or(0) as usize;
                    if index == 0 {
                        continue;
                    }
                    let c = palette.colors.get(bank * 256 + index).or(palette.colors.get(index)).copied().unwrap_or([255, 0, 255, 255]);
                    let at = (((ty as usize * 8 + y) * screen.width as usize) + tx as usize * 8 + x) * 4;
                    if let Some(d) = out.data.get_mut(at..at + 4) {
                        d.copy_from_slice(&c);
                    }
                }
            }
        }
    }
    out
}

/// La palette d'une image de `nitrochr/` (rien dans les fichiers ne la désigne ; les `.nclr` sont partagés) :
/// le `.nclr` de même nom s'il existe ; sinon ceux dont le nom partage le plus de mots avec celui de l'image
/// (mots séparés par `_`, un mot de 4 lettres ou plus qui commence l'autre compte, `cod7`/`cod8`/`pal` ignorés,
/// ex. `cod8_levelscreen_mp_10_lobby` -> `cod8_mp_levels_pal` / `cod8_mp_levels_final_pal`), départagés par
/// [`pick_palette`] (image la plus lisse). `palettes` = noms sans dossier ni extension et palettes lues.
pub fn palette_for(image: &str, names: &[&str], screen: &nds_nitro::g2d::Screen, tiles: &nds_nitro::g2d::Tiles, palettes: &[nds_nitro::g2d::Palette]) -> Option<usize> {
    if let Some(i) = names.iter().position(|p| *p == image) {
        return Some(i);
    }
    let words = |n: &str| -> Vec<String> { n.split('_').filter(|w| !["cod7", "cod8", "pal", ""].contains(w)).map(str::to_string).collect() };
    let mine = words(image);
    let same = |a: &str, b: &str| a == b || (a.len() >= 4 && b.len() >= 4 && (a.starts_with(b) || b.starts_with(a)));
    let scores: Vec<usize> = names.iter().map(|n| words(n).iter().filter(|w| mine.iter().any(|m| same(m, w))).count()).collect();
    let top = scores.iter().copied().max().unwrap_or(0);
    let candidates: Vec<usize> = if top > 0 { (0..names.len()).filter(|i| scores[*i] == top).collect() } else { (0..names.len().min(palettes.len())).collect() };
    let subset: Vec<nds_nitro::g2d::Palette> = candidates.iter().filter_map(|i| palettes.get(*i)).map(|p| nds_nitro::g2d::Palette { colors: p.colors.clone() }).collect();
    pick_palette(screen, tiles, &subset).and_then(|k| candidates.get(k).copied())
}

/// Choisit, parmi des palettes, celle qui donne l'image la plus « lisse » : écart moyen entre pixels voisins
/// rapporté au contraste de toute l'image ; une image presque unie est écartée. Rend le n° de la palette.
pub fn pick_palette(screen: &nds_nitro::g2d::Screen, tiles: &nds_nitro::g2d::Tiles, palettes: &[nds_nitro::g2d::Palette]) -> Option<usize> {
    if palettes.len() == 1 {
        return Some(0);
    }
    let mut best: Option<(usize, f64)> = None;
    for (i, pal) in palettes.iter().enumerate() {
        let img = render_screen_ext(screen, tiles, pal);
        let (w, h) = (img.width as usize, img.height as usize);
        if w < 2 || h < 2 {
            continue;
        }
        let luma = |x: usize, y: usize| -> f64 {
            let p = &img.data[(y * w + x) * 4..(y * w + x) * 4 + 3];
            0.3 * p[0] as f64 + 0.59 * p[1] as f64 + 0.11 * p[2] as f64
        };
        let (mut sum, mut sum2, mut diff, mut n) = (0.0, 0.0, 0.0, 0.0);
        for y in (0..h - 1).step_by(2) {
            for x in 0..w - 1 {
                let l = luma(x, y);
                sum += l;
                sum2 += l * l;
                diff += (l - luma(x + 1, y)).abs() + (l - luma(x, y + 1)).abs();
                n += 1.0;
            }
        }
        let mean = sum / n;
        let sd = (sum2 / n - mean * mean).max(0.0).sqrt();
        if sd < 8.0 {
            continue;
        }
        let score = diff / n / sd;
        if best.map_or(true, |b| score < b.1) {
            best = Some((i, score));
        }
    }
    best.map(|b| b.0)
}
