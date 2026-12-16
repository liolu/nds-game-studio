//! Ratatouille : animations à os `.hsa` et leurs tables `.hat`.
//!
//! Un acteur (dossier `actor_types/<acteur>/` ou `cooking/models/`) a une scène `<nom>.hsg`, une table `<nom>.hat`
//! (même dossier, même nom) et des animations `.hsa` listées par la table. La table donne aussi les noms des os :
//! une piste d'animation vise un os par son numéro dans cette liste, l'os est le nœud de type 4 de même nom dans
//! la scène. Une clé remplace la rotation et la translation locales de l'os (celles écrites dans le `.hsg`).
//!
//! Ce fichier ne dépend que de l'API publique de `nds_nitro` ; la lecture de scène est une copie de celle de
//! `ratatouille.rs` (nœuds, maillages, maillages à os) avec un seul ajout : la pose des os nommés.

use nds_nitro::model3d::ModelOut;
use nds_nitro::Rgba;

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

fn i16_at(b: &[u8], o: usize) -> Option<i16> {
    Some(i16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}

fn i32_at(b: &[u8], o: usize) -> Option<i32> {
    Some(i32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

/// Unités de temps d'une clé : la durée d'une animation est (images - 1) x 16.
const TIME_PER_FRAME: u32 = 16;
/// Durée affichée d'une image d'animation, en 1/60 s (30 images par seconde, valeur supposée).
pub const FRAME_TICKS: u16 = 2;

// --------------------------------------------------------------------------------------------
//  Table .hat
// --------------------------------------------------------------------------------------------

/// Une animation de la table `.hat` : son nom dans le jeu et son fichier `.hsa` (même dossier).
pub struct HatAnim {
    pub name: String,
    pub file: String,
    /// Boîte (min x, y, z, max x, y, z) en 4.12.
    pub bounds: [i32; 6],
}

/// Une table d'animations `.hat`.
pub struct Hat {
    pub bones: Vec<String>,
    pub anims: Vec<HatAnim>,
}

/// Lit une table `.hat` (après le gzip maison) : u32 version (4), u32 1, i32 -1, u32 0, u32 nombre d'os, u32 taille
/// de la table de noms, u16 position de chaque nom dans la table, la table (noms finis par 0), u32 nombre
/// d'animations, puis par animation : nom (u32 longueur + texte), fichier `.hsa` (u32 + texte), u32 0, boîte
/// (6 x i32 en 4.12), u32 0.
pub fn read_hat(file: &[u8]) -> Option<Hat> {
    let file = nds_nitro::ratatouille::unpack(file);
    let b: &[u8] = &file;
    if u32_at(b, 0)? != 4 {
        return None;
    }
    let count = u32_at(b, 16)? as usize;
    let size = u32_at(b, 20)? as usize;
    if count > 1000 {
        return None;
    }
    let mut o = 24;
    let table_at = o + count * 2;
    let table = b.get(table_at..table_at.checked_add(size)?)?;
    let mut bones = Vec::new();
    for i in 0..count {
        let at = u16_at(b, o + i * 2)? as usize;
        let rest = table.get(at..)?;
        let end = rest.iter().position(|&c| c == 0).unwrap_or(rest.len());
        bones.push(String::from_utf8_lossy(&rest[..end]).to_string());
    }
    o = table_at + size;
    let n = u32_at(b, o)? as usize;
    o += 4;
    if n > 1000 {
        return None;
    }
    let text = |o: &mut usize| -> Option<String> {
        let l = u32_at(b, *o)? as usize;
        let s = b.get(*o + 4..(*o + 4).checked_add(l)?)?;
        *o += 4 + l;
        Some(String::from_utf8_lossy(s).trim_end_matches('\0').to_string())
    };
    let mut anims = Vec::new();
    for _ in 0..n {
        let name = text(&mut o)?;
        let file = text(&mut o)?;
        let mut bounds = [0i32; 6];
        for (k, v) in bounds.iter_mut().enumerate() {
            *v = i32_at(b, o + 4 + k * 4)?;
        }
        o += 32;
        anims.push(HatAnim { name, file, bounds });
    }
    Some(Hat { bones, anims })
}

/// Résumé lisible d'une table `.hat` : les os puis les animations (nom -> fichier).
pub fn hat_text(file: &[u8]) -> Option<Vec<String>> {
    let hat = read_hat(file)?;
    let mut out = vec![format!("Table d'animations : {} os, {} animations", hat.bones.len(), hat.anims.len())];
    out.push(String::new());
    out.push("Os (numéro = piste des .hsa) :".to_string());
    for (i, b) in hat.bones.iter().enumerate() {
        out.push(format!("  {i:>2}  {b}"));
    }
    out.push(String::new());
    out.push("Animations :".to_string());
    for a in &hat.anims {
        out.push(format!("  {:<28} {:<36} boîte {:?}", a.name, a.file, a.bounds));
    }
    Some(out)
}

// --------------------------------------------------------------------------------------------
//  Animation .hsa
// --------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Key {
    /// Valeur : bits 12-15 = tableau (rotation : 0 quaternion, 1 angle + axe), bits 0-11 = numéro.
    value: u16,
    frame: u8,
    /// Numéro dans la table des inverses (4096 / écart jusqu'à la clé suivante).
    step: u8,
}

/// Une animation `.hsa` lue.
pub struct Hsa {
    pub version: u16,
    /// `true` : une pose complète par image (14 octets par os) ; `false` : clés.
    pub streamed: bool,
    /// Numéro (dans la liste d'os du `.hat`) de l'os de chaque piste.
    pub bones: Vec<u8>,
    /// Durée en unités de 1/16 d'image.
    pub duration: u32,
    /// Nombre d'images (durée / 16 + 1).
    pub frames: usize,
    /// Nombre d'enregistrements de 6 octets « événements » (déplacement de la racine ? tous à 0 chez Remy).
    pub events: usize,
    trans_keys: Vec<Vec<Key>>,
    rot_keys: Vec<Vec<Key>>,
    axes: Vec<[f32; 3]>,
    trans: Vec<[f32; 3]>,
    quats: Vec<[f32; 4]>,
    angles: Vec<(u16, u16)>,
    steps: Vec<f32>,
    stream: Vec<u8>,
}

fn quat4(b: &[u8], o: usize) -> Option<[f32; 4]> {
    Some([i16_at(b, o)? as f32 / 4096.0, i16_at(b, o + 2)? as f32 / 4096.0, i16_at(b, o + 4)? as f32 / 4096.0, i16_at(b, o + 6)? as f32 / 4096.0])
}

/// Translation d'animation : 3 x i16 en unités de 1/512 (x 8 = unités 4.12 du `.hsg`).
fn trans3(b: &[u8], o: usize) -> Option<[f32; 3]> {
    Some([i16_at(b, o)? as f32 * 8.0 / 4096.0, i16_at(b, o + 2)? as f32 * 8.0 / 4096.0, i16_at(b, o + 4)? as f32 * 8.0 / 4096.0])
}

/// Lit une animation `.hsa` (après le gzip maison).
///
/// En-tête : u16 version (6, 7 ou 8) ; version 8 : u16 mode (1 = poses complètes, 0 = clés), u16 0, u16 nombre de
/// pistes N, u32 0 ; versions 6-7 : u16 N, u32 0 (toujours en clés). Puis N octets : numéro de l'os de chaque piste
/// dans la liste du `.hat`.
///
/// Mode 1 (Remy, porte du frigo, ressorts, volets...) : u16 durée (images - 1) x 16, u16 n, n x 6 octets (n = images - 1,
/// à 0), u32 position des poses, puis pour chaque image et chaque piste 14 octets : translation 3 x i16 (1/512) et
/// quaternion (x, y, z, w) 4 x i16 en 4.12.
///
/// Mode clés : u32 taille, u16 nA + nA clés de translation, u16 nB + nB clés de rotation (clé = u16 valeur, u8 image,
/// u8 numéro dans la table des inverses), N x u16 première clé de translation de chaque piste, N x u16 première clé de
/// rotation, u16 durée, u32 taille, puis des tableaux (u16 nombre + éléments) : axes (3 x i16, 4.12), translations
/// (3 x i16, 1/512), quaternions (4 x i16, 4.12), rotations courtes (u16 angle, 65536 = 360° pour le demi-angle du
/// quaternion, u16 numéro d'axe), inverses (u16, 4096 / écart en images entre une clé et la suivante), événements
/// (6 octets, absents en version 6). Valeur de clé de rotation : 0x0nnn quaternion n, 0x1nnn rotation courte n ;
/// de translation : translation n. Entre deux clés : interpolation linéaire.
pub fn read_hsa(file: &[u8]) -> Option<Hsa> {
    let file = nds_nitro::ratatouille::unpack(file);
    let b: &[u8] = &file;
    let version = u16_at(b, 0)?;
    let (streamed, n, mut o) = match version {
        8 => {
            let mode = u16_at(b, 2)?;
            if mode > 1 {
                return None;
            }
            (mode == 1, u16_at(b, 6)? as usize, 12)
        }
        6 | 7 => (false, u16_at(b, 2)? as usize, 8),
        _ => return None,
    };
    if n > 255 {
        return None;
    }
    let bones = b.get(o..o + n)?.to_vec();
    o += n;
    let mut hsa = Hsa {
        version,
        streamed,
        bones,
        duration: 0,
        frames: 1,
        events: 0,
        trans_keys: Vec::new(),
        rot_keys: Vec::new(),
        axes: Vec::new(),
        trans: Vec::new(),
        quats: Vec::new(),
        angles: Vec::new(),
        steps: Vec::new(),
        stream: Vec::new(),
    };
    if streamed {
        hsa.duration = u16_at(b, o)? as u32;
        hsa.events = u16_at(b, o + 2)? as usize;
        o += 4 + hsa.events * 6;
        let at = u32_at(b, o)? as usize;
        hsa.frames = (hsa.duration / TIME_PER_FRAME) as usize + 1;
        let len = hsa.frames.checked_mul(n * 14)?;
        hsa.stream = b.get(at..at.checked_add(len)?)?.to_vec();
        return Some(hsa);
    }
    // Clés
    o += 4;
    let keys = |o: &mut usize| -> Option<Vec<Key>> {
        let c = u16_at(b, *o)? as usize;
        *o += 2;
        let mut v = Vec::with_capacity(c);
        for i in 0..c {
            let p = *o + i * 4;
            v.push(Key { value: u16_at(b, p)?, frame: *b.get(p + 2)?, step: *b.get(p + 3)? });
        }
        *o += c * 4;
        Some(v)
    };
    let all_t = keys(&mut o)?;
    let all_r = keys(&mut o)?;
    let starts_t: Vec<usize> = (0..n).map(|i| u16_at(b, o + i * 2).map(|v| v as usize)).collect::<Option<_>>()?;
    o += n * 2;
    let starts_r: Vec<usize> = (0..n).map(|i| u16_at(b, o + i * 2).map(|v| v as usize)).collect::<Option<_>>()?;
    o += n * 2;
    let split = |all: &[Key], starts: &[usize]| -> Option<Vec<Vec<Key>>> {
        (0..starts.len())
            .map(|i| {
                let end = starts.get(i + 1).copied().unwrap_or(all.len());
                all.get(starts[i]..end.max(starts[i])).map(|s| s.to_vec())
            })
            .collect()
    };
    hsa.trans_keys = split(&all_t, &starts_t)?;
    hsa.rot_keys = split(&all_r, &starts_r)?;
    hsa.duration = u16_at(b, o)? as u32;
    hsa.frames = (hsa.duration / TIME_PER_FRAME) as usize + 1;
    o += 2 + 4;
    let list = |o: &mut usize, size: usize| -> Option<(usize, usize)> {
        let c = u16_at(b, *o)? as usize;
        let at = *o + 2;
        b.get(at..at + c * size)?;
        *o = at + c * size;
        Some((at, c))
    };
    let (at, c) = list(&mut o, 6)?;
    hsa.axes = (0..c).map(|i| trans3(b, at + i * 6).map(|v| v.map(|x| x / 8.0))).collect::<Option<_>>()?;
    let (at, c) = list(&mut o, 6)?;
    hsa.trans = (0..c).map(|i| trans3(b, at + i * 6)).collect::<Option<_>>()?;
    let (at, c) = list(&mut o, 8)?;
    hsa.quats = (0..c).map(|i| quat4(b, at + i * 8)).collect::<Option<_>>()?;
    let (at, c) = list(&mut o, 4)?;
    hsa.angles = (0..c).map(|i| Some((u16_at(b, at + i * 4)?, u16_at(b, at + i * 4 + 2)?))).collect::<Option<_>>()?;
    let (at, c) = list(&mut o, 2)?;
    hsa.steps = (0..c).map(|i| u16_at(b, at + i * 2).map(|v| v as f32 / 4096.0)).collect::<Option<_>>()?;
    if o < b.len() {
        let (_, c) = list(&mut o, 6)?;
        hsa.events = c;
    }
    Some(hsa)
}

fn normalize(q: [f32; 4]) -> [f32; 4] {
    let n = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    if n < 1e-6 {
        [0.0, 0.0, 0.0, 1.0]
    } else {
        q.map(|v| v / n)
    }
}

impl Hsa {
    fn rot_value(&self, v: u16) -> Option<[f32; 4]> {
        let i = (v & 0xfff) as usize;
        match v >> 12 {
            0 => self.quats.get(i).copied(),
            1 => {
                let (angle, axis) = *self.angles.get(i)?;
                let axis = self.axes.get(axis as usize).copied().unwrap_or([0.0; 3]);
                let h = angle as f32 * std::f32::consts::TAU / 65536.0;
                let (s, c) = h.sin_cos();
                Some([axis[0] * s, axis[1] * s, axis[2] * s, c])
            }
            _ => None,
        }
    }

    /// Clé courante et facteur vers la suivante.
    fn find(&self, keys: &[Key], frame: f32) -> Option<(usize, f32)> {
        let k = keys.iter().rposition(|k| k.frame as f32 <= frame).unwrap_or(0);
        let key = keys.get(k)?;
        if k + 1 >= keys.len() || frame <= key.frame as f32 {
            return Some((k, 0.0));
        }
        let step = self.steps.get(key.step as usize).copied().unwrap_or(1.0);
        Some((k, ((frame - key.frame as f32) * step).clamp(0.0, 1.0)))
    }

    /// Pose de la piste `track` à l'image `frame` : quaternion (x, y, z, w) dans la convention des os du `.hsg`
    /// (conjugué de celui du fichier) et translation (1.0 = 4096), chacun absent si la piste ne l'anime pas.
    pub fn sample(&self, track: usize, frame: f32) -> (Option<[f32; 4]>, Option<[f32; 3]>) {
        // Les quaternions du fichier tournent dans l'autre sens que ceux des os du .hsg : conjugué
        let (q, t) = self.sample_raw(track, frame);
        (q.map(|q| [-q[0], -q[1], -q[2], q[3]]), t)
    }

    fn sample_raw(&self, track: usize, frame: f32) -> (Option<[f32; 4]>, Option<[f32; 3]>) {
        if self.streamed {
            let n = self.bones.len();
            let f = (frame.max(0.0) as usize).min(self.frames.saturating_sub(1));
            let o = (f * n + track) * 14;
            return (quat4(&self.stream, o + 6).map(normalize), trans3(&self.stream, o));
        }
        let rot = self.rot_keys.get(track).and_then(|keys| {
            let (k, t) = self.find(keys, frame)?;
            let a = self.rot_value(keys[k].value)?;
            if t <= 0.0 {
                return Some(normalize(a));
            }
            let mut b = self.rot_value(keys.get(k + 1)?.value)?;
            if a.iter().zip(&b).map(|(x, y)| x * y).sum::<f32>() < 0.0 {
                b = b.map(|v| -v);
            }
            Some(normalize(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)))
        });
        let tr = self.trans_keys.get(track).and_then(|keys| {
            let (k, t) = self.find(keys, frame)?;
            let a = *self.trans.get((keys[k].value & 0xfff) as usize)?;
            if t <= 0.0 {
                return Some(a);
            }
            let b = *self.trans.get((keys.get(k + 1)?.value & 0xfff) as usize)?;
            Some(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t))
        });
        (rot, tr)
    }
}

/// Résumé lisible d'une animation `.hsa` (voir [`read_hsa`]) : mode, pistes, images, durée.
pub fn hsa_text(hsa: &[u8]) -> Option<Vec<String>> {
    hsa_text_named(hsa, None)
}

/// Comme [`hsa_text`], avec les noms des os pris dans la table `.hat` de l'acteur.
pub fn hsa_text_named(hsa: &[u8], hat: Option<&[u8]>) -> Option<Vec<String>> {
    let h = read_hsa(hsa)?;
    let names = hat.and_then(read_hat).map(|h| h.bones).unwrap_or_default();
    let mut out = vec![
        format!("Animation à os .hsa, version {}", h.version),
        format!("Mode : {}", if h.streamed { "pose complète à chaque image" } else { "clés interpolées" }),
        format!(
            "{} images ({} unités de temps), environ {:.2} s à 30 images/s",
            h.frames,
            h.duration,
            h.frames as f32 * FRAME_TICKS as f32 / 60.0
        ),
        format!("{} pistes (os animés)", h.bones.len()),
    ];
    if h.events > 0 {
        out.push(format!("{} enregistrements de 6 octets (déplacement ?)", h.events));
    }
    if !h.streamed {
        out.push(format!(
            "{} quaternions, {} rotations courtes, {} axes, {} translations",
            h.quats.len(),
            h.angles.len(),
            h.axes.len(),
            h.trans.len()
        ));
    }
    out.push(String::new());
    for (i, &bone) in h.bones.iter().enumerate() {
        let name = names.get(bone as usize).map(String::as_str).unwrap_or("?");
        let keys = if h.streamed {
            String::new()
        } else {
            format!(
                "  {} clés de rotation, {} de translation",
                h.rot_keys.get(i).map_or(0, |k| k.len()),
                h.trans_keys.get(i).map_or(0, |k| k.len())
            )
        };
        out.push(format!("  piste {i:>2} : os {bone:>2} {name}{keys}"));
    }
    Some(out)
}

// --------------------------------------------------------------------------------------------
//  Fichiers liés
// --------------------------------------------------------------------------------------------

fn dir_of(p: &str) -> &str {
    p.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
}

fn file_of(p: &str) -> &str {
    p.rsplit_once('/').map(|(_, f)| f).unwrap_or(p)
}

/// Les tables `.hat` du dossier d'un `.hsa` (parmi `paths`, chemins du ROM séparés par `/`).
pub fn hsa_hat_candidates(hsa_path: &str, paths: &[&str]) -> Vec<String> {
    let dir = dir_of(hsa_path).to_lowercase();
    paths.iter().filter(|p| dir_of(p).to_lowercase() == dir && p.to_lowercase().ends_with(".hat")).map(|p| p.to_string()).collect()
}

/// La table `.hat` et la scène `.hsg` d'une animation : la table du même dossier qui liste ce `.hsa`, la scène est
/// le `.hsg` de même nom que la table. `read(chemin)` donne les octets d'un fichier du ROM.
pub fn hsa_companions(hsa_path: &str, paths: &[&str], mut read: impl FnMut(&str) -> Option<Vec<u8>>) -> Option<(String, String)> {
    let name = file_of(hsa_path).to_lowercase();
    for hat_path in hsa_hat_candidates(hsa_path, paths) {
        let Some(hat) = read(&hat_path).and_then(|b| read_hat(&b)) else { continue };
        if hat.anims.iter().any(|a| a.file.to_lowercase() == name) {
            let stem = hat_path.rsplit_once('.').map(|(s, _)| s).unwrap_or(&hat_path);
            let hsg = format!("{stem}.hsg");
            let hsg = paths.iter().find(|p| p.eq_ignore_ascii_case(&hsg)).map(|p| p.to_string()).unwrap_or(hsg);
            return Some((hat_path, hsg));
        }
    }
    None
}

// --------------------------------------------------------------------------------------------
//  Scène posée (copie de la lecture .hsg de ratatouille.rs, avec la pose des os)
// --------------------------------------------------------------------------------------------

type Mat = [[f32; 3]; 4];
const IDENTITY: Mat = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 0.0]];

fn quat_matrix(q: [f32; 4], t: [f32; 3]) -> Mat {
    let [x, y, z, w] = normalize(q);
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
        [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
        [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
        t,
    ]
}

fn mat_mul(a: &Mat, b: &Mat) -> Mat {
    let mut out = [[0.0; 3]; 4];
    for r in 0..4 {
        for c in 0..3 {
            out[r][c] = (0..3).map(|k| a[r][k] * b[k][c]).sum::<f32>() + if r == 3 { b[3][c] } else { 0.0 };
        }
    }
    out
}

/// Pose d'un os nommé : quaternion et translation (chacun facultatif : sinon ceux du `.hsg`).
type Pose<'p> = &'p dyn Fn(&str) -> (Option<[f32; 4]>, Option<[f32; 3]>);

struct Mesh {
    name: String,
    texture: String,
    alpha: u8,
    palette: String,
    scale: [i32; 3],
    center: [i32; 3],
    matrix: Mat,
    commands: std::ops::Range<usize>,
    bones: Vec<Mat>,
}

struct Reader<'a, 'p> {
    b: &'a [u8],
    meshes: Vec<Mesh>,
    depth: usize,
    bones: Vec<(String, Mat)>,
    pose: Pose<'p>,
}

impl Reader<'_, '_> {
    fn string(&self, o: &mut usize) -> Option<String> {
        let n = u16_at(self.b, *o)? as usize;
        let s = self.b.get(*o + 2..*o + 2 + n)?;
        *o += 2 + n;
        Some(String::from_utf8_lossy(s).trim_end_matches('\0').to_string())
    }

    fn file_ref(&self, o: &mut usize) -> Option<String> {
        let s = self.string(o)?;
        if !s.is_empty() {
            *o += 8;
        }
        Some(s)
    }

    fn mesh(&mut self, o: &mut usize, name: String, material: &(String, String, u8), matrix: &Mat, skinned: bool) -> Option<()> {
        let b = self.b;
        let v: Vec<i32> = (0..6).map(|i| i32_at(b, *o + i * 4)).collect::<Option<_>>()?;
        *o += 24;
        if b.get(*o..*o + 3)? != [0x0a, 0x04, 0x00] {
            return None;
        }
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
        self.meshes.push(Mesh {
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
            let count = u16_at(b, *o)?;
            *o += 2;
            let mut slots = Vec::new();
            for _ in 0..count {
                let bone = self.string(o)?;
                slots.push(self.bones.iter().find(|(n, _)| *n == bone).map(|(_, m)| *m).unwrap_or(IDENTITY));
            }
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

    fn node(&mut self, o: &mut usize, material: &(String, String, u8), matrix: &Mat) -> Option<()> {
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
            3 | 5 | 9 => {
                let name = self.string(o)?;
                match kind {
                    3 => self.mesh(o, name, &material, &matrix, false)?,
                    5 => {
                        *o += 24;
                        self.mesh(o, name, &material, &matrix, true)?
                    }
                    _ => {
                        let tex = self.file_ref(o)?;
                        let pal = self.file_ref(o)?;
                        *o += 2;
                        self.mesh(o, name, &(tex, pal, 31), &matrix, false)?
                    }
                }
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
                // Os : quaternion (4 x i32, 1.0 = 1 << 22) puis translation (3 x i32, 4.12), remplacés par la pose
                let q: Vec<f32> = (0..4).map(|i| i32_at(b, *o + i * 4).map(|v| v as f32 / 4194304.0)).collect::<Option<_>>()?;
                let t: Vec<f32> = (0..3).map(|i| i32_at(b, *o + 16 + i * 4).map(|v| v as f32 / 4096.0)).collect::<Option<_>>()?;
                let mut p = *o + 30;
                let name = self.string(&mut p)?;
                let (pq, pt) = (self.pose)(&name);
                let local = quat_matrix(pq.unwrap_or([q[0], q[1], q[2], q[3]]), pt.unwrap_or([t[0], t[1], t[2]]));
                matrix = mat_mul(&local, &matrix);
                *o += 28;
                self.bones.push((name, matrix));
            }
            8 => *o += 8,
            10 => {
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
            *o = b.len();
            self.depth -= 1;
            return Some(());
        }
        let _name = self.string(o)?;
        let children = u16_at(b, *o)?;
        *o += 2;
        for _ in 0..children {
            if *o >= b.len() {
                break;
            }
            self.node(o, &material, &matrix)?;
        }
        self.depth -= 1;
        Some(())
    }
}

fn meshes(file: &[u8], pose: Pose) -> Vec<Mesh> {
    let mut r = Reader { b: file, meshes: Vec::new(), depth: 0, bones: Vec::new(), pose };
    let mut o = 0;
    let _ = (|| {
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
        r.node(&mut o, &none, &IDENTITY)
    })();
    r.meshes
}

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

fn skinned_model(cmds: &[u8], mesh: &Mesh, texture: Option<Rgba>) -> Option<ModelOut> {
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

/// Le modèle d'une scène `.hsg` déjà décompressée, os posés par `pose` (voir `ratatouille::read_hsg`).
fn posed_model(file: &[u8], name: &str, texture_of: &mut dyn FnMut(&str, &str) -> Option<Rgba>, pose: Pose) -> Option<ModelOut> {
    let mut models = Vec::new();
    for mesh in meshes(file, pose) {
        let texture = if mesh.texture.is_empty() { None } else { texture_of(&mesh.texture, &mesh.palette) };
        let Some(cmds) = file.get(mesh.commands.clone()).and_then(keep_geometry) else { continue };
        let mut model = if !mesh.bones.is_empty() {
            let Some(model) = skinned_model(&cmds, &mesh, texture) else { continue };
            model
        } else {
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
            model
        };
        for mat in &mut model.materials {
            mat.texture_name = Some(mesh.texture.clone());
            mat.alpha = mesh.alpha as f32 / 31.0;
        }
        models.push(model);
    }
    nds_nitro::gx_mesh::merge(name, models)
}

/// Les modèles posés de chaque image d'une animation `.hsa` appliquée à la scène `.hsg` de l'acteur, avec la table
/// `.hat` (noms des os des pistes). `texture_of(tex, pal)` comme pour `ratatouille::read_hsg`.
pub fn hsa_models(hsa: &[u8], hat: &[u8], hsg: &[u8], hsg_name: &str, mut texture_of: impl FnMut(&str, &str) -> Option<Rgba>) -> Option<Vec<ModelOut>> {
    let anim = read_hsa(hsa)?;
    let table = read_hat(hat)?;
    let file = nds_nitro::ratatouille::unpack(hsg);
    let mut cache: Vec<(String, Option<Rgba>)> = Vec::new();
    let mut textures = |tex: &str, pal: &str| -> Option<Rgba> {
        if let Some((_, t)) = cache.iter().find(|(n, _)| n == tex) {
            return t.clone();
        }
        let t = texture_of(tex, pal);
        cache.push((tex.to_string(), t.clone()));
        t
    };
    // Os de la scène -> piste
    let tracks: Vec<(String, usize)> = anim.bones.iter().enumerate().filter_map(|(i, &b)| Some((table.bones.get(b as usize)?.clone(), i))).collect();
    let mut out = Vec::new();
    for f in 0..anim.frames.min(256) {
        let pose = |bone: &str| -> (Option<[f32; 4]>, Option<[f32; 3]>) {
            match tracks.iter().find(|(n, _)| n == bone) {
                Some(&(_, i)) => anim.sample(i, f as f32),
                None => (None, None),
            }
        };
        out.push(posed_model(&file, hsg_name, &mut textures, &pose)?);
    }
    Some(out)
}

/// Les images d'une animation `.hsa` : le modèle `.hsg` posé à chaque image, rendu par `model3d::render_thumbnail`
/// dans un cadre commun à toutes les images, axe z du jeu vers le haut, `FRAME_TICKS` (1/60 s) par image.
pub fn hsa_frames(hsa: &[u8], hat: &[u8], hsg: &[u8], hsg_name: &str, texture_of: impl FnMut(&str, &str) -> Option<Rgba>, size: u32) -> Option<Vec<(Rgba, u16)>> {
    let models = hsa_models(hsa, hat, hsg, hsg_name, texture_of)?;
    let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
    for m in &models {
        for i in 0..3 {
            min[i] = min[i].min(m.min[i]);
            max[i] = max[i].max(m.max[i]);
        }
    }
    if min[0] > max[0] {
        return None;
    }
    // Le jeu a l'axe z vers le haut, le rendu l'axe y : (x, y, z) -> (x, z, -y)
    let mut models = models;
    for m in &mut models {
        for part in &mut m.parts {
            for p in part.positions.iter_mut().chain(part.normals.iter_mut()) {
                *p = [p[0], p[2], -p[1]];
            }
        }
    }
    (min, max) = ([min[0], min[2], -max[1]], [max[0], max[2], -min[1]]);
    Some(models.iter().map(|m| (nds_nitro::model3d::render_thumbnail(m, None, min, max, size), FRAME_TICKS)).collect())
}
