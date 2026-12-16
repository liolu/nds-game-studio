//! Ratatouille (ALWE) : formats maison du moteur « Helix ».
//!
//! Beaucoup de fichiers sont dans un gzip maison : en-tête de 10 octets `1f 8b 08 00` + taille décompressée (u32)
//! + 2 octets, puis un flux deflate brut ; le CRC de fin vaut 0 (un gunzip normal le refuse).

use nds_nitro::g2d::{raw_palette, render_texel, Palette, Texel};
use nds_nitro::model3d::ModelOut;
use nds_nitro::Rgba;

// --------------------------------------------------------------------------------------------
//  Outils
// --------------------------------------------------------------------------------------------

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

fn i32_at(b: &[u8], o: usize) -> Option<i32> {
    u32_at(b, o).map(|v| v as i32)
}

/// Le contenu d'un fichier gzip maison (`1f 8b 08 00`, taille décompressée à l'octet 4, deflate brut à l'octet 10) ;
/// `None` si ce n'en est pas un.
pub fn gunzip(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.get(0..3) != Some(&[0x1f, 0x8b, 0x08]) {
        return None;
    }
    let flags = *bytes.get(3)?;
    let mut at = 10;
    if flags & 4 != 0 {
        at += 2 + u16_at(bytes, at)? as usize;
    }
    for bit in [8u8, 16] {
        if flags & bit != 0 {
            at += bytes.get(at..)?.iter().position(|&c| c == 0)? + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    miniz_oxide::inflate::decompress_to_vec(bytes.get(at..)?).ok()
}

/// Le fichier décompressé s'il est dans le gzip maison, sinon tel quel.
pub fn unpack(bytes: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    match gunzip(bytes) {
        Some(out) => std::borrow::Cow::Owned(out),
        None => std::borrow::Cow::Borrowed(bytes),
    }
}

// --------------------------------------------------------------------------------------------
//  Textures .tex et palettes .pal
// --------------------------------------------------------------------------------------------

/// En-tête d'une texture `.tex` (ou d'une palette `.pal`, même en-tête).
pub struct TexInfo {
    /// Format de texture de la DS (1 A3I5, 2 4 couleurs, 3 16 couleurs, 4 256 couleurs, 5 4x4 compressé, 6 A5I3, 7 direct).
    pub format: u32,
    pub width: u32,
    pub height: u32,
    /// La couleur 0 est transparente.
    pub transparent0: bool,
    /// Début des pixels.
    pub data_at: usize,
}

/// En-tête `.tex` / `.pal` (après le gzip maison) : u16 version (9, ou 8 pour quelques fichiers « placeholder »),
/// u16 format DS, u16 couleur 0 transparente (1) ou non (0), u16 log2(largeur/8), u16 log2(hauteur/8) ; en version 9
/// suivent u32 taille des texels et u32 taille des index de palette (seulement pour le format 5), donc 18 octets
/// d'en-tête, 10 en version 8. Puis les pixels, rangés comme dans la VRAM de la DS. La `.pal` a le même en-tête
/// (taille à 0) suivi des couleurs BGR555.
pub fn tex_info(file: &[u8]) -> Option<TexInfo> {
    let version = u16_at(file, 0)?;
    let data_at = match version {
        9 => 18,
        8 => 10,
        _ => return None,
    };
    let format = u16_at(file, 2)? as u32;
    let flag = u16_at(file, 4)?;
    let (wl, hl) = (u16_at(file, 6)?, u16_at(file, 8)?);
    if !(1..=7).contains(&format) || flag > 1 || wl > 7 || hl > 7 || file.len() < data_at {
        return None;
    }
    Some(TexInfo { format, width: 8 << wl, height: 8 << hl, transparent0: flag == 1, data_at })
}

/// Les couleurs d'une palette `.pal` (même en-tête que `.tex`, puis couleurs BGR555).
pub fn read_pal(file: &[u8]) -> Option<Palette> {
    let file = unpack(file);
    let info = tex_info(&file)?;
    let colors = file.get(info.data_at..)?;
    if colors.len() < 2 {
        return None;
    }
    Some(raw_palette(colors))
}

/// Les chemins où chercher la palette d'une texture `chemin/nom.tex`, dans l'ordre : `chemin/nom.pal` (presque
/// toujours), puis `chemin/../pal/nom.pal` (dossier `placeholder/tex` à côté de `placeholder/pal`).
pub fn palette_paths(tex_path: &str) -> Vec<String> {
    let stem = tex_path.strip_suffix(".tex").unwrap_or(tex_path);
    let mut out = vec![format!("{stem}.pal")];
    if let Some((dir, name)) = stem.rsplit_once('/') {
        if let Some((parent, _)) = dir.rsplit_once('/') {
            out.push(format!("{parent}/pal/{name}.pal"));
        }
    }
    out
}

/// La texture d'une palette `chemin/nom.pal` : `nom.tex` dans le même dossier ; sinon c'est une palette de rechange
/// `base_variante.pal` (ex. `water_beef.pal` pour `water.tex`, `carrot_n.pal` pour `carrot.tex`) : on enlève des
/// morceaux `_xxx` à la fin, puis on prend une texture du dossier qui commence comme elle (`arrow_done.pal` ->
/// `arrow_notdone.tex`) ; puis `chemin/../tex/nom.tex`. `textures` = les `.tex` du même dossier (noms seuls).
/// Les palettes de `shared/font` vont avec les polices `.sts`, pas avec une `.tex`.
pub fn texture_for_palette(pal_path: &str, textures: &[&str]) -> Option<String> {
    let stem = pal_path.strip_suffix(".pal").unwrap_or(pal_path);
    let (dir, name) = stem.rsplit_once('/').unwrap_or(("", stem));
    let with_dir = |n: &str| if dir.is_empty() { format!("{n}.tex") } else { format!("{dir}/{n}.tex") };
    let has = |n: &str| textures.iter().any(|t| t.strip_suffix(".tex").unwrap_or(t).eq_ignore_ascii_case(n));
    let mut base = name;
    loop {
        if has(base) {
            return Some(with_dir(base));
        }
        match base.rsplit_once('_') {
            Some((b, _)) => base = b,
            None => break,
        }
    }
    let first = name.split('_').next().unwrap_or(name);
    if let Some(t) = textures.iter().find(|t| t.split('_').next().unwrap_or("").eq_ignore_ascii_case(first)) {
        return Some(with_dir(t.strip_suffix(".tex").unwrap_or(t)));
    }
    let (parent, folder) = dir.rsplit_once('/')?;
    (folder == "pal").then(|| format!("{parent}/tex/{name}.tex"))
}

/// Palette grise de secours (texture sans `.pal`, ex. `vent_frame.tex`).
fn gray_palette(format: u32) -> Palette {
    let n: u32 = match format {
        1 => 32,
        2 => 4,
        3 => 16,
        6 => 8,
        _ => 256,
    };
    Palette { colors: (0..n).map(|i| {
        let v = (i * 255 / (n - 1)) as u8;
        [v, v, v, 255]
    }).collect() }
}

/// Une texture `.tex` en RGBA, avec sa palette `.pal` (voir [`palette_paths`] ; sans palette : gris). Le format 5
/// (4x4 compressé) a ses texels (taille u32 à l'octet 10) puis ses index de palette (u32 à 14).
pub fn render_tex(tex: &[u8], pal: Option<&[u8]>) -> Option<Rgba> {
    let tex = unpack(tex);
    let info = tex_info(&tex)?;
    let data = tex.get(info.data_at..)?;
    let palette = match pal {
        Some(p) => read_pal(p)?,
        None => gray_palette(info.format),
    };
    let count = (info.width * info.height) as usize;
    let needed = match info.format {
        2 => count / 4,
        3 => count / 2,
        5 => count / 4 + count / 8,
        7 => count * 2,
        _ => count,
    };
    if data.len() < needed {
        return None;
    }
    if info.format == 5 {
        return Some(render_4x4(info.width, info.height, &data[..count / 4], &data[count / 4..needed], &palette));
    }
    let mut texel = Texel::new(info.format, info.width, info.height, data);
    texel.opaque = !info.transparent0;
    render_texel(&texel, &palette).ok()
}

fn render_4x4(width: u32, height: u32, texels: &[u8], index: &[u8], palette: &Palette) -> Rgba {
    let (w, h) = (width as usize, height as usize);
    let mut out = Rgba { width, height, data: vec![0; w * h * 4] };
    let color = |i: usize| palette.colors.get(i).copied().unwrap_or([0, 0, 0, 255]);
    let mix = |a: [u8; 4], b: [u8; 4], wa: u32, wb: u32| {
        let m = |x: u8, y: u8| ((x as u32 * wa + y as u32 * wb) / (wa + wb)) as u8;
        [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2]), 255]
    };
    let blocks_x = w / 4;
    for block in 0..(w * h / 16) {
        let (Some(bits), Some(extra)) = (u32_at(texels, block * 4), u16_at(index, block * 2)) else { break };
        let base = ((extra & 0x3fff) as usize) * 2;
        let mode = extra >> 14;
        let (c0, c1) = (color(base), color(base + 1));
        let colors = match mode {
            0 => [c0, c1, color(base + 2), [0; 4]],
            1 => [c0, c1, mix(c0, c1, 1, 1), [0; 4]],
            2 => [c0, c1, color(base + 2), color(base + 3)],
            _ => [c0, c1, mix(c0, c1, 5, 3), mix(c0, c1, 3, 5)],
        };
        let (bx, by) = ((block % blocks_x) * 4, (block / blocks_x) * 4);
        for p in 0..16 {
            let c = colors[((bits >> (p * 2)) & 3) as usize];
            let i = ((by + p / 4) * w + bx + p % 4) * 4;
            out.data[i..i + 4].copy_from_slice(&c);
        }
    }
    out
}

// --------------------------------------------------------------------------------------------
//  Scènes 3D .hsg
// --------------------------------------------------------------------------------------------

/// Un morceau de scène `.hsg` : un maillage avec sa texture.
pub struct HsgMesh {
    pub name: String,
    /// Nom du fichier `.tex` (même dossier), vide sans texture.
    pub texture: String,
    pub palette: String,
    /// Alpha du matériau (0..31).
    pub alpha: u8,
    /// Demi-taille (x, y, z) puis centre, en unités 4.12 : les sommets du display list sont dans ±8.
    pub scale: [i32; 3],
    pub center: [i32; 3],
    /// Matrice 4x3 (4.12) des nœuds parents.
    pub matrix: [[f32; 3]; 4],
    /// Display list GX.
    pub commands: std::ops::Range<usize>,
    /// Maillage à os : matrice (pose de repos) de chaque case de la pile de matrices (case 1 = premier os
    /// nommé après la display list) ; vide pour un maillage simple.
    pub bones: Vec<[[f32; 3]; 4]>,
}

/// Pose d'un os nommé : quaternion (x, y, z, w) et translation (1.0 = 4096), chacun facultatif (absent : ceux
/// écrits dans le `.hsg`).
pub type HsgPose<'p> = &'p dyn Fn(&str) -> (Option<[f32; 4]>, Option<[f32; 3]>);

struct HsgReader<'a, 'p> {
    b: &'a [u8],
    meshes: Vec<HsgMesh>,
    depth: usize,
    /// Os rencontrés : nom et matrice dans la scène (pose de repos ou pose donnée).
    bones: Vec<(String, [[f32; 3]; 4])>,
    pose: Option<HsgPose<'p>>,
}

/// Matrice 4x3 (vecteurs lignes) d'un quaternion (x, y, z, w) puis d'une translation.
fn quat_matrix(q: [f32; 4], t: [f32; 3]) -> [[f32; 3]; 4] {
    let n = (q.iter().map(|v| v * v).sum::<f32>()).sqrt().max(1e-6);
    let [x, y, z, w] = q.map(|v| v / n);
    // Lignes = images des axes (convention v * M)
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
        [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
        [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
        t,
    ]
}

const IDENTITY: [[f32; 3]; 4] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 0.0]];

fn mat_mul(a: &[[f32; 3]; 4], b: &[[f32; 3]; 4]) -> [[f32; 3]; 4] {
    // Vecteurs lignes : v * a * b
    let mut out = [[0.0; 3]; 4];
    for r in 0..4 {
        for c in 0..3 {
            out[r][c] = (0..3).map(|k| a[r][k] * b[k][c]).sum::<f32>() + if r == 3 { b[3][c] } else { 0.0 };
        }
    }
    out
}

impl HsgReader<'_, '_> {
    fn string(&self, o: &mut usize) -> Option<String> {
        let n = u16_at(self.b, *o)? as usize;
        let s = self.b.get(*o + 2..*o + 2 + n)?;
        *o += 2 + n;
        Some(String::from_utf8_lossy(s).trim_end_matches('\0').to_string())
    }

    /// Nom de fichier suivi (s'il n'est pas vide) de 4 octets de hachage et 4 octets à 0.
    fn file_ref(&self, o: &mut usize) -> Option<String> {
        let s = self.string(o)?;
        if !s.is_empty() {
            *o += 8;
        }
        Some(s)
    }

    fn mesh(&mut self, o: &mut usize, name: String, material: &(String, String, u8), matrix: &[[f32; 3]; 4], skinned: bool) -> Option<()> {
        let b = self.b;
        let v: Vec<i32> = (0..6).map(|i| i32_at(b, *o + i * 4)).collect::<Option<_>>()?;
        *o += 24;
        // Bloc de géométrie 0a 04 00 : 24 octets (+ une liste), boîte ±8 (6 x i32), taille du display list en mots, display list
        if b.get(*o..*o + 3)? != [0x0a, 0x04, 0x00] {
            return None;
        }
        // u16, u32 1, u32 2, u32 n, u16, n x u32 (positions croissantes dans la display list), 2 x u32
        let n = u32_at(b, *o + 13)? as usize;
        if n > 100_000 {
            return None;
        }
        *o += 27 + n * 4 + 24;
        let words = u32_at(b, *o)? as usize;
        *o += 4;
        let end = o.checked_add(words.checked_mul(4)?)?;
        if end > b.len() {
            return None;
        }
        self.meshes.push(HsgMesh {
            name,
            texture: material.0.clone(),
            palette: material.1.clone(),
            alpha: material.2,
            scale: [v[0], v[1], v[2]],
            center: [v[3], v[4], v[5]],
            matrix: *matrix,
            commands: *o..end,
            bones: Vec::new(),
        });
        *o = end;
        if skinned {
            // u16 nombre d'os, leurs noms (case 1, 2...)
            let count = u16_at(b, *o)?;
            *o += 2;
            let mut slots = Vec::new();
            for _ in 0..count {
                let bone = self.string(o)?;
                let m = self.bones.iter().find(|(n, _)| *n == bone).map(|(_, m)| *m).unwrap_or(IDENTITY);
                slots.push(m);
            }
            // u16 nombre d'enregistrements (u8, 4 x i32, u8, 4 x i32, u8, u8 n, n x u16 : sans doute des volumes
            // liés aux os, non lus), puis u16
            let records = u16_at(b, *o).unwrap_or(0);
            *o += 2;
            for _ in 0..records {
                let n = *b.get(*o + 35)? as usize;
                *o += 36 + n * 2;
            }
            *o = (*o + 2).min(b.len());
            self.meshes.last_mut()?.bones = slots;
        }
        Some(())
    }

    fn node(&mut self, o: &mut usize, material: &(String, String, u8), matrix: &[[f32; 3]; 4]) -> Option<()> {
        self.depth += 1;
        if self.depth > 400 {
            return None;
        }
        let b = self.b;
        let kind = *b.get(*o)?;
        *o += 3;
        let mut material = material.clone();
        let mut matrix = *matrix;
        match kind {
            3 => {
                let name = self.string(o)?;
                self.mesh(o, name, &material, &matrix, false)?;
                self.depth -= 1;
                return Some(());
            }
            5 => {
                // Maillage à os : nom, 6 x u32 (nombres), puis demi-taille et centre comme le type 3
                let name = self.string(o)?;
                *o += 24;
                self.mesh(o, name, &material, &matrix, true)?;
                self.depth -= 1;
                return Some(());
            }
            9 => {
                let name = self.string(o)?;
                let tex = self.file_ref(o)?;
                let pal = self.file_ref(o)?;
                *o += 2;
                self.mesh(o, name, &(tex, pal, 31), &matrix, false)?;
                self.depth -= 1;
                return Some(());
            }
            6 => {
                let _name = self.string(o)?;
                *o += 4;
                if *o < b.len() {
                    self.node(o, &material, &matrix)?;
                }
                self.depth -= 1;
                return Some(());
            }
            0 | 7 => {
                if kind == 7 {
                    *o += 20;
                }
                let m: Vec<f32> = (0..12).map(|i| i32_at(b, *o + i * 4).map(|v| v as f32 / 4096.0)).collect::<Option<_>>()?;
                let local = [[m[0], m[1], m[2]], [m[3], m[4], m[5]], [m[6], m[7], m[8]], [m[9], m[10], m[11]]];
                matrix = mat_mul(&local, &matrix);
                *o += 72;
            }
            4 => {
                // Os : quaternion (4 x i32, 1.0 = 1 << 22) puis translation (3 x i32, 4.12)
                let q: Vec<f32> = (0..4).map(|i| i32_at(b, *o + i * 4).map(|v| v as f32 / 4194304.0)).collect::<Option<_>>()?;
                let t: Vec<f32> = (0..3).map(|i| i32_at(b, *o + 16 + i * 4).map(|v| v as f32 / 4096.0)).collect::<Option<_>>()?;
                let mut p = *o + 30;
                let name = self.string(&mut p)?;
                let (pq, pt) = self.pose.map_or((None, None), |pose| pose(&name));
                let local = quat_matrix(pq.unwrap_or([q[0], q[1], q[2], q[3]]), pt.unwrap_or([t[0], t[1], t[2]]));
                matrix = mat_mul(&local, &matrix);
                *o += 28;
                self.bones.push((name, matrix));
            }
            8 => *o += 8,
            10 => {
                // Matériau à texture animée (.ani) : nom du fichier, u16 drapeaux
                let ani = self.string(o)?;
                *o += 2;
                material = (ani, String::new(), 31);
            }
            1 => {
                let tex = self.file_ref(o)?;
                let pal = self.file_ref(o)?;
                let flags = u16_at(b, *o)?;
                *o += 2;
                if flags & 1 != 0 {
                    // Défilement de texture : u8 + 2 x i32
                    *o += 9;
                }
                let alpha = *b.get(*o)? & 31;
                *o += 1;
                material = (tex, pal, alpha);
            }
            _ => return None,
        }
        *o += 2;
        if *o >= b.len() {
            // Dernier nœud du fichier sans nom ni enfants
            *o = b.len();
            self.depth -= 1;
            return Some(());
        }
        let _name = self.string(o)?;
        let children = u16_at(b, *o)?;
        *o += 2;
        for _ in 0..children {
            // Certaines scènes à os s'arrêtent avant le dernier enfant annoncé : fin du fichier = fin de l'arbre
            if *o >= b.len() {
                break;
            }
            self.node(o, &material, &matrix)?;
        }
        self.depth -= 1;
        Some(())
    }
}

/// Les maillages d'une scène `.hsg` (après le gzip maison). En-tête facultatif : octet 0xF1, chemin du dossier
/// (u16 longueur + texte) puis, si ce chemin n'est pas vide, nom du fichier (u16 + texte), sinon un octet à 0.
/// Puis un arbre de nœuds : octet type + u16 version, puis selon le type :
/// - 0 transformation (72 octets : matrice 4x3 en 4.12, puis 6 x i32), 7 racine d'objet (20 octets + les 72),
///   4 os (28 octets) : puis u16 (1), nom, u16 nombre d'enfants, enfants ;
/// - 1 matériau : `.tex` et `.pal` (u16 longueur + nom + 8 octets si non vide), u16 drapeaux (bit 0 : + 9 octets de
///   défilement), u8 alpha, puis u16, nom, u16 enfants, enfants (les maillages qui l'utilisent) ;
/// - 3 maillage : nom, demi-taille et centre (6 x i32), bloc `0a 04 00` de 24 octets, boîte (6 x i32, ±8),
///   u32 nombre de mots, display list GX (sans enfants) ; 9 = maillage avec son propre `.tex`/`.pal` après le nom ;
/// - 6 : nom, 4 octets, un seul enfant (absent en fin de fichier) ; 5 maillage à os : nom, 6 x i32, puis comme 3,
///   puis u16 nombre d'os + noms, u16 nombre d'enregistrements (36 octets + u16 x n, n à l'octet 35), u16 ;
///   8 : 8 octets ; 10 : texture animée `.ani` (nom + u16). Un arbre peut s'arrêter en fin de fichier avant le
///   dernier enfant annoncé.
///
/// Renvoie les maillages lus et `true` si tout le fichier a été lu.
pub fn hsg_meshes(file: &[u8]) -> (Vec<HsgMesh>, bool) {
    hsg_meshes_posed(file, None)
}

/// Comme [`hsg_meshes`], les os nommés posés par `pose` (animations `.hsa`).
fn hsg_meshes_posed(file: &[u8], pose: Option<HsgPose>) -> (Vec<HsgMesh>, bool) {
    let mut r = HsgReader { b: file, meshes: Vec::new(), depth: 0, bones: Vec::new(), pose };
    let mut o = 0;
    let ok = (|| {
        if *file.first()? == 0xf1 {
            o = 1;
            let path = r.string(&mut o)?;
            if path.len() > 1 {
                r.string(&mut o)?;
            } else {
                o += 1;
            }
        }
        let none = (String::new(), String::new(), 31u8);
        r.node(&mut o, &none, &IDENTITY)?;
        Some(o == file.len())
    })()
    .unwrap_or(false);
    (r.meshes, ok)
}

/// Les noms des textures (`.tex`, `.pal`) d'une scène `.hsg` : fichiers du même dossier.
pub fn hsg_textures(file: &[u8]) -> Vec<(String, String)> {
    let file = unpack(file);
    let mut out: Vec<(String, String)> = Vec::new();
    for m in hsg_meshes(&file).0 {
        if !m.texture.is_empty() && !out.iter().any(|(t, _)| *t == m.texture) {
            out.push((m.texture, m.palette));
        }
    }
    out
}

/// Nombre de paramètres (mots) de chaque commande GX, -1 = inconnue.
fn gx_params(op: u8) -> i32 {
    match op {
        0x00 | 0x11 | 0x15 | 0x41 => 0,
        0x10 | 0x12 | 0x13 | 0x14 | 0x20..=0x22 | 0x24..=0x2b | 0x30..=0x34 | 0x40 | 0x50 | 0x60 | 0x72 => 1,
        0x23 => 2,
        0x1b | 0x1c => 3,
        0x16 | 0x18 => 16,
        0x17 | 0x19 => 12,
        0x1a => 9,
        0x70 => 3,
        0x71 => 2,
        _ => -1,
    }
}

/// La display list réécrite avec les seules commandes de géométrie (début/fin, sommets, couleurs, normales,
/// coordonnées de texture) : les commandes de matériau (0x10, 0x29, 0x30, 0x31...) arrêteraient la lecture.
fn keep_geometry(dl: &[u8]) -> Option<Vec<u8>> {
    let mut kept: Vec<(u8, &[u8])> = Vec::new();
    let mut o = 0;
    while o + 4 <= dl.len() {
        let ops = &dl[o..o + 4];
        o += 4;
        for &op in ops {
            let n = gx_params(op);
            if n < 0 {
                return None;
            }
            let params = dl.get(o..o + n as usize * 4)?;
            o += n as usize * 4;
            if matches!(op, 0x14 | 0x1b | 0x20..=0x28 | 0x40 | 0x41) {
                kept.push((op, params));
            }
        }
    }
    let mut out = Vec::new();
    for group in kept.chunks(4) {
        let mut ops = [0u8; 4];
        for (i, (op, _)) in group.iter().enumerate() {
            ops[i] = *op;
        }
        out.extend_from_slice(&ops);
        for (_, params) in group {
            out.extend_from_slice(params);
        }
    }
    Some(out)
}

/// Le modèle 3D d'une scène `.hsg` (voir [`hsg_meshes`]) : chaque display list est lue, ramenée de ±8 à sa
/// demi-taille, déplacée à son centre, puis passée par les matrices des nœuds. `texture_of(tex, pal)` donne l'image
/// d'une texture du même dossier (voir [`render_tex`]). Unité : 1.0 = 4096.
pub fn read_hsg(file: &[u8], name: &str, texture_of: impl FnMut(&str, &str) -> Option<Rgba>) -> Option<ModelOut> {
    read_hsg_posed(file, name, texture_of, None)
}

/// Comme [`read_hsg`], les os (nœuds de type 4) posés par `pose(nom de l'os)` à la place de leur rotation et
/// translation écrites dans la scène (utilisé par les animations `.hsa`, voir `ratatouille_hsa`). `file` peut
/// être déjà décompressé.
pub fn read_hsg_posed(file: &[u8], name: &str, mut texture_of: impl FnMut(&str, &str) -> Option<Rgba>, pose: Option<HsgPose>) -> Option<ModelOut> {
    let file = unpack(file);
    let (meshes, complete) = hsg_meshes_posed(&file, pose);
    let mut models = Vec::new();
    let mut cache: Vec<(String, Option<Rgba>)> = Vec::new();
    for mesh in &meshes {
        let texture = if mesh.texture.is_empty() {
            None
        } else if let Some((_, t)) = cache.iter().find(|(n, _)| *n == mesh.texture) {
            t.clone()
        } else {
            let t = texture_of(&mesh.texture, &mesh.palette);
            cache.push((mesh.texture.clone(), t.clone()));
            t
        };
        let Some(cmds) = keep_geometry(&file[mesh.commands.clone()]) else { continue };
        if !mesh.bones.is_empty() {
            if let Some(mut model) = skinned_model(&cmds, mesh, texture) {
                for mat in &mut model.materials {
                    mat.texture_name = Some(mesh.texture.clone());
                    mat.alpha = mesh.alpha as f32 / 31.0;
                }
                models.push(model);
            }
            continue;
        }
        let Ok(mut model) = nds_nitro::gx_mesh::read_commands(&cmds, texture, &mesh.name) else { continue };
        let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
        for part in &mut model.parts {
            for p in &mut part.positions {
                let local: [f32; 3] = std::array::from_fn(|i| (p[i] * mesh.scale[i] as f32 + mesh.center[i] as f32) / 8.0 / 4096.0);
                let m = &mesh.matrix;
                *p = std::array::from_fn(|c| local[0] * m[0][c] + local[1] * m[1][c] + local[2] * m[2][c] + m[3][c]);
                for i in 0..3 {
                    min[i] = min[i].min(p[i]);
                    max[i] = max[i].max(p[i]);
                }
            }
        }
        model.min = min;
        model.max = max;
        for mat in &mut model.materials {
            mat.texture_name = Some(mesh.texture.clone());
            mat.alpha = mesh.alpha as f32 / 31.0;
        }
        models.push(model);
    }
    let mut all = nds_nitro::gx_mesh::merge(name, models)?;
    if !complete {
        all.warnings.push("scène lue en partie (nœud inconnu)".to_string());
    }
    let missing: Vec<&str> = cache.iter().filter(|(_, t)| t.is_none()).map(|(n, _)| n.as_str()).collect();
    if !missing.is_empty() {
        all.warnings.push(format!("textures introuvables : {}", missing.join(", ")));
    }
    Some(all)
}

/// Un maillage à os en pose de repos : chaque sommet passe par la matrice de l'os choisi par la dernière
/// commande GX 0x14 (MTX_RESTORE, case n = n-ième os nommé après la display list).
fn skinned_model(cmds: &[u8], mesh: &HsgMesh, texture: Option<Rgba>) -> Option<ModelOut> {
    use nds_nitro::model3d::{MaterialOut, Part};
    use nds_nitro::nds::gpu_cmds::{CmdParser, GpuCmd};
    let (tw, th) = texture.as_ref().map_or((1.0, 1.0), |t| (t.width.max(1) as f64, t.height.max(1) as f64));
    let mut part = Part { positions: Vec::new(), normals: Vec::new(), uvs: Vec::new(), colors: Vec::new(), indices: Vec::new(), material: 0, lit: false };
    let mut m = mesh.bones.first().copied().unwrap_or(IDENTITY);
    let (mut uv, mut normal, mut color) = ([0.0f32; 2], [0.0f32; 3], [1.0f32; 4]);
    let (mut prim, mut first) = (0u32, 0u32);
    let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
    let close = |prim: u32, first: u32, end: u32, idx: &mut Vec<u32>| {
        let n = end.saturating_sub(first);
        match prim {
            0 => idx.extend(first..first + n / 3 * 3),
            1 => (0..n / 4).for_each(|q| {
                let a = first + q * 4;
                idx.extend([a, a + 1, a + 2, a, a + 2, a + 3]);
            }),
            2 => (0..n.saturating_sub(2)).for_each(|t| {
                let a = first + t;
                idx.extend(if t % 2 == 0 { [a, a + 1, a + 2] } else { [a + 1, a, a + 2] });
            }),
            _ => (0..n.saturating_sub(2) / 2).for_each(|q| {
                let a = first + q * 2;
                idx.extend([a, a + 1, a + 3, a, a + 3, a + 2]);
            }),
        }
    };
    for cmd in CmdParser::new(cmds) {
        let Ok(cmd) = cmd else { break };
        match cmd {
            GpuCmd::Restore { idx } => {
                m = (idx as usize).checked_sub(1).and_then(|i| mesh.bones.get(i)).copied().unwrap_or(IDENTITY);
            }
            GpuCmd::Begin { prim_type } => {
                close(prim, first, part.positions.len() as u32, &mut part.indices);
                prim = prim_type;
                first = part.positions.len() as u32;
            }
            GpuCmd::End => {
                close(prim, first, part.positions.len() as u32, &mut part.indices);
                first = part.positions.len() as u32;
            }
            GpuCmd::TexCoord { texcoord } => uv = [(texcoord.x / tw) as f32, (texcoord.y / th) as f32],
            GpuCmd::Color { color: c } => {
                color = [c.x, c.y, c.z, 1.0];
                normal = [0.0; 3];
            }
            GpuCmd::Normal { normal: n } => {
                let l = (n.x * n.x + n.y * n.y + n.z * n.z).sqrt().max(1e-9);
                let n = [n.x / l, n.y / l, n.z / l].map(|v| v as f32);
                normal = std::array::from_fn(|c| n[0] * m[0][c] + n[1] * m[1][c] + n[2] * m[2][c]);
                color = [1.0; 4];
                part.lit = true;
            }
            GpuCmd::Vertex { position } => {
                let p = [position.x as f32, position.y as f32, position.z as f32];
                let local: [f32; 3] = std::array::from_fn(|i| (p[i] * mesh.scale[i] as f32 + mesh.center[i] as f32) / 8.0 / 4096.0);
                let at: [f32; 3] = std::array::from_fn(|c| local[0] * m[0][c] + local[1] * m[1][c] + local[2] * m[2][c] + m[3][c]);
                for i in 0..3 {
                    min[i] = min[i].min(at[i]);
                    max[i] = max[i].max(at[i]);
                }
                part.positions.push(at);
                part.normals.push(normal);
                part.uvs.push(uv);
                part.colors.push(color);
            }
            _ => {}
        }
    }
    close(prim, first, part.positions.len() as u32, &mut part.indices);
    if part.indices.is_empty() {
        return None;
    }
    let (vertex_count, triangle_count) = (part.positions.len(), part.indices.len() / 3);
    let material = MaterialOut { name: mesh.name.clone(), texture, texture_name: None, repeat_s: true, repeat_t: true, mirror_s: false, mirror_t: false, alpha: 1.0, cull_back: false };
    Some(ModelOut { name: mesh.name.clone(), parts: vec![part], materials: vec![material], min, max, vertex_count, triangle_count, warnings: Vec::new() })
}

// --------------------------------------------------------------------------------------------
//  Textes
// --------------------------------------------------------------------------------------------

/// Une liste d'objets `.ass` : u8 0, puis des sections jusqu'à `EOF` : type (u8 longueur + texte, ex. `Texture`,
/// `Anm3D`, `Model`, `Pfx`), u16 taille de la section, u16 nombre d'entrées, puis par entrée nom (u8 + texte),
/// chemin (u8 + texte) et deux octets.
pub fn ass_text(file: &[u8]) -> Option<Vec<String>> {
    let str8 = |o: &mut usize| -> Option<String> {
        let n = *file.get(*o)? as usize;
        let s = file.get(*o + 1..*o + 1 + n)?;
        *o += 1 + n;
        Some(String::from_utf8_lossy(s).to_string())
    };
    if file.first() != Some(&0) {
        return None;
    }
    let mut o = 1;
    let mut lines = Vec::new();
    loop {
        let kind = str8(&mut o)?;
        if kind == "EOF" {
            break;
        }
        if kind.is_empty() || !kind.bytes().all(|c| c.is_ascii_alphanumeric()) {
            return None;
        }
        let (_size, count) = (u16_at(file, o)?, u16_at(file, o + 2)?);
        o += 4;
        lines.push(format!("[{kind}] {count}"));
        for _ in 0..count {
            let name = str8(&mut o)?;
            let path = str8(&mut o)?;
            let (a, b) = (*file.get(o)?, *file.get(o + 1)?);
            o += 2;
            lines.push(format!("  {name} = {path} ({a}, {b})"));
        }
        if o >= file.len() {
            break;
        }
    }
    Some(lines)
}

/// Une table de textes `strtab_<langue>.bin` (et `credits_<langue>.bin`) : u32 1, u32 identifiant, u32 0, u32 nombre
/// de textes, u32 taille des textes, puis un u16 de position par texte, puis les textes terminés par 0. Si la taille
/// est en caractères de 2 octets, les textes sont en UTF-16 (japonais des cinématiques). Le japonais de `shared` écrit
/// chaque caractère en 4 chiffres hexadécimaux. Les crédits commencent chaque ligne par un u32 de style.
pub fn strtab_text(file: &[u8]) -> Option<Vec<String>> {
    if u32_at(file, 0)? != 1 || u32_at(file, 8)? != 0 {
        return None;
    }
    let count = u32_at(file, 12)? as usize;
    let size = u32_at(file, 16)? as usize;
    let data_at = 20 + count * 2;
    let rest = file.len().checked_sub(data_at)?;
    let wide = size * 2 <= rest && size * 2 + 2 > rest && size * 2 != size;
    if count == 0 || (!wide && size > rest) {
        return None;
    }
    let data = &file[data_at..];
    let mut lines = Vec::new();
    for i in 0..count {
        let off = u16_at(file, 20 + i * 2)? as usize;
        let text = if wide {
            let mut chars = Vec::new();
            let mut p = off * 2;
            while let Some(c) = u16_at(data, p) {
                if c == 0 {
                    break;
                }
                chars.push(c);
                p += 2;
            }
            String::from_utf16_lossy(&chars)
        } else {
            let mut start = off;
            let mut style = None;
            // Crédits : u32 de style (petit nombre) devant le texte
            if let (Some(s), Some(next)) = (u32_at(data, off), data.get(off + 4)) {
                if s > 0 && s < 32 && *next >= 0x20 || s > 0 && s < 32 && *next == 0 {
                    style = Some(s);
                    start = off + 4;
                }
            }
            let bytes = data.get(start..)?;
            let end = bytes.iter().position(|&c| c == 0).unwrap_or(bytes.len());
            let raw = &bytes[..end];
            let hex = raw.len() >= 4 && raw.len() % 4 == 0 && raw.iter().all(|c| c.is_ascii_hexdigit());
            let s = if hex {
                let chars: Vec<u16> = raw.chunks(4).filter_map(|c| u16::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect();
                String::from_utf16_lossy(&chars)
            } else {
                raw.iter().map(|&c| c as char).collect()
            };
            match style {
                Some(st) => format!("[{st}] {s}"),
                None => s,
            }
        };
        lines.push(format!("{i:4}: {}", text.replace('\n', "\\n")));
    }
    Some(lines)
}

/// Une table de collision `.tc` (après le gzip maison) : u8 version (3), u8 drapeau, 8 x u16 de nombres, puis des tables
/// (pas encore comprises). On montre les nombres.
pub fn tc_text(file: &[u8]) -> Option<Vec<String>> {
    let file = unpack(file);
    if *file.first()? != 3 || *file.get(1)? > 1 || file.len() < 52 {
        return None;
    }
    let counts: Vec<String> = (0..8).filter_map(|i| u16_at(&file, 2 + i * 2)).map(|v| v.to_string()).collect();
    let mut lines = vec![
        format!("Collision (.tc), version 3, drapeau {}", file[1]),
        format!("nombres : {}", counts.join(", ")),
        format!("taille : {} octets", file.len()),
    ];
    // Chemins lisibles (le drapeau 1 ajoute le chemin de la géométrie)
    let mut run = Vec::new();
    for &c in file.iter().take(4096) {
        if (0x20..0x7f).contains(&c) {
            run.push(c);
        } else {
            if run.len() >= 8 && run.contains(&b'/') {
                lines.push(format!("chemin : {}", String::from_utf8_lossy(&run)));
            }
            run.clear();
        }
    }
    Some(lines)
}

// --------------------------------------------------------------------------------------------
//  Images en « brosses » : .bts (tuiles + brosses) et .brs (plan d'écran)
// --------------------------------------------------------------------------------------------

/// Un bloc de tuiles d'un `.bts`.
struct TileBlock {
    /// 4 bits par point (palettes de 16 couleurs dans le fichier) ; sinon 8 bits (palette dans le `.brs`).
    bpp4: bool,
    tiles: Vec<u8>,
    offsets: Vec<u32>,
}

/// Les tuiles et brosses d'un `.bts`.
struct Bts {
    /// Type 1 : un bloc 8 bits ; type 4 : un bloc 4 bits ; type 5 : un bloc 8 bits puis un bloc 4 bits.
    blocks: Vec<TileBlock>,
    /// Numéro de palette de chaque tuile du bloc 4 bits.
    tile_palette: Vec<u8>,
    palettes: Vec<[u8; 4]>,
    /// Cases animées : valeurs de toutes les images, début de chaque case, animation de chaque case.
    anim_values: Vec<u16>,
    anim_start: Vec<u16>,
    anim_of: Vec<u8>,
    /// Animations : nombre d'images et nom.
    anims: Vec<(usize, String)>,
    /// Jeux de brosses : données (mots) et position (en mots) de chaque brosse.
    sets: Vec<(Vec<u8>, Vec<u16>)>,
}

fn bgr555(c: u16) -> [u8; 4] {
    let f = |v: u16| ((v & 31) * 255 / 31) as u8;
    [f(c), f(c >> 5), f(c >> 10), 255]
}

fn tile_block(b: &[u8], o: usize, bpp4: bool) -> Option<(TileBlock, usize)> {
    let size = u32_at(b, o)? as usize;
    let tiles = b.get(o + 4..(o + 4).checked_add(size)?)?.to_vec();
    let o = o + 4 + size;
    let count = u32_at(b, o)? as usize;
    if count > 65536 {
        return None;
    }
    let offsets: Vec<u32> = (0..count).map(|i| u32_at(b, o + 4 + i * 4)).collect::<Option<_>>()?;
    Some((TileBlock { bpp4, tiles, offsets }, o + 4 + count * 4))
}

/// u32 nombre + u16 valeurs, puis alignement 4.
fn u16_list(b: &[u8], o: usize) -> Option<(Vec<u16>, usize)> {
    let n = u32_at(b, o)? as usize;
    if n > 1 << 20 {
        return None;
    }
    let v: Vec<u16> = (0..n).map(|i| u16_at(b, o + 4 + i * 2)).collect::<Option<_>>()?;
    Some((v, (o + 4 + n * 2 + 3) & !3))
}

fn parse_bts(b: &[u8]) -> Option<Bts> {
    let kind = u32_at(b, 0)?;
    if !matches!(kind, 1 | 4 | 5) {
        return None;
    }
    let (first, mut o) = tile_block(b, 4, kind == 4)?;
    let mut blocks = vec![first];
    if kind == 5 {
        // 3 mots (nuls), puis le bloc 4 bits
        let (second, next) = tile_block(b, o + 12, true)?;
        blocks.push(second);
        o = next;
    }
    let (mut tile_palette, mut palettes) = (Vec::new(), Vec::new());
    if kind != 1 {
        let n = u32_at(b, o)? as usize;
        tile_palette = b.get(o + 4..o + 4 + n)?.to_vec();
        o = (o + 4 + n + 3) & !3;
        let np = u32_at(b, o)? as usize;
        if np > 64 {
            return None;
        }
        o += 4;
        for i in 0..np * 16 {
            palettes.push(bgr555(u16_at(b, o + i * 2)?));
        }
        // palettes, puis un mot (nul)
        o += np * 32 + 4;
    }
    // Cases animées : valeurs (u16), début de chaque case (u16), animation de chaque case (u8)
    let (anim_values, next) = u16_list(b, o)?;
    let (anim_start, next) = u16_list(b, next)?;
    let n = u32_at(b, next)? as usize;
    let anim_of = b.get(next + 4..next + 4 + n)?.to_vec();
    o = (next + 4 + n + 3) & !3;
    // Animations : u32 nombre, (u32 images, u32 255, u32 numéro, u32 position du nom) ; u32 taille + noms
    let na = u32_at(b, o)? as usize;
    if na > 4096 {
        return None;
    }
    o += 4;
    let mut anims = Vec::new();
    let heads: Vec<(usize, usize)> =
        (0..na).map(|i| Some((u32_at(b, o + i * 16)? as usize, u32_at(b, o + i * 16 + 12)? as usize))).collect::<Option<_>>()?;
    o += na * 16;
    if na > 0 {
        let size = u32_at(b, o)? as usize;
        let names = b.get(o + 4..o + 4 + size)?;
        for (frames, at) in heads {
            let s = names.get(at..).unwrap_or(&[]);
            let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
            anims.push((frames, String::from_utf8_lossy(&s[..end]).into_owned()));
        }
        o = (o + 4 + size + 3) & !3;
    }
    let mut sets = Vec::new();
    // Deux jeux de brosses (le 3e, vide, est ignoré)
    while sets.len() < 2 && o + 8 <= b.len() {
        let set = (|| {
            let words = u32_at(b, o)? as usize;
            let data = b.get(o + 4..o + 4 + words.checked_mul(4)?)?.to_vec();
            let e = o + 4 + words * 4;
            let n = u32_at(b, e)? as usize;
            let offs: Vec<u16> = (0..n).map(|i| u16_at(b, e + 4 + i * 2)).collect::<Option<_>>()?;
            if offs.iter().any(|&w| w as usize * 4 + 8 > data.len()) {
                return None;
            }
            Some(((data, offs), (e + 4 + n * 2 + 3) & !3))
        })();
        let Some((set, next)) = set else { break };
        sets.push(set);
        o = next;
    }
    if sets.is_empty() {
        return None;
    }
    Some(Bts { blocks, tile_palette, palettes, anim_values, anim_start, anim_of, anims, sets })
}

/// Bit `k` (0..63) d'un masque de deux mots : chaque mot est lu du bit 31 au bit 0.
fn mask_bit(b: &[u8], at: usize, k: usize) -> Option<bool> {
    Some((u32_at(b, at + (k / 32) * 4)? >> (31 - k % 32)) & 1 != 0)
}

impl Bts {
    /// Une case de brosse : `v` = tuile * 4 + retournements (bit 0 horizontal, bit 1 vertical) ; bits 13-15 = 7 :
    /// case animée n° `v & 0x1fff` (valeur de l'image `frame`).
    fn resolve(&self, v: u16, frame: usize) -> Option<u16> {
        if v >> 13 != 7 {
            return Some(v);
        }
        let n = (v & 0x1fff) as usize;
        let start = *self.anim_start.get(n)? as usize;
        let frames = self.anim_frames(n).max(1);
        let r = *self.anim_values.get(start + frame % frames)?;
        (r >> 13 != 7).then_some(r)
    }

    /// Nombre d'images de la case animée `n`.
    fn anim_frames(&self, n: usize) -> usize {
        if let Some((f, _)) = self.anim_of.get(n).and_then(|&a| self.anims.get(a as usize)) {
            return *f;
        }
        let start = self.anim_start.get(n).copied().unwrap_or(0) as usize;
        let end = self.anim_start.get(n + 1).map(|&e| e as usize).unwrap_or(self.anim_values.len());
        end.saturating_sub(start)
    }

    /// Les 64 points d'une tuile (couleur, alpha 0 = transparent).
    fn tile(&self, v: u16, palette: Option<&[[u8; 4]]>) -> Option<[[u8; 4]; 64]> {
        // Type 5 : le bloc 8 bits sert aux `.brs` qui ont une palette, le bloc 4 bits aux autres
        let i = (v & 0x7fff) as usize >> 2;
        let block = if palette.is_none() && self.blocks.len() > 1 { self.blocks.get(1)? } else { self.blocks.first()? };
        let o = *block.offsets.get(i)? as usize * 4;
        let d = &block.tiles;
        let mut out = [[0u8; 4]; 64];
        if block.bpp4 {
            // Masque d'un mot pour 32 octets (2 points par octet) ; bit à 1 = même octet que le précédent
            let mask = u32_at(d, o)?;
            let pal = *self.tile_palette.get(i).unwrap_or(&0) as usize * 16;
            let (mut p, mut prev) = (o + 4, 0u8);
            for k in 0..32 {
                if (mask >> (31 - k)) & 1 == 0 {
                    prev = *d.get(p)?;
                    p += 1;
                }
                for (n, c) in [prev & 15, prev >> 4].into_iter().enumerate() {
                    if c != 0 {
                        out[k * 2 + n] = self.palettes.get(pal + c as usize).copied().unwrap_or([c * 17, c * 17, c * 17, 255]);
                    }
                }
            }
        } else {
            // Masque de 64 bits ; bit à 1 = même point que le précédent (0 au début)
            let (mut p, mut prev) = (o + 8, 0u8);
            for (k, px) in out.iter_mut().enumerate() {
                if !mask_bit(d, o, k)? {
                    prev = *d.get(p)?;
                    p += 1;
                }
                if prev != 0 {
                    *px = palette.and_then(|p| p.get(prev as usize)).copied().unwrap_or([prev, prev, prev, 255]);
                }
            }
        }
        Some(out)
    }

    /// Les 64 cases (8 x 8 tuiles) d'une brosse, `None` = vide. Le 2e jeu range ses cases colonne par colonne.
    fn brush(&self, set: usize, i: usize) -> Option<[Option<u16>; 64]> {
        let (data, offs) = self.sets.get(set)?;
        let o = *offs.get(i)? as usize * 4;
        let mut out = [None; 64];
        let (mut p, mut prev) = (o + 8, None);
        for k in 0..64 {
            if !mask_bit(data, o, k)? {
                prev = Some(u16_at(data, p)?);
                p += 2;
            }
            let at = if set == 1 { (k % 8) * 8 + k / 8 } else { k };
            out[at] = prev;
        }
        Some(out)
    }

    /// Nombre d'images d'une brosse (1 si elle n'a pas de case animée).
    fn brush_frames(&self, set: usize, i: usize) -> usize {
        let Some(b) = self.brush(set, i) else { return 1 };
        b.iter().flatten().filter(|&&v| v >> 13 == 7).map(|&v| self.anim_frames((v & 0x1fff) as usize)).max().unwrap_or(1).max(1)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_brush(&self, set: usize, i: usize, mirror: bool, frame: usize, palette: Option<&[[u8; 4]]>, img: &mut Rgba, x0: usize, y0: usize) -> Option<()> {
        let brush = self.brush(set, i)?;
        let w = img.width as usize;
        for (k, e) in brush.iter().enumerate() {
            let Some(e) = *e else { continue };
            let Some(e) = self.resolve(e, frame) else { continue };
            let Some(px) = self.tile(e, palette) else { continue };
            let (mut cx, cy) = (k % 8, k / 8);
            let mut hf = e & 1 != 0;
            if mirror {
                cx = 7 - cx;
                hf = !hf;
            }
            for (q, c) in px.iter().enumerate() {
                if c[3] == 0 {
                    continue;
                }
                let (mut x, mut y) = (q % 8, q / 8);
                if hf {
                    x = 7 - x;
                }
                if e & 2 != 0 {
                    y = 7 - y;
                }
                let (px, py) = (x0 + cx * 8 + x, y0 + cy * 8 + y);
                if px >= w || py >= img.height as usize {
                    continue;
                }
                let at = (py * w + px) * 4;
                img.data[at..at + 4].copy_from_slice(c);
            }
        }
        Some(())
    }
}

/// En-tête d'un `.brs` : chemin du `.bts`, palette éventuelle, plan.
struct Brs {
    tiles_path: String,
    palette: Option<Vec<[u8; 4]>>,
    width: usize,
    height: usize,
    stream: Vec<u8>,
}

fn parse_brs(b: &[u8]) -> Option<Brs> {
    let has_palette = *b.first()?;
    if has_palette > 1 {
        return None;
    }
    let n = *b.get(1)? as usize;
    let path = String::from_utf8_lossy(b.get(2..2 + n)?).trim_end_matches('\0').to_string();
    let mut o = (2 + n + 1) & !1;
    let (width, height) = (u16_at(b, o + 2)? as usize, u16_at(b, o + 4)? as usize);
    if width == 0 || height == 0 || width > 64 || height > 64 {
        return None;
    }
    o += 6;
    let palette = if has_palette == 1 {
        let p: Vec<[u8; 4]> = (0..256).map(|i| u16_at(b, o + i * 2).map(bgr555)).collect::<Option<_>>()?;
        o += 512;
        Some(p)
    } else {
        None
    };
    o = (o + 3) & !3;
    let size = u32_at(b, o)? as usize;
    let stream = b.get(o + 4..o + 4 + size)?.to_vec();
    Some(Brs { tiles_path: path, palette, width, height, stream })
}

/// Les cases du plan : (jeu de brosses, brosse, miroir).
fn brs_cells(brs: &Brs) -> Option<Vec<Option<(usize, usize, bool)>>> {
    let s = &brs.stream;
    let total = brs.width * brs.height;
    let flags = *s.first()?;
    let mut raw: Vec<u32> = Vec::with_capacity(total);
    let mut p = 4;
    if flags & 4 != 0 {
        // Enregistrements : u8 répétitions, u8 valeurs, u16 valeur répétée, puis les valeurs
        while raw.len() < total && p + 4 <= s.len() {
            let (run, lit, value) = (s[p] as usize, s[p + 1] as usize, u16_at(s, p + 2)? as u32);
            p += 4;
            raw.extend(std::iter::repeat_n(value, run));
            for _ in 0..lit {
                raw.push(u16_at(s, p)? as u32);
                p += 2;
            }
        }
    } else {
        // Suite de u16 : bit 15 = répéter (valeur & 0x7fff) u8 fois, bit 14 = deux fois (la 2e en miroir)
        while raw.len() < total && p + 2 <= s.len() {
            let v = u16_at(s, p)? as u32;
            p += 2;
            if v & 0x8000 != 0 {
                let n = *s.get(p)? as usize;
                p += 1;
                raw.extend(std::iter::repeat_n(v & 0x7fff, n));
            } else if v & 0x4000 != 0 {
                raw.push(v & 0x3fff);
                raw.push((v & 0x3fff) | 0x10000);
            } else {
                raw.push(v);
            }
        }
    }
    if raw.len() < total {
        return None;
    }
    raw.truncate(total);
    if flags & 4 != 0 && flags & 1 == 0 {
        // Drapeau 6 (Linguine de la cuisine, menus principaux) : plan rangé colonne par colonne
        let mut by_rows = vec![0u32; total];
        for (k, v) in raw.iter().enumerate() {
            by_rows[(k % brs.height) * brs.width + k / brs.height] = *v;
        }
        raw = by_rows;
    }
    let wide = flags & 0x80 != 0;
    Some(
        raw.into_iter()
            .map(|v| {
                let mirror = v & 0x10000 != 0;
                if flags & 4 != 0 {
                    let (set, i) = ((v >> 15 & 1) as usize, (v & 0x7fff) as usize);
                    (set != 0 || i != 0).then_some((set, i, mirror))
                } else if wide {
                    // Variante 0x83 : u8 brosse, bit 8 = 1er jeu, bit 10 = 2e jeu (sans l'un ni l'autre : vide) ;
                    // le bit 9 n'est pas compris (la ligne du milieu de CreditPage14Brs reste fausse)
                    let (set, i) = ((v >> 10 & 1) as usize, (v & 0xff) as usize);
                    (v & 0x500 != 0).then_some((set, i, mirror))
                } else {
                    (v != 0).then_some((0, (v & 0x3fff) as usize, mirror))
                }
            })
            .collect(),
    )
}

/// Les chemins où chercher le `.bts` d'un `.brs` : le chemin écrit dans le `.brs` (`\` ou `/`, extension `.bbt`
/// remplacée par `.bts`), puis le même nom dans le dossier du `.brs` (les astuces de chargement par langue).
pub fn brs_tiles_paths(brs_path: &str, brs: &[u8]) -> Vec<String> {
    let Some(h) = parse_brs(brs) else { return Vec::new() };
    let mut p = h.tiles_path.replace('\\', "/");
    while p.contains("//") {
        p = p.replace("//", "/");
    }
    let p = p.trim_start_matches('/').to_string();
    let p = match p.rsplit_once('.') {
        Some((s, _)) => format!("{s}.bts"),
        None => format!("{p}.bts"),
    };
    let name = p.rsplit('/').next().unwrap_or(&p).to_string();
    let mut out = vec![p];
    let dir = brs_path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    let same = if dir.is_empty() { name } else { format!("{dir}/{name}") };
    if !out.contains(&same) {
        out.push(same);
    }
    out
}

/// Un écran `.brs` (plan de brosses) dessiné avec ses tuiles `.bts`.
///
/// `.brs` : u8 1 si palette, u8 longueur + chemin du `.bts` (écrit `.bbt`), alignement 2, u16 (2), u16 largeur et
/// u16 hauteur du plan en brosses (32 x 32), 256 couleurs BGR555 si palette, alignement 4, u32 taille, puis le plan :
/// u8 drapeaux, 3 octets, puis les cases. Drapeau 4 : enregistrements (u8 nombre de cases répétées, u8 nombre de
/// valeurs, u16 valeur répétée, valeurs u16) ; bit 15 d'une valeur = 2e jeu de brosses ; avec le bit 0 (5) les cases
/// sont rangées ligne par ligne, sans lui (6) colonne par colonne. Sans le drapeau 4 : u16, bit 15 = répéter la
/// valeur (u8 fois), bit 14 = deux cases.
///
/// `.bts` : u32 type 1 (8 bits par point), 4 (4 bits) ou 5 (les deux) ; bloc de tuiles = u32 taille, tuiles,
/// u32 nombre, positions u32 (en mots) ; le type 5 a un bloc 8 bits, 3 mots nuls, puis un bloc 4 bits (le bloc 8 bits
/// sert aux `.brs` qui ont une palette, le bloc 4 bits aux autres). Types 4 et 5 : u32 n + n octets (palette de
/// chaque tuile 4 bits), u32 nombre de palettes de 16 couleurs, couleurs, u32 (0). Puis les cases animées (voir
/// [`brs_frames`] ; quatre mots nuls s'il n'y en a pas) et des jeux de brosses : u32 mots, données, u32 nombre,
/// positions u16.
/// Une tuile 8 x 8 = masque (2 mots lus du bit 31 au bit 0 ; 1 = même valeur que la précédente) puis les valeurs
/// (8 bits : un point ; 4 bits : masque d'un mot sur 32 octets de 2 points). Une brosse 64 x 64 points = masque de
/// la même façon sur 8 x 8 cases, valeurs u16 = tuile * 4 + retournements ; le 2e jeu range les cases par colonnes.
/// La couleur 0 est transparente.
pub fn render_brs(brs: &[u8], bts: &[u8]) -> Option<Rgba> {
    let h = parse_brs(brs)?;
    let t = parse_bts(bts)?;
    draw_brs(&h, &t, 0)
}

fn draw_brs(h: &Brs, t: &Bts, frame: usize) -> Option<Rgba> {
    let cells = brs_cells(h)?;
    let (mut w, mut hh) = (0, 0);
    for (i, c) in cells.iter().enumerate() {
        if c.is_some() {
            w = w.max(i % h.width + 1);
            hh = hh.max(i / h.width + 1);
        }
    }
    if w == 0 {
        return None;
    }
    let palette = h.palette.as_deref();
    let mut img = Rgba { width: (w * 64) as u32, height: (hh * 64) as u32, data: vec![0; w * hh * 64 * 64 * 4] };
    let mut drawn = 0;
    for (i, c) in cells.iter().enumerate() {
        if let Some((set, b, mirror)) = *c {
            if t.draw_brush(set, b, mirror, frame, palette, &mut img, (i % h.width) * 64, (i / h.width) * 64).is_some() {
                drawn += 1;
            }
        }
    }
    (drawn > 0).then_some(img)
}

/// Les images d'un `.brs` dont des brosses ont des cases animées (personnages des écrans de chargement et de
/// cuisine) : une image par pas d'animation, durée 6/60 s (supposée) ; `None` si rien n'est animé.
///
/// Dans le `.bts`, après les palettes : u32 nombre + valeurs u16 de toutes les images, u32 nombre + début (u16)
/// de chaque case animée, u32 nombre + n° d'animation (u8) de chaque case, puis u32 nombre d'animations et pour
/// chacune u32 images, u32 255, u32 numéro, u32 position du nom, puis u32 taille + noms. Une case de brosse dont
/// les bits 13-15 valent 7 désigne la case animée n° `v & 0x1fff`.
pub fn brs_frames(brs: &[u8], bts: &[u8]) -> Option<Vec<(Rgba, u16)>> {
    let h = parse_brs(brs)?;
    let t = parse_bts(bts)?;
    let cells = brs_cells(&h)?;
    let frames = cells.iter().flatten().map(|&(s, b, _)| t.brush_frames(s, b)).max().unwrap_or(1);
    if frames < 2 {
        return None;
    }
    (0..frames.min(256)).map(|f| draw_brs(&h, &t, f).map(|img| (img, 6))).collect()
}

/// Toutes les brosses d'un `.bts` côte à côte (8 par ligne), avec la palette du `.brs` qui l'utilise (8 bits ; un
/// `.brs` du même dossier dont [`brs_tiles_paths`] donne ce fichier) ; sans `.brs`, gris.
pub fn render_bts(bts: &[u8], brs: Option<&[u8]>) -> Option<Rgba> {
    let t = parse_bts(bts)?;
    let palette = brs.and_then(parse_brs).and_then(|h| h.palette);
    let list: Vec<(usize, usize)> = t.sets.iter().enumerate().take(2).flat_map(|(s, (_, offs))| (0..offs.len()).map(move |i| (s, i))).filter(|&(s, i)| s > 0 || i > 0).collect();
    if list.is_empty() {
        return None;
    }
    let cols = list.len().min(8);
    let rows = list.len().div_ceil(cols);
    let (w, h) = (cols * 66, rows * 66);
    let mut img = Rgba { width: w as u32, height: h as u32, data: vec![0; w * h * 4] };
    for (n, &(s, i)) in list.iter().enumerate() {
        t.draw_brush(s, i, false, 0, palette.as_deref(), &mut img, (n % cols) * 66, (n / cols) * 66);
    }
    Some(img)
}

// --------------------------------------------------------------------------------------------
//  Conteneur compressé 0x0b (.ani, .fnt) et animations 2D .ani
// --------------------------------------------------------------------------------------------

/// Un bloc PalmDoc (méthode 10) : 01-08 = autant d'octets bruts, 09-7f et 00 = l'octet, 80-bf + 1 octet = copie de
/// `(x & 7) + 3` octets pris `(x >> 3) + longueur` octets en arrière (x = 14 bits), c0-ff = espace + `(b & 0x3f) + 0x41`.
fn palm_block(src: &[u8], n: usize) -> Option<Vec<u8>> {
    let mut o = Vec::with_capacity(n);
    let mut i = 0;
    while i < src.len() && o.len() < n {
        let b = src[i];
        i += 1;
        match b {
            0xc0..=0xff => o.extend_from_slice(&[0x20, (b & 0x3f) + 0x41]),
            0x80..=0xbf => {
                let x = ((b as usize) << 8 | *src.get(i)? as usize) & 0x3fff;
                i += 1;
                let len = (x & 7) + 3;
                let start = o.len().checked_sub((x >> 3) + len)?;
                for k in 0..len {
                    o.push(o[start + k]);
                }
            }
            1..=8 => {
                o.extend_from_slice(src.get(i..i + b as usize)?);
                i += b as usize;
            }
            _ => o.push(b),
        }
    }
    Some(o)
}

/// Un bloc d'un octet par case : (u8 répétitions, u8 octets bruts, u8 valeur) puis les octets bruts (méthodes 1 et 2).
fn rle8_block(src: &[u8], n: usize) -> Option<Vec<u8>> {
    let mut o = Vec::with_capacity(n);
    let mut i = 0;
    while i + 3 <= src.len() && o.len() < n {
        let (run, raw, v) = (src[i] as usize, src[i + 1] as usize, src[i + 2]);
        i += 3;
        o.extend(std::iter::repeat(v).take(run));
        o.extend_from_slice(src.get(i..i + raw)?);
        i += raw;
    }
    Some(o)
}

/// Méthode 3 : u16 dont les 2 bits du haut disent 1, 2 ou 3 copies (0, 1, 3) ou « u8 nombre suit » (2) de la
/// valeur sur 14 bits.
fn rle16a_block(src: &[u8], n: usize) -> Option<Vec<u8>> {
    let mut o = Vec::with_capacity(n);
    let mut i = 0;
    while i + 2 <= src.len() && o.len() < n {
        let w = u16_at(src, i)?;
        i += 2;
        let v = (w & 0x3fff).to_le_bytes();
        let count = match w >> 14 {
            0 => 1,
            1 => 2,
            3 => 3,
            _ => {
                i += 1;
                *src.get(i - 1)? as usize
            }
        };
        for _ in 0..count {
            o.extend_from_slice(&v);
        }
    }
    Some(o)
}

/// Méthode 5 : (u8 répétitions, u8 mots bruts, u16 valeur) puis les mots bruts de 16 bits.
fn rle16b_block(src: &[u8], n: usize) -> Option<Vec<u8>> {
    let mut o = Vec::with_capacity(n);
    let mut i = 0;
    while i + 4 <= src.len() && o.len() < n {
        let (run, raw) = (src[i] as usize, src[i + 1] as usize);
        let v = [src[i + 2], src[i + 3]];
        i += 4;
        for _ in 0..run {
            o.extend_from_slice(&v);
        }
        o.extend_from_slice(src.get(i..i + raw * 2)?);
        i += raw * 2;
    }
    Some(o)
}

/// Méthode 7 (Huffman) : u16 position des bits (après 4 octets), puis l'arbre en nœuds de 2 octets (valeur,
/// saut vers les enfants en nœuds ; 0 = feuille), puis les bits, du poids fort au poids faible. Bit 1 = enfant de droite.
fn huffman_block(src: &[u8], n: usize) -> Option<Vec<u8>> {
    let bits_at = 4 + u16_at(src, 0)? as usize;
    let tree = src.get(4..)?;
    let bits = src.get(bits_at..)?;
    let mut o = Vec::with_capacity(n);
    let mut node = 0usize;
    for bit in 0..bits.len() * 8 {
        if o.len() >= n {
            break;
        }
        if (bits[bit >> 3] >> (7 - (bit & 7))) & 1 != 0 {
            node += 2;
        }
        let (v, jump) = (*tree.get(node)?, *tree.get(node + 1)? as usize);
        if jump == 0 {
            o.push(v);
            node = 0;
        } else {
            node += jump * 2;
        }
    }
    Some(o)
}

/// Le conteneur compressé des `.ani` et `.fnt` (lu par le jeu en 0x0209dd44) : u8 0x0b (bit 7 : filtre en plus, jamais
/// vu), u8 ?, u16 taille décompressée / 4 (modulo 256 Kio), puis des blocs : u16 = méthode << 12 | taille, et la
/// taille en octets. Chaque bloc donne 1024 octets (le dernier, le reste). Méthodes : 0 brut, 1-2 répétitions
/// d'octets, 3 et 5 répétitions de mots de 16 bits, 7 Huffman, 10 LZ PalmDoc. `None` si ce n'en est pas un.
pub fn decompress(file: &[u8]) -> Option<Vec<u8>> {
    if *file.first()? != 0x0b {
        return None;
    }
    // Compte des blocs d'abord : la taille de l'en-tête ne garde que 18 bits
    let mut blocks = Vec::new();
    let mut i = 4;
    while i + 2 <= file.len() {
        let h = u16_at(file, i)?;
        let data = file.get(i + 2..i + 2 + (h & 0xfff) as usize)?;
        blocks.push((h >> 12, data));
        i += 2 + (h & 0xfff) as usize;
    }
    if blocks.is_empty() || i != file.len() {
        return None;
    }
    let mut size = u16_at(file, 2)? as usize * 4;
    while size <= (blocks.len() - 1) * 1024 {
        size += 0x40000;
    }
    if size > blocks.len() * 1024 {
        return None;
    }
    let mut out = Vec::with_capacity(size);
    for (method, data) in blocks {
        let n = (size - out.len()).min(1024);
        let block = match method {
            0 => data.get(..n)?.to_vec(),
            1 | 2 => rle8_block(data, n)?,
            3 => rle16a_block(data, n)?,
            5 => rle16b_block(data, n)?,
            7 => huffman_block(data, n)?,
            10 => palm_block(data, n)?,
            _ => return None,
        };
        if block.len() < n {
            return None;
        }
        out.extend_from_slice(&block[..n]);
    }
    Some(out)
}

/// Un morceau d'image d'une case `.ani` : position, octets des pixels, format DS, taille.
struct AniPiece {
    x: i32,
    y: i32,
    offset: usize,
    format: u32,
    width: u32,
    height: u32,
}

/// Une `.ani` décompressée, ses tables découpées.
struct Ani {
    /// (u8 palette, u8 durée, u8 nombre de cases, u16 première case)
    anims: Vec<(usize, u16, usize, usize)>,
    /// (nombre de morceaux, premier morceau)
    cells: Vec<(usize, usize)>,
    pieces: Vec<AniPiece>,
    pixels: Vec<u8>,
    /// Palettes (BGR555 brutes)
    palettes: Vec<Vec<u8>>,
    pal_files: (String, String),
}

fn parse_ani(file: &[u8]) -> Option<Ani> {
    let d = decompress(file)?;
    if u32_at(&d, 0)? != 1 {
        return None;
    }
    let h: Vec<usize> = (0..7).map(|k| u32_at(&d, k * 4).map(|v| v as usize)).collect::<Option<_>>()?;
    let mut p = 28;
    let mut names = Vec::new();
    for _ in 0..2 {
        let n = *d.get(p)? as usize;
        let s = d.get(p + 1..p + 1 + n)?;
        names.push(String::from_utf8_lossy(s.split(|&c| c == 0).next().unwrap_or(&[])).trim_start_matches('/').to_string());
        p += 1 + n;
        p += p & 1;
    }
    let base = p + 8;
    let table = |a: usize, b: usize| d.get(base + a..base + b);
    let anims = table(h[3], h[4])?.chunks_exact(8).map(|r| (r[1] as usize, r[2] as u16, r[3] as usize, u16::from_le_bytes([r[6], r[7]]) as usize)).collect();
    let cells = table(h[4], h[5])?.chunks_exact(4).map(|r| (u16::from_le_bytes([r[0], r[1]]) as usize, u16::from_le_bytes([r[2], r[3]]) as usize)).collect();
    let pieces = table(h[5], h[6])?
        .chunks_exact(8)
        .map(|r| {
            let attr = u16::from_le_bytes([r[6], r[7]]) as u32;
            AniPiece {
                x: i16::from_le_bytes([r[0], r[1]]) as i32,
                y: i16::from_le_bytes([r[2], r[3]]) as i32,
                offset: ((attr as usize & 15) << 16 | u16::from_le_bytes([r[4], r[5]]) as usize) * 4,
                format: (attr >> 10) & 7,
                width: 8 << ((attr >> 7) & 7),
                height: 8 << ((attr >> 4) & 7),
            }
        })
        .collect();
    let pal_area = d.get(base + h[2]..)?;
    let palettes = table(h[6], h[1])?
        .chunks_exact(4)
        .filter_map(|r| {
            let off = u16::from_le_bytes([r[0], r[1]]) as usize * 4;
            let size = (u16::from_le_bytes([r[2], r[3]]) & 0x3fff) as usize;
            pal_area.get(off..off + size).map(|s| s.to_vec())
        })
        .collect();
    Some(Ani { anims, cells, pieces, pixels: table(h[1], h[2])?.to_vec(), palettes, pal_files: (names[0].clone(), names.get(1).cloned().unwrap_or_default()) })
}

impl Ani {
    fn piece_image(&self, piece: &AniPiece, palette: &Palette) -> Option<Rgba> {
        let bpp = match piece.format {
            1 | 4 | 6 => 8,
            2 => 2,
            3 => 4,
            7 => 16,
            _ => return None,
        };
        let size = (piece.width * piece.height * bpp / 8) as usize;
        let data = self.pixels.get(piece.offset..piece.offset + size)?;
        render_texel(&Texel::new(piece.format, piece.width, piece.height, data), palette).ok()
    }
}

/// Les images d'une animation 2D `.ani` (après [`decompress`]) : u32 1, u32 position des pixels, u32 position des
/// palettes, 4 u32 positions des tables (toutes comptées depuis la fin des compteurs), 2 noms (u8 longueur, alignés
/// sur 2 : le `.txs` et le `.pls` où le jeu range ces données), 4 u16 compteurs, puis les tables :
/// - animations, 8 octets : u8 numéro, u8 palette, u8 durée d'une case (1/60 s), u8 nombre de cases, u8 largeur et
///   u8 hauteur / 8, u16 première case ;
/// - cases, 4 octets : u16 nombre de morceaux, u16 premier morceau ;
/// - morceaux, 8 octets : s16 x, s16 y, u16 position des pixels / 4, u16 (bits 0-3 bits 16-19 de la position,
///   bits 4-6 hauteur et 7-9 largeur = 8 << n, bits 10-12 format de texture DS) ;
/// - palettes, 4 octets : u16 position / 4, u16 taille en octets (+ 0x4000 16 couleurs, 0x8000 256 couleurs).
///
/// Toutes les cases de toutes les animations, à la suite, chacune avec sa durée. Les données sont dans le fichier :
/// `loader(chemin)` ne sert que si la palette manque (le `.pls` nommé dans l'en-tête).
pub fn ani_frames(ani: &[u8], loader: &dyn Fn(&str) -> Option<Vec<u8>>) -> Option<Vec<(Rgba, u16)>> {
    let a = parse_ani(ani)?;
    let fallback = if a.palettes.is_empty() { loader(&a.pal_files.1).map(|p| raw_palette(&p)) } else { None };
    let mut frames = Vec::new();
    for &(pal, duration, count, first) in &a.anims {
        let palette = match a.palettes.get(pal).or(a.palettes.first()) {
            Some(p) => raw_palette(p),
            None => fallback.clone()?,
        };
        let cells: Vec<&(usize, usize)> = (first..first + count).filter_map(|c| a.cells.get(c)).collect();
        // Cadre commun : tous les morceaux de toutes les cases de l'animation
        let (mut x0, mut y0, mut x1, mut y1) = (0i32, 0i32, 1i32, 1i32);
        for &&(n, start) in &cells {
            for p in a.pieces.get(start..start + n)? {
                x0 = x0.min(p.x);
                y0 = y0.min(p.y);
                x1 = x1.max(p.x + p.width as i32);
                y1 = y1.max(p.y + p.height as i32);
            }
        }
        let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
        if w > 1024 || h > 1024 {
            return None;
        }
        for &&(n, start) in &cells {
            let mut img = Rgba { width: w, height: h, data: vec![0; (w * h * 4) as usize] };
            // Le premier morceau est devant : on dessine du dernier au premier
            for p in a.pieces.get(start..start + n)?.iter().rev() {
                let Some(src) = a.piece_image(p, &palette) else { continue };
                for sy in 0..src.height {
                    for sx in 0..src.width {
                        let si = ((sy * src.width + sx) * 4) as usize;
                        if src.data[si + 3] == 0 {
                            continue;
                        }
                        let (dx, dy) = ((p.x - x0) as u32 + sx, (p.y - y0) as u32 + sy);
                        let di = ((dy * w + dx) * 4) as usize;
                        img.data[di..di + 4].copy_from_slice(&src.data[si..si + 4]);
                    }
                }
            }
            frames.push((img, duration.max(1)));
        }
    }
    if frames.is_empty() {
        None
    } else {
        Some(frames)
    }
}

/// La texture d'un matériau animé de `.hsg` (nœud de type 10, nom de `.ani`) : la première image de l'animation.
/// Dans le `texture_of(tex, pal)` de [`read_hsg`], si `tex` finit par `.ani` (alors `pal` est vide), lire ce fichier
/// du même dossier et renvoyer `ani_texture(octets)`.
pub fn ani_texture(ani: &[u8]) -> Option<Rgba> {
    ani_frames(ani, &|_| None)?.into_iter().next().map(|(img, _)| img)
}

// --------------------------------------------------------------------------------------------
//  Polices : .fnt (métriques) et .sts (tuiles des lettres)
// --------------------------------------------------------------------------------------------

/// Les tuiles 4 bits d'un `.sts` (`<Police>_spritetiles.sts`) : u32 8, 8 octets à 0xff, u32 taille des données
/// (= fichier - 16), puis à l'octet 16 les tuiles à la suite. Une tuile : u32 masque (lu du bit 31 au bit 0, un bit
/// par octet de 2 points ; bit à 1 = même octet que le précédent, 0 au début), les octets nouveaux, puis des 0xee
/// jusqu'au mot suivant. Une tuile est désignée par sa position en mots depuis l'octet 16 (la première, vide, à 0).
fn sts_tile(sts: &[u8], word: usize) -> Option<[u8; 64]> {
    let mut o = 16 + word.checked_mul(4)?;
    let mask = u32_at(sts, o)?;
    o += 4;
    let (mut out, mut prev) = ([0u8; 64], 0u8);
    for k in 0..32 {
        if (mask >> (31 - k)) & 1 == 0 {
            prev = *sts.get(o)?;
            o += 1;
        }
        out[k * 2] = prev & 15;
        out[k * 2 + 1] = prev >> 4;
    }
    Some(out)
}

fn sts_ok(sts: &[u8]) -> bool {
    u32_at(sts, 0) == Some(8) && u32_at(sts, 12).map(|n| n as usize + 16) == Some(sts.len())
}

/// Positions (en mots) de toutes les tuiles d'un `.sts`, dans l'ordre du fichier.
fn sts_words(sts: &[u8]) -> Option<Vec<usize>> {
    if !sts_ok(sts) {
        return None;
    }
    let mut out = Vec::new();
    let mut o = 16;
    while o + 4 <= sts.len() {
        out.push((o - 16) / 4);
        let mask = u32_at(sts, o)?;
        o += 4 + mask.count_zeros() as usize;
        o = (o + 3) & !3;
    }
    (o == sts.len()).then_some(out)
}

/// Couleurs d'une police : couleur 0 (magenta dans les palettes) transparente ; sans palette, blanc et gris.
fn font_colors(pal: Option<&Palette>) -> Vec<[u8; 4]> {
    let mut c: Vec<[u8; 4]> = match pal {
        Some(p) if !p.colors.is_empty() => p.colors.clone(),
        // Couleur 1 = le corps des lettres : blanc, puis des gris de plus en plus sombres
        _ => (0..16u32).map(|i| {
            let v = 255 - (i.saturating_sub(1) * 12) as u8;
            [v, v, v, 255]
        }).collect(),
    };
    c.resize(16, [255, 0, 255, 255]);
    c[0] = [0, 0, 0, 0];
    c
}

/// Fond sombre des planches de police (les lettres sont blanches).
const FONT_BG: [u8; 4] = [40, 44, 52, 255];

fn put_tile(img: &mut Rgba, tile: &[u8; 64], colors: &[[u8; 4]], x0: usize, y0: usize) {
    let w = img.width as usize;
    for (k, &c) in tile.iter().enumerate() {
        let (x, y) = (x0 + k % 8, y0 + k / 8);
        if c == 0 || x >= w || y >= img.height as usize {
            continue;
        }
        let at = (y * w + x) * 4;
        img.data[at..at + 4].copy_from_slice(&colors[c as usize & 15]);
    }
}

/// Une police `.sts` seule : ses tuiles 8x8 à la suite, 16 par ligne, sur fond sombre (voir [`fnt_sheet`] pour les
/// lettres à leur place). `pal` : une palette `.pal` de `shared/font` (sinon gris).
pub fn render_sts(sts: &[u8], pal: Option<&[u8]>) -> Option<Rgba> {
    let words = sts_words(sts)?;
    let colors = font_colors(pal.and_then(read_pal).as_ref());
    let cols = 16;
    let rows = words.len().div_ceil(cols).max(1);
    let (w, h) = (cols * 9 + 1, rows * 9 + 1);
    let mut img = Rgba { width: w as u32, height: h as u32, data: FONT_BG.repeat(w * h) };
    for (i, &word) in words.iter().enumerate() {
        let Some(t) = sts_tile(sts, word) else { continue };
        put_tile(&mut img, &t, &colors, 1 + (i % cols) * 9, 1 + (i / cols) * 9);
    }
    Some(img)
}

/// Une police `.fnt` lue (après [`decompress`]).
struct Fnt {
    /// Hauteur d'une ligne en points.
    line: u32,
    /// Planche : largeur et hauteur en tuiles, position (en mots dans le `.sts`) de la tuile de chaque case.
    width: usize,
    height: usize,
    cells: Vec<usize>,
    sts_path: String,
    narc_path: String,
    /// Caractère -> numéro de lettre (0xffff = absent).
    map: Vec<u16>,
    /// Lettres : caractère, x et y (tuiles) dans la planche, colonnes, lignes, avance (points).
    glyphs: Vec<(u32, u16, u16, u16, u16, u16)>,
}

fn c_string(b: &[u8], o: usize) -> Option<String> {
    let s = b.get(o..)?;
    let end = s.iter().position(|&c| c == 0)?;
    Some(String::from_utf8_lossy(&s[..end]).trim_start_matches('/').to_string())
}

/// Police `.fnt` (conteneur de [`decompress`]) : u32 nombre de lettres, u32 nombre de cases de la planche, u32 nombre
/// de palettes (fichiers du `.narc`), u16 hauteur de ligne, u16 5, u32 0, u16 largeur et u16 hauteur de la planche
/// (en tuiles), puis 5 positions : chemin du `.sts`, chemin du `.narc` (palettes), table des cases (u32 par case :
/// position en mots de sa tuile dans le `.sts`, 0 = vide), table caractère -> lettre (u16, 0xffff absent), lettres
/// (18 octets : u16 x, u16 y en tuiles, u16 lignes, u16 colonnes, u16 avance en points, 2 x u16, u32 caractère).
fn parse_fnt(file: &[u8]) -> Option<Fnt> {
    let un;
    let b: &[u8] = if file.first() == Some(&0x0b) {
        un = decompress(file)?;
        &un
    } else {
        file
    };
    let count = u32_at(b, 0)? as usize;
    let ncells = u32_at(b, 4)? as usize;
    let line = u16_at(b, 12)? as u32;
    let (width, height) = (u16_at(b, 20)? as usize, u16_at(b, 22)? as usize);
    if width * height != ncells || ncells == 0 || ncells > 1 << 16 || count > 1 << 16 {
        return None;
    }
    let at = |i: usize| u32_at(b, 24 + i * 4).map(|v| v as usize);
    let (sts_at, narc_at, cells_at, map_at, glyphs_at) = (at(0)?, at(1)?, at(2)?, at(3)?, at(4)?);
    let cells: Vec<usize> = (0..ncells).map(|i| u32_at(b, cells_at + i * 4).map(|v| v as usize)).collect::<Option<_>>()?;
    let map: Vec<u16> = (0..glyphs_at.checked_sub(map_at)? / 2).map(|i| u16_at(b, map_at + i * 2)).collect::<Option<_>>()?;
    let n = count.min(b.len().saturating_sub(glyphs_at) / 18);
    let glyphs = (0..n)
        .map(|i| {
            let o = glyphs_at + i * 18;
            Some((u32_at(b, o + 14)?, u16_at(b, o)?, u16_at(b, o + 2)?, u16_at(b, o + 6)?, u16_at(b, o + 4)?, u16_at(b, o + 8)?))
        })
        .collect::<Option<_>>()?;
    Some(Fnt { line, width, height, cells, sts_path: c_string(b, sts_at)?, narc_path: c_string(b, narc_at)?, map, glyphs })
}

/// Les fichiers d'une police `.fnt` (chemins du ROM, sans `/` au début) : ses tuiles `.sts` et son `.narc` de palettes.
pub fn fnt_companions(fnt: &[u8]) -> Option<(String, String)> {
    let f = parse_fnt(fnt)?;
    Some((f.sts_path, f.narc_path))
}

/// La police `.fnt` d'un `.sts` : `dossier/<Police>_spritetiles.sts` -> `dossier/<Police>.fnt`.
pub fn sts_fnt_path(sts_path: &str) -> Option<String> {
    let stem = sts_path.strip_suffix(".sts")?;
    Some(format!("{}.fnt", stem.strip_suffix("_spritetiles")?))
}

/// La planche de lettres d'une police `.fnt` (voir `parse_fnt` : le `.fnt` donne pour chaque case de la planche la
/// tuile du `.sts`), sur fond sombre, en couleurs de la première palette du `.narc` (la couleur normale ; les autres
/// fichiers sont les variantes or, rouge, gris...). `loader(chemin)` lit le `.sts` et le `.narc` (chemins écrits dans
/// le `.fnt`, ex. `shared/font/RatsSmallFont_spritetiles.sts`) ; sans palette, gris.
pub fn fnt_sheet(fnt: &[u8], loader: &dyn Fn(&str) -> Option<Vec<u8>>) -> Option<Rgba> {
    let f = parse_fnt(fnt)?;
    let sts = loader(&f.sts_path)?;
    if !sts_ok(&sts) {
        return None;
    }
    let pal = loader(&f.narc_path).and_then(|narc| {
        let e = nds_nitro::narc::read(&narc).ok()?.into_iter().next()?;
        read_pal(narc.get(e.start..e.end)?)
    });
    let colors = font_colors(pal.as_ref());
    let (w, h) = (f.width * 8, f.height * 8);
    let mut img = Rgba { width: w as u32, height: h as u32, data: FONT_BG.repeat(w * h) };
    let mut drawn = 0;
    for (i, &word) in f.cells.iter().enumerate() {
        if word == 0 {
            continue;
        }
        let Some(t) = sts_tile(&sts, word) else { continue };
        put_tile(&mut img, &t, &colors, (i % f.width) * 8, (i / f.width) * 8);
        drawn += 1;
    }
    (drawn > 0).then_some(img)
}

/// Les métriques d'une police `.fnt` en texte : taille de la planche, hauteur de ligne, et chaque lettre (caractère,
/// place dans la planche, taille en tuiles, avance).
pub fn fnt_text(fnt: &[u8]) -> Option<Vec<String>> {
    let f = parse_fnt(fnt)?;
    let mut out = vec![
        format!("Police .fnt : {} lettres, ligne de {} points", f.glyphs.len(), f.line),
        format!("Planche de {} x {} tuiles ({} x {} points)", f.width, f.height, f.width * 8, f.height * 8),
        format!("Tuiles : {}", f.sts_path),
        format!("Palettes : {}", f.narc_path),
        format!("{} caractères dans la table", f.map.iter().filter(|&&g| g != 0xffff).count()),
        String::new(),
    ];
    for &(c, x, y, cols, rows, adv) in &f.glyphs {
        let ch = char::from_u32(c).filter(|c| !c.is_control()).map(|c| c.to_string()).unwrap_or_else(|| "?".into());
        out.push(format!("  {c:>3} {ch:<2} case ({x:>2}, {y:>2})  {cols} x {rows} tuiles  avance {adv}"));
    }
    Some(out)
}
