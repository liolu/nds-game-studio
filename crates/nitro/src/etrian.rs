//! Etrian Odyssey III (BJ3E) : tout le contenu du jeu est rangé dans `Data/Target.bin`, décrit par
//! `Data/Target.ndx` (l'arborescence des noms) et `Data/Target.idx` (table de hachage nom -> place).
//! Trouvé dans le code ARM9 (fonctions 0x02033480 = hachage, 0x020334F4 = recherche).

/// Un fichier de `Target.bin`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Chemin complet sans « / » de tête, ex. `Data/2D/2D_keyboard_obj.bin`.
    pub path: String,
    /// Début dans `Target.bin` (multiple de 4).
    pub offset: u32,
    pub size: u32,
}

fn u16le(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}
fn u32le(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

/// `Target.ndx` : un dossier = u16 nombre d'entrées, puis par entrée u16 longueur, le nom (sans zéro),
/// u32 décalage du sous-dossier dans le .ndx (0 = fichier, ou dossier vide). La racine est à 0
/// (une seule entrée « Data »). Renvoie les chemins des fichiers dans l'ordre du .ndx (qui est aussi
/// l'ordre de rangement dans Target.bin).
pub fn ndx_paths(ndx: &[u8]) -> Option<Vec<String>> {
    fn walk(ndx: &[u8], off: usize, path: &str, depth: usize, out: &mut Vec<String>) -> Option<()> {
        if depth > 32 || out.len() > 200_000 {
            return None;
        }
        let cnt = u16le(ndx, off)? as usize;
        let mut p = off + 2;
        for _ in 0..cnt {
            let l = u16le(ndx, p)? as usize;
            let name = ndx.get(p + 2..p + 2 + l)?;
            let name: String = name.iter().map(|&c| c as char).collect();
            p += 2 + l;
            let sub = u32le(ndx, p)? as usize;
            p += 4;
            let full = format!("{}{}", path, name);
            if sub != 0 {
                if sub <= off || sub >= ndx.len() {
                    return None;
                }
                walk(ndx, sub, &format!("{}/", full), depth + 1, out)?;
            } else {
                out.push(full);
            }
        }
        Some(())
    }
    let mut out = Vec::new();
    walk(ndx, 0, "", 0, &mut out)?;
    Some(out)
}

fn norm(c: u8) -> u8 {
    let c = if c == b'\\' { b'/' } else { c };
    c.to_ascii_lowercase()
}

/// Hachage du jeu : minuscules, « \ » vaut « / » ; h = premier caractère (0 si « / »), puis
/// h = h * 37 + caractère pour chacun des suivants (sur 32 bits).
pub fn path_hash(path: &str) -> u32 {
    let b = path.as_bytes();
    let Some(&first) = b.first() else { return 0 };
    let mut h = norm(first) as u32;
    if h == b'/' as u32 {
        h = 0;
    }
    for &c in &b[1..] {
        h = h.wrapping_mul(37).wrapping_add(norm(c) as u32);
    }
    h
}

/// `Target.idx` : u32 nombre de cases N (0x800), u32 0, puis N cases de 6 octets (w0 = u32, w1 = u16).
/// Case = hachage & (N-1). Si le bit 0 de w0 vaut 0 : un seul fichier, début = bits 1-25 de w0 × 4,
/// taille = w1 × 64 + (w0 >> 26). Sinon, bits 1-25 de w0 = position dans le .idx d'une liste :
/// u8 nombre d'entrées, puis par entrée u32 début/4, [u32 taille, sauf la 1re qui prend la taille
/// de la case], et des paires (caractère, position dans le chemin) terminées par 0 qui distinguent
/// les noms. Renvoie (début, taille) dans Target.bin.
pub fn idx_lookup(idx: &[u8], path: &str) -> Option<(u32, u32)> {
    let n = u32le(idx, 0)? as usize;
    if n == 0 || !n.is_power_of_two() {
        return None;
    }
    let k = (path_hash(path) as usize) & (n - 1);
    let e = 8 + 6 * k;
    let w0 = u32le(idx, e)?;
    let w1 = u16le(idx, e + 4)? as u32;
    let mut size = (w1 << 6) + (w0 >> 26);
    let field = (w0 >> 1) & 0x1ff_ffff;
    if w0 & 1 == 0 {
        return Some((field << 2, size));
    }
    let mut q = field as usize;
    let cnt = *idx.get(q)? as usize;
    q += 1;
    let pb = path.as_bytes();
    for j in 0..cnt {
        let a = u32le(idx, q)?;
        q += 4;
        if j > 0 {
            size = u32le(idx, q)?;
            q += 4;
        }
        let mut ok = true;
        loop {
            let ch = *idx.get(q)?;
            if ch == 0 {
                q += 1;
                break;
            }
            let pos = *idx.get(q + 1)? as usize;
            if pb.get(pos).map(|&c| norm(c)) != Some(ch) {
                ok = false;
            }
            q += 2;
        }
        if ok {
            return Some((a << 2, size));
        }
    }
    None
}

/// Tous les fichiers de Target.bin avec leur vrai nom : les chemins du .ndx, cherchés dans le .idx.
/// Les chemins introuvables (dossiers vides du .ndx) ou qui sortent de Target.bin (`bin_len`) sont
/// laissés de côté. Ordre du .ndx.
pub fn list_files(ndx: &[u8], idx: &[u8], bin_len: usize) -> Option<Vec<Entry>> {
    let paths = ndx_paths(ndx)?;
    let mut out = Vec::with_capacity(paths.len());
    for p in paths {
        if let Some((offset, size)) = idx_lookup(idx, &p) {
            if offset as usize + size as usize <= bin_len {
                out.push(Entry { path: p, offset, size });
            }
        }
    }
    Some(out)
}

/// Le .ndx en texte : l'arbre des dossiers (indentation) et, si le .idx est donné, début et taille
/// de chaque fichier.
pub fn ndx_text(ndx: &[u8], idx: Option<&[u8]>) -> Option<Vec<String>> {
    let paths = ndx_paths(ndx)?;
    let mut out = vec![format!("{} fichiers", paths.len())];
    let mut last_dir: Vec<&str> = Vec::new();
    for p in &paths {
        let parts: Vec<&str> = p.split('/').collect();
        let (dirs, name) = parts.split_at(parts.len() - 1);
        let same = dirs.iter().zip(&last_dir).take_while(|(a, b)| a == b).count();
        for (d, dir) in dirs.iter().enumerate().skip(same) {
            out.push(format!("{}{}/", "  ".repeat(d), dir));
        }
        last_dir = dirs.to_vec();
        let place = idx.and_then(|i| idx_lookup(i, p));
        out.push(match place {
            Some((o, s)) => format!("{}{}  @0x{:08x}  {} o", "  ".repeat(dirs.len()), name[0], o, s),
            None => format!("{}{}  (absent du .idx)", "  ".repeat(dirs.len()), name[0]),
        });
    }
    Some(out)
}

/// Le .idx en texte : une ligne par case non vide (fichier seul ou liste de collisions, avec les
/// caractères qui départagent), et le nom trouvé si le .ndx est donné.
pub fn idx_text(idx: &[u8], ndx: Option<&[u8]>) -> Option<Vec<String>> {
    let n = u32le(idx, 0)? as usize;
    if n == 0 || !n.is_power_of_two() || 8 + 6 * n > idx.len() {
        return None;
    }
    let mut names: Vec<Vec<String>> = vec![Vec::new(); n];
    if let Some(paths) = ndx.and_then(ndx_paths) {
        for p in paths {
            names[(path_hash(&p) as usize) & (n - 1)].push(p);
        }
    }
    let mut out = vec![format!("{} cases de hachage", n)];
    for k in 0..n {
        let e = 8 + 6 * k;
        let w0 = u32le(idx, e)?;
        let w1 = u16le(idx, e + 4)? as u32;
        if w0 == 0 && w1 == 0 {
            continue;
        }
        let size0 = (w1 << 6) + (w0 >> 26);
        let field = (w0 >> 1) & 0x1ff_ffff;
        if w0 & 1 == 0 {
            out.push(format!("case {:4} : @0x{:08x} {} o  {}", k, field << 2, size0, names[k].join(" ")));
            continue;
        }
        let mut q = field as usize;
        let cnt = *idx.get(q)? as usize;
        q += 1;
        out.push(format!("case {:4} : {} fichiers", k, cnt));
        let mut size = size0;
        for j in 0..cnt {
            let a = u32le(idx, q)?;
            q += 4;
            if j > 0 {
                size = u32le(idx, q)?;
                q += 4;
            }
            let mut keys = String::new();
            loop {
                let ch = *idx.get(q)?;
                if ch == 0 {
                    q += 1;
                    break;
                }
                let pos = *idx.get(q + 1)?;
                keys += &format!(" [{}]='{}'", pos, ch as char);
                q += 2;
            }
            let name = names[k]
                .iter()
                .find(|p| idx_lookup(idx, p) == Some((a << 2, size)))
                .cloned()
                .unwrap_or_default();
            out.push(format!("    @0x{:08x} {} o{}  {}", a << 2, size, keys, name));
        }
    }
    Some(out)
}
