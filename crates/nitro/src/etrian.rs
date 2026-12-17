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

// ---------------------------------------------------------------------------------------------------------------
// Les paquets FBIN `.bin` (dossiers `2D/` et `InterfaceFile/`) : images 2D

/// Un paquet `FBIN` : « FBIN », u32 nombre de morceaux, u32 taille de l'en-tête, puis u32 taille de chaque
/// morceau ; les morceaux se suivent après l'en-tête. Renvoie (début, fin) de chacun (sans limite de nombre).
pub fn fbin_parts(d: &[u8]) -> Option<Vec<(usize, usize)>> {
    if d.get(..4)? != b"FBIN" {
        return None;
    }
    let n = u32le(d, 4)? as usize;
    let mut at = u32le(d, 8)? as usize;
    if n > 4096 || at < 12 + 4 * n {
        return None;
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let size = u32le(d, 12 + 4 * i)? as usize;
        let end = at.checked_add(size)?;
        if end > d.len() {
            return None;
        }
        out.push((at, end));
        at = end;
    }
    Some(out)
}

fn part(d: &[u8], i: usize) -> Option<&[u8]> {
    let (a, b) = *fbin_parts(d)?.get(i)?;
    d.get(a..b)
}

/// Une palette de 16 couleurs BGR555 (32 octets) ; la couleur 0 est transparente.
fn pal16(b: &[u8]) -> Vec<[u8; 4]> {
    let mut out = vec![[0u8; 4]; 16];
    for (k, c) in out.iter_mut().enumerate() {
        if let Some(v) = u16le(b, 2 * k) {
            let ch = |s: u16| (((v >> s) & 31) as u32 * 255 / 31) as u8;
            *c = [ch(0), ch(5), ch(10), if k == 0 { 0 } else { 255 }];
        }
    }
    out
}

/// Les sprites (OBJ) des paquets `2D/2D_map_obj.bin`, `2D_keyboard_obj.bin`, `2D_sea_obj.bin` : chaque morceau
/// est un sprite 4 bpp en tuiles 8×8 (rangées ligne par ligne, mode 1D). Ni la taille ni la palette ne sont dans
/// le fichier : elles sont dans les tables de sprites du code ARM9 (0x020EA084…, 12 octets par sprite : morceau,
/// taille en octets, attributs OAM forme/taille, palette). Recopiées ici, un octet par morceau :
/// forme (4 bits hauts, voir `OBJ_DIMS`) et palette (4 bits bas) ; 0xFF = jamais cité.
const OBJ_DIMS: [(usize, usize); 12] = [(8, 8), (16, 16), (32, 32), (64, 64), (16, 8), (32, 8), (32, 16), (64, 32), (8, 16), (8, 32), (16, 32), (32, 64)];
const OBJ_MAP: [u8; 128] = [
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x60, 0x60, 0xa0, 0xa0, 0x60, 0xa0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x71, 0x51, 0x51, 0x51, 0x51, 0x61, 0x61, 0x61,
    0x61, 0x61, 0x61, 0x51, 0x61, 0x61, 0x61, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x13, 0x63, 0x63, 0x63, 0x13, 0x13, 0x13, 0x04, 0x14, 0x14, 0x14,
    0x14, 0x14, 0x14, 0x14, 0x14, 0x24, 0x24, 0x64, 0x64, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15,
    0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x16, 0x16, 0x16, 0x16, 0x07, 0x17, 0x87, 0x07, 0x17, 0x67, 0x87,
];
const OBJ_KEYBOARD: [u8; 33] = [
    0x21, 0xb2, 0x22, 0x22, 0x22, 0x22, 0x22, 0x22, 0x22, 0x22, 0xb2, 0xa2, 0xa2, 0xa2, 0x63, 0x13, 0x13, 0x63, 0x13, 0x13, 0x63, 0x13, 0x14, 0x14, 0x74, 0x14, 0x74, 0xa4, 0xff, 0x1d, 0x1d, 0x1d,
    0x1d,
];
const OBJ_SEA: [u8; 91] = [
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x60, 0x60, 0xa0, 0xa0, 0x60, 0xa0, 0x71, 0x51, 0x51, 0x51, 0x51, 0x61, 0x61, 0x61, 0x61, 0x52, 0x52, 0x63, 0x63,
    0x63, 0x13, 0x13, 0x13, 0x13, 0x04, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x24, 0x24, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15,
    0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x15, 0x16, 0x16, 0x16, 0x16, 0x07, 0x17, 0x07, 0x17, 0x07, 0x17, 0x17, 0x67, 0x87, 0x1b, 0x1b, 0x2c, 0x1d, 0x1d, 0x1d, 0x1d,
];

fn file_name(name: &str) -> String {
    name.rsplit(['/', '\\']).next().unwrap_or(name).to_ascii_lowercase()
}

/// Taille et palette du morceau `i` (de `size` octets) d'un paquet de sprites ; la table recopiée si elle
/// correspond (même taille), sinon la forme carrée ou large par défaut et la palette 0.
fn obj_shape(name: &str, i: usize, size: usize) -> Option<(usize, usize, usize)> {
    let table: &[u8] = match file_name(name).as_str() {
        "2d_map_obj.bin" => &OBJ_MAP,
        "2d_keyboard_obj.bin" => &OBJ_KEYBOARD,
        "2d_sea_obj.bin" => &OBJ_SEA,
        _ => &[],
    };
    if let Some(&v) = table.get(i) {
        if v != 0xff {
            let (w, h) = OBJ_DIMS[(v >> 4) as usize % 12];
            if w * h / 2 == size {
                return Some((w, h, (v & 15) as usize));
            }
        }
    }
    let (w, h) = match size {
        32 => (8, 8),
        64 => (16, 8),
        128 => (16, 16),
        256 => (32, 16),
        512 => (32, 32),
        1024 => (64, 32),
        2048 => (64, 64),
        _ => return None,
    };
    Some((w, h, 0))
}

fn put_tiles(img: &mut crate_rgba::Img, b: &[u8], w: usize, h: usize, pal: &[[u8; 4]], x0: usize, y0: usize) {
    let tw = w / 8;
    for t in 0..(w / 8) * (h / 8) {
        for y in 0..8 {
            for x in 0..8 {
                let Some(&byte) = b.get(t * 32 + y * 4 + x / 2) else { return };
                let c = if x & 1 == 0 { byte & 15 } else { byte >> 4 } as usize;
                img.set(x0 + (t % tw) * 8 + x, y0 + (t / tw) * 8 + y, pal[c]);
            }
        }
    }
}

fn put_linear(img: &mut crate_rgba::Img, b: &[u8], w: usize, h: usize, pal: &[[u8; 4]], x0: usize, y0: usize) {
    for y in 0..h {
        for x in 0..w {
            let Some(&byte) = b.get((y * w + x) / 2) else { return };
            let c = if x & 1 == 0 { byte & 15 } else { byte >> 4 } as usize;
            img.set(x0 + x, y0 + y, pal[c]);
        }
    }
}

mod crate_rgba {
    pub struct Img {
        pub w: usize,
        pub h: usize,
        pub data: Vec<u8>,
    }
    impl Img {
        pub fn new(w: usize, h: usize) -> Self {
            Img { w, h, data: vec![0; w * h * 4] }
        }
        pub fn set(&mut self, x: usize, y: usize, c: [u8; 4]) {
            if x < self.w && y < self.h {
                let o = (y * self.w + x) * 4;
                self.data[o..o + 4].copy_from_slice(&c);
            }
        }
        pub fn into_rgba(self) -> nds_nitro::Rgba {
            nds_nitro::Rgba { width: self.w as u32, height: self.h as u32, data: self.data }
        }
    }
}

/// Palette `k` d'un paquet `_pal.bin` (16 couleurs par morceau) ; la 0 si `k` n'existe pas, gris sans paquet.
fn pack_palette(pal_pack: Option<&[u8]>, k: usize) -> Vec<[u8; 4]> {
    let parts = pal_pack.and_then(fbin_parts).unwrap_or_default();
    let pick = parts.get(k).or(parts.first());
    match (pal_pack, pick) {
        (Some(p), Some(&(a, b))) => pal16(&p[a..b]),
        _ => (0..16u8).map(|i| [i * 17, i * 17, i * 17, if i == 0 { 0 } else { 255 }]).collect(),
    }
}

/// Un sprite d'un paquet `2D/2D_*_obj.bin` : le morceau `part` (4 bpp, tuiles 8×8), à la taille et avec la
/// palette que lui donne le jeu (table du code ARM9). Palette : le paquet compagnon `2D/<même nom>_pal.bin`
/// (voir `palette_companion`) ; sans lui, en gris.
pub fn obj_sprite(name: &str, obj_pack: &[u8], pal_pack: Option<&[u8]>, part: usize) -> Option<nds_nitro::Rgba> {
    let parts = fbin_parts(obj_pack)?;
    let &(a, b) = parts.get(part)?;
    let (w, h, p) = obj_shape(name, part, b - a)?;
    let mut img = crate_rgba::Img::new(w, h);
    put_tiles(&mut img, &obj_pack[a..b], w, h, &pack_palette(pal_pack, p), 0, 0);
    Some(img.into_rgba())
}

/// Planche de tous les sprites d'un paquet `2D/2D_*_obj.bin` (cases de 64×64, 8 par ligne).
pub fn obj_sheet(name: &str, obj_pack: &[u8], pal_pack: Option<&[u8]>) -> Option<nds_nitro::Rgba> {
    let parts = fbin_parts(obj_pack)?;
    if parts.is_empty() {
        return None;
    }
    let cols = parts.len().min(8);
    let rows = parts.len().div_ceil(8);
    let mut img = crate_rgba::Img::new(cols * 66, rows * 66);
    let mut drawn = 0;
    for (i, &(a, b)) in parts.iter().enumerate() {
        let Some((w, h, p)) = obj_shape(name, i, b - a) else { continue };
        put_tiles(&mut img, &obj_pack[a..b], w, h, &pack_palette(pal_pack, p), (i % 8) * 66, (i / 8) * 66);
        drawn += 1;
    }
    (drawn > 0).then(|| img.into_rgba())
}

/// Dimensions d'une texture 4 bpp linéaire de `size` octets : largeur = plus petite puissance de 2 dont le
/// carré couvre les pixels (32×32 pour 512 o, 256×128 pour 16384 o).
fn tex_dims(size: usize) -> Option<(usize, usize)> {
    let px = size * 2;
    if px == 0 {
        return None;
    }
    let mut w = 8;
    while w * w < px {
        w *= 2;
    }
    (px % w == 0).then_some((w, px / w))
}

/// Une texture d'un paquet `InterfaceFile/*_tex.bin` (clavier : touches de `Eiji`, `Hiragana`, `katakana`,
/// `oomoji`, `Sign`, et les 5 claviers entiers de `BgTex`) : morceau `part` = texture 3D 16 couleurs (format 3),
/// pixels linéaires 4 bpp, couleur 0 transparente. Palette : le même morceau `part` du paquet compagnon
/// `<nom>_pal.bin` (autant de morceaux des deux côtés).
pub fn tex_image(tex_pack: &[u8], pal_pack: Option<&[u8]>, part: usize) -> Option<nds_nitro::Rgba> {
    let d = self::part(tex_pack, part)?;
    let (w, h) = tex_dims(d.len())?;
    let mut img = crate_rgba::Img::new(w, h);
    put_linear(&mut img, d, w, h, &pack_palette(pal_pack, part), 0, 0);
    Some(img.into_rgba())
}

/// Planche de toutes les textures d'un paquet `InterfaceFile/*_tex.bin`, en lignes de 256 pixels au plus.
pub fn tex_sheet(tex_pack: &[u8], pal_pack: Option<&[u8]>) -> Option<nds_nitro::Rgba> {
    let parts = fbin_parts(tex_pack)?;
    let dims: Vec<(usize, usize)> = parts.iter().map(|&(a, b)| tex_dims(b - a)).collect::<Option<_>>()?;
    let mut places = Vec::new();
    let (mut x, mut y, mut row_h, mut width) = (0, 0, 0, 0);
    for &(w, h) in &dims {
        if x > 0 && x + w > 258 {
            x = 0;
            y += row_h + 2;
            row_h = 0;
        }
        places.push((x, y));
        x += w + 2;
        row_h = row_h.max(h);
        width = width.max(x);
    }
    if places.is_empty() {
        return None;
    }
    let mut img = crate_rgba::Img::new(width, y + row_h);
    for (i, (&(a, b), &(w, h))) in parts.iter().zip(&dims).enumerate() {
        put_linear(&mut img, &tex_pack[a..b], w, h, &pack_palette(pal_pack, i), places[i].0, places[i].1);
    }
    Some(img.into_rgba())
}

/// Un paquet `*_pal.bin` : une palette de 16 couleurs BGR555 (32 octets) par morceau. Image : une ligne de 16
/// cases de 8×8 par palette.
pub fn pal_image(pal_pack: &[u8]) -> Option<nds_nitro::Rgba> {
    let parts = fbin_parts(pal_pack)?;
    if parts.is_empty() {
        return None;
    }
    let mut img = crate_rgba::Img::new(16 * 8, parts.len() * 8);
    for (r, &(a, b)) in parts.iter().enumerate() {
        for (k, c) in pal16(&pal_pack[a..b]).into_iter().enumerate() {
            for y in 0..8 {
                for x in 0..8 {
                    img.set(k * 8 + x, r * 8 + y, [c[0], c[1], c[2], 255]);
                }
            }
        }
    }
    Some(img.into_rgba())
}

/// Le compagnon palette d'un paquet d'images, dans le même dossier : `X.bin` -> `X_pal.bin`,
/// `X_tex.bin` -> `X_pal.bin`. `None` pour un paquet qui est déjà une palette.
pub fn palette_companion(path: &str) -> Option<String> {
    let stem = path.strip_suffix(".bin")?;
    if stem.ends_with("_pal") {
        return None;
    }
    Some(format!("{}_pal.bin", stem.strip_suffix("_tex").unwrap_or(stem)))
}

/// Ce qu'est un paquet `.bin` de Target.bin d'après son nom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinKind {
    /// `2D/2D_*_obj.bin` : sprites 4 bpp en tuiles (`obj_sprite`, `obj_sheet`).
    Sprites,
    /// `InterfaceFile/*_tex.bin` : textures 4 bpp linéaires (`tex_image`, `tex_sheet`).
    Textures,
    /// `*_pal.bin` : palettes (`pal_image`).
    Palettes,
}

/// La sorte d'un paquet FBIN `.bin` d'après son nom (avec ou sans dossiers).
pub fn bin_kind(path: &str) -> Option<BinKind> {
    let n = file_name(path);
    if !n.ends_with(".bin") {
        return None;
    }
    Some(if n.ends_with("_pal.bin") {
        BinKind::Palettes
    } else if n.ends_with("_tex.bin") {
        BinKind::Textures
    } else {
        BinKind::Sprites
    })
}

/// Raccourci pour la visionneuse : l'image d'un paquet `.bin` (planche entière si `part` vaut `None`, sinon le
/// morceau), avec le paquet palette compagnon s'il est donné.
pub fn bin_image(path: &str, pack: &[u8], pal_pack: Option<&[u8]>, part: Option<usize>) -> Option<nds_nitro::Rgba> {
    match (bin_kind(path)?, part) {
        (BinKind::Palettes, _) => pal_image(pack),
        (BinKind::Textures, None) => tex_sheet(pack, pal_pack),
        (BinKind::Textures, Some(i)) => tex_image(pack, pal_pack, i),
        (BinKind::Sprites, None) => obj_sheet(path, pack, pal_pack),
        (BinKind::Sprites, Some(i)) => obj_sprite(path, pack, pal_pack, i),
    }
}
