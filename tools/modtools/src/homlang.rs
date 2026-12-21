//! Langues que Heroes of Mana n'a jamais eues (chinois, coréen, arabe, russe...) : leurs lettres en plus dans la police
//! (`<langue>/police.txt`) et la mise en forme de l'arabe et de l'hébreu (formes des lettres, sens de lecture). Même
//! travail que `mod-langue/outils/hom_langues.py` du dépôt des mods, qui fabrique les `police.txt`.

use std::collections::HashMap;

/// Une unité ajoutée (une lettre, ou une grappe : syllabe thaïe, devanagari... dessinée d'un bloc) : ses glyphes du jeu,
/// un seul en général, plusieurs si elle dépasse 15 pixels ; chacun avec son code, sa largeur et son dessin 16x16 (une
/// couleur 0-15 par pixel).
pub struct Letter {
    pub codes: Vec<u16>,
    pub widths: Vec<u8>,
    pub glyphs: Vec<[[u8; 16]; 16]>,
}

/// Lit un `police.txt` : `code(s)<TAB>U+XXXX(+YYYY...)<TAB>largeur(s)<TAB>unité<TAB>glyphe(s)`, plusieurs glyphes séparés
/// par des virgules ; glyphe = 64 chiffres hexa (1 bit par pixel, couleur 1) ou 256 (une couleur par pixel).
pub fn parse_police(text: &str) -> Result<HashMap<String, Letter>, String> {
    let mut out = HashMap::new();
    for (n, line) in text.trim_start_matches('\u{FEFF}').lines().enumerate() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let bad = || format!("police.txt ligne {} illisible", n + 1);
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 5 {
            return Err(bad());
        }
        let codes: Vec<u16> = f[0].split(',').map(|c| u16::from_str_radix(c, 16).ok().filter(|c| (0x5C..0x1000).contains(c))).collect::<Option<_>>().ok_or_else(|| format!("police.txt ligne {} : code hors de 005C..0FFF", n + 1))?;
        let unit: String = f[1].strip_prefix("U+").ok_or_else(bad)?.split('+').map(|h| u32::from_str_radix(h, 16).ok().and_then(char::from_u32)).collect::<Option<_>>().ok_or_else(bad)?;
        let widths: Vec<u8> = f[2].split(',').map(|w| w.parse::<u8>().ok().map(|w| w.min(15))).collect::<Option<_>>().ok_or_else(bad)?;
        let mut glyphs = Vec::new();
        for piece in f[4].split(',') {
            let digits: Vec<u8> = piece.chars().map(|c| c.to_digit(16).map(|v| v as u8)).collect::<Option<_>>().ok_or_else(bad)?;
            let mut glyph = [[0u8; 16]; 16];
            match digits.len() {
                64 => {
                    for (y, row) in glyph.iter_mut().enumerate() {
                        let bits = digits[4 * y..4 * y + 4].iter().fold(0u16, |a, &d| a << 4 | d as u16);
                        for (x, px) in row.iter_mut().enumerate() {
                            *px = (bits >> (15 - x) & 1) as u8;
                        }
                    }
                }
                256 => {
                    for (y, row) in glyph.iter_mut().enumerate() {
                        row.copy_from_slice(&digits[16 * y..16 * y + 16]);
                    }
                }
                _ => return Err(bad()),
            }
            glyphs.push(glyph);
        }
        if unit.is_empty() || codes.len() != widths.len() || codes.len() != glyphs.len() {
            return Err(bad());
        }
        out.insert(unit, Letter { codes, widths, glyphs });
    }
    Ok(out)
}

/// La police d'une langue : celle de `base` (police 5/13 du jeu), portée à 0x1000 glyphes, avec ses lettres en plus.
pub fn build_font(d: &[u8], base: usize, letters: &HashMap<String, Letter>) -> Option<Vec<u8>> {
    let word = |i: usize| -> Option<usize> { Some(u32::from_le_bytes(d.get(base + 4 * i..base + 4 * i + 4)?.try_into().ok()?) as usize) };
    let (n_old, goff, ncodes, woff, npal, poff) = (word(0)?, word(1)?, word(2)?, word(3)?, word(4)?, word(5)?);
    const N: usize = 0x1000;
    if n_old > N || ncodes > N {
        return None;
    }
    let mut data = d.get(base + goff..base + goff + n_old * 0x80)?.to_vec();
    let empty = d.get(base + goff + 0x5B * 0x80..base + goff + 0x5C * 0x80)?.to_vec();
    for _ in n_old..N {
        data.extend(&empty);
    }
    let mut widths = d.get(base + woff..base + woff + ncodes.div_ceil(2))?.to_vec();
    widths.resize(N / 2, 0);
    for l in letters.values() {
        for ((&code, &width), glyph) in l.codes.iter().zip(&l.widths).zip(&l.glyphs) {
            let code = code as usize;
            let cell = &mut data[code * 0x80..(code + 1) * 0x80];
            cell.fill(0);
            for (y, row) in glyph.iter().enumerate() {
                for (x, &v) in row.iter().enumerate() {
                    let o = ((x / 8) * 2 + y / 8) * 32 + (y % 8) * 4 + (x % 8) / 2;
                    cell[o] |= (v & 15) << (4 * (x & 1));
                }
            }
            let shift = 4 * (code & 1);
            widths[code / 2] = (widths[code / 2] & !(0xF << shift)) | (width & 15) << shift;
        }
    }
    let pal = d.get(base + poff..base + poff + npal * 0x20)?;
    let mut out = Vec::new();
    for v in [N, 0x18, N, 0x18 + data.len() + pal.len(), npal, 0x18 + data.len()] {
        out.extend((v as u32).to_le_bytes());
    }
    out.extend(data);
    out.extend(pal);
    out.extend(widths);
    Some(out)
}

// --------------------------------------------------------------------------------------------
//  Arabe et hébreu : le jeu dessine de gauche à droite, lettre par lettre
// --------------------------------------------------------------------------------------------

/// Les langues qui se lisent de droite à gauche.
pub fn right_to_left(language: &str) -> bool {
    matches!(language, "ar" | "he")
}

/// Formes de présentation : (isolée, finale, initiale, médiane), Unicode FE80-FEFC.
fn arabic_forms(c: char) -> Option<(char, Option<char>, Option<char>, Option<char>)> {
    let (base, kind) = match c as u32 {
        0x0621 => (0xFE80, 0),
        0x0622 => (0xFE81, 1),
        0x0623 => (0xFE83, 1),
        0x0624 => (0xFE85, 1),
        0x0625 => (0xFE87, 1),
        0x0626 => (0xFE89, 2),
        0x0627 => (0xFE8D, 1),
        0x0628 => (0xFE8F, 2),
        0x0629 => (0xFE93, 1),
        0x062A => (0xFE95, 2),
        0x062B => (0xFE99, 2),
        0x062C => (0xFE9D, 2),
        0x062D => (0xFEA1, 2),
        0x062E => (0xFEA5, 2),
        0x062F => (0xFEA9, 1),
        0x0630 => (0xFEAB, 1),
        0x0631 => (0xFEAD, 1),
        0x0632 => (0xFEAF, 1),
        0x0633 => (0xFEB1, 2),
        0x0634 => (0xFEB5, 2),
        0x0635 => (0xFEB9, 2),
        0x0636 => (0xFEBD, 2),
        0x0637 => (0xFEC1, 2),
        0x0638 => (0xFEC5, 2),
        0x0639 => (0xFEC9, 2),
        0x063A => (0xFECD, 2),
        0x0640 => return Some((c, Some(c), Some(c), Some(c))),
        0x0641 => (0xFED1, 2),
        0x0642 => (0xFED5, 2),
        0x0643 => (0xFED9, 2),
        0x0644 => (0xFEDD, 2),
        0x0645 => (0xFEE1, 2),
        0x0646 => (0xFEE5, 2),
        0x0647 => (0xFEE9, 2),
        0x0648 => (0xFEED, 1),
        0x0649 => (0xFEEF, 1),
        0x064A => (0xFEF1, 2),
        _ => return None,
    };
    let at = |i: u32| char::from_u32(base + i);
    Some(match kind {
        0 => (at(0)?, None, None, None),
        1 => (at(0)?, at(1), None, None),
        _ => (at(0)?, at(1), at(2), at(3)),
    })
}

fn joins_next(c: char) -> bool {
    arabic_forms(c).is_some_and(|f| f.2.is_some())
}

fn joins_previous(c: char) -> bool {
    arabic_forms(c).is_some_and(|f| f.1.is_some())
}

fn lam_alef(c: char) -> Option<char> {
    match c {
        '\u{0622}' => Some('\u{FEF5}'),
        '\u{0623}' => Some('\u{FEF7}'),
        '\u{0625}' => Some('\u{FEF9}'),
        '\u{0627}' => Some('\u{FEFB}'),
        _ => None,
    }
}

/// Les lettres arabes dans leur forme selon leurs voisines (voyelles courtes arabes et points-voyelles hébreux retirés,
/// lam-alif liés).
pub fn shape_arabic(s: &str) -> String {
    let s: Vec<char> = s.chars().filter(|c| !matches!(*c as u32, 0x064B..=0x0652 | 0x0670 | 0x0591..=0x05BD | 0x05BF | 0x05C1 | 0x05C2 | 0x05C4 | 0x05C5 | 0x05C7)).collect();
    let mut out = String::new();
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        let link_prev = i > 0 && joins_next(s[i - 1]) && arabic_forms(c).is_some();
        if c == '\u{0644}' {
            if let Some(lig) = s.get(i + 1).and_then(|&n| lam_alef(n)) {
                out.push(if link_prev { char::from_u32(lig as u32 + 1).unwrap_or(lig) } else { lig });
                i += 2;
                continue;
            }
        }
        let Some((iso, fin, ini, med)) = arabic_forms(c) else {
            out.push(c);
            i += 1;
            continue;
        };
        let link_next = ini.is_some() && s.get(i + 1).is_some_and(|&n| joins_previous(n));
        out.push(match (link_prev, link_next) {
            (true, true) => med.unwrap_or(iso),
            (true, false) => fin.unwrap_or(iso),
            (false, true) => ini.unwrap_or(iso),
            _ => iso,
        });
        i += 1;
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Dir {
    L,
    R,
    N,
}

fn strong(c: char) -> Dir {
    let o = c as u32;
    if (0x590..0x900).contains(&o) || (0xFB1D..0xFE00).contains(&o) || (0xFE70..0xFF00).contains(&o) {
        Dir::R
    } else if c.is_alphanumeric() {
        Dir::L
    } else {
        Dir::N
    }
}

fn mirror(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        _ => c,
    }
}

/// Un bout de ligne sans commande, dans l'ordre où le jeu le dessine (phrase de droite à gauche, nombres et mots latins
/// gardés de gauche à droite).
pub fn visual_rtl(s: &str) -> String {
    let mut runs: Vec<(Dir, Vec<char>)> = Vec::new();
    for c in s.chars() {
        let d = strong(c);
        match runs.last_mut() {
            Some((last, chars)) if *last == d => chars.push(c),
            _ => runs.push((d, vec![c])),
        }
    }
    let dirs: Vec<Dir> = runs.iter().map(|r| r.0).collect();
    for (i, run) in runs.iter_mut().enumerate() {
        if run.0 == Dir::N {
            let before = if i > 0 { dirs[i - 1] } else { Dir::R };
            let after = dirs.get(i + 1).copied().unwrap_or(Dir::R);
            run.0 = if before == Dir::L && after == Dir::L { Dir::L } else { Dir::R };
        }
    }
    let mut merged: Vec<(Dir, Vec<char>)> = Vec::new();
    for (d, chars) in runs {
        match merged.last_mut() {
            Some((last, prev)) if *last == d => prev.extend(chars),
            _ => merged.push((d, chars)),
        }
    }
    let mut out = String::new();
    for (d, chars) in merged.into_iter().rev() {
        if d == Dir::R {
            out.extend(chars.into_iter().rev().map(mirror));
        } else {
            out.extend(chars);
        }
    }
    out
}

/// Le texte d'un message tel que le jeu doit le recevoir : pour l'arabe et l'hébreu, chaque morceau entre deux commandes
/// (`\n`, `{..}`) mis en forme et retourné. Les autres langues ne changent pas.
pub fn for_game(t: &str, language: &str) -> String {
    if !right_to_left(language) {
        return t.to_string();
    }
    let mut out = String::new();
    let mut piece = String::new();
    let mut rest = t;
    let flush = |piece: &mut String, out: &mut String| {
        if !piece.is_empty() {
            out.push_str(&visual_rtl(&shape_arabic(piece)));
            piece.clear();
        }
    };
    while let Some(c) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("\\n") {
            flush(&mut piece, &mut out);
            out.push_str("\\n");
            rest = after;
        } else if c == '{' {
            if let Some(end) = rest.find('}') {
                flush(&mut piece, &mut out);
                out.push_str(&rest[..=end]);
                rest = &rest[end + 1..];
            } else {
                piece.push(c);
                rest = &rest[1..];
            }
        } else {
            piece.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    flush(&mut piece, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arabic_is_shaped_and_reversed_between_commands() {
        // « سلام » : sin initiale, lam médiane, alif finale (lam-alif lié), mim isolée ; puis retourné
        let shown = for_game("{EC} سلام\\n 12 ب", "ar");
        assert_eq!(shown, "{EC}\u{FEE1}\u{FEFC}\u{FEB3} \\n\u{FE8F} 12 ");
        assert_eq!(for_game("Bonjour {EC}", "fr"), "Bonjour {EC}");
    }

    #[test]
    fn police_lines_are_read() {
        let one = "0000".repeat(15) + "8001";
        let text = format!("# x\n0900\tU+4E2D\t12\t中\t{one}\n");
        let text = text + &format!("0901,0902\tU+0E2A+0E35\t15,3\tสี\t{one},{}\n", "1".repeat(256));
        let p = parse_police(&text).unwrap();
        let l = &p["中"];
        assert_eq!((l.codes[0], l.widths[0], l.glyphs[0][15][0], l.glyphs[0][15][15], l.glyphs[0][15][1]), (0x900, 12, 1, 1, 0));
        let g = &p["สี"];
        assert_eq!((g.codes.clone(), g.widths.clone(), g.glyphs[1][3][3]), (vec![0x901, 0x902], vec![15, 3], 1));
    }
}
