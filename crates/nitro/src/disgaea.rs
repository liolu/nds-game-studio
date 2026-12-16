//! Formats maison de Disgaea DS (Nippon Ichi) : archives `DSARC`, images `IMY`, décors `MAP` (.mpb), personnages
//! `.amd` + `.amt` (images prises dans `sprts.bin`), tables `.tbl`, tables de jeu (`table.dat`) et textes.

use nds_nitro::Rgba;

fn u16_at(b: &[u8], off: usize) -> Option<u16> {
    b.get(off..off + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn u32_at(b: &[u8], off: usize) -> Option<u32> {
    b.get(off..off + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn sext(v: u32, bits: u32) -> i32 {
    let v = v & ((1 << bits) - 1);
    if v & (1 << (bits - 1)) != 0 {
        v as i32 - (1 << bits)
    } else {
        v as i32
    }
}

fn bgr555(c: u16, alpha: u8) -> [u8; 4] {
    let f = |v: u16| ((v & 31) * 255 / 31) as u8;
    [f(c), f(c >> 5), f(c >> 10), alpha]
}

// ---------------------------------------------------------------------------------------------------------------
// Archives DSARC
// ---------------------------------------------------------------------------------------------------------------

/// Un fichier rangé dans une archive DSARC : son nom et sa place (début, fin) dans l'archive.
#[derive(Clone, Debug)]
pub struct DsarcEntry {
    pub name: String,
    pub start: usize,
    pub end: usize,
}

/// Archive DSARC (`bg.dat`, `maptex.dat`, `se.dat`...). Deux sortes :
/// - `DSARC FL` : nombre (u32), u32 inutile, puis les entrées ;
/// - `DSARCIDX` : nombre (u32), u32 inutile, puis un n° (u16) par fichier (le n° que le jeu demande), complété à 4 octets,
///   puis les entrées.
///
/// Une entrée fait 48 octets : nom (40 octets, fini par 0), taille (u32), position dans l'archive (u32).
/// Les fichiers ne sont pas compressés dans l'archive (certains le sont eux-mêmes en LZ77 : `.dsm`, `.mpds`).
pub fn dsarc_entries(file: &[u8]) -> Option<Vec<DsarcEntry>> {
    let magic = file.get(..8)?;
    let count = u32_at(file, 8)? as usize;
    if count == 0 || count > 100_000 {
        return None;
    }
    let mut at = match magic {
        b"DSARC FL" => 0x10,
        b"DSARCIDX" => (0x10 + 2 * count + 3) & !3,
        _ => return None,
    };
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let rec = file.get(at..at + 48)?;
        let name_len = rec[..40].iter().position(|&c| c == 0).unwrap_or(40);
        let name: String = rec[..name_len].iter().map(|&c| c as char).collect();
        let size = u32_at(rec, 40)? as usize;
        let start = u32_at(rec, 44)? as usize;
        let end = start.checked_add(size)?;
        if end > file.len() {
            return None;
        }
        out.push(DsarcEntry { name, start, end });
        at += 48;
    }
    Some(out)
}

/// Les n° (u16) d'une archive `DSARCIDX`, dans l'ordre des entrées (vide pour `DSARC FL`).
pub fn dsarc_ids(file: &[u8]) -> Vec<u16> {
    if file.get(..8) != Some(b"DSARCIDX") {
        return Vec::new();
    }
    let count = u32_at(file, 8).unwrap_or(0) as usize;
    (0..count.min(100_000)).map_while(|i| u16_at(file, 0x10 + 2 * i)).collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Images IMY
// ---------------------------------------------------------------------------------------------------------------

/// Ce que dit l'en-tête d'une image IMY.
#[derive(Clone, Copy, Debug)]
pub struct ImyInfo {
    pub width: u32,
    pub height: u32,
    /// Octets par ligne.
    pub stride: usize,
    pub bpp: u8,
    pub flags: u8,
    pub colors: usize,
}

/// En-tête IMY (0x20 octets) : `IMY\0`, taille une fois décompressée (u32, en-tête compris), octets par ligne (u16),
/// drapeaux (u8), bits par point (u8 : 4 ou 8), hauteur (u16), nombre de couleurs (u16), puis des zéros.
pub fn imy_info(file: &[u8]) -> Option<ImyInfo> {
    if file.get(..4)? != b"IMY\0" {
        return None;
    }
    let stride = u16_at(file, 8)? as usize;
    let flags = *file.get(10)?;
    let bpp = *file.get(11)?;
    let height = u16_at(file, 12)? as u32;
    let colors = u16_at(file, 14)? as usize;
    if !(bpp == 4 || bpp == 8) || stride == 0 || height == 0 || colors > 256 {
        return None;
    }
    let width = (stride * 8 / bpp as usize) as u32;
    Some(ImyInfo { width, height, stride, bpp, flags, colors })
}

/// Décompression des points d'une IMY (fonction du jeu en 0x0203d8d8), par mots de 16 bits :
/// longueur L des ordres (u16, ou u32 qui suit si 0) ; les ordres (octets) puis, à L octets plus loin, les mots bruts.
/// - ordre < 0x10 : copier ordre+1 mots bruts (le pointeur des mots bruts avance) ;
/// - 0x10 à 0xbf : redonner le mot brut déjà lu (ordre - 0x10 + 1) mots en arrière ;
/// - 0xc0 à 0xff : copier (ordre & 15) + 1 mots déjà écrits, pris 1 mot avant, une ligne au-dessus, une ligne au-dessus
///   un mot à gauche, ou une ligne au-dessus un mot à droite (selon (ordre - 0xc0) >> 4).
fn imy_unpack(src: &[u8], stride: usize, height: usize) -> Option<Vec<u8>> {
    let total = stride * height / 2;
    let row = (stride / 2) as isize;
    let mut out: Vec<u16> = Vec::with_capacity(total);
    let mut p = 0usize;
    let mut n = u16_at(src, p)? as usize;
    p += 2;
    if n == 0 {
        n = u32_at(src, p)? as usize;
        p += 4;
    }
    let mut lit = p.checked_add(n)?;
    while out.len() < total {
        let b = *src.get(p)? as usize;
        p += 1;
        if b < 0x10 {
            for _ in 0..=b {
                out.push(u16_at(src, lit)?);
                lit += 2;
            }
        } else if b < 0xc0 {
            let back = 2 * (b - 0x10 + 1);
            out.push(u16_at(src, lit.checked_sub(back)?)?);
        } else {
            let r = b - 0xc0;
            let off: isize = [-1, -row, -row - 1, -row + 1][r >> 4];
            for _ in 0..(r & 15) + 1 {
                let at = out.len() as isize + off;
                if at < 0 {
                    return None;
                }
                out.push(*out.get(at as usize)?);
            }
        }
    }
    out.truncate(total);
    Some(out.iter().flat_map(|w| w.to_le_bytes()).collect())
}

/// Couleurs et points (bruts : 4 ou 8 bits par point, lignes de haut en bas) d'une IMY.
/// Après l'en-tête : la palette, en u16 BGR555 si (drapeaux >> 2) & 3 == 3, sinon en u32 (0xA_RRGGBB, alpha en bit 31) ;
/// puis les points, bruts si le bit 0 des drapeaux est mis, sinon compressés (voir `imy_unpack`).
pub fn imy_pixels(file: &[u8]) -> Option<(ImyInfo, Vec<u16>, Vec<u8>)> {
    let info = imy_info(file)?;
    let mut colors = Vec::with_capacity(info.colors);
    let mut p = 0x20;
    if (info.flags >> 2) & 3 == 3 {
        for i in 0..info.colors {
            colors.push(u16_at(file, p + 2 * i)?);
        }
        p += 2 * info.colors;
    } else {
        for i in 0..info.colors {
            let v = u32_at(file, p + 4 * i)?;
            let c = ((v >> 19) & 0x1f) | ((v >> 6) & 0x3e0) | ((v & 0xf8) << 7) | ((v >> 16) & 0x8000);
            colors.push(c as u16);
        }
        p += 4 * info.colors;
    }
    let size = info.stride * info.height as usize;
    let data = if info.flags & 1 != 0 {
        file.get(p..p + size)?.to_vec()
    } else {
        imy_unpack(file.get(p..)?, info.stride, info.height as usize)?
    };
    Some((info, colors, data))
}

/// Image IMY (fichiers `.imy` seuls ou dans les DSARC `ThumbBg.dat`, `maptex.dat`, `objtex.dat`, `efcttex.dat`,
/// `dspack.dat`). 4 bits : couleur 0 transparente. 8 bits : selon (drapeaux >> 5) & 3, 0 = 256 couleurs (0 transparente),
/// 1 = A3I5 (5 bits de couleur, 3 d'opacité), 2 = A5I3 (3 bits de couleur, 5 d'opacité), comme les textures DS.
pub fn read_imy(file: &[u8]) -> Option<Rgba> {
    let (info, colors, data) = imy_pixels(file)?;
    let (w, h) = (info.width as usize, info.height as usize);
    let alpha_mode = (info.flags >> 5) & 3;
    let color = |i: usize| colors.get(i).copied().unwrap_or(0);
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let px = match info.bpp {
                4 => {
                    let v = (data[y * info.stride + x / 2] >> (4 * (x & 1))) as usize & 15;
                    if v == 0 { [0; 4] } else { bgr555(color(v), 255) }
                }
                _ => {
                    let v = data[y * info.stride + x] as usize;
                    match alpha_mode {
                        1 => bgr555(color(v & 31), ((v >> 5) * 255 / 7) as u8),
                        2 => bgr555(color(v & 7), ((v >> 3) * 255 / 31) as u8),
                        _ => {
                            if v == 0 { [0; 4] } else { bgr555(color(v), 255) }
                        }
                    }
                }
            };
            out[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&px);
        }
    }
    Some(Rgba { width: w as u32, height: h as u32, data: out })
}

// ---------------------------------------------------------------------------------------------------------------
// Décors MAP (.mpb)
// ---------------------------------------------------------------------------------------------------------------

/// Décor MAP (`.mpb` seuls, et dans `bg.dat`, `bu.dat`, `dspack.dat`) : en-tête de 0x20 octets puis la carte, puis une
/// image IMY qui contient les cases les unes sous les autres (largeur de l'IMY = largeur d'une case).
/// En-tête : `MAP\0` (`MAP\1` : chaque case a un bord de 1 point tout autour), position de l'IMY (u32), 0 (u32),
/// 1 (u8), bits par point (u8), nombre de cases + 1 (u16), largeur et hauteur de la carte en cases (u16, u16),
/// largeur et hauteur d'une case en points (u16, u16), taille de l'écran (u16, u16), deux u16.
/// La carte : un u16 par case, 0x8000 | n° (n° 1 = première case de l'IMY), 0 = vide.
pub fn read_mpb(file: &[u8]) -> Option<Rgba> {
    if file.get(..3)? != b"MAP" {
        return None;
    }
    let border = if file[3] == 1 { 2 } else { 0 };
    let imy_at = u32_at(file, 4)? as usize;
    let (mw, mh) = (u16_at(file, 0x10)? as usize, u16_at(file, 0x12)? as usize);
    let (cw, ch) = (u16_at(file, 0x14)? as usize, u16_at(file, 0x16)? as usize);
    if mw == 0 || mh == 0 || cw == 0 || ch == 0 || mw * cw > 4096 || mh * ch > 4096 {
        return None;
    }
    let cells = read_imy(file.get(imy_at..)?)?;
    let (iw, ih) = (cells.width as usize, cells.height as usize);
    let (w, h) = (mw * cw, mh * ch);
    let mut out = vec![0u8; w * h * 4];
    for my in 0..mh {
        for mx in 0..mw {
            let e = u16_at(file, 0x20 + 2 * (my * mw + mx))? as usize;
            let n = e & 0x3fff;
            if n == 0 {
                continue;
            }
            let (sx, sy) = (border / 2, (n - 1) * (ch + border) + border / 2);
            for y in 0..ch {
                for x in 0..cw {
                    if sx + x >= iw || sy + y >= ih {
                        continue;
                    }
                    let s = ((sy + y) * iw + sx + x) * 4;
                    let d = ((my * ch + y) * w + mx * cw + x) * 4;
                    out[d..d + 4].copy_from_slice(&cells.data[s..s + 4]);
                }
            }
        }
    }
    Some(Rgba { width: w as u32, height: h as u32, data: out })
}

// ---------------------------------------------------------------------------------------------------------------
// Personnages .amd / .amt / sprts.bin
// ---------------------------------------------------------------------------------------------------------------

/// Une animation du `.amt` : son n° (celui que le jeu demande), sa place et sa taille dans le `.amd`.
#[derive(Clone, Copy, Debug)]
pub struct AmtEntry {
    pub id: u16,
    pub offset: usize,
    pub size: usize,
}

/// Index `.amt` d'un personnage (`ch_NNNN.amt`, même nom que le `.amd`) : `FA CE`, u8, nombre d'animations (u8),
/// nombre de palettes (u8), u8, plus grande taille (u16) ; puis par animation 8 octets : position dans le `.amd` (u32,
/// multiple de 0x200), n° (u16), taille (u16) ; puis 16 octets (le 1er = nombre de palettes) ; puis les palettes de
/// 16 couleurs BGR555.
pub fn amt_entries(amt: &[u8]) -> Option<Vec<AmtEntry>> {
    if amt.get(..2)? != [0xfa, 0xce] {
        return None;
    }
    let n = *amt.get(3)? as usize;
    (0..n)
        .map(|i| {
            let at = 8 + 8 * i;
            Some(AmtEntry { offset: u32_at(amt, at)? as usize, id: u16_at(amt, at + 4)?, size: u16_at(amt, at + 6)? as usize })
        })
        .collect()
}

/// Les couleurs (BGR555) des palettes d'un `.amt`, à la suite (16 par palette).
/// Les palettes commencent au premier multiple de 32 après la fin des entrées + octet 5 de l'en-tête ; leur nombre est
/// l'octet qui suit les entrées (& 0x7f).
pub fn amt_colors(amt: &[u8]) -> Vec<u16> {
    let n = amt.get(3).copied().unwrap_or(0) as usize;
    let gap = amt.get(5).copied().unwrap_or(0) as usize & 0x1f;
    let start = (8 + 8 * n + gap + 0x1f) & !0x1f;
    let count = amt.get(8 + 8 * n).copied().unwrap_or(0) as usize & 0x7f;
    (0..count * 16).map_while(|i| u16_at(amt, start + 2 * i)).collect()
}

/// Une étape d'animation : premier morceau (n° à partir de 1 dans l'animation), sorte (1 = début de boucle,
/// 2 = fin, 0x0f = repère), durée en 1/60 s, nombre de morceaux, décalage x (i8) et y (i16).
#[derive(Clone, Copy, Debug)]
pub struct AmdFrame {
    pub first: usize,
    pub kind: u8,
    pub duration: u8,
    pub count: usize,
    pub dx: i32,
    pub dy: i32,
}

/// Un morceau d'image (20 octets, lus par la fonction du jeu en 0x0207078c) :
/// - octets 0, 1 : u, v (coin dans la texture), 2 : opacité (0x80 = pleine), 3 : source de la palette (4 bits bas,
///   0 = palettes du `.amt`, 1 à 7 = armes de `chtex.bin`, autres = palette commune) et n° de palette (4 bits hauts) ;
/// - u32 suivant : n° de texture (20 bits, position dans `sprts.bin` en blocs de 32 octets), largeur 8 << (3 bits),
///   angle en degrés (9 bits hauts) ;
/// - u32 : bit 0 (répétition miroir), largeur affichée (10 bits), hauteur affichée (10 bits), x du bord gauche (11 bits signés) ;
/// - u32 : format (2 bits : 0 = 4 bits, 1 = 8 bits, 2 = A3I5, 3 = A5I3), échelle x en % (9 bits), échelle y en %
///   (9 bits), y du bord haut (12 bits signés) ;
/// - u32 : hauteur de texture 8 << (3 bits), 3 bits, retournements (bit 6 horizontal, bit 7 vertical),
///   décalage x (11 bits signés), décalage y (11 bits signés).
#[derive(Clone, Copy, Debug)]
pub struct AmdPart {
    pub u: i32,
    pub v: i32,
    pub alpha: u8,
    pub palette_source: u8,
    pub palette: usize,
    pub texture: usize,
    pub tex_width: usize,
    pub tex_height: usize,
    pub angle: i32,
    pub width: i32,
    pub height: i32,
    pub x: i32,
    pub y: i32,
    pub format: u8,
    pub scale_x: i32,
    pub scale_y: i32,
    pub flip_x: bool,
    pub flip_y: bool,
    pub dx: i32,
    pub dy: i32,
}

/// Une animation d'un `.amd` : `FA CE 5F 41`, nombre d'étapes (u16), nombre de morceaux (u16), les étapes
/// (8 octets, voir `AmdFrame`), puis les morceaux (20 octets, voir `AmdPart`).
pub fn amd_animation(chunk: &[u8]) -> Option<(Vec<AmdFrame>, Vec<AmdPart>)> {
    if chunk.get(..2)? != [0xfa, 0xce] {
        return None;
    }
    let nf = u16_at(chunk, 4)? as usize;
    let np = u16_at(chunk, 6)? as usize;
    let mut frames = Vec::with_capacity(nf);
    for i in 0..nf {
        let f = chunk.get(8 + 8 * i..16 + 8 * i)?;
        frames.push(AmdFrame {
            first: u16::from_le_bytes([f[0], f[1]]) as usize,
            kind: f[2],
            duration: f[3],
            count: f[4] as usize,
            dx: f[5] as i8 as i32,
            dy: i16::from_le_bytes([f[6], f[7]]) as i32,
        });
    }
    let base = 8 + 8 * nf;
    let mut parts = Vec::with_capacity(np);
    for i in 0..np {
        let at = base + 20 * i;
        let p = chunk.get(at..at + 20)?;
        let w1 = u32_at(p, 4)?;
        let w2 = u32_at(p, 8)?;
        let w3 = u32_at(p, 12)?;
        let w4 = u32_at(p, 16)?;
        parts.push(AmdPart {
            u: p[0] as i32,
            v: p[1] as i32,
            alpha: p[2],
            palette_source: p[3] & 15,
            palette: (p[3] >> 4) as usize,
            texture: (w1 & 0xfffff) as usize,
            tex_width: 8 << ((w1 >> 20) & 7),
            tex_height: 8 << (w4 & 7),
            angle: (w1 >> 23) as i32,
            width: ((w2 >> 1) & 0x3ff) as i32,
            height: ((w2 >> 11) & 0x3ff) as i32,
            x: sext(w2 >> 21, 11),
            y: sext(w3 >> 20, 12),
            format: (w3 & 3) as u8,
            scale_x: ((w3 >> 2) & 0x1ff) as i32,
            scale_y: ((w3 >> 11) & 0x1ff) as i32,
            flip_x: w4 & 0x40 != 0,
            flip_y: w4 & 0x80 != 0,
            dx: sext(w4 >> 8, 11),
            dy: sext(w4 >> 19, 11),
        });
    }
    Some((frames, parts))
}

/// Les points d'une texture DS linéaire (pas de tuiles) de `w` x `h`, prise dans `sprts.bin` au bloc `block`
/// (32 octets), couleurs `colors[base..]`. Couleur 0 transparente.
fn texels(sprts: &[u8], block: usize, w: usize, h: usize, format: u8, colors: &[u16], base: usize) -> Option<Vec<[u8; 4]>> {
    let bpp = [4, 8, 8, 8][format as usize & 3];
    let start = block.checked_mul(32)?;
    let data = sprts.get(start..start.checked_add(w * h * bpp / 8)?)?;
    let color = |i: usize, a: u8| bgr555(colors.get(base + i).copied().unwrap_or(0), a);
    let mut out = Vec::with_capacity(w * h);
    for i in 0..w * h {
        let px = match format & 3 {
            0 => {
                let v = (data[i / 2] >> (4 * (i & 1))) as usize & 15;
                if v == 0 { [0; 4] } else { color(v, 255) }
            }
            1 => {
                let v = data[i] as usize;
                if v == 0 { [0; 4] } else { color(v, 255) }
            }
            2 => {
                let v = data[i] as usize;
                color(v & 31, ((v >> 5) * 255 / 7) as u8)
            }
            _ => {
                let v = data[i] as usize;
                color(v & 7, ((v >> 3) * 255 / 31) as u8)
            }
        };
        out.push(px);
    }
    Some(out)
}

// ---------------------------------------------------------------------------------------------------------------
// Armes : chtex.bin + chclut.bin
// ---------------------------------------------------------------------------------------------------------------

/// Une fiche de `chtex.bin` (12 octets) : bloc de la texture dans `sprts.bin` (u32, blocs de 32 octets), taille utile
/// (u16, u16 & 0x7fff), puis un u32 : n° de la 1re palette dans `chclut.bin` (14 bits), format (2 bits),
/// nombre de palettes (6 bits), 4 bits, largeur de texture 8 << (3 bits), hauteur 8 << (3 bits).
#[derive(Clone, Copy, Debug)]
pub struct ChtexRecord {
    pub texture: usize,
    pub width: u16,
    pub height: u16,
    pub clut: usize,
    pub format: u8,
    pub palettes: usize,
    pub tex_width: usize,
    pub tex_height: usize,
}

/// Fiche n° `index` de `chtex.bin` (racine de la ROM). Le fichier est une suite de fiches de 12 octets ; la fiche 0 est
/// la signature `12BYTES-ARMS`, les fiches 1 à 320 sont les armes (voir `weapon_record_index`), la 321 donne la
/// palette commune des personnages (32 palettes), les suivantes servent ailleurs (icônes, effets).
pub fn chtex_record(chtex: &[u8], index: usize) -> Option<ChtexRecord> {
    let at = index.checked_mul(12)?;
    let f = u32_at(chtex, at + 8)?;
    Some(ChtexRecord {
        texture: u32_at(chtex, at)? as usize,
        width: u16_at(chtex, at + 4)?,
        height: u16_at(chtex, at + 6)? & 0x7fff,
        clut: (f & 0x3fff) as usize,
        format: ((f >> 14) & 3) as u8,
        palettes: ((f >> 16) & 63) as usize,
        tex_width: 8 << ((f >> 26) & 7),
        tex_height: 8 << (f >> 29),
    })
}

/// Sortes d'armes (source de palette 1 à 7 des morceaux) : 1 poing, 2 épée, 3 lance, 4 arc, 5 fusil, 6 hache, 7 bâton.
pub const WEAPON_KINDS: [&str; 8] = ["", "fist", "sword", "spear", "bow", "gun", "axe", "staff"];

/// N° de la fiche de `chtex.bin` d'une arme (fonction du jeu en 0x02071ea4) : `kind` = sorte (1 à 7, voir
/// `WEAPON_KINDS`), `id` = n° d'image de l'arme (forme = id % 20, les id 60 et plus prennent la 2e fiche de la forme),
/// `key` = 0 ou 1 (n° de texture du morceau, seulement pour l'arc : corde tendue ou non).
/// Fiche = 1 + 2 × (20 × rang + forme) + (id < 60), rang 0, 1, 2 pour les sortes 1 à 3, 5 à 7 pour 5 à 7 ;
/// l'arc a 4 fiches par forme à partir de 121.
pub fn weapon_record_index(kind: u8, id: u16, key: usize) -> Option<usize> {
    let kind = if kind == 0x10 { 8 } else { kind } as usize;
    let (tier, shape) = ((id / 20) as usize, (id % 20) as usize);
    let low = (tier < 3) as usize;
    match kind {
        0 => None,
        1..=3 | 5..=7 => {
            let slot = if kind < 4 { kind - 1 } else { kind };
            Some(1 + 2 * (20 * slot + shape) + low)
        }
        4 => Some(key + 1 + 2 * (60 + 2 * shape + low)),
        _ => Some(0x141),
    }
}

/// L'arme tenue pour dessiner un personnage : sorte (1 à 7, voir `WEAPON_KINDS`) et n° d'image (`id`) : forme =
/// id % 20, couleur = min(id / 20, 5) (6 palettes par arme dans `chclut.bin`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weapon {
    pub kind: u8,
    pub id: u16,
}

/// Image d'une arme seule (fiche `chtex.bin`, palette `chclut.bin`), pour la voir : toute la texture.
pub fn weapon_image(chtex: &[u8], chclut: &[u8], sprts: &[u8], weapon: Weapon, key: usize) -> Option<Rgba> {
    let rec = chtex_record(chtex, weapon_record_index(weapon.kind, weapon.id, key)?)?;
    let colors = clut_colors(chclut);
    let tier = (weapon.id as usize / 20).min(5);
    let tex = texels(sprts, rec.texture, rec.tex_width, rec.tex_height, rec.format, &colors, (rec.clut + tier) * 16)?;
    Some(Rgba { width: rec.tex_width as u32, height: rec.tex_height as u32, data: tex.concat() })
}

fn clut_colors(chclut: &[u8]) -> Vec<u16> {
    chclut.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
}

/// Un morceau prêt à dessiner : ses points et sa place.
struct Placed {
    tex: Vec<[u8; 4]>,
    part: AmdPart,
    alpha: f32,
}

impl Placed {
    /// Coins du morceau à l'écran (y vers le bas), après échelle, rotation et décalage.
    fn corners(&self, fdx: i32, fdy: i32) -> [(f32, f32); 4] {
        let p = &self.part;
        let (x0, x1) = (p.x as f32 * p.scale_x as f32 / 100.0, (p.x + p.width) as f32 * p.scale_x as f32 / 100.0);
        let (y0, y1) = (p.y as f32 * p.scale_y as f32 / 100.0, (p.y + p.height) as f32 * p.scale_y as f32 / 100.0);
        let (x0, x1) = if p.flip_x { (-x1, -x0) } else { (x0, x1) };
        let (y0, y1) = if p.flip_y { (-y1, -y0) } else { (y0, y1) };
        let (s, c) = (p.angle as f32).to_radians().sin_cos();
        let t = |x: f32, y: f32| (x * c - y * s + (p.dx + fdx) as f32, x * s + y * c + (p.dy + fdy) as f32);
        [t(x0, y0), t(x1, y0), t(x1, y1), t(x0, y1)]
    }

    /// Point du morceau vu au point (px, py) de l'écran, s'il y en a un.
    fn sample(&self, px: f32, py: f32, fdx: i32, fdy: i32) -> Option<[u8; 4]> {
        let p = &self.part;
        let (qx, qy) = (px - (p.dx + fdx) as f32, py - (p.dy + fdy) as f32);
        let (s, c) = (p.angle as f32).to_radians().sin_cos();
        let (mut lx, mut ly) = (qx * c + qy * s, -qx * s + qy * c);
        if p.scale_x == 0 || p.scale_y == 0 {
            return None;
        }
        lx = lx * 100.0 / p.scale_x as f32;
        ly = ly * 100.0 / p.scale_y as f32;
        // Retourné : le quadrilatère et la texture sont pris en miroir autour de l'origine du morceau.
        if p.flip_x {
            lx = -lx;
        }
        if p.flip_y {
            ly = -ly;
        }
        let (fx, fy) = (lx - p.x as f32, ly - p.y as f32);
        if fx < 0.0 || fy < 0.0 || fx >= p.width as f32 || fy >= p.height as f32 {
            return None;
        }
        let tx = (p.u + fx as i32).rem_euclid(p.tex_width as i32) as usize;
        let ty = (p.v + fy as i32).rem_euclid(p.tex_height as i32) as usize;
        let px = *self.tex.get(ty * p.tex_width + tx)?;
        (px[3] != 0).then(|| [px[0], px[1], px[2], (px[3] as f32 * self.alpha) as u8])
    }
}

/// Compte des morceaux de la dernière animation lue (une fois par image) : dessinés, laissés de côté faute de
/// données (`skipped` : armes et palette commune quand `chtex.bin`/`chclut.bin` ne sont pas donnés), et cachés
/// comme le fait le jeu (`hidden` : armes d'une autre sorte que celle tenue, morceaux sans texture).
#[derive(Clone, Copy, Debug, Default)]
pub struct CharaStats {
    pub drawn: usize,
    pub skipped: usize,
    pub hidden: usize,
}

/// Une animation de personnage en images : `amd` = le `.amd`, `amt` = le `.amt` de même nom, `sprts` = `sprts.bin`
/// (racine de la ROM, toutes les textures des personnages), `index` = rang dans le `.amt`.
/// Les morceaux sont dessinés du dernier au premier (le premier est devant). Toutes les images ont la même taille
/// (cadre commun à l'animation), le pied du personnage vers le bas du cadre. Sans `chtex.bin`/`chclut.bin`, les
/// armes (source de palette 1 à 7) et les morceaux sur la palette commune ne sont pas dessinés (comptés dans
/// `skipped`) : voir `chara_animation_full`.
pub fn chara_animation(amd: &[u8], amt: &[u8], sprts: &[u8], index: usize) -> Option<(u16, Vec<(Rgba, u16)>, CharaStats)> {
    chara_render(amd, amt, sprts, None, None, index)
}

/// Comme `chara_animation`, avec les armes et la palette commune : `chtex` = `chtex.bin`, `chclut` = `chclut.bin`
/// (racine de la ROM). Chaque animation porte les morceaux d'arme des 7 sortes au même endroit ; le jeu ne dessine
/// que ceux de la sorte tenue (source de palette du morceau = sorte), avec la texture de la fiche `chtex.bin` de l'arme
/// (voir `weapon_record_index`) et ses palettes dans `chclut.bin` (fiche : 1re palette + couleur + n° du morceau).
/// `weapon` = l'arme tenue ; `None` = la sorte la plus présente dans l'animation, forme 0, couleur 0.
/// Les morceaux de source 8 à 15 prennent la palette commune (fiche 321 de `chtex.bin`) + n° de palette du morceau.
pub fn chara_animation_full(
    amd: &[u8],
    amt: &[u8],
    sprts: &[u8],
    chtex: &[u8],
    chclut: &[u8],
    index: usize,
    weapon: Option<Weapon>,
) -> Option<(u16, Vec<(Rgba, u16)>, CharaStats)> {
    chara_render(amd, amt, sprts, Some((chtex, chclut)), weapon, index)
}

/// Les sortes d'armes (1 à 7) qui ont des morceaux dans l'animation n° `index`, de la plus présente à la moins présente.
pub fn chara_weapon_kinds(amd: &[u8], amt: &[u8], index: usize) -> Vec<u8> {
    let Some((_, parts)) = amt_entries(amt)
        .and_then(|e| e.get(index).copied())
        .and_then(|e| amd.get(e.offset..e.offset.checked_add(e.size)?))
        .and_then(amd_animation)
    else {
        return Vec::new();
    };
    let mut n = [0usize; 8];
    for p in &parts {
        if (1..=7).contains(&p.palette_source) && p.texture <= 1 {
            n[p.palette_source as usize] += 1;
        }
    }
    let mut kinds: Vec<u8> = (1..8u8).filter(|&k| n[k as usize] > 0).collect();
    kinds.sort_by_key(|&k| std::cmp::Reverse(n[k as usize]));
    kinds
}

/// Rang dans le `.amt` de la première animation qui montre vraiment le personnage. L'animation n° 0 (et d'autres
/// d'un seul morceau qui reprennent sa texture) est l'image « NO DATA » du jeu : on la saute. Rend 0 s'il n'y a
/// rien d'autre.
pub fn chara_first_animation(amd: &[u8], amt: &[u8]) -> usize {
    let Some(entries) = amt_entries(amt) else { return 0 };
    let anim = |e: &AmtEntry| amd.get(e.offset..e.offset.checked_add(e.size)?).and_then(amd_animation);
    // Textures de l'image « NO DATA » : celles de l'animation n° 0 quand elle n'a qu'un morceau.
    let mut placeholder: Vec<usize> = Vec::new();
    if let Some((_, parts)) = entries.iter().find(|e| e.id == 0).and_then(anim) {
        if parts.len() <= 1 {
            placeholder.extend(parts.iter().map(|p| p.texture));
        }
    }
    for (i, e) in entries.iter().enumerate() {
        if e.id == 0 {
            continue;
        }
        let Some((frames, parts)) = anim(e) else { continue };
        let visible = parts.iter().any(|p| p.texture > 1 && p.width > 0 && p.height > 0 && p.alpha != 0);
        let only_placeholder = parts.len() == 1 && placeholder.contains(&parts[0].texture);
        if visible && !only_placeholder && frames.iter().any(|f| f.count > 0) {
            return i;
        }
    }
    0
}

fn chara_render(
    amd: &[u8],
    amt: &[u8],
    sprts: &[u8],
    arms: Option<(&[u8], &[u8])>,
    weapon: Option<Weapon>,
    index: usize,
) -> Option<(u16, Vec<(Rgba, u16)>, CharaStats)> {
    let entry = *amt_entries(amt)?.get(index)?;
    let chunk = amd.get(entry.offset..entry.offset.checked_add(entry.size)?)?;
    let (frames, parts) = amd_animation(chunk)?;
    let colors = amt_colors(amt);
    let clut = arms.map(|(_, c)| clut_colors(c)).unwrap_or_default();
    // Palette commune : fiche 0x141 de chtex.bin.
    let common = arms.and_then(|(t, _)| chtex_record(t, 0x141)).map(|r| r.clut * 16);
    let weapon = weapon.or_else(|| chara_weapon_kinds(amd, amt, index).first().map(|&kind| Weapon { kind, id: 0 }));
    let mut stats = CharaStats::default();
    // Ce qu'il advient de chaque morceau : dessiné, caché comme dans le jeu, ou laissé de côté.
    enum Fate {
        Draw(Placed),
        Hidden,
        Skipped,
    }
    let mut placed: Vec<Fate> = Vec::with_capacity(parts.len());
    for p in &parts {
        let alpha = (p.alpha as f32 / 128.0).min(1.0);
        let fate = if p.alpha == 0 || p.width == 0 || p.height == 0 {
            Fate::Hidden
        } else if p.palette_source == 0 {
            if p.texture <= 1 {
                Fate::Hidden
            } else {
                match texels(sprts, p.texture, p.tex_width, p.tex_height, p.format, &colors, p.palette * 16) {
                    Some(tex) => Fate::Draw(Placed { tex, part: *p, alpha }),
                    None => Fate::Skipped,
                }
            }
        } else if p.palette_source <= 7 {
            // Arme : seulement la sorte tenue, n° de texture 0 ou 1.
            match (arms, weapon) {
                (None, _) => Fate::Skipped,
                (Some(_), Some(w)) if w.kind == p.palette_source && p.texture <= 1 => {
                    let (chtex, _) = arms?;
                    let rec = weapon_record_index(w.kind, w.id, p.texture).and_then(|i| chtex_record(chtex, i));
                    match rec {
                        Some(r) => {
                            let tier = (w.id as usize / 20).min(5);
                            let base = (r.clut + tier + p.palette) * 16;
                            let mut part = *p;
                            part.tex_width = r.tex_width;
                            part.tex_height = r.tex_height;
                            match texels(sprts, r.texture, r.tex_width, r.tex_height, p.format, &clut, base) {
                                Some(tex) => Fate::Draw(Placed { tex, part, alpha }),
                                None => Fate::Skipped,
                            }
                        }
                        None => Fate::Skipped,
                    }
                }
                _ => Fate::Hidden,
            }
        } else {
            // Palette commune.
            match common {
                Some(base) if p.texture > 1 => {
                    match texels(sprts, p.texture, p.tex_width, p.tex_height, p.format, &clut, base + p.palette * 16) {
                        Some(tex) => Fate::Draw(Placed { tex, part: *p, alpha }),
                        None => Fate::Skipped,
                    }
                }
                Some(_) => Fate::Hidden,
                None => Fate::Skipped,
            }
        };
        placed.push(fate);
    }
    let frame_parts = |f: &AmdFrame| -> Vec<usize> {
        let first = f.first.saturating_sub(1);
        (first..first + f.count).filter(|&i| i < parts.len()).collect()
    };
    // Cadre commun.
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for f in &frames {
        for i in frame_parts(f) {
            if let Fate::Draw(pl) = &placed[i] {
                for (x, y) in pl.corners(f.dx, f.dy) {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
            }
        }
    }
    if x0 > x1 {
        return None;
    }
    let (ox, oy) = (x0.floor() as i32, y0.floor() as i32);
    let (w, h) = ((x1.ceil() as i32 - ox).clamp(1, 1024) as usize, (y1.ceil() as i32 - oy).clamp(1, 1024) as usize);
    let mut out = Vec::new();
    for f in &frames {
        if f.count == 0 && f.duration == 0 {
            continue;
        }
        let mut img = vec![0u8; w * h * 4];
        for i in frame_parts(f).into_iter().rev() {
            match &placed[i] {
                Fate::Draw(pl) => {
                    stats.drawn += 1;
                    for y in 0..h {
                        for x in 0..w {
                            let (px, py) = (x as f32 + ox as f32 + 0.5, y as f32 + oy as f32 + 0.5);
                            if let Some(c) = pl.sample(px, py, f.dx, f.dy) {
                                let d = (y * w + x) * 4;
                                let a = c[3] as u32;
                                for k in 0..3 {
                                    img[d + k] = ((c[k] as u32 * a + img[d + k] as u32 * (255 - a)) / 255) as u8;
                                }
                                img[d + 3] = (a + img[d + 3] as u32 * (255 - a) / 255).min(255) as u8;
                            }
                        }
                    }
                }
                Fate::Hidden => stats.hidden += 1,
                Fate::Skipped => stats.skipped += 1,
            }
        }
        out.push((Rgba { width: w as u32, height: h as u32, data: img }, f.duration.max(1) as u16));
    }
    Some((entry.id, out, stats))
}

// ---------------------------------------------------------------------------------------------------------------
// Textes
// ---------------------------------------------------------------------------------------------------------------

/// Signes Shift-JIS 0x8140 à 0x81ff.
const SJIS_81: &str = "　、。，．・：；？！゛゜´｀¨＾￣＿ヽヾゝゞ〃仝々〆〇ー―‐／＼～∥｜…‥‘’“”（）〔〕［］｛｝〈〉《》「」『』【】＋－±×\u{FFFD}÷＝≠＜＞≦≧∞∴♂♀°′″℃￥＄￠￡％＃＆＊＠§☆★○●◎◇◆□■△▲▽▼※〒→←↑↓〓\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}∈∋⊆⊇⊂⊃∪∩\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}∧∨￢⇒⇔∀∃\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}∠⊥⌒∂∇≡≒≪≫√∽∝∵∫∬\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}Å‰♯♭♪†‡¶\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}◯\u{FFFD}\u{FFFD}\u{FFFD}";

/// Un signe Shift-JIS de deux octets : ponctuation, chiffres et lettres pleine chasse, hiragana, katakana.
/// Les kanji ne sont pas dans la table : '〓'.
fn sjis_char(hi: u8, lo: u8) -> Option<char> {
    let c = (hi as u32) << 8 | lo as u32;
    let ch = match c {
        0x8140..=0x81ff => SJIS_81.chars().nth((c - 0x8140) as usize)?,
        0x824f..=0x8258 => char::from_u32(0xff10 + c - 0x824f)?,
        0x8260..=0x8279 => char::from_u32(0xff21 + c - 0x8260)?,
        0x8281..=0x829a => char::from_u32(0xff41 + c - 0x8281)?,
        0x829f..=0x82f1 => char::from_u32(0x3041 + c - 0x829f)?,
        0x8340..=0x837e => char::from_u32(0x30a1 + c - 0x8340)?,
        0x8380..=0x8396 => char::from_u32(0x30e0 + c - 0x8380)?,
        _ if (0x88..=0x9f).contains(&hi) || (0xe0..=0xea).contains(&hi) => '〓',
        _ => return None,
    };
    (ch != '\u{FFFD}').then_some(ch)
}

/// Les chaînes lisibles d'un bloc (ASCII et Shift-JIS), d'au moins `min` signes, dans l'ordre du fichier, avec leur
/// position. Sert pour `talk.dat` (dialogues : code d'événements avec les phrases au milieu), `script.dat`,
/// les tables et les fichiers inconnus.
pub fn strings(file: &[u8], min: usize) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut count = 0;
    let mut start = 0;
    let mut i = 0;
    let flush = |cur: &mut String, count: &mut usize, start: usize, out: &mut Vec<(usize, String)>| {
        if *count >= min && cur.trim().chars().count() >= min.min(2) {
            out.push((start, cur.trim().to_string()));
        }
        cur.clear();
        *count = 0;
    };
    while i < file.len() {
        let b = file[i];
        if (0x20..0x7f).contains(&b) {
            if count == 0 {
                start = i;
            }
            cur.push(b as char);
            count += 1;
            i += 1;
            continue;
        }
        if (0x81..=0x9f).contains(&b) || (0xe0..=0xef).contains(&b) {
            if let Some(ch) = file.get(i + 1).and_then(|&lo| sjis_char(b, lo)) {
                if count == 0 {
                    start = i;
                }
                cur.push(ch);
                count += 1;
                i += 2;
                continue;
            }
        }
        flush(&mut cur, &mut count, start, &mut out);
        i += 1;
    }
    flush(&mut cur, &mut count, start, &mut out);
    out
}

/// Texte d'un fichier : une ligne par chaîne lisible (au moins 4 signes), précédée de sa position.
pub fn text_lines(file: &[u8]) -> Vec<String> {
    strings(file, 4)
        .into_iter()
        .filter(|(_, s)| s.chars().filter(|&c| c == '〓').count() * 2 < s.chars().count())
        .map(|(at, s)| format!("{at:06x}  {s}"))
        .collect()
}

/// Table `.tbl` (`bgm.dat.tbl`, `se.dat.tbl`, `voice.dat.tbl`...) : nombre (u32), nom de l'archive (28 octets), puis
/// un u32 par entrée : le n° de son que le jeu demande pour la n-ième entrée de l'archive de ce nom (même dossier,
/// nom = celui du `.tbl` sans `.tbl`). `archive` (facultatif) donne les noms des fichiers.
pub fn tbl_lines(tbl: &[u8], archive: Option<&[u8]>) -> Option<Vec<String>> {
    let n = u32_at(tbl, 0)? as usize;
    let name_bytes = tbl.get(4..0x20)?;
    let name: String = name_bytes.iter().take_while(|&&c| c != 0).map(|&c| c as char).collect();
    if n == 0 || n > 100_000 || tbl.len() < 0x20 + 4 * n || name.is_empty() {
        return None;
    }
    let names = archive.and_then(dsarc_entries).unwrap_or_default();
    let mut out = vec![format!("{name} : {n} entrées (n° demandé par le jeu -> fichier)")];
    for i in 0..n {
        let id = u32_at(tbl, 0x20 + 4 * i)?;
        let file = names.get(i).map(|e| e.name.as_str()).unwrap_or("");
        out.push(format!("{i:4}  n° {id:5}  {file}"));
    }
    Some(out)
}

/// Table de jeu de `table.dat` (`char.dat`, `magic.dat`, `mitem.dat`...) : nombre de fiches (u32) puis des fiches de
/// même taille ((taille du fichier - 4) / nombre). Une ligne par fiche : ses chaînes, puis ses u16 non nuls du début.
/// `None` si la taille ne tombe pas juste (`name.dat` : utiliser `text_lines`).
pub fn table_lines(file: &[u8]) -> Option<Vec<String>> {
    let n = u32_at(file, 0)? as usize;
    if n == 0 || n > 100_000 || file.len() <= 4 || (file.len() - 4) % n != 0 {
        return None;
    }
    let size = (file.len() - 4) / n;
    let mut out = vec![format!("{n} fiches de {size} octets")];
    for i in 0..n {
        let rec = file.get(4 + i * size..4 + (i + 1) * size)?;
        let texts: Vec<String> = strings(rec, 2).into_iter().map(|(_, s)| s).collect();
        let nums: Vec<String> = (0..size.min(16) / 2).filter_map(|k| u16_at(rec, 2 * k)).map(|v| v.to_string()).collect();
        out.push(format!("{i:4}  {}   [{}]", texts.join(" | "), nums.join(" ")));
    }
    Some(out)
}
