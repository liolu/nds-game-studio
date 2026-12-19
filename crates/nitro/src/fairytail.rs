//! Fairy Tail (Gekitotsu! Kardia Daiseidou TFTJ, Gekitou! Madoushi Kessen) : archives `data/arcNNdat.bin`.
//!
//! Une archive = table de u32 (décalages des membres, le premier décalage donne le nombre de membres),
//! puis les membres. Le dernier membre est souvent `end\x1a`. Chaque membre peut être enveloppé dans un
//! en-tête `ECD` (compression LZSS maison, voir [`unpack_ecd`]). Une fois déballé, un membre commence
//! par une étiquette : `PLT\0` (palette), `IMG` (tuiles ou image linéaire), `SCR\0` (écran de fond),
//! `PAT\0` (cellules de sprite), `TIM\0` (animations de cellules), `TON\0` (animation de palette),
//! `ATTR` (grille d'attributs). Les membres sans étiquette sont des tables de données (arc03) ou la
//! police 12x12 (arc01 n°3).
//!
//! Les membres d'un même objet se suivent : fond = PLT, IMG, SCR ; sprite = PLT, IMG (une ou plusieurs),
//! PAT, TIM. [`companions`] retrouve les voisins utiles à partir de la liste des types.

#![allow(non_snake_case)]

use nds_nitro::Rgba;

fn u16le(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}
fn i16le(b: &[u8], o: usize) -> Option<i16> {
    Some(u16le(b, o)? as i16)
}
fn u32le(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}
fn u32be(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

/// Découpe une archive `arcNNdat.bin` : u32 décalages depuis le début du fichier ; le nombre de
/// membres vaut premier décalage / 4 ; un membre va jusqu'au décalage suivant (ou la fin du fichier).
/// Renvoie les plages (début, fin) des membres.
pub fn split_arc(file: &[u8]) -> Option<Vec<(usize, usize)>> {
    let first = u32le(file, 0)? as usize;
    if first < 4 || first % 4 != 0 || first > file.len() {
        return None;
    }
    let n = first / 4;
    let mut offs = Vec::with_capacity(n + 1);
    for i in 0..n {
        offs.push(u32le(file, i * 4)? as usize);
    }
    offs.push(file.len());
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let (s, e) = (offs[i], offs[i + 1]);
        if s > e || e > file.len() {
            return None;
        }
        out.push((s, e));
    }
    Some(out)
}

/// LZSS maison : anneau de 1024 octets rempli de zéros, écriture qui commence à 1024 - 66,
/// un octet de drapeaux pour 8 éléments (bit de poids faible d'abord, 1 = octet littéral),
/// une référence = 2 octets : position = b0 | (b1 & 0xC0) << 2, longueur = (b1 & 0x3F) + 3.
fn lzss(src: &[u8], out_len: usize, out: &mut Vec<u8>) {
    const N: usize = 1024;
    const F: usize = 66;
    let mut ring = [0u8; N];
    let mut r = N - F;
    let mut i = 0;
    let mut flags: u32 = 0;
    let goal = out.len() + out_len;
    while out.len() < goal && i < src.len() {
        flags >>= 1;
        if flags & 0x100 == 0 {
            flags = src[i] as u32 | 0xff00;
            i += 1;
            if i >= src.len() {
                break;
            }
        }
        if flags & 1 != 0 {
            let c = src[i];
            i += 1;
            out.push(c);
            ring[r] = c;
            r = (r + 1) % N;
        } else {
            if i + 1 >= src.len() {
                break;
            }
            let p = src[i] as usize | ((src[i + 1] as usize & 0xc0) << 2);
            let l = (src[i + 1] as usize & 0x3f) + 3;
            i += 2;
            for k in 0..l {
                if out.len() >= goal {
                    break;
                }
                let c = ring[(p + k) % N];
                out.push(c);
                ring[r] = c;
                r = (r + 1) % N;
            }
        }
    }
}

/// En-tête `ECD` + version (0 = brut, 1 = LZSS), puis trois u32 grand-boutistes : nombre d'octets
/// laissés en clair au début (8 : l'en-tête du bloc), taille stockée, taille déballée ; données à 0x10.
/// Renvoie le membre déballé, ou `None` si ce n'est pas un ECD valide.
pub fn unpack_ecd(m: &[u8]) -> Option<Vec<u8>> {
    if m.get(0..3)? != b"ECD" {
        return None;
    }
    let ver = m[3];
    let raw = u32be(m, 4)? as usize;
    let cs = u32be(m, 8)? as usize;
    let ds = u32be(m, 12)? as usize;
    let body = m.get(16..(16 + cs).min(m.len()))?;
    if ds > 16 << 20 {
        return None;
    }
    if ver == 0 {
        return Some(body.get(..ds)?.to_vec());
    }
    let raw = raw.min(body.len()).min(ds);
    let mut out = Vec::with_capacity(ds);
    out.extend_from_slice(&body[..raw]);
    lzss(&body[raw..], ds - raw, &mut out);
    if out.len() != ds {
        return None;
    }
    Some(out)
}

/// Le membre déballé s'il est en ECD, sinon tel quel.
pub fn member_data(m: &[u8]) -> Vec<u8> {
    unpack_ecd(m).unwrap_or_else(|| m.to_vec())
}

/// Type d'un membre déballé.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Plt,
    Img,
    Scr,
    Pat,
    Tim,
    Ton,
    Attr,
    Font12,
    End,
    Data,
}

impl Kind {
    /// Extension conseillée pour nommer le membre dans F6.
    pub fn ext(self) -> &'static str {
        match self {
            Kind::Plt => "plt",
            Kind::Img => "img",
            Kind::Scr => "scr",
            Kind::Pat => "pat",
            Kind::Tim => "tim",
            Kind::Ton => "ton",
            Kind::Attr => "attr",
            Kind::Font12 => "fnt",
            Kind::End => "end",
            Kind::Data => "bin",
        }
    }
}

/// Reconnaît le type d'un membre DÉBALLÉ par son étiquette. La police 12x12 se reconnaît à ses
/// fiches de 26 octets qui commencent par un code Shift-JIS croissant (0x8140, 0x8141...).
pub fn kind(d: &[u8]) -> Kind {
    match d.get(0..4) {
        Some(b"PLT\0") => Kind::Plt,
        Some([b'I', b'M', b'G', f]) if *f < 4 => Kind::Img,
        Some(b"SCR\0") => Kind::Scr,
        Some(b"PAT\0") => Kind::Pat,
        Some(b"TIM\0") => Kind::Tim,
        Some(b"TON\0") => Kind::Ton,
        Some(b"ATTR") => Kind::Attr,
        Some(b"end\x1a") => Kind::End,
        _ => {
            if d.len() >= 26 * 4 && d[0] == 0x81 && d[1] == 0x40 && d[26] == 0x81 && d[27] == 0x41 {
                Kind::Font12
            } else {
                Kind::Data
            }
        }
    }
}

/// Nom conseillé d'un membre : numéro sur 4 chiffres + extension du type (ex. `0012.img`).
pub fn member_name(index: usize, unpacked: &[u8]) -> String {
    format!("{:04}.{}", index, kind(unpacked).ext())
}

/// Membres utiles pour afficher le membre `index`, trouvés dans la liste des types de l'archive.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Companions {
    /// Palette à utiliser.
    pub plt: Option<usize>,
    /// Images (une seule pour SCR/IMG ; toutes celles du bloc pour PAT/TIM, empilées dans cet ordre).
    pub imgs: Vec<usize>,
    /// Palette de chaque IMG de `imgs` (pour PAT/TIM : la PLT la plus proche avant l'IMG dans son bloc).
    pub img_plts: Vec<Option<usize>>,
    /// Cellules (pour TIM).
    pub pat: Option<usize>,
}

/// Règles de voisinage (trouvées en parcourant arc02/arc04) :
/// - SCR : l'IMG la plus proche avant lui ; la PLT du même bloc PLT/IMG que cette IMG, sinon la
///   première PLT qui suit le SCR (certains fonds rangent IMG, SCR puis PLT), sinon la plus proche avant ;
/// - IMG : la PLT la plus proche avant lui dans le même bloc PLT/IMG, sinon la plus proche avant ;
/// - PAT : on remonte les PAT/TIM/SCR/ATTR/données précédents (plusieurs PAT partagent la même mémoire
///   d'objets), puis on prend tout le bloc de PLT/IMG contigu (toutes les IMG dans l'ordre, la première
///   PLT) ; un bloc fait d'une PLT seule (changement de couleurs) garde sa PLT et reprend les IMG du bloc d'avant ;
/// - TIM : le PAT juste avant, et ses voisins à lui.
pub fn companions(kinds: &[Kind], index: usize) -> Companions {
    let mut c = Companions::default();
    let Some(k) = kinds.get(index) else { return c };
    let prev_plt = |from: usize| (0..from).rev().take_while(|&j| kinds[j] != Kind::End).find(|&j| kinds[j] == Kind::Plt);
    // PLT du bloc PLT/IMG qui contient la position `at`.
    let block_plt = |at: usize| {
        let mut j = at;
        while j > 0 {
            j -= 1;
            match kinds[j] {
                Kind::Plt => return Some(j),
                Kind::Img => {}
                _ => return None,
            }
        }
        None
    };
    match k {
        Kind::Scr => {
            let img = (0..index).rev().take_while(|&j| kinds[j] != Kind::End).find(|&j| kinds[j] == Kind::Img);
            if let Some(i) = img {
                c.imgs.push(i);
                c.plt = block_plt(i).or_else(|| {
                    (index + 1..kinds.len())
                        .take_while(|&j| matches!(kinds[j], Kind::Scr | Kind::Plt | Kind::Ton))
                        .find(|&j| kinds[j] == Kind::Plt)
                }).or_else(|| prev_plt(i));
            }
        }
        Kind::Img => {
            c.plt = block_plt(index).or_else(|| prev_plt(index));
        }
        Kind::Pat => {
            let mut j = index;
            let mut first_plt = None;
            for _round in 0..8 {
                while j > 0 && matches!(kinds[j - 1], Kind::Pat | Kind::Tim | Kind::Scr | Kind::Ton | Kind::Attr | Kind::Data) {
                    j -= 1;
                }
                let mut block = Vec::new();
                while j > 0 && matches!(kinds[j - 1], Kind::Plt | Kind::Img) {
                    j -= 1;
                    block.push(j);
                }
                if block.is_empty() {
                    break;
                }
                block.reverse();
                if first_plt.is_none() {
                    first_plt = block.iter().copied().find(|&b| kinds[b] == Kind::Plt);
                }
                c.imgs = block.iter().copied().filter(|&b| kinds[b] == Kind::Img).collect();
                if !c.imgs.is_empty() {
                    break;
                }
            }
            c.plt = first_plt.or_else(|| c.imgs.first().and_then(|&f| prev_plt(f)));
            let swap = first_plt.filter(|&p| c.imgs.first().is_some_and(|&f| p > f));
            c.img_plts = c.imgs.iter().map(|&i| swap.or_else(|| block_plt(i)).or(c.plt)).collect();
        }
        Kind::Tim => {
            let mut j = index;
            while j > 0 {
                j -= 1;
                if kinds[j] == Kind::Pat {
                    let mut p = companions(kinds, j);
                    p.pat = Some(j);
                    return p;
                }
                if kinds[j] != Kind::Tim {
                    break;
                }
            }
        }
        _ => {}
    }
    c
}

fn bgr555(v: u16) -> [u8; 4] {
    let f = |c: u16| ((c << 3) | (c >> 2)) as u8;
    [f(v & 31), f((v >> 5) & 31), f((v >> 10) & 31), 255]
}

/// `PLT\0`, u32 nombre de couleurs, puis les couleurs BGR555 (u16). Renvoie les couleurs RGBA.
pub fn read_palette(d: &[u8]) -> Option<Vec<[u8; 4]>> {
    if d.get(0..4)? != b"PLT\0" {
        return None;
    }
    let n = (u32le(d, 4)? as usize).min((d.len().saturating_sub(8)) / 2);
    Some((0..n).map(|k| bgr555(u16le(d, 8 + 2 * k).unwrap_or(0))).collect())
}

fn gray_palette() -> Vec<[u8; 4]> {
    (0..256).map(|i| {
        let v = ((i & 15) * 17) as u8;
        [v, v, v, 255]
    }).collect()
}

/// Image décodée en indices de couleur (une ligne = `width` pixels).
struct Pixels {
    width: usize,
    height: usize,
    bpp8: bool,
    px: Vec<u8>,
}

/// `IMG` + octet de format, u16 largeur et u16 hauteur en tuiles de 8 px, puis les données.
/// Format 0 = tuiles 8x8 4 bits, 1 = tuiles 8 bits, 2 = image linéaire 8 bits, 3 = image linéaire 4 bits
/// (lignes de largeur*8 pixels).
fn img_pixels(d: &[u8]) -> Option<Pixels> {
    if d.get(0..3)? != b"IMG" {
        return None;
    }
    let fmt = d[3];
    let w = u16le(d, 4)? as usize;
    let h = u16le(d, 6)? as usize;
    if fmt > 3 || w == 0 || h == 0 || w > 256 || h > 256 {
        return None;
    }
    let bpp8 = fmt == 1 || fmt == 2;
    let data = &d[8..];
    let (wp, hp) = (w * 8, h * 8);
    let get = |i: usize| -> u8 {
        if bpp8 {
            data.get(i).copied().unwrap_or(0)
        } else {
            let b = data.get(i / 2).copied().unwrap_or(0);
            if i & 1 == 0 { b & 15 } else { b >> 4 }
        }
    };
    let mut px = vec![0u8; wp * hp];
    if fmt & 2 != 0 {
        for (i, p) in px.iter_mut().enumerate() {
            *p = get(i);
        }
    } else {
        for t in 0..w * h {
            let (tx, ty) = ((t % w) * 8, (t / w) * 8);
            for k in 0..64 {
                px[(ty + k / 8) * wp + tx + k % 8] = get(t * 64 + k);
            }
        }
    }
    Some(Pixels { width: wp, height: hp, bpp8, px })
}

fn color(pal: &[[u8; 4]], i: usize) -> [u8; 4] {
    pal.get(i).copied().unwrap_or([255, 0, 255, 255])
}

/// Dessine une IMG seule avec la banque `bank` de la palette (images 4 bits) ; sans palette, en gris.
/// L'indice 0 est transparent.
pub fn render_img(img: &[u8], plt: Option<&[u8]>, bank: usize) -> Option<Rgba> {
    let p = img_pixels(img)?;
    let pal = plt.and_then(read_palette).unwrap_or_else(gray_palette);
    let mut data = vec![0u8; p.width * p.height * 4];
    for (i, &v) in p.px.iter().enumerate() {
        if v == 0 {
            continue;
        }
        let c = if p.bpp8 { v as usize } else { v as usize + bank * 16 };
        data[i * 4..i * 4 + 4].copy_from_slice(&color(&pal, c));
    }
    Some(Rgba { width: p.width as u32, height: p.height as u32, data })
}

/// `SCR\0`, octet 0, octet largeur, octet hauteur (en tuiles), octet 0, puis largeur*hauteur u16 :
/// tuile (10 bits), retournement H (bit 10) et V (bit 11), banque de palette (bits 12-15), comme le
/// matériel. Dessine le fond avec son IMG et sa PLT.
pub fn render_screen(scr: &[u8], img: &[u8], plt: &[u8]) -> Option<Rgba> {
    if scr.get(0..4)? != b"SCR\0" {
        return None;
    }
    let (w, h) = (*scr.get(5)? as usize, *scr.get(6)? as usize);
    if w == 0 || h == 0 {
        return None;
    }
    let p = img_pixels(img)?;
    let pal = read_palette(plt)?;
    let tw = p.width / 8;
    let ntiles = tw * (p.height / 8);
    let (wp, hp) = (w * 8, h * 8);
    let mut data = vec![0u8; wp * hp * 4];
    for y in 0..h {
        for x in 0..w {
            let e = u16le(scr, 8 + 2 * (y * w + x)).unwrap_or(0);
            let t = (e & 0x3ff) as usize;
            if t >= ntiles {
                continue;
            }
            let (hf, vf, bank) = (e & 0x400 != 0, e & 0x800 != 0, (e >> 12) as usize);
            let (sx, sy) = ((t % tw) * 8, (t / tw) * 8);
            for k in 0..64 {
                let (mut xx, mut yy) = (k % 8, k / 8);
                let v = p.px[(sy + yy) * p.width + sx + xx] as usize;
                if hf {
                    xx = 7 - xx;
                }
                if vf {
                    yy = 7 - yy;
                }
                let c = if p.bpp8 { v } else if v == 0 { 0 } else { v + bank * 16 };
                let o = ((y * 8 + yy) * wp + x * 8 + xx) * 4;
                data[o..o + 4].copy_from_slice(&color(&pal, c));
            }
        }
    }
    Some(Rgba { width: wp as u32, height: hp as u32, data })
}

/// Un objet (morceau matériel) d'une cellule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Obj {
    /// Largeur et hauteur en pixels.
    pub w: u32,
    pub h: u32,
    pub hflip: bool,
    pub vflip: bool,
    /// Drapeaux bruts (bit 0x20 = position présente ; 0x08 et 0x10 pas compris).
    pub flags: u8,
    /// Mot inconnu (0-3 le plus souvent), absent de certains fichiers.
    pub extra: u16,
    pub x: i16,
    pub y: i16,
    /// Tuile de départ dans la grille VRAM 32 tuiles de large (bits 0-11).
    pub tile: u16,
    /// Banque de palette (bits 12-15).
    pub bank: u8,
}

fn parse_cell(c: &[u8], has_extra: bool) -> Option<(Vec<Obj>, usize)> {
    let cnt = u16le(c, 0)? as usize;
    let mut p = 2;
    let mut objs = Vec::with_capacity(cnt);
    for _ in 0..cnt {
        let code = *c.get(p)?;
        let fl = *c.get(p + 1)?;
        if fl & 0xc4 != 0 {
            return None;
        }
        p += 2;
        let mut extra = 0;
        if has_extra {
            extra = u16le(c, p)?;
            p += 2;
        }
        let (mut x, mut y) = (0, 0);
        if fl & 0x20 != 0 {
            x = i16le(c, p)?;
            y = i16le(c, p + 2)?;
            p += 4;
        }
        let t = u16le(c, p)?;
        p += 2;
        objs.push(Obj {
            w: 8 << (code & 3),
            h: 8 << ((code >> 2) & 3),
            hflip: fl & 1 != 0,
            vflip: fl & 2 != 0,
            flags: fl,
            extra,
            x,
            y,
            tile: t & 0xfff,
            bank: (t >> 12) as u8,
        });
    }
    Some((objs, p))
}

/// `PAT\0`, u32 nombre de cellules, u32 décalages (depuis le début du PAT), puis chaque cellule :
/// u16 nombre d'objets, et par objet : u8 taille (bits 0-1 = log2(largeur/8), 2-3 = log2(hauteur/8),
/// 4-7 = forme/taille matérielle), u8 drapeaux (bit 0 = miroir H, bit 1 = miroir V, bit 5 = x/y présents),
/// [u16 inconnu, présent dans la plupart des fichiers], [s16 x, s16 y si bit 5], u16 tuile | banque << 12.
/// La présence du u16 inconnu se décide par fichier : la variante qui retombe juste sur toutes les cellules.
pub fn read_cells(pat: &[u8]) -> Option<Vec<Vec<Obj>>> {
    if pat.get(0..4)? != b"PAT\0" {
        return None;
    }
    let n = u32le(pat, 4)? as usize;
    if n > 4096 {
        return None;
    }
    let mut offs = Vec::with_capacity(n + 1);
    for k in 0..n {
        let o = u32le(pat, 8 + 4 * k)? as usize;
        if o > pat.len() {
            return None;
        }
        offs.push(o);
    }
    offs.push(pat.len());
    'mode: for has_extra in [true, false] {
        let mut out = Vec::with_capacity(n);
        for k in 0..n {
            let (s, e) = (offs[k], offs[k + 1].max(offs[k]));
            let c = &pat[s..e];
            match parse_cell(c, has_extra) {
                Some((objs, used)) if used == c.len() || (k == n - 1 && c.len() >= used && c.len() - used < 4) => {
                    out.push(objs)
                }
                _ => continue 'mode,
            }
        }
        return Some(out);
    }
    None
}

/// Mémoire d'objets : les IMG du bloc empilées de haut en bas, alignées à gauche, dans une grille
/// de la largeur de la première IMG (32 tuiles le plus souvent, 16 pour les personnages de
/// Madoushi Kessen) ; la tuile t d'un objet est en (t % largeur, t / largeur).
pub struct Vram {
    /// Largeur de la grille en tuiles (celle de la première IMG).
    tiles_wide: usize,
    rows: Vec<Vec<u8>>,
    /// Pour chaque ligne : (palette, 8 bits ?).
    row_info: Vec<(usize, bool)>,
    pals: Vec<Vec<[u8; 4]>>,
}

/// Prépare la mémoire d'objets à partir des IMG (dans l'ordre de l'archive) ; `plts[k]` est la
/// palette de `imgs[k]` (chaque IMG d'un bloc suit sa propre PLT ; sans palette : gris).
pub fn make_vram(imgs: &[&[u8]], plts: &[Option<&[u8]>]) -> Option<Vram> {
    let mut rows = Vec::new();
    let mut row_info = Vec::new();
    let mut pals = Vec::new();
    let mut tiles_wide = 0;
    for (k, d) in imgs.iter().enumerate() {
        let Some(p) = img_pixels(d) else { continue };
        if p.height == 0 {
            continue;
        }
        if tiles_wide == 0 {
            tiles_wide = (p.width / 8).clamp(1, 64);
        }
        let W = tiles_wide * 8;
        let pal = plts.get(k).copied().flatten().and_then(read_palette).unwrap_or_else(gray_palette);
        pals.push(pal);
        for y in 0..p.height {
            let mut r = vec![0u8; W];
            let w = p.width.min(W);
            r[..w].copy_from_slice(&p.px[y * p.width..y * p.width + w]);
            rows.push(r);
            row_info.push((pals.len() - 1, p.bpp8));
        }
    }
    if rows.is_empty() {
        return None;
    }
    Some(Vram { tiles_wide, rows, row_info, pals })
}

/// Image d'une cellule et position de l'origine (0,0) de la cellule dans l'image.
pub struct CellImage {
    pub image: Rgba,
    pub origin_x: i32,
    pub origin_y: i32,
}

/// Dessine une cellule (le premier objet de la liste passe devant).
pub fn render_cell(objs: &[Obj], vram: &Vram) -> Option<CellImage> {
    if objs.is_empty() {
        return None;
    }
    let x0 = objs.iter().map(|o| o.x as i32).min()?;
    let y0 = objs.iter().map(|o| o.y as i32).min()?;
    let x1 = objs.iter().map(|o| o.x as i32 + o.w as i32).max()?;
    let y1 = objs.iter().map(|o| o.y as i32 + o.h as i32).max()?;
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    if w == 0 || h == 0 || w > 1024 || h > 1024 {
        return None;
    }
    let mut data = vec![0u8; w * h * 4];
    for o in objs.iter().rev() {
        let u = (o.tile as usize % vram.tiles_wide) * 8;
        let v = (o.tile as usize / vram.tiles_wide) * 8;
        for yy in 0..o.h as usize {
            let Some(row) = vram.rows.get(v + yy) else { break };
            let (pi, bpp8) = vram.row_info[v + yy];
            let pal = &vram.pals[pi];
            for xx in 0..o.w as usize {
                let Some(&c) = row.get(u + xx) else { break };
                if c == 0 {
                    continue;
                }
                let ci = if bpp8 { c as usize } else { c as usize + o.bank as usize * 16 };
                let dx = if o.hflip { o.w as usize - 1 - xx } else { xx };
                let dy = if o.vflip { o.h as usize - 1 - yy } else { yy };
                let X = (o.x as i32 - x0) as usize + dx;
                let Y = (o.y as i32 - y0) as usize + dy;
                if X < w && Y < h {
                    let p = (Y * w + X) * 4;
                    data[p..p + 4].copy_from_slice(&color(pal, ci));
                }
            }
        }
    }
    Some(CellImage { image: Rgba { width: w as u32, height: h as u32, data }, origin_x: -x0, origin_y: -y0 })
}

/// Une image clé d'animation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    /// Moment de départ (1/60 s).
    pub time: u16,
    pub cell: u16,
    pub x: i16,
    pub y: i16,
    /// Échelle (0x100 = 1).
    pub sx: i16,
    pub sy: i16,
    /// Angle (0x10000 = un tour).
    pub angle: u16,
}

/// Une animation : durée totale et images clés.
#[derive(Clone, Debug, PartialEq)]
pub struct Anim {
    pub length: u16,
    pub flags: u16,
    pub keys: Vec<Key>,
}

/// `TIM\0`, u32 nombre d'animations, u32 décalages ; chaque animation : u16 durée totale (1/60 s),
/// u16 nombre d'images clés, u16 drapeaux, u16 0, puis par image clé : u16 moment, u16 cellule,
/// [s16 x, s16 y si drapeau 1], [u16 échelle x, u16 échelle y si drapeau 2 ; 0x100 = 1],
/// [u16 angle si drapeau 4].
pub fn read_anims(tim: &[u8]) -> Option<Vec<Anim>> {
    if tim.get(0..4)? != b"TIM\0" {
        return None;
    }
    let n = u32le(tim, 4)? as usize;
    if n > 4096 {
        return None;
    }
    let mut out = Vec::with_capacity(n);
    for k in 0..n {
        let o = u32le(tim, 8 + 4 * k)? as usize;
        let length = u16le(tim, o)?;
        let cnt = u16le(tim, o + 2)? as usize;
        let flags = u16le(tim, o + 4)?;
        let mut p = o + 8;
        let mut keys = Vec::with_capacity(cnt);
        for _ in 0..cnt {
            let mut key = Key { time: u16le(tim, p)?, cell: u16le(tim, p + 2)?, x: 0, y: 0, sx: 0x100, sy: 0x100, angle: 0 };
            p += 4;
            if flags & 1 != 0 {
                key.x = i16le(tim, p)?;
                key.y = i16le(tim, p + 2)?;
                p += 4;
            }
            if flags & 2 != 0 {
                key.sx = i16le(tim, p)?;
                key.sy = i16le(tim, p + 2)?;
                p += 4;
            }
            if flags & 4 != 0 {
                key.angle = u16le(tim, p)?;
                p += 2;
            }
            keys.push(key);
        }
        out.push(Anim { length, flags, keys });
    }
    Some(out)
}

/// Images d'une animation : chaque image clé = sa cellule, déplacée, mise à l'échelle et tournée
/// autour de l'origine de la cellule, sur un cadre commun ; durée = moment suivant - moment
/// (la dernière va jusqu'à la durée totale), au moins 1.
pub fn render_anim(anim: &Anim, cells: &[Vec<Obj>], vram: &Vram) -> Vec<(Rgba, u16)> {
    struct Fr {
        img: Option<CellImage>,
        key: Key,
        dur: u16,
    }
    let mut frames = Vec::new();
    for (i, k) in anim.keys.iter().enumerate() {
        let next = anim.keys.get(i + 1).map(|n| n.time).unwrap_or(anim.length);
        let dur = next.saturating_sub(k.time).max(1);
        let img = cells.get(k.cell as usize).and_then(|c| render_cell(c, vram));
        frames.push(Fr { img, key: *k, dur });
    }
    // Boîte de chaque image transformée, en coordonnées de l'objet.
    let tf = |k: &Key| {
        let sx = k.sx as f32 / 256.0;
        let sy = k.sy as f32 / 256.0;
        let a = -(k.angle as f32) / 65536.0 * std::f32::consts::TAU;
        (sx, sy, a.cos(), a.sin())
    };
    let (mut bx0, mut by0, mut bx1, mut by1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for f in &frames {
        let Some(ci) = &f.img else { continue };
        let (sx, sy, c, s) = tf(&f.key);
        for (cx, cy) in [(0, 0), (ci.image.width as i32, 0), (0, ci.image.height as i32), (ci.image.width as i32, ci.image.height as i32)] {
            let lx = (cx - ci.origin_x) as f32 * sx;
            let ly = (cy - ci.origin_y) as f32 * sy;
            let X = (lx * c - ly * s) as i32 + f.key.x as i32;
            let Y = (lx * s + ly * c) as i32 + f.key.y as i32;
            bx0 = bx0.min(X - 1);
            by0 = by0.min(Y - 1);
            bx1 = bx1.max(X + 1);
            by1 = by1.max(Y + 1);
        }
    }
    if bx0 >= bx1 || by0 >= by1 {
        return Vec::new();
    }
    let (w, h) = ((bx1 - bx0).min(1024) as usize, (by1 - by0).min(1024) as usize);
    let mut out = Vec::with_capacity(frames.len());
    for f in &frames {
        let mut data = vec![0u8; w * h * 4];
        if let Some(ci) = &f.img {
            let (sx, sy, c, s) = tf(&f.key);
            if sx.abs() > 1e-3 && sy.abs() > 1e-3 {
                for Y in 0..h {
                    for X in 0..w {
                        // Inverse : position cadre -> position dans la cellule.
                        let dx = (X as i32 + bx0 - f.key.x as i32) as f32 + 0.5;
                        let dy = (Y as i32 + by0 - f.key.y as i32) as f32 + 0.5;
                        let lx = (dx * c + dy * s) / sx;
                        let ly = (-dx * s + dy * c) / sy;
                        let u = (lx + ci.origin_x as f32).floor() as i32;
                        let v = (ly + ci.origin_y as f32).floor() as i32;
                        if u < 0 || v < 0 || u >= ci.image.width as i32 || v >= ci.image.height as i32 {
                            continue;
                        }
                        let si = (v as usize * ci.image.width as usize + u as usize) * 4;
                        let di = (Y * w + X) * 4;
                        data[di..di + 4].copy_from_slice(&ci.image.data[si..si + 4]);
                    }
                }
            }
        }
        out.push((Rgba { width: w as u32, height: h as u32, data }, f.dur));
    }
    out
}

/// `TON\0`, u32 0, u16 nombre de couleurs animées, u16 décalages (depuis l'octet 8) ; chaque entrée :
/// u16 nombre d'étapes, u16 indice de couleur, puis par étape u16 durée (1/60 s) et u16 couleur BGR555.
/// Rendu en texte.
pub fn ton_text(d: &[u8]) -> Option<Vec<String>> {
    if d.get(0..4)? != b"TON\0" {
        return None;
    }
    let n = u16le(d, 8)? as usize;
    let mut out = vec![format!("Animation de palette : {} couleurs", n)];
    for k in 0..n {
        let o = 8 + u16le(d, 10 + 2 * k)? as usize;
        let cnt = u16le(d, o)? as usize;
        let idx = u16le(d, o + 2)?;
        let mut s = format!("couleur {:3} :", idx);
        for j in 0..cnt.min(64) {
            let dur = u16le(d, o + 4 + 4 * j)?;
            let c = bgr555(u16le(d, o + 6 + 4 * j)?);
            s += &format!(" {}x#{:02x}{:02x}{:02x}", dur, c[0], c[1], c[2]);
        }
        out.push(s);
    }
    Some(out)
}

/// Images d'une animation de palette (TON) appliquée à une PLT : une bande de nuanciers par
/// changement de couleur, durée = plus petite étape. Pratique pour voir l'effet.
pub fn ton_frames(d: &[u8], plt: &[u8]) -> Option<Vec<(Rgba, u16)>> {
    let base = read_palette(plt)?;
    let n = u16le(d, 8)? as usize;
    let mut tracks = Vec::new();
    let mut total = 0u32;
    for k in 0..n {
        let o = 8 + u16le(d, 10 + 2 * k)? as usize;
        let cnt = u16le(d, o)? as usize;
        let idx = u16le(d, o + 2)? as usize;
        let mut steps = Vec::new();
        let mut t = 0u32;
        for j in 0..cnt.min(64) {
            let dur = u16le(d, o + 4 + 4 * j)?.max(1) as u32;
            steps.push((t, bgr555(u16le(d, o + 6 + 4 * j)?)));
            t += dur;
        }
        total = total.max(t);
        tracks.push((idx, steps, t));
    }
    if total == 0 || total > 3600 {
        return None;
    }
    let cols = base.len().clamp(1, 256);
    let (cw, ch) = (8usize, 8usize);
    let (w, h) = (16 * cw, cols.div_ceil(16) * ch);
    let mut out: Vec<(Rgba, u16)> = Vec::new();
    for t in 0..total {
        let mut pal = base.clone();
        for (idx, steps, len) in &tracks {
            let tt = t % len.max(&1);
            if let Some(c) = steps.iter().rev().find(|s| s.0 <= tt) {
                if *idx < pal.len() {
                    pal[*idx] = c.1;
                }
            }
        }
        let mut data = vec![0u8; w * h * 4];
        for (i, c) in pal.iter().enumerate().take(cols) {
            for y in 0..ch {
                for x in 0..cw {
                    let p = (((i / 16) * ch + y) * w + (i % 16) * cw + x) * 4;
                    data[p..p + 4].copy_from_slice(c);
                }
            }
        }
        let img = Rgba { width: w as u32, height: h as u32, data };
        match out.last_mut() {
            Some((prev, d)) if prev.data == img.data => *d += 1,
            _ => out.push((img, 1u16)),
        }
    }
    Some(out)
}

/// `ATTR`, u8 largeur, u8 hauteur (en pixels ?), u16 0, puis (largeur/2)*(hauteur/2) octets : une
/// grille d'attributs (collision/zones) d'un octet par case. Dessinée case = 4x4 px, une couleur par valeur.
pub fn render_attr(d: &[u8]) -> Option<Rgba> {
    if d.get(0..4)? != b"ATTR" {
        return None;
    }
    let body = d.get(8..)?;
    let (mut w, mut h) = (*d.get(4)? as usize / 2, *d.get(5)? as usize / 2);
    if w * h != body.len() {
        // Repli : grille carrée.
        let s = (body.len() as f64).sqrt() as usize;
        if s * s != body.len() || s == 0 {
            return None;
        }
        w = s;
        h = s;
    }
    let z = 4;
    let (W, H) = (w * z, h * z);
    let mut data = vec![0u8; W * H * 4];
    for y in 0..h {
        for x in 0..w {
            let v = body[y * w + x] as u32;
            let c = if v == 0 {
                [0, 0, 0, 255]
            } else {
                let hsh = v.wrapping_mul(2654435761);
                [(hsh >> 24) as u8 | 0x40, (hsh >> 16) as u8 | 0x40, (hsh >> 8) as u8 | 0x40, 255]
            };
            for yy in 0..z {
                for xx in 0..z {
                    let p = ((y * z + yy) * W + x * z + xx) * 4;
                    data[p..p + 4].copy_from_slice(&c);
                }
            }
        }
    }
    Some(Rgba { width: W as u32, height: H as u32, data })
}

/// Police 12x12 (arc01 n°3) : fiches de 26 octets = u16 code Shift-JIS (grand-boutiste) puis 12 lignes
/// de u16 grand-boutistes (bit 15 = pixel de gauche, 12 pixels utiles). Planche de 64 caractères par ligne.
pub fn render_font12(d: &[u8]) -> Option<Rgba> {
    let n = d.len() / 26;
    if n == 0 {
        return None;
    }
    let per = 64;
    let (cw, ch) = (13usize, 13usize);
    let (w, h) = (per * cw, n.div_ceil(per) * ch);
    let mut data = vec![0u8; w * h * 4];
    for k in 0..n {
        let e = &d[k * 26..k * 26 + 26];
        let (bx, by) = ((k % per) * cw, (k / per) * ch);
        for r in 0..12 {
            let v = u16::from_be_bytes([e[2 + 2 * r], e[3 + 2 * r]]);
            for c in 0..12 {
                let on = v & (0x8000 >> c) != 0;
                let p = ((by + r) * w + bx + c) * 4;
                data[p..p + 4].copy_from_slice(if on { &[255, 255, 255, 255] } else { &[0, 0, 40, 255] });
            }
        }
    }
    Some(Rgba { width: w as u32, height: h as u32, data })
}

/// Liste des caractères de la police 12x12 (codes Shift-JIS en hexadécimal, 32 par ligne).
pub fn font12_codes(d: &[u8]) -> Vec<String> {
    let codes: Vec<String> = d.chunks_exact(26).map(|e| format!("{:02x}{:02x}", e[0], e[1])).collect();
    codes.chunks(32).map(|c| c.join(" ")).collect()
}

/// Tables de données sans étiquette (arc03 : réglages de personnages, d'ennemis, de niveaux...) :
/// rendu texte en s16, 8 par ligne, avec le décalage. Format interne non décodé.
pub fn data_text(d: &[u8], max_lines: usize) -> Vec<String> {
    let mut out = Vec::new();
    for (i, ch) in d.chunks(16).enumerate().take(max_lines) {
        let vals: Vec<String> = ch.chunks(2).map(|p| {
            let v = if p.len() == 2 { i16::from_le_bytes([p[0], p[1]]) } else { p[0] as i16 };
            format!("{:6}", v)
        }).collect();
        out.push(format!("{:06x}: {}", i * 16, vals.join(" ")));
    }
    out
}
