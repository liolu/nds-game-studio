//! Ratatouille : animations à os `.hsa` et leurs tables `.hat`.
//!
//! Un acteur (dossier `actor_types/<acteur>/` ou `cooking/models/`) a une scène `<nom>.hsg`, une table `<nom>.hat`
//! (même dossier, même nom) et des animations `.hsa` listées par la table. La table donne aussi les noms des os :
//! une piste d'animation vise un os par son numéro dans cette liste, l'os est le nœud de type 4 de même nom dans
//! la scène. Une clé remplace la rotation et la translation locales de l'os (celles écrites dans le `.hsg`).
//!
//! Ce fichier ne dépend que de l'API publique de `nds_nitro` ; la scène posée est lue par
//! `nds_nitro::ratatouille::read_hsg_posed`.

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
    /// Nombre d'enregistrements de 6 octets : déplacement de l'acteur d'une image à la suivante.
    pub events: usize,
    /// Déplacement de l'acteur (racine) entre chaque image et la suivante, 3 x i16 en 4.12 (ici 1.0 = 4096, axe y
    /// du jeu, négatif = vers l'avant) : -141 par image pour `remy_walk_2leg`, -261 pour
    /// `remy_run_4leg`, des poussées pour `remy_knockback` ; à 0 pour les animations sur place. La scène posée reste
    /// sur place (comme la caméra du jeu qui suit l'acteur) ; voir [`Hsa::root_offset`].
    pub motion: Vec<[f32; 3]>,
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

/// Déplacement de la racine : 3 x i16 en 4.12 (pas en 1/512 comme les translations : en 1/512 Remy ferait
/// 9 fois sa longueur par pas de marche, en 4.12 une longueur de corps par cycle de 20 images).
fn motion3(b: &[u8], o: usize) -> Option<[f32; 3]> {
    Some([i16_at(b, o)? as f32 / 4096.0, i16_at(b, o + 2)? as f32 / 4096.0, i16_at(b, o + 4)? as f32 / 4096.0])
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
        motion: Vec::new(),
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
        hsa.motion = (0..hsa.events).map(|i| motion3(b, o + 4 + i * 6)).collect::<Option<_>>()?;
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
        let (at, c) = list(&mut o, 6)?;
        hsa.events = c;
        hsa.motion = (0..c).map(|i| motion3(b, at + i * 6)).collect::<Option<_>>()?;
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

    /// Déplacement total de l'acteur depuis l'image 0 jusqu'à l'image `frame` (somme des déplacements par image,
    /// 1.0 = 4096) : à ajouter à la racine pour voir l'acteur avancer.
    pub fn root_offset(&self, frame: usize) -> [f32; 3] {
        let mut t = [0.0f32; 3];
        for m in self.motion.iter().take(frame) {
            for i in 0..3 {
                t[i] += m[i];
            }
        }
        t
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
    if h.motion.iter().any(|m| m.iter().any(|&v| v != 0.0)) {
        let total = h.root_offset(h.motion.len());
        out.push(format!(
            "Déplacement de l'acteur : {:.3} x {:.3} x {:.3} sur l'animation (1.0 = 4096, y = avant), {} pas",
            total[0], total[1], total[2], h.motion.len()
        ));
    } else if h.events > 0 {
        out.push(format!("Sur place ({} pas de déplacement à 0)", h.events));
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
        out.push(nds_nitro::ratatouille::read_hsg_posed(&file, hsg_name, &mut textures, Some(&pose))?);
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
