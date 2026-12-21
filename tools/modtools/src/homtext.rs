//! Les textes de Heroes of Mana (`AHE?`), rangés dans `data/skana.dat` : export en `.txt` et retour dans l'archive.
//!
//! `skana.dat` est une archive `ANAG` : un arbre de tables de positions absolues (nombre, puis une position par enfant et une de fin).
//! Le jeu choisit la branche de sa langue (`changePosNoForOverSea`) : interface 4/2, messages 4/3, scènes 8/1, chacune avec 7 langues.
//! Dans la rom européenne les 7 pointent vers le même anglais. Les textes sont des banques `ANAD` : nombre, positions sur 3 octets,
//! chaînes. Une chaîne : un glyphe sur 2 octets (poids fort < 0x10), sinon une commande d'un octet (`E0` ligne, `E2` page...) ;
//! `ED` et `EE` prennent un octet de plus.
//!
//! Au retour, la branche anglaise est recopiée à la fin de l'archive avec les nouveaux textes, et les 7 langues pointent dessus :
//! rien d'autre ne bouge, les vidéos restent où elles sont. Le même format que `mod-langue/outils/hom_textes.py` du dépôt de mods.
//!
//! Un `.txt` : une ligne par message, `numéro<TAB>texte`, `\n` pour aller à la ligne, `{E2}` page suivante, `{ED:05}` commande à
//! paramètre, `{EC}` commande d'un octet, `{G:07EB}` glyphe sans lettre.

use std::collections::{BTreeMap, HashMap};

const BRANCHES: [(&str, [usize; 2]); 3] = [("interface", [4, 2]), ("messages", [4, 3]), ("scenes", [8, 1])];
const ENGLISH: usize = 1;
/// Les emplacements des langues, ceux de la langue de la console DS : un dossier `fr/`, `de/`... à côté des banques
/// ne change que l'emplacement de sa langue. La version européenne fixe la sienne à l'anglais : le mod langue la remet.
/// Au-delà de 5, des langues que le jeu n'a jamais eues (6 chinois et 7 coréen comme la console DSi) : le noeud de langue
/// s'allonge (le jeu prend l'emplacement 0 pour un numéro trop grand) et `<langue>/police.txt` ajoute ses lettres à la
/// police 5/13 de cet emplacement (`homlang`). Même table que `hom_langues.SLOTS` et le script du mod langue.
pub const LANGUAGES: [(&str, usize); 22] = [
    ("ja", 0), ("en", 1), ("fr", 2), ("de", 3), ("it", 4), ("es", 5), ("zh", 6), ("ko", 7), ("ar", 8), ("ru", 9), ("he", 10),
    ("zh-hant", 11), ("pl", 12), ("tr", 13), ("vi", 14), ("pt", 15), ("uk", 16), ("el", 17), ("th", 18), ("hi", 19),
    ("bn", 20), ("ta", 21),
];
const FONT: [usize; 2] = [5, 13];
/// Le fichier des lettres en plus d'une langue, dans son dossier
pub const POLICE: &str = "police.txt";
const NEW_LINE: u8 = 0xE0;

fn rd(d: &[u8], at: usize) -> Option<usize> {
    d.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

fn node_at(d: &[u8], path: &[usize]) -> Option<usize> {
    let mut node = rd(d, 4 + 4 * path[0])?;
    for &i in &path[1..] {
        node = child(d, node, i)?;
    }
    Some(node)
}

fn child(d: &[u8], node: usize, i: usize) -> Option<usize> {
    let n = rd(d, node)?;
    if i >= n {
        return None;
    }
    rd(d, node + 4 + 4 * i).filter(|&at| at < d.len())
}

fn children(d: &[u8], node: usize) -> Option<Vec<usize>> {
    let n = rd(d, node)?;
    if n == 0 || n > 0x10000 {
        return None;
    }
    (0..n).map(|i| child(d, node, i)).collect()
}

fn is_bank(d: &[u8], at: usize) -> bool {
    d.get(at..at + 4) == Some(b"ANAD")
}

/// Chaque banque sous un noeud, une seule fois, avec son chemin.
fn walk_banks(d: &[u8], node: usize, path: &mut Vec<usize>, seen: &mut Vec<usize>, out: &mut Vec<(Vec<usize>, usize)>, depth: usize) -> Option<()> {
    if is_bank(d, node) {
        if !seen.contains(&node) {
            seen.push(node);
            out.push((path.clone(), node));
        }
        return Some(());
    }
    if depth > 6 {
        return None;
    }
    for (i, c) in children(d, node)?.into_iter().enumerate() {
        path.push(i);
        walk_banks(d, c, path, seen, out, depth + 1)?;
        path.pop();
    }
    Some(())
}

fn bank_file(branch: &str, path: &[usize]) -> String {
    let name: Vec<String> = path.iter().map(|i| format!("{i:02}")).collect();
    format!("{branch}/{}.txt", if name.is_empty() { "00".to_string() } else { name.join("-") })
}

fn english_root(d: &[u8], branch: [usize; 2]) -> Option<usize> {
    child(d, node_at(d, &branch)?, ENGLISH)
}

fn read_bank(d: &[u8], b: usize) -> Option<(Vec<Vec<u8>>, [u8; 4])> {
    let n = rd(d, b + 8)?;
    let offset = |i: usize| d.get(b + 0xC + 3 * i..b + 0xF + 3 * i).map(|x| x[0] as usize | (x[1] as usize) << 8 | (x[2] as usize) << 16);
    let mut strings = Vec::with_capacity(n);
    for i in 0..n {
        strings.push(d.get(b + offset(i)?..b + offset(i + 1)?)?.to_vec());
    }
    Some((strings, d[b + 4..b + 8].try_into().ok()?))
}

fn write_bank(strings: &[Vec<u8>], word4: [u8; 4]) -> Vec<u8> {
    let head = (0xC + 3 * (strings.len() + 1) + 3) & !3;
    let mut out = b"ANAD".to_vec();
    out.extend(word4);
    out.extend((strings.len() as u32).to_le_bytes());
    let mut at = head;
    for s in strings.iter().map(Some).chain([None]) {
        out.extend(&(at as u32).to_le_bytes()[..3]);
        at += s.map_or(0, |s| s.len());
    }
    out.resize(head, 0);
    for s in strings {
        out.extend(s);
    }
    while out.len() % 4 != 0 {
        out.push(0);
    }
    out
}

// --------------------------------------------------------------------------------------------
//  Glyphes : la police 5/13 du jeu, la même pour toutes les langues
// --------------------------------------------------------------------------------------------

struct Font {
    glyph: HashMap<u16, char>,
    code: HashMap<char, u16>,
}

fn font() -> Font {
    let mut glyph: Vec<(u16, char)> = vec![
        (0x00, ' '), (0x01, ','), (0x02, '.'), (0x03, '·'), (0x04, ':'), (0x05, '?'), (0x06, '!'), (0x07, '★'), (0x09, '/'), (0x0A, '~'),
        (0x0B, '-'), (0x0D, '"'), (0x0E, '('), (0x0F, ')'), (0x12, '['), (0x13, ']'), (0x14, '『'), (0x15, '』'), (0x16, '–'), (0x17, '<'),
        (0x18, '>'), (0x19, '&'), (0x1A, '%'), (0x1C, '♪'), (0x7EA, '%'), (0x7EB, '\''),
    ];
    glyph.extend((0..10).map(|i| (0x1D + i as u16, char::from(b'0' + i))));
    glyph.extend((0..26).map(|i| (0x27 + i as u16, char::from(b'A' + i))));
    glyph.extend((0..26).map(|i| (0x41 + i as u16, char::from(b'a' + i))));
    glyph.extend("€„…‰‘’“”™›œ¡¢§¨©®×±·".chars().enumerate().map(|(i, c)| (0x600 + i as u16, c)));
    // ¿ À ... Ý dans l'ordre Latin-1 à partir de 0x614 ; la police n'a pas de Þ, ß à ÿ reculent d'un glyphe
    glyph.extend((0xBFu32..0xDE).map(|c| (0x555 + c as u16, char::from_u32(c).unwrap_or(' '))));
    glyph.extend((0xDFu32..0x100).map(|c| (0x554 + c as u16, char::from_u32(c).unwrap_or(' '))));
    // Une lettre qui a plusieurs glyphes prend le plus petit, sauf ceux que l'anglais utilise
    let mut code = HashMap::new();
    let mut sorted = glyph.clone();
    sorted.sort_by_key(|(g, _)| std::cmp::Reverse(*g));
    for (g, c) in sorted {
        code.insert(c, g);
    }
    code.insert('%', 0x7EA);
    code.insert('\'', 0x7EB);
    code.insert('-', 0x0B);
    let mut glyph: HashMap<u16, char> = glyph.into_iter().collect();
    glyph.insert(0x603, 'Œ');
    code.insert('Œ', 0x603);
    Font { glyph, code }
}

fn decode(font: &Font, s: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if c < 0x10 && i + 1 < s.len() {
            let g = (c as u16) << 8 | s[i + 1] as u16;
            match font.glyph.get(&g) {
                Some(&ch) if !"{}\\".contains(ch) && font.code.get(&ch) == Some(&g) => out.push(ch),
                _ => out.push_str(&format!("{{G:{g:04X}}}")),
            }
            i += 2;
        } else if c == NEW_LINE {
            out.push_str("\\n");
            i += 1;
        } else if (c == 0xED || c == 0xEE) && i + 1 < s.len() {
            out.push_str(&format!("{{{c:02X}:{:02X}}}", s[i + 1]));
            i += 2;
        } else {
            out.push_str(&format!("{{{c:02X}}}"));
            i += 1;
        }
    }
    out
}

/// `extra` : les unités qu'une langue ajoute (`homlang`) ; une grappe de plusieurs caractères passe avant ses lettres,
/// la plus longue qui commence ici.
fn encode(font: &Font, t: &str, extra: &HashMap<String, Vec<u16>>) -> Result<Vec<u8>, String> {
    let longest = extra.keys().map(|k| k.chars().count()).max().unwrap_or(1);
    let mut out = Vec::new();
    let mut rest = t;
    let hex = |s: &str| u16::from_str_radix(s, 16).map_err(|_| format!("commande illisible : {{{s}}}"));
    while let Some(c) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("\\n") {
            out.push(NEW_LINE);
            rest = after;
        } else if c == '{' {
            let end = rest.find('}').ok_or_else(|| format!("accolade non fermee : {t}"))?;
            let command = &rest[1..end];
            if let Some(g) = command.strip_prefix("G:") {
                out.extend(hex(g)?.to_be_bytes());
            } else if let Some((a, b)) = command.split_once(':') {
                out.push(hex(a)? as u8);
                out.push(hex(b)? as u8);
            } else {
                out.push(hex(command)? as u8);
            }
            rest = &rest[end + 1..];
        } else {
            let ends: Vec<usize> = rest.char_indices().map(|(i, ch)| i + ch.len_utf8()).take(longest).collect();
            let cluster = ends.iter().skip(1).rev().find_map(|&end| extra.get(&rest[..end]).map(|codes| (end, codes.clone())));
            let (end, codes) = match cluster {
                Some(found) => found,
                None => {
                    let single = font.code.get(&c).map(|g| vec![*g]).or_else(|| extra.get(&rest[..c.len_utf8()]).cloned());
                    (c.len_utf8(), single.ok_or_else(|| format!("lettre absente de la police : {c:?}"))?)
                }
            };
            for g in codes {
                out.extend(g.to_be_bytes());
            }
            rest = &rest[end..];
        }
    }
    Ok(out)
}

fn parse_txt(text: &str) -> BTreeMap<usize, String> {
    text.trim_start_matches('\u{FEFF}')
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let (k, t) = l.split_once('\t')?;
            Some((k.trim().parse().ok()?, t.trim_end_matches('\r').to_string()))
        })
        .collect()
}

// --------------------------------------------------------------------------------------------
//  Export et retour
// --------------------------------------------------------------------------------------------

fn all_banks(d: &[u8]) -> Option<Vec<(&'static str, Vec<usize>, usize)>> {
    let mut out = Vec::new();
    for (name, branch) in BRANCHES {
        let (mut found, mut seen) = (Vec::new(), Vec::new());
        walk_banks(d, english_root(d, branch)?, &mut Vec::new(), &mut seen, &mut found, 0)?;
        out.extend(found.into_iter().map(|(path, b)| (name, path, b)));
    }
    Some(out)
}

/// Les textes d'un `skana.dat`, un `.txt` par banque ; rien si ce n'est pas l'archive de Heroes of Mana.
pub fn export(d: &[u8]) -> Vec<(String, String)> {
    if d.get(..4) != Some(b"ANAG") {
        return Vec::new();
    }
    let font = font();
    let Some(banks) = all_banks(d) else { return Vec::new() };
    let mut out = Vec::new();
    for (branch, path, b) in banks {
        let Some((strings, _)) = read_bank(d, b) else { return Vec::new() };
        let lines: String = strings.iter().enumerate().filter(|(_, s)| !s.is_empty()).map(|(k, s)| format!("{k}\t{}\n", decode(&font, s))).collect();
        out.push((bank_file(branch, &path), lines));
    }
    out
}

/// L'archive avec ces textes (chemin de banque -> contenu du `.txt`) : chaque branche touchée est recopiée à la fin, ses 7 langues dessus.
/// `files` : `<branche>/<banque>` remplace l'anglais pour toutes les langues ; `<langue>/<branche>/<banque>` ne vaut que
/// pour l'emplacement de cette langue (`LANGUAGES`).
pub fn import(d: &[u8], files: &BTreeMap<String, String>) -> Result<Vec<u8>, String> {
    let font = font();
    let mut d = d.to_vec();
    let mut by_language: BTreeMap<&str, BTreeMap<String, String>> = BTreeMap::new();
    let mut common = BTreeMap::new();
    for (name, text) in files {
        match name.split_once('/').and_then(|(head, rest)| LANGUAGES.iter().find(|(code, _)| *code == head).map(|(code, _)| (*code, rest))) {
            Some((code, rest)) => {
                by_language.entry(code).or_default().insert(rest.to_string(), text.clone());
            }
            None => {
                common.insert(name.clone(), text.clone());
            }
        }
    }
    // Les lettres en plus de chaque langue, et le code de chacune
    let mut letters = BTreeMap::new();
    for (code, set) in &by_language {
        if let Some(text) = set.get(POLICE) {
            letters.insert(*code, crate::homlang::parse_police(text).map_err(|e| format!("{code}/{e}"))?);
        }
    }
    let no_extra = HashMap::new();
    let touches = |set: &BTreeMap<String, String>, name: &str| set.keys().any(|f| f.starts_with(&format!("{name}/")));
    for (name, branch) in BRANCHES {
        let lang_node = node_at(&d, &branch).ok_or("skana.dat inattendu")?;
        let languages = rd(&d, lang_node).ok_or("skana.dat inattendu")?;
        let old_root = child(&d, lang_node, ENGLISH).ok_or("skana.dat inattendu")?;
        let mut root = old_root;
        if touches(&common, name) {
            let text = Text { font: &font, extra: &no_extra, language: "" };
            root = copy(&mut d, old_root, &mut Vec::new(), name, &common, &text, &mut HashMap::new(), 0)?.0;
            for lang in 0..languages {
                if child(&d, lang_node, lang) == Some(old_root) {
                    let at = lang_node + 4 + 4 * lang;
                    d[at..at + 4].copy_from_slice(&(root as u32).to_le_bytes());
                }
            }
        }
        for (code, set) in &by_language {
            let slot = LANGUAGES.iter().find(|(c, _)| c == code).map_or(usize::MAX, |(_, n)| *n);
            if !touches(set, name) {
                continue;
            }
            let extra: HashMap<String, Vec<u16>> = letters.get(code).map(|l| l.iter().map(|(u, l)| (u.clone(), l.codes.clone())).collect()).unwrap_or_default();
            let text = Text { font: &font, extra: &extra, language: code };
            let own = copy(&mut d, root, &mut Vec::new(), name, set, &text, &mut HashMap::new(), 0)?.0;
            set_slot(&mut d, &branch, slot, own)?;
        }
    }
    if !letters.is_empty() {
        let fonts = node_at(&d, &FONT).ok_or("skana.dat inattendu")?;
        let base = child(&d, fonts, ENGLISH).ok_or("skana.dat inattendu")?;
        for (code, set) in &letters {
            let slot = LANGUAGES.iter().find(|(c, _)| c == code).map_or(usize::MAX, |(_, n)| *n);
            let built = crate::homlang::build_font(&d, base, set).ok_or("police du jeu illisible")?;
            align(&mut d);
            let start = d.len();
            d.extend(built);
            set_slot(&mut d, &FONT, slot, start)?;
        }
    }
    Ok(d)
}

/// Fait pointer l'emplacement `slot` du noeud de langue `path` sur `target` ; un noeud trop court est recopié plus long
/// à la fin de l'archive, les emplacements en plus sur l'anglais.
fn set_slot(d: &mut Vec<u8>, path: &[usize], slot: usize, target: usize) -> Result<(), String> {
    let node = node_at(d, path).ok_or("skana.dat inattendu")?;
    let mut kids = children(d, node).ok_or("skana.dat inattendu")?;
    if slot < kids.len() {
        let at = node + 4 + 4 * slot;
        d[at..at + 4].copy_from_slice(&(target as u32).to_le_bytes());
        return Ok(());
    }
    if slot > 64 {
        return Err("emplacement de langue trop grand".into());
    }
    let english = *kids.get(ENGLISH).ok_or("skana.dat inattendu")?;
    kids.resize(slot + 1, english);
    kids[slot] = target;
    align(d);
    let start = d.len();
    d.extend((kids.len() as u32).to_le_bytes());
    for k in &kids {
        d.extend((*k as u32).to_le_bytes());
    }
    d.extend((*kids.iter().max().unwrap_or(&start) as u32).to_le_bytes());
    let parent_at = match path {
        [top] => 4 + 4 * top,
        [head @ .., last] => node_at(d, head).ok_or("skana.dat inattendu")? + 4 + 4 * last,
        [] => return Err("skana.dat inattendu".into()),
    };
    d[parent_at..parent_at + 4].copy_from_slice(&(start as u32).to_le_bytes());
    Ok(())
}

/// Ce qu'il faut pour écrire les messages d'une langue : la police du jeu, ses lettres en plus, son sens d'écriture.
struct Text<'a> {
    font: &'a Font,
    extra: &'a HashMap<String, Vec<u16>>,
    language: &'a str,
}

fn align(d: &mut Vec<u8>) {
    while d.len() % 4 != 0 {
        d.push(0);
    }
}

/// Recopie un noeud et ce qu'il y a dessous à la fin de l'archive ; rend son début et sa fin.
#[allow(clippy::too_many_arguments)]
fn copy(d: &mut Vec<u8>, node: usize, path: &mut Vec<usize>, branch: &str, files: &BTreeMap<String, String>, text: &Text, done: &mut HashMap<usize, (usize, usize)>, depth: usize) -> Result<(usize, usize), String> {
    if let Some(&span) = done.get(&node) {
        return Ok(span);
    }
    let span = if is_bank(d, node) {
        let (mut strings, word4) = read_bank(d, node).ok_or("banque de textes illisible")?;
        let file = bank_file(branch, path);
        if let Some(lines) = files.get(&file) {
            for (k, t) in parse_txt(lines) {
                let bytes = encode(text.font, &crate::homlang::for_game(&t, text.language), text.extra).map_err(|e| format!("{file} {k} : {e}"))?;
                *strings.get_mut(k).ok_or_else(|| format!("{file} : pas de message {k} dans le jeu"))? = bytes;
            }
        }
        align(d);
        let start = d.len();
        d.extend(write_bank(&strings, word4));
        (start, d.len())
    } else {
        if depth > 6 {
            return Err("skana.dat inattendu".into());
        }
        let mut kids = Vec::new();
        for (i, c) in children(d, node).ok_or("skana.dat inattendu")?.into_iter().enumerate() {
            path.push(i);
            kids.push(copy(d, c, path, branch, files, text, done, depth + 1)?);
            path.pop();
        }
        align(d);
        let start = d.len();
        d.extend((kids.len() as u32).to_le_bytes());
        for k in &kids {
            d.extend((k.0 as u32).to_le_bytes());
        }
        d.extend((kids.iter().map(|k| k.1).max().unwrap_or(start) as u32).to_le_bytes());
        (start, d.len())
    };
    done.insert(node, span);
    Ok(span)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_and_commands_come_back() {
        let font = font();
        for text in ["{EC} Il y a très longtemps... À l'époque\\n Œuvre, ça !{E2}{F2}", "{ED:05}{EE:05} Hm ?–{G:0008}{E2}", "àâäçèéêëîïôöùûüÿ ÉÈÊ ß"] {
            let bytes = encode(&font, text, &HashMap::new()).unwrap();
            assert_eq!(decode(&font, &bytes), text);
        }
        assert_eq!(encode(&font, "é", &HashMap::new()).unwrap(), vec![0x06, 0x3D]);
        assert_eq!(encode(&font, "É", &HashMap::new()).unwrap(), vec![0x06, 0x1E]);
        assert!(encode(&font, "«", &HashMap::new()).is_err());
        let extra = HashMap::from([("สี".to_string(), vec![0x901, 0x902]), ("ส".to_string(), vec![0x903])]);
        assert_eq!(encode(&font, "สีส a", &extra).unwrap(), vec![0x09, 0x01, 0x09, 0x02, 0x09, 0x03, 0x00, 0x00, 0x00, 0x41]);
    }

    /// Une petite archive : 4/2, 4/3 et 8/1 avec 2 langues chacune sur la même banque.
    fn archive() -> Vec<u8> {
        let font = font();
        let bank = write_bank(&[encode(&font, "Hello", &HashMap::new()).unwrap(), Vec::new(), encode(&font, "{EC} World{E2}", &HashMap::new()).unwrap()], [0x14, 0, 0, 0]);
        let mut d = b"ANAG".to_vec();
        d.resize(0x40, 0);
        let mut langs = Vec::new();
        for _ in 0..3 {
            let bank_at = d.len();
            d.extend(&bank);
            langs.push(d.len());
            for w in [7, bank_at, bank_at, bank_at, bank_at, bank_at, bank_at, bank_at, bank_at + bank.len()] {
                d.extend((w as u32).to_le_bytes());
            }
        }
        let four = d.len();
        for w in [4, langs[0], langs[0], langs[0], langs[1], d.len()] {
            d.extend((w as u32).to_le_bytes());
        }
        let eight = d.len();
        for w in [2, langs[2], langs[2], d.len()] {
            d.extend((w as u32).to_le_bytes());
        }
        for (i, at) in [(4, four), (8, eight)] {
            d[4 + 4 * i..8 + 4 * i].copy_from_slice(&(at as u32).to_le_bytes());
        }
        d
    }

    #[test]
    fn texts_go_out_and_back() {
        let d = archive();
        let files = export(&d);
        assert_eq!(files.len(), 3);
        assert_eq!(files[0], ("interface/00.txt".to_string(), "0\tHello\n2\t{EC} World{E2}\n".to_string()));
        let mut new = BTreeMap::new();
        new.insert("scenes/00.txt".to_string(), "0\tBonjour\n2\t{EC} Le monde{E2}\n".to_string());
        let out = import(&d, &new).unwrap();
        let again: BTreeMap<String, String> = export(&out).into_iter().collect();
        assert_eq!(again["scenes/00.txt"], "0\tBonjour\n2\t{EC} Le monde{E2}\n");
        assert_eq!(again["interface/00.txt"], "0\tHello\n2\t{EC} World{E2}\n");
        assert_eq!(&out[..0x40], &d[..0x40], "le haut de l'archive ne bouge pas");
        assert_eq!(out.len() > d.len(), true);
        assert!(import(&d, &BTreeMap::from([("scenes/00.txt".to_string(), "0\t«\n".to_string())])).is_err());
    }

    #[test]
    fn a_language_folder_changes_only_its_language() {
        let d = archive();
        let mut new = BTreeMap::new();
        new.insert("scenes/00.txt".to_string(), "0\tBonjour\n".to_string());
        new.insert("de/scenes/00.txt".to_string(), "0\tGuten Tag\n".to_string());
        let out = import(&d, &new).unwrap();
        let (_, branch) = BRANCHES.iter().find(|(n, _)| *n == "scenes").unwrap();
        let lang_node = node_at(&out, branch).unwrap();
        let first = |lang: usize| {
            let mut node = child(&out, lang_node, lang).unwrap();
            while !is_bank(&out, node) {
                node = child(&out, node, 0).unwrap();
            }
            decode(&font(), &read_bank(&out, node).unwrap().0[0])
        };
        assert_eq!(first(ENGLISH), "Bonjour");
        assert_eq!(first(2), "Bonjour");
        assert_eq!(first(3), "Guten Tag");
        let again: BTreeMap<String, String> = export(&out).into_iter().collect();
        assert_eq!(again["scenes/00.txt"], "0\tBonjour\n2\t{EC} World{E2}\n");
    }

    #[test]
    fn a_new_language_lengthens_the_language_node() {
        let d = archive();
        let new = BTreeMap::from([("ru/scenes/00.txt".to_string(), "0\tPrivet\n".to_string())]);
        let out = import(&d, &new).unwrap();
        let lang_node = node_at(&out, &[8, 1]).unwrap();
        assert_eq!(rd(&out, lang_node), Some(10));
        let first = |lang: usize| {
            let mut node = child(&out, lang_node, lang).unwrap();
            while !is_bank(&out, node) {
                node = child(&out, node, 0).unwrap();
            }
            decode(&font(), &read_bank(&out, node).unwrap().0[0])
        };
        assert_eq!((first(9), first(8), first(ENGLISH)), ("Privet".to_string(), "Hello".to_string(), "Hello".to_string()));
        assert_eq!(node_at(&out, &[4, 2]), node_at(&d, &[4, 2]), "les autres branches ne bougent pas");
    }
}
