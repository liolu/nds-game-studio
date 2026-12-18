//! Règles générales pour les fichiers sans signature connue, valables dans beaucoup de jeux à la fois.
//!
//! Chaque règle est une fonction pure sur les octets (et parfois le nom du fichier) :
//! - une enveloppe à enlever : compression du BIOS au début ou derrière un petit en-tête (`LZ77`, `ASBASEFILE00`...),
//!   zlib, gzip, fichier Nitro collé après un en-tête ;
//! - une table de positions au début (archive de morceaux), gardée seulement si ses morceaux sont reconnus ;
//! - du texte (ASCII, UTF-16, Shift-JIS) ;
//! - des graphismes bruts annoncés par le nom (`_ncg`, `_ncl`, `_nsc`, `_nce`...) ou par l'extension commune à tout un
//!   dossier de palettes.
//!
//! `guess` les essaie dans cet ordre et dit ce qu'il a trouvé, avec les octets d'après les enveloppes.

#![allow(dead_code)]

use nds_nitro::{sniff, Kind};

/// Une enveloppe enlevée.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// Compression du BIOS (LZ77 0x10/0x11, RLE, Huffman) sur tout le fichier.
    Bios,
    /// LZ77 du BIOS qui commence à cette position, après un petit en-tête (`LZ77`, `ASBASEFILE00`...).
    LzAt(usize),
    Zlib,
    Gzip,
    /// Fichier Nitro (signature, `FF FE`, taille) qui commence à cette position.
    NitroAt(usize),
}

/// Façon dont une table de positions est rangée.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// u32 nombre, puis les positions (depuis le début du fichier).
    CountOffsets,
    /// u32 nombre, puis (position, taille).
    CountPairs,
    /// Les positions seules ; la première donne la taille de la table ; la dernière peut être la fin du fichier.
    Offsets,
    /// (position, taille) ; la première position donne la taille de la table.
    Pairs,
}

/// Écriture d'un texte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Ascii,
    Utf16,
    ShiftJis,
}

/// Graphisme brut (sans en-tête).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RawGfx {
    Tiles,
    Palette,
    Screen,
    Cells,
}

/// Ce que `guess` a reconnu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// Un fichier Nitro (ou autre signature connue de `nds_nitro::sniff`).
    Known(Kind),
    /// Une archive : ses morceaux (début, fin) dans les octets d'après les enveloppes.
    Table(Layout, Vec<(usize, usize)>),
    Text(Encoding),
    Raw(RawGfx),
    /// Image TGA (`tga`) ou bannière DS (`banner`) : se dessine sans autre fichier.
    Image,
    /// Compressé, mais le contenu n'est pas reconnu : montrer le contenu décompressé.
    Unpacked,
    Unknown,
}

/// Résultat de `guess` : les enveloppes enlevées, les octets d'après, et ce qu'ils sont.
#[derive(Clone, Debug)]
pub struct Guess {
    pub layers: Vec<Layer>,
    pub inner: Vec<u8>,
    pub what: What,
}

impl Guess {
    /// Nom court de la règle qui a servi (pour les relevés).
    pub fn label(&self) -> String {
        let mut s = String::new();
        for l in &self.layers {
            s.push_str(match l {
                Layer::Bios => "bios>",
                Layer::LzAt(_) => "lz-at>",
                Layer::Zlib => "zlib>",
                Layer::Gzip => "gzip>",
                Layer::NitroAt(_) => "nitro-at>",
            });
        }
        s.push_str(&match &self.what {
            What::Known(k) => format!("known:{k:?}"),
            What::Table(l, m) => format!("table:{l:?}:{}", m.len()),
            What::Text(e) => format!("text:{e:?}"),
            What::Raw(g) => format!("raw:{g:?}"),
            What::Image => "image".into(),
            What::Unpacked => "unpacked".into(),
            What::Unknown => "unknown".into(),
        });
        s
    }
}

fn u32_at(d: &[u8], at: usize) -> Option<usize> {
    d.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
}

const MAX_OUT: usize = 32 << 20;

/// LZ77 du BIOS (0x10, et 0x11 « LZ11 ») qui commence à `at` : le contenu, et le nombre d'octets lus. `None` au moindre
/// renvoi impossible ou si les données s'arrêtent avant la fin annoncée.
pub fn lz_at(d: &[u8], at: usize) -> Option<(Vec<u8>, usize)> {
    let kind = *d.get(at)?;
    if kind != 0x10 && kind != 0x11 {
        return None;
    }
    let mut size = u32_at(d, at)? >> 8;
    let mut p = at + 4;
    if size == 0 {
        size = u32_at(d, p)?;
        p += 4;
    }
    if size == 0 || size > MAX_OUT {
        return None;
    }
    let mut out: Vec<u8> = Vec::with_capacity(size);
    while out.len() < size {
        let flags = *d.get(p)?;
        p += 1;
        for bit in 0..8 {
            if out.len() >= size {
                break;
            }
            if flags & (0x80 >> bit) == 0 {
                out.push(*d.get(p)?);
                p += 1;
                continue;
            }
            let (count, disp) = if kind == 0x10 {
                let (b1, b2) = (*d.get(p)? as usize, *d.get(p + 1)? as usize);
                p += 2;
                ((b1 >> 4) + 3, ((b1 & 15) << 8 | b2) + 1)
            } else {
                let b1 = *d.get(p)? as usize;
                match b1 >> 4 {
                    0 => {
                        let (b2, b3) = (*d.get(p + 1)? as usize, *d.get(p + 2)? as usize);
                        p += 3;
                        (((b1 & 15) << 4 | b2 >> 4) + 0x11, ((b2 & 15) << 8 | b3) + 1)
                    }
                    1 => {
                        let (b2, b3, b4) = (*d.get(p + 1)? as usize, *d.get(p + 2)? as usize, *d.get(p + 3)? as usize);
                        p += 4;
                        (((b1 & 15) << 12 | b2 << 4 | b3 >> 4) + 0x111, ((b3 & 15) << 8 | b4) + 1)
                    }
                    n => {
                        let b2 = *d.get(p + 1)? as usize;
                        p += 2;
                        (n + 1, ((b1 & 15) << 8 | b2) + 1)
                    }
                }
            };
            if disp > out.len() {
                return None;
            }
            for _ in 0..count.min(size - out.len()) {
                out.push(out[out.len() - disp]);
            }
        }
    }
    Some((out, p - at))
}

/// Tout le fichier est compressé par le BIOS (LZ77, RLE, Huffman) et les données vont jusqu'au bout (au remplissage
/// près) : le contenu. Plus sévère que `decompress_any` pour le LZ77 : un fichier de données qui commence par 0x10 n'y
/// passe pas.
pub fn bios_whole(d: &[u8]) -> Option<Vec<u8>> {
    match d.first()? {
        0x10 | 0x11 => {
            let (out, used) = lz_at(d, 0)?;
            let tail = d.len() - used;
            (tail <= 32.max(d.len() / 16) && out.len() + 16 >= d.len()).then_some(out)
        }
        0x24 | 0x28 | 0x30 => nds_nitro::decompress_any(d),
        _ => None,
    }
}

/// LZ77 du BIOS derrière un petit en-tête (au plus 32 octets, position multiple de 4) : `LZ77` + données
/// (Super Mario 64 DS), `ASBASEFILE00` + données (Beyblade), taille + données... Les données doivent finir avec le
/// fichier (32 octets de remplissage au plus) et le contenu ne pas être plus petit qu'elles.
pub fn find_compressed(d: &[u8]) -> Option<(usize, Vec<u8>)> {
    for at in (4..=32).step_by(4) {
        if at + 8 > d.len() || !matches!(d[at], 0x10 | 0x11) {
            continue;
        }
        let declared = u32_at(d, at)? >> 8;
        let rest = d.len() - at;
        if declared == 0 || declared + 32 < rest {
            continue;
        }
        if let Some((out, used)) = lz_at(d, at) {
            if rest - used <= 32 {
                return Some((at, out));
            }
        }
    }
    None
}

/// deflate brut, lu par `nds_nitro::ratatouille::gunzip` derrière un en-tête gzip minimal (pas d'autre dépendance).
fn inflate_raw(raw: &[u8]) -> Option<Vec<u8>> {
    let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0xff];
    gz.extend_from_slice(raw);
    nds_nitro::ratatouille::gunzip(&gz).filter(|out| !out.is_empty() && out.len() <= MAX_OUT)
}

/// zlib (78 01 / 78 5E / 78 9C / 78 DA) au début, ou après 4 octets de taille (`.ZL` de Need for Speed).
pub fn zlib(d: &[u8]) -> Option<(usize, Vec<u8>)> {
    for at in [0usize, 4] {
        if let [0x78, b, ..] = d.get(at..)? {
            if (0x7800u16 | *b as u16) % 31 == 0 {
                if let Some(out) = inflate_raw(&d[at + 2..]) {
                    return Some((at, out));
                }
            }
        }
    }
    None
}

/// gzip (1F 8B 08) : l'en-tête de 10 octets, ses champs facultatifs, puis deflate.
pub fn gzip(d: &[u8]) -> Option<Vec<u8>> {
    nds_nitro::ratatouille::gunzip(d).filter(|out| !out.is_empty())
}

/// Un fichier Nitro (`RGCN`, `RLCN`, `BMD0`, `SSEQ`...) qui commence après un en-tête maison (au plus 256 octets) :
/// sa position et sa fin. Contrôlé par l'ordre des octets `FF FE` et la taille écrite à +8.
pub fn nitro_at(d: &[u8]) -> Option<(usize, usize)> {
    let limit = d.len().min(256 + 4);
    (1..limit.saturating_sub(16)).find_map(|at| {
        if sniff(&d[at..at + 4]) == Kind::Other || d.get(at + 4..at + 6)? != [0xFF, 0xFE] {
            return None;
        }
        let size = u32_at(d, at + 8)?;
        (size >= 16 && at + size <= d.len()).then_some((at, at + size))
    })
}

/// Une enveloppe : enlevée, avec ce qu'il y avait dedans. Ordre : BIOS sur tout le fichier, LZ77 derrière un en-tête,
/// zlib, gzip, Nitro après un en-tête.
pub fn unwrap(d: &[u8]) -> Option<(Layer, Vec<u8>)> {
    if sniff(d) != Kind::Other {
        return None;
    }
    if let Some(out) = bios_whole(d) {
        return Some((Layer::Bios, out));
    }
    if let Some((at, out)) = find_compressed(d) {
        return Some((Layer::LzAt(at), out));
    }
    if let Some((_, out)) = zlib(d) {
        return Some((Layer::Zlib, out));
    }
    if let Some(out) = gzip(d) {
        return Some((Layer::Gzip, out));
    }
    if let Some((start, end)) = nitro_at(d) {
        return Some((Layer::NitroAt(start), d[start..end].to_vec()));
    }
    None
}

/// Une table de positions au début : les morceaux (début, fin), sans les vides. Quatre rangements (voir `Layout`) ;
/// positions croissantes, dans le fichier, la table finit avant le premier morceau. Ne dit pas si les morceaux sont
/// de vrais fichiers : `guess` le vérifie.
pub fn split_table(d: &[u8]) -> Option<(Layout, Vec<(usize, usize)>)> {
    const MAX_COUNT: usize = 8192;
    let n = d.len();
    let clean = |m: Vec<(usize, usize)>| -> Vec<(usize, usize)> { m.into_iter().filter(|(a, b)| b > a).collect() };
    let count = u32_at(d, 0)?;
    if (2..=MAX_COUNT).contains(&count) && 4 + 4 * count <= n {
        let offs: Vec<usize> = (0..count).filter_map(|i| u32_at(d, 4 + 4 * i)).collect();
        if offs[0] >= 4 + 4 * count && offs.windows(2).all(|w| w[0] <= w[1]) && offs[count - 1] <= n {
            let ends = offs.iter().skip(1).copied().chain([n]);
            return Some((Layout::CountOffsets, clean(offs.iter().copied().zip(ends).collect())));
        }
        if 4 + 8 * count <= n {
            let pairs: Vec<(usize, usize)> = (0..count).filter_map(|i| Some((u32_at(d, 4 + 8 * i)?, u32_at(d, 8 + 8 * i)?))).collect();
            if pairs[0].0 >= 4 + 8 * count && pairs.windows(2).all(|w| w[0].0 <= w[1].0) && pairs.iter().all(|(o, s)| o + s <= n) {
                return Some((Layout::CountPairs, clean(pairs.iter().map(|&(o, s)| (o, o + s)).collect())));
            }
        }
    }
    let first = count;
    if first >= 8 && first % 4 == 0 && first <= n.min(MAX_COUNT * 4) {
        let offs: Vec<usize> = (0..first / 4).filter_map(|i| u32_at(d, 4 * i)).collect();
        if offs.windows(2).all(|w| w[0] <= w[1]) && offs[offs.len() - 1] <= n {
            let members: Vec<(usize, usize)> = if offs[offs.len() - 1] == n {
                offs.windows(2).map(|w| (w[0], w[1])).collect()
            } else {
                offs.iter().copied().zip(offs.iter().skip(1).copied().chain([n])).collect()
            };
            return Some((Layout::Offsets, clean(members)));
        }
        if first % 8 == 0 {
            let pairs: Vec<(usize, usize)> = (0..first / 8).filter_map(|i| Some((u32_at(d, 8 * i)?, u32_at(d, 8 * i + 4)?))).collect();
            if pairs.windows(2).all(|w| w[0].0 <= w[1].0) && pairs.iter().all(|(o, s)| o + s <= n) {
                return Some((Layout::Pairs, clean(pairs.iter().map(|&(o, s)| (o, o + s)).collect())));
            }
        }
    }
    None
}

/// Du texte : ASCII (97 % de caractères imprimables, retours, tabulations ou zéros, et au moins 30 % de lettres),
/// UTF-16 (90 % d'octets forts à zéro), Shift-JIS (lisible, avec 20 % de kana). Au moins 8 octets.
pub fn text_encoding(d: &[u8]) -> Option<Encoding> {
    if d.len() < 8 {
        return None;
    }
    let printable = d.iter().filter(|&&b| (0x20..0x7f).contains(&b) || matches!(b, 0 | 9 | 10 | 13)).count();
    let letters = d.iter().filter(|b| b.is_ascii_alphabetic()).count();
    // Des tuiles 4 bits (0x33, 0x44...) sont « imprimables » : du vrai texte a des séparateurs et beaucoup de lettres
    // différentes
    let separators = d.iter().filter(|&&b| matches!(b, 0 | 9 | 10 | 13 | 0x20)).count();
    let mut seen = [false; 128];
    for &b in d.iter().filter(|b| b.is_ascii_alphabetic()) {
        seen[b as usize] = true;
    }
    let distinct = seen.iter().filter(|s| **s).count();
    if printable * 100 >= d.len() * 97 && letters * 10 >= d.len() * 3 && separators * 50 >= d.len() && distinct >= 10 {
        return Some(Encoding::Ascii);
    }
    let body = d.strip_prefix(&[0xFF, 0xFE]).unwrap_or(d);
    let units = body.len() / 2;
    if units >= 4 {
        let high_zero = body.chunks_exact(2).filter(|c| c[1] == 0).count();
        let ascii = body.chunks_exact(2).filter(|c| c[1] == 0 && ((0x20..0x7f).contains(&c[0]) || matches!(c[0], 0 | 10 | 13))).count();
        let letters = body.chunks_exact(2).filter(|c| c[1] == 0 && c[0].is_ascii_alphabetic()).count();
        // Un écran brut (n° de tuiles < 256) a aussi ses octets forts à zéro : il faut des lettres variées
        let mut seen = [false; 128];
        for c in body.chunks_exact(2).filter(|c| c[1] == 0 && c[0].is_ascii_alphabetic()) {
            seen[c[0] as usize] = true;
        }
        let spaces = body.chunks_exact(2).filter(|c| c[1] == 0 && matches!(c[0], 0 | 0x20 | 10 | 13)).count();
        if high_zero * 10 >= units * 9 && ascii * 10 >= units * 9 && letters * 10 >= units * 3 && seen.iter().filter(|s| **s).count() >= 10 && spaces * 50 >= units {
            return Some(Encoding::Utf16);
        }
    }
    let trimmed = &d[..d.iter().rposition(|b| *b != 0).map_or(0, |p| p + 1)];
    let (mut chars, mut kana, mut i) = (0usize, 0usize, 0usize);
    while i < trimmed.len() {
        let b = trimmed[i];
        match b {
            0x20..=0x7e | 0 | 9 | 10 | 13 => i += 1,
            // Kana demi-largeur
            0xa1..=0xdf => {
                kana += 1;
                i += 1;
            }
            0x81..=0x9f | 0xe0..=0xfc => {
                let t = *trimmed.get(i + 1)?;
                if !matches!(t, 0x40..=0x7e | 0x80..=0xfc) {
                    return None;
                }
                // Hiragana (82 9F-F1), katakana (83 40-96)
                if (b == 0x82 && (0x9f..=0xf1).contains(&t)) || (b == 0x83 && (0x40..=0x96).contains(&t)) {
                    kana += 1;
                }
                i += 2;
            }
            _ => return None,
        }
        chars += 1;
    }
    // Des tuiles faites des octets 0x82/0x83 ressemblent à des kana : il faut des caractères variés
    let mut distinct: Vec<u16> = trimmed.windows(2).filter(|w| matches!(w[0], 0x82 | 0x83)).map(|w| u16::from_be_bytes([w[0], w[1]])).collect();
    distinct.sort_unstable();
    distinct.dedup();
    if chars >= 4 && kana * 5 >= chars && distinct.len() >= 6 {
        return Some(Encoding::ShiftJis);
    }
    None
}

/// Graphisme brut annoncé par le nom (mots séparés par `_`, `.`, `-`). Les noms du SDK Nitro valent partout dans le
/// nom : `ncg`/`cgx` = tuiles, `ncl`/`pltt` = palette, `nsc` = écran, `nce` = cellules (le dernier trouvé compte :
/// `castle_bg01_pltt_ncl.bin`, `d_2d_mario_ncg.bin`, `face_ncg_datablock.bin`). Les mots courts `chr`, `pal`, `plt`,
/// `scr` seulement en dernier mot avant l'extension (`defaultmap_pal.bin`) : ailleurs `chr` veut souvent dire
/// « personnage » (`chr_back.atm`).
pub fn name_hint(name: &str) -> Option<RawGfx> {
    let name = name.rsplit(['/', '#']).next().unwrap_or(name).to_lowercase();
    let stem = name.split_once('.').map_or(name.as_str(), |(s, _)| s);
    let words: Vec<&str> = stem.split(['_', '-', ' ']).collect();
    let last = words.len().saturating_sub(1);
    words
        .iter()
        .enumerate()
        .filter_map(|(i, word)| match *word {
            "ncg" | "cgx" => Some(RawGfx::Tiles),
            "ncl" | "pltt" => Some(RawGfx::Palette),
            "nsc" => Some(RawGfx::Screen),
            "nce" => Some(RawGfx::Cells),
            "chr" if i == last => Some(RawGfx::Tiles),
            "pal" | "plt" if i == last => Some(RawGfx::Palette),
            "scr" if i == last => Some(RawGfx::Screen),
            _ => None,
        })
        .last()
}

/// Palette brute BGR555 : de 32 à 8 Ko, multiple de 32, aucun bit 15, au moins 3 couleurs différentes. Seule, la
/// règle se trompe souvent (petites tables) : la prendre pour toute une extension d'un jeu (`vote_palette`).
pub fn palette_like(d: &[u8]) -> bool {
    if d.len() < 32 || d.len() > 8192 || d.len() % 32 != 0 {
        return false;
    }
    let colors: Vec<u16> = d.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    if colors.iter().any(|c| c & 0x8000 != 0) {
        return false;
    }
    let mut distinct = colors.clone();
    distinct.sort_unstable();
    distinct.dedup();
    // Des petites valeurs (< 32) n'ont que du rouge : une table de nombres, pas des couleurs. Il faut du vert ou du bleu
    // dans au moins un quart des couleurs non noires
    let lit = colors.iter().filter(|c| **c & 0x7fff != 0).count();
    let green_blue = colors.iter().filter(|c| **c & 0x7fe0 != 0).count();
    distinct.len() >= 3 && green_blue * 4 >= lit
}

/// Vote sur les fichiers d'une même extension d'un jeu : palettes si au moins 3 fichiers et 90 % passent `palette_like`
/// (`.acl` de Naruto, `.clb`, `.ncol` de Beyblade...).
pub fn vote_palette<'a>(files: impl IntoIterator<Item = &'a [u8]>) -> bool {
    let (mut all, mut yes) = (0usize, 0usize);
    for f in files {
        all += 1;
        yes += usize::from(palette_like(f));
    }
    all >= 3 && yes * 10 >= all * 9
}

/// Un morceau est-il « reconnu » (pour juger une table) : fichier connu, texte, ou enveloppe qui en contient un.
fn member_known(d: &[u8], depth: usize) -> bool {
    let g = guess_depth(d, "", depth);
    matches!(g.what, What::Known(_) | What::Text(_) | What::Table(..))
}

/// Les règles dans l'ordre, sur les octets d'un fichier et son nom :
/// 1. signature connue ; 2. enveloppes (`unwrap`, jusqu'à 3) ; 3. table de positions dont la moitié au moins des
/// morceaux (64 premiers) sont reconnus ; 4. nom (`name_hint`) ; 5. texte. Sinon `Unpacked` s'il y avait une
/// compression, `Unknown` sinon.
pub fn guess(d: &[u8], name: &str) -> Guess {
    guess_depth(d, name, 0)
}

fn guess_depth(d: &[u8], name: &str, depth: usize) -> Guess {
    let mut layers = Vec::new();
    let mut inner = d.to_vec();
    while layers.len() < 3 {
        match unwrap(&inner) {
            Some((layer, out)) => {
                layers.push(layer);
                inner = out;
            }
            None => break,
        }
    }
    let what = classify(&inner, name, depth, !layers.is_empty());
    Guess { layers, inner, what }
}

fn classify(d: &[u8], name: &str, depth: usize, unwrapped: bool) -> What {
    let kind = sniff(d);
    if kind != Kind::Other {
        return What::Known(kind);
    }
    if tga(d).is_some() || banner(d).is_some() {
        return What::Image;
    }
    if depth < 2 {
        if let Some((layout, members)) = split_table(d) {
            let sample = &members[..members.len().min(64)];
            let known = sample.iter().filter(|&&(a, b)| member_known(&d[a..b], depth + 1)).count();
            if !sample.is_empty() && known * 2 >= sample.len() {
                return What::Table(layout, members);
            }
        }
    }
    if let Some(gfx) = name_hint(name) {
        return What::Raw(gfx);
    }
    if let Some(enc) = text_encoding(d) {
        return What::Text(enc);
    }
    if unwrapped {
        What::Unpacked
    } else {
        What::Unknown
    }
}

/// Image TGA (formats 1, 2, 3 et leurs versions RLE 9, 10, 11 ; 8, 15/16, 24, 32 bits) : en-tête de 18 octets
/// (type à +2, palette à +3..+8, largeur +12, hauteur +14, bits +16, bit 5 de +17 = haut en premier), identifiant,
/// palette, pixels BGR(A). Trois jeux en ont (`.tga` de Harry Potter, Horsez, ...).
pub fn tga(d: &[u8]) -> Option<nds_nitro::Rgba> {
    let u16_at = |at: usize| d.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]]) as usize);
    let (id_len, cmap_type, kind) = (*d.first()? as usize, *d.get(1)?, *d.get(2)?);
    let (cmap_first, cmap_len, cmap_bits) = (u16_at(3)?, u16_at(5)?, *d.get(7)? as usize);
    let (w, h, bpp, desc) = (u16_at(12)?, u16_at(14)?, *d.get(16)? as usize, *d.get(17)?);
    if !matches!(kind, 1 | 2 | 3 | 9 | 10 | 11) || cmap_type > 1 || w == 0 || h == 0 || w > 2048 || h > 2048 {
        return None;
    }
    if !matches!(bpp, 8 | 15 | 16 | 24 | 32) || (kind & 3 == 1 && (cmap_type != 1 || bpp != 8)) {
        return None;
    }
    let color = |px: &[u8], bits: usize| -> [u8; 4] {
        match bits {
            15 | 16 => {
                let v = u16::from_le_bytes([px[0], px[1]]);
                let ch = |c: u16| ((c & 31) as u32 * 255 / 31) as u8;
                [ch(v >> 10), ch(v >> 5), ch(v), if bits == 16 && v & 0x8000 == 0 { 0 } else { 255 }]
            }
            24 => [px[2], px[1], px[0], 255],
            32 => [px[2], px[1], px[0], px[3]],
            _ => [px[0], px[0], px[0], 255],
        }
    };
    let mut p = 18 + id_len;
    let mut palette = Vec::new();
    if cmap_type == 1 {
        let step = cmap_bits.div_ceil(8);
        if !matches!(cmap_bits, 15 | 16 | 24 | 32) {
            return None;
        }
        for i in 0..cmap_len {
            palette.push(color(d.get(p + i * step..p + (i + 1) * step)?, cmap_bits));
        }
        p += cmap_len * step;
    }
    let step = bpp.div_ceil(8);
    let pixel = |px: &[u8]| -> Option<[u8; 4]> {
        if kind & 3 == 1 {
            palette.get((px[0] as usize).checked_sub(cmap_first)?).copied()
        } else {
            Some(color(px, bpp))
        }
    };
    let mut out: Vec<[u8; 4]> = Vec::with_capacity(w * h);
    if kind < 8 {
        // Sans compression, la taille doit tomber juste (au pied de page TGA 2.0 près)
        if d.len() < p + w * h * step || d.len() > p + w * h * step + 4096 {
            return None;
        }
        for i in 0..w * h {
            out.push(pixel(d.get(p + i * step..p + (i + 1) * step)?)?);
        }
    } else {
        while out.len() < w * h {
            let head = *d.get(p)? as usize;
            p += 1;
            let n = (head & 0x7f) + 1;
            if head & 0x80 != 0 {
                let c = pixel(d.get(p..p + step)?)?;
                p += step;
                out.extend(std::iter::repeat_n(c, n.min(w * h - out.len())));
            } else {
                for _ in 0..n.min(w * h - out.len()) {
                    out.push(pixel(d.get(p..p + step)?)?);
                    p += step;
                }
            }
        }
    }
    let mut data = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let row = if desc & 0x20 != 0 { y } else { h - 1 - y };
        for c in &out[row * w..row * w + w] {
            data.extend_from_slice(c);
        }
    }
    Some(nds_nitro::Rgba { width: w as u32, height: h as u32, data })
}

/// Bannière DS (`banner.bnr`, `icon.bnr` : la même que dans l'en-tête de la rom) : version u16 (1, 2, 3, 0x103), icône
/// 32x32 en tuiles 4 bits à 0x20, palette de 16 couleurs à 0x220, titres en UTF-16 (6 x 256 octets) à 0x240.
pub fn banner(d: &[u8]) -> Option<(nds_nitro::Rgba, Vec<String>)> {
    let version = u16::from_le_bytes([*d.first()?, *d.get(1)?]);
    if !matches!(version, 1 | 2 | 3 | 0x103) || d.len() < 0x840 {
        return None;
    }
    // CRC-16 (polynôme 0xA001, départ 0xFFFF) des octets 0x20..0x840, écrit à +2
    let mut crc: u16 = 0xffff;
    for &b in &d[0x20..0x840] {
        crc ^= b as u16;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xa001 } else { crc >> 1 };
        }
    }
    if crc != u16::from_le_bytes([d[2], d[3]]) {
        return None;
    }
    let pal: Vec<[u8; 4]> = d[0x220..0x240]
        .chunks_exact(2)
        .enumerate()
        .map(|(i, c)| {
            let v = u16::from_le_bytes([c[0], c[1]]);
            let ch = |x: u16| ((x & 31) as u32 * 255 / 31) as u8;
            [ch(v), ch(v >> 5), ch(v >> 10), if i == 0 { 0 } else { 255 }]
        })
        .collect();
    let mut data = vec![0u8; 32 * 32 * 4];
    for (i, b) in d[0x20..0x220].iter().enumerate() {
        let (tile, within) = (i / 32, i % 32);
        let (tx, ty) = (tile % 4, tile / 4);
        let (y, x) = (ty * 8 + within / 4, tx * 8 + (within % 4) * 2);
        for (k, c) in [b & 15, b >> 4].into_iter().enumerate() {
            let at = (y * 32 + x + k) * 4;
            data[at..at + 4].copy_from_slice(&pal[c as usize]);
        }
    }
    let titles = d[0x240..0x840]
        .chunks_exact(0x100)
        .map(|t| {
            let units: Vec<u16> = t.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|u| *u != 0).collect();
            String::from_utf16_lossy(&units).replace('\n', " / ")
        })
        .collect();
    Some((nds_nitro::Rgba { width: 32, height: 32, data }, titles))
}

/// Un fichier rangé dans un zip.
#[derive(Clone, Debug)]
pub struct ZipMember {
    pub name: String,
    /// Ses octets dans le zip (compressés s'il l'est).
    pub start: usize,
    pub end: usize,
    /// Compressé par « deflate » (méthode 8) ; sinon rangé tel quel (méthode 0).
    pub deflated: bool,
    /// Taille une fois décompressé.
    pub size: usize,
}

/// Les fichiers d'un zip, lus dans son répertoire de fin (`PK 05 06`) puis l'en-tête local de chacun (`PK 03 04`,
/// 30 octets + nom + extra) qui dit où commencent ses octets. Seules les méthodes 0 (rangé) et 8 (deflate) sont
/// gardées. `vfsflat.zip` de Code Lyoko : 7 706 fichiers Nitro aux noms hachés.
pub fn zip_members(d: &[u8]) -> Vec<ZipMember> {
    let u16_at = |at: usize| d.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]]) as usize);
    let Some(end) = d.windows(4).rposition(|w| w == b"PK\x05\x06") else { return Vec::new() };
    let count = u16_at(end + 10).unwrap_or(0);
    let Some(mut at) = u32_at(d, end + 16) else { return Vec::new() };
    let mut out = Vec::new();
    for _ in 0..count {
        if d.get(at..at + 4) != Some(b"PK\x01\x02") {
            break;
        }
        let (Some(method), Some(csize), Some(size), Some(names), Some(extra), Some(comment), Some(local)) =
            (u16_at(at + 10), u32_at(d, at + 20), u32_at(d, at + 24), u16_at(at + 28), u16_at(at + 30), u16_at(at + 32), u32_at(d, at + 42))
        else {
            break;
        };
        let Some(name) = d.get(at + 46..at + 46 + names) else { break };
        let name = String::from_utf8_lossy(name).into_owned();
        at += 46 + names + extra + comment;
        if d.get(local..local + 4) != Some(b"PK\x03\x04") || name.ends_with('/') || !matches!(method, 0 | 8) {
            continue;
        }
        let (Some(lnames), Some(lextra)) = (u16_at(local + 26), u16_at(local + 28)) else { continue };
        let start = local + 30 + lnames + lextra;
        if start + csize > d.len() {
            continue;
        }
        out.push(ZipMember { name, start, end: start + csize, deflated: method == 8, size });
    }
    out
}

/// Décompresse des octets « deflate » bruts (sans en-tête zlib), comme dans un zip.
pub fn inflate(d: &[u8]) -> Option<Vec<u8>> {
    miniz_oxide::inflate::decompress_to_vec_with_limit(d, MAX_OUT).ok()
}
