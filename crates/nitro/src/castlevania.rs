//! Formats maison de Castlevania: Order of Ecclesia (YR9E) : pages graphiques (`sc/`, `sc2/`, `bc/`), sprites (`so/`,
//! magie 0xBEEFF00D) et squelettes des boss (`jnt/`).
//!
//! Les pages n'ont ni taille ni palette dans le fichier : tout est dans le programme. L'ARM9 contient la table des
//! fichiers (0x20 octets : adresse en RAM u32, sorte u16, chemin), et pour chaque page l'adresse de son « enveloppe »
//! (12 octets : 0, mode 1 = 4 bpp / 2 = 8 bpp, largeur en tuiles, 0, hauteur en tuiles u16, pointeur rempli au
//! chargement). Les palettes sont dans les overlays : on les retrouve en suivant les salles (décors `bc/`) et les
//! pointeurs rangés près des pages dans le code (objets et ennemis `sc/`, `sc2/`). D'où [`index`], qui lit la ROM
//! entière une fois.

use std::collections::HashMap;

use nds_nitro::Rgba;

fn u8_at(b: &[u8], o: usize) -> Option<u8> {
    b.get(o).copied()
}
fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    b.get(o..o.checked_add(2)?).map(|s| u16::from_le_bytes([s[0], s[1]]))
}
fn i16_at(b: &[u8], o: usize) -> Option<i16> {
    u16_at(b, o).map(|v| v as i16)
}
fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o.checked_add(4)?).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn rgb555(c: u16, alpha: u8) -> [u8; 4] {
    let f = |v: u16| ((v & 31) * 255 / 31) as u8;
    [f(c), f(c >> 5), f(c >> 10), alpha]
}

/// Un morceau de code chargé en RAM : l'ARM9 ou un overlay.
pub struct Module {
    pub name: String,
    pub ram: u32,
    pub data: Vec<u8>,
}

impl Module {
    fn has(&self, addr: u32, len: usize) -> bool {
        addr >= self.ram && ((addr - self.ram) as usize).saturating_add(len) <= self.data.len()
    }
    fn u32(&self, addr: u32) -> Option<u32> {
        if addr < self.ram {
            return None;
        }
        u32_at(&self.data, (addr - self.ram) as usize)
    }
    fn bytes(&self, addr: u32, len: usize) -> Option<&[u8]> {
        if !self.has(addr, len) {
            return None;
        }
        let o = (addr - self.ram) as usize;
        self.data.get(o..o + len)
    }
}

/// Une ligne de la table des fichiers de l'ARM9.
#[derive(Clone, Debug)]
pub struct FileEntry {
    /// Chemin sans `/` au début, par ex. `sc/f_aadoor.dat`.
    pub path: String,
    /// Adresse : enveloppe de page (sorte 1), sprite (sorte 8), 0 pour les autres.
    pub ram: u32,
    pub kind: u16,
}

/// Taille et profondeur d'une page, lues dans son enveloppe.
#[derive(Clone, Copy, Debug)]
pub struct PageInfo {
    pub bpp8: bool,
    pub width: u32,
    pub height: u32,
}

/// Palette trouvée pour une page.
#[derive(Clone, Debug)]
pub struct PagePalette {
    /// Couleurs BGR555 de la liste entière (16 par groupe en 4 bpp).
    pub colors: Vec<u16>,
    /// Groupe de couleurs de chaque bloc 16x16 (pages de décor, d'après les tuiles des salles) ; -1 = inconnu.
    pub blocks: Vec<i16>,
    /// Groupe par défaut.
    pub default_group: u16,
    /// D'où vient la palette (pour le rapport).
    pub source: String,
}

/// Lien d'un sprite `so/` : ses pages (dans l'ordre de leur n° dans le sprite) et sa palette.
#[derive(Clone, Debug, Default)]
pub struct SpriteLink {
    pub pages: Vec<String>,
    pub colors: Option<Vec<u16>>,
    pub source: String,
}

/// Tout ce qu'il faut savoir sur les fichiers du jeu, construit une fois depuis la ROM.
pub struct CvIndex {
    pub modules: Vec<Module>,
    pub files: Vec<FileEntry>,
    pub pages: HashMap<String, PageInfo>,
    pub palettes: HashMap<String, PagePalette>,
    pub sprites: HashMap<String, SpriteLink>,
}

fn norm(path: &str) -> &str {
    path.trim_start_matches('/')
}

/// Charge l'ARM9 et les overlays depuis la ROM (en-tête 0x20.. et table des overlays 0x50, FAT 0x48).
pub fn modules(rom: &[u8]) -> Option<Vec<Module>> {
    let a9_off = u32_at(rom, 0x20)? as usize;
    let a9_ram = u32_at(rom, 0x28)?;
    let a9_len = u32_at(rom, 0x2c)? as usize;
    let mut out = vec![Module { name: "arm9".into(), ram: a9_ram, data: rom.get(a9_off..a9_off.checked_add(a9_len)?)?.to_vec() }];
    let ovt = u32_at(rom, 0x50)? as usize;
    let ovn = u32_at(rom, 0x54)? as usize / 32;
    let fat = u32_at(rom, 0x48)? as usize;
    for i in 0..ovn {
        let e = ovt + i * 32;
        let (id, ram, fid, flags) = (u32_at(rom, e)?, u32_at(rom, e + 4)?, u32_at(rom, e + 0x18)?, u32_at(rom, e + 0x1c)?);
        if flags & 0x0100_0000 != 0 {
            continue; // overlay compressé : aucun dans ce jeu
        }
        let s = u32_at(rom, fat + 8 * fid as usize)? as usize;
        let t = u32_at(rom, fat + 8 * fid as usize + 4)? as usize;
        if let Some(d) = rom.get(s..t) {
            out.push(Module { name: format!("ov{id}"), ram, data: d.to_vec() });
        }
    }
    Some(out)
}

/// Table des fichiers de l'ARM9 : suite d'entrées de 0x20 octets (adresse u32, sorte u16, chemin commençant par `/`
/// sur 0x1A octets). On prend la plus longue suite trouvée.
pub fn file_table(arm9: &[u8]) -> Vec<FileEntry> {
    let entry = |o: usize| -> Option<FileEntry> {
        let b = arm9.get(o..o + 0x20)?;
        if b[6] != b'/' {
            return None;
        }
        let name = &b[6..];
        let end = name.iter().position(|&c| c == 0)?;
        let s = std::str::from_utf8(&name[..end]).ok()?;
        if s.len() < 3 || !s.bytes().all(|c| c.is_ascii_graphic()) {
            return None;
        }
        Some(FileEntry { path: s[1..].to_string(), ram: u32_at(b, 0)?, kind: u16_at(b, 4)? })
    };
    let mut best: Vec<FileEntry> = Vec::new();
    let mut o = 0;
    while o + 0x20 <= arm9.len() {
        if arm9[o + 6] == b'/' {
            let mut run = Vec::new();
            let mut p = o;
            while let Some(e) = entry(p) {
                run.push(e);
                p += 0x20;
            }
            if run.len() > best.len() {
                best = run;
            }
            if p > o {
                o = p;
                continue;
            }
        }
        o += 1;
    }
    best
}

/// Une liste de palettes : en-tête (0, 1 = groupes de 16 / 2 = 256 couleurs, nombre de groupes, 0) puis BGR555.
fn palette_list(m: &Module, addr: u32) -> Option<Vec<u16>> {
    let h = m.bytes(addr, 4)?;
    if h[0] != 0 || !(h[1] == 1 || h[1] == 2) || h[3] != 0 || h[2] == 0 {
        return None;
    }
    let n = h[2] as usize * if h[1] == 1 { 16 } else { 256 };
    let raw = m.bytes(addr + 4, n * 2)?;
    let cols: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    if cols.iter().any(|c| c & 0x8000 != 0) || cols.iter().all(|&c| c == 0) {
        return None;
    }
    Some(cols)
}

fn stem(name: &str) -> String {
    let base = name.rsplit('/').next().unwrap_or(name);
    let mut s = base.trim_end_matches(".dat").to_string();
    // suffixe de langue _e/_f/_g/_i/_j/_s/_u
    if s.len() > 2 && s.as_bytes()[s.len() - 2] == b'_' {
        s.truncate(s.len() - 2);
    }
    if s.starts_with("f_") && s.len() == 7 && name.contains("bc/") {
        s.truncate(5); // décor : f_ + zone + secteur + n° de page
        return s;
    }
    loop {
        let b = s.as_bytes();
        let n = b.len();
        if n > 3 && (b[n - 1].is_ascii_digit() || b[n - 1] == b'_') {
            s.pop();
        } else if n > 3 && (b'a'..=b'f').contains(&b[n - 1]) && b[n - 2].is_ascii_digit() {
            s.pop();
        } else {
            break;
        }
    }
    s
}

/// Construit l'index à partir de la ROM entière : table des fichiers, enveloppes des pages, palettes des décors
/// (par les salles), palettes des objets/ennemis et pages des sprites (par les pointeurs voisins dans le code).
pub fn index(rom: &[u8]) -> Option<CvIndex> {
    let mods = modules(rom)?;
    let files = file_table(&mods[0].data);
    if files.len() < 100 {
        return None;
    }
    let by_ram: HashMap<u32, usize> = files.iter().enumerate().filter(|(_, f)| f.ram != 0).map(|(i, f)| (f.ram, i)).collect();
    let mut pages = HashMap::new();
    for f in &files {
        if f.kind != 1 {
            continue;
        }
        if let Some(w) = mods[0].bytes(f.ram, 6) {
            let bpp8 = w[1] == 2;
            let width = w[2] as u32 * 8;
            let height = u16_at(w, 4).unwrap_or(0) as u32 * 8;
            if width > 0 && height > 0 {
                pages.insert(f.path.clone(), PageInfo { bpp8, width, height });
            }
        }
    }
    let is_page = |v: u32| by_ram.get(&v).map(|&i| files[i].kind == 1).unwrap_or(false);
    let is_bc = |v: u32| by_ram.get(&v).map(|&i| files[i].kind == 1 && files[i].path.starts_with("bc/")).unwrap_or(false);

    // Où apparaît chaque mot de 32 bits qui ressemble à une adresse (module, décalage).
    let mut refs: HashMap<u32, Vec<(usize, usize)>> = HashMap::new();
    for (mi, m) in mods.iter().enumerate() {
        for o in (0..m.data.len().saturating_sub(3)).step_by(4) {
            let v = u32_at(&m.data, o).unwrap_or(0);
            if (0x0200_0000..0x0240_0000).contains(&v) {
                refs.entry(v).or_default().push((mi, o));
            }
        }
    }

    let mut palettes: HashMap<String, PagePalette> = HashMap::new();

    // --- Décors : salles. Salle = [couches, liste des pages, pages de palettes, ...].
    // Liste des pages : (enveloppe u32, 0 u32)... ; couches : 4 x 0x10 octets, pointeur des infos en +0xC ;
    // infos de couche : largeur u8, hauteur u8, u16, jeu de tuiles, collisions, carte ;
    // tuile du jeu (u32) : bloc 16x16 = bits 0-5, page = bits 12-16, retournements 17-18, groupe de couleurs = bits 24-31.
    let mut block_votes: HashMap<String, Vec<HashMap<u16, u32>>> = HashMap::new();
    let mut bc_colors: HashMap<String, Vec<(Vec<u16>, String, u32)>> = HashMap::new();
    // Les listes de pages de décor : toute suite (enveloppe bc, 0).
    let mut gfx_list_starts: Vec<(usize, u32, Vec<String>)> = Vec::new();
    for (mi, m) in mods.iter().enumerate() {
        let mut o = 0;
        while o + 8 <= m.data.len() {
            let v = u32_at(&m.data, o).unwrap_or(0);
            if is_bc(v) && u32_at(&m.data, o + 4) == Some(0) {
                let start = o;
                let mut names = Vec::new();
                while let (Some(v), Some(0)) = (u32_at(&m.data, o), u32_at(&m.data, o + 4)) {
                    if !is_bc(v) {
                        break;
                    }
                    names.push(files[by_ram[&v]].path.clone());
                    o += 8;
                }
                gfx_list_starts.push((mi, m.ram + start as u32, names));
            } else {
                o += 4;
            }
        }
    }
    for (_, gaddr, gnames) in &gfx_list_starts {
        let Some(rs) = refs.get(gaddr) else { continue };
        for &(rmi, ro) in rs {
            let rm = &mods[rmi];
            let (Some(layers), Some(pal_pages)) = (ro.checked_sub(4).and_then(|x| u32_at(&rm.data, x)), u32_at(&rm.data, ro + 4)) else {
                continue;
            };
            // pages de palettes : (liste u32, u16, u16) jusqu'à 0
            let mut lists = Vec::new();
            for k in 0..8u32 {
                match rm.u32(pal_pages + 8 * k) {
                    Some(p) if p != 0 => lists.push(p),
                    _ => break,
                }
            }
            if lists.is_empty() {
                continue;
            }
            // le module des couches : celui où tout se tient
            'cand: for x in mods.iter() {
                if !x.has(layers, 16) {
                    continue;
                }
                let mut colors = Vec::new();
                for &l in &lists {
                    match palette_list(x, l) {
                        Some(c) => colors.extend(c),
                        None => break,
                    }
                }
                if colors.is_empty() {
                    continue;
                }
                let ngroups = colors.len() / 16;
                let mut tiles = Vec::new();
                // tuiles hors des pages de la salle (pages communes chargées à part) : tolérées si peu nombreuses
                let mut bad = 0usize;
                for k in 0..4u32 {
                    let meta = match x.u32(layers + 16 * k + 12) {
                        Some(0) | None => break,
                        Some(v) => v,
                    };
                    let Some(mb) = x.bytes(meta, 16) else { continue 'cand };
                    let (w, h) = (mb[0], mb[1]);
                    let (ts, co) = (u32_at(mb, 4).unwrap_or(0), u32_at(mb, 8).unwrap_or(0));
                    if !(1..=64).contains(&w) || !(1..=64).contains(&h) || ts >= co || co - ts > 0x1004 || !x.has(ts, (co - ts) as usize) {
                        continue 'cand;
                    }
                    let Some(tb) = x.bytes(ts, (co - ts) as usize) else { continue 'cand };
                    for c in tb.chunks_exact(4) {
                        let t = u32::from_le_bytes([c[0], c[1], c[2], c[3]]);
                        let page = ((t >> 12) & 0x1f) as usize;
                        let group = (t >> 24) as usize;
                        if group >= ngroups {
                            continue 'cand;
                        }
                        if t & 0xffff != 0 && page >= gnames.len() {
                            bad += 1;
                            continue;
                        }
                        tiles.push(t);
                    }
                }
                if tiles.is_empty() || bad * 8 > tiles.len() {
                    continue;
                }
                for t in tiles {
                    let page = ((t >> 12) & 0x1f) as usize;
                    if t & 0xffff == 0 && page == 0 && (t & 0x3f) == 0 {
                        continue; // tuile vide
                    }
                    let Some(name) = gnames.get(page) else { continue };
                    let votes = block_votes.entry(name.clone()).or_insert_with(|| vec![HashMap::new(); 64]);
                    *votes[(t & 0x3f) as usize].entry((t >> 24) as u16).or_default() += 1;
                    let e = bc_colors.entry(name.clone()).or_default();
                    match e.iter_mut().find(|c| c.0 == colors) {
                        Some(c) => c.2 += 1,
                        None => e.push((colors.clone(), format!("salle {}:{:08x}", rm.name, ro as u32 - 4 + rm.ram), 1)),
                    }
                }
                break;
            }
        }
    }
    for (name, cands) in bc_colors {
        let Some((colors, source, _)) = cands.into_iter().max_by_key(|c| c.2) else { continue };
        let votes = &block_votes[&name];
        let mut total: HashMap<u16, u32> = HashMap::new();
        let blocks: Vec<i16> = votes
            .iter()
            .map(|v| {
                for (&g, &n) in v {
                    *total.entry(g).or_default() += n;
                }
                v.iter().max_by_key(|(g, n)| (**n, std::cmp::Reverse(**g))).map(|(g, _)| *g as i16).unwrap_or(-1)
            })
            .collect();
        let default_group = total.iter().max_by_key(|(g, n)| (**n, std::cmp::Reverse(**g))).map(|(g, _)| *g).unwrap_or(0);
        palettes.insert(name, PagePalette { colors, blocks, default_group, source });
    }

    // --- Objets, ennemis : listes de pages (0, mode, n, 0, pointeur vers n enveloppes) et palettes rangées à
    // côté dans le code (pool de constantes) : on prend la plus proche autour de chaque mention.
    let mut gfx_lists: HashMap<u32, (usize, Vec<String>)> = HashMap::new(); // adresse -> (module, pages)
    for (mi, m) in mods.iter().enumerate() {
        for o in (0..m.data.len().saturating_sub(8)).step_by(4) {
            let h = &m.data[o..o + 4];
            if h[0] != 0 || !(h[1] == 1 || h[1] == 2) || h[3] != 0 || h[2] == 0 || h[2] > 32 {
                continue;
            }
            let p = u32_at(&m.data, o + 4).unwrap_or(0);
            let n = h[2] as usize;
            let Some(arr) = m.bytes(p, 4 * n) else { continue };
            let ws: Vec<u32> = arr.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
            if ws.iter().all(|&w| is_page(w)) {
                gfx_lists.insert(m.ram + o as u32, (mi, ws.iter().map(|w| files[by_ram[w]].path.clone()).collect()));
            }
        }
    }
    let mut page_lists: HashMap<String, Vec<u32>> = HashMap::new();
    for (&a, (_, names)) in &gfx_lists {
        for n in names {
            page_lists.entry(n.clone()).or_default().push(a);
        }
    }
    let is_known = |v: u32| is_page(v) || gfx_lists.contains_key(&v);
    // palette la plus proche d'une mention (module, décalage) : (distance en mots, couleurs, source)
    let near_palette = |mi: usize, o: usize| -> Option<(usize, Vec<u16>, String)> {
        let m = &mods[mi];
        for dist in 1..=8usize {
            for k in [dist as isize, -(dist as isize)] {
                let Some(oo) = (o as isize + 4 * k).try_into().ok() else { continue };
                let Some(v) = u32_at(&m.data, oo) else { continue };
                if is_known(v) || by_ram.contains_key(&v) {
                    continue;
                }
                for x in [m, &mods[0]] {
                    if x.has(v, 4) {
                        if let Some(c) = palette_list(x, v) {
                            return Some((dist, c, format!("{}:{:08x}", x.name, v)));
                        }
                    }
                }
            }
        }
        None
    };
    for f in &files {
        if f.kind != 1 || palettes.contains_key(&f.path) {
            continue;
        }
        let mut anchors: Vec<(usize, usize)> = refs.get(&f.ram).cloned().unwrap_or_default();
        for a in page_lists.get(&f.path).into_iter().flatten() {
            anchors.extend(refs.get(a).into_iter().flatten().copied());
        }
        anchors.sort_unstable();
        anchors.dedup();
        let best = anchors.iter().filter_map(|&(mi, o)| near_palette(mi, o)).min_by_key(|x| x.0);
        if let Some((_, colors, source)) = best {
            palettes.insert(f.path.clone(), PagePalette { colors, blocks: vec![], default_group: 0, source });
        }
    }
    // --- Numéros de fichiers : les menus, l'écran titre, les listes (bestiaire, objets...) et les sprites sont
    // chargés par leur n° dans la table des fichiers (u32). Une suite de n° de pages est suivie ou précédée de sa
    // palette, ou désignée par un pointeur voisin de sa palette.
    let idx_links = index_links(&mods, &files, &refs, &is_known, &by_ram);
    // Pages communes (objets, effets) : chargées par du code sans liste ni pointeur voisin. Palette commune notée à
    // la main pour la version américaine (YR9E, adresse relevée par DSVEdit, vérifiée à l'œil).
    if rom.get(0x0c..0x10) == Some(b"YR9E") {
        if let Some(c) = palette_list(&mods[0], 0x020C_8E50) {
            for f in &files {
                let b = f.path.rsplit('/').next().unwrap_or("");
                if f.kind == 1 && f.path.starts_with("sc/") && (b.starts_with("f_com0") || b == "f_exp00.dat") && !palettes.contains_key(&f.path) {
                    palettes.insert(f.path.clone(), PagePalette { colors: c.clone(), blocks: vec![], default_group: 0, source: "palette commune arm9:020c8e50 (YR9E)".into() });
                }
            }
        }
        // icônes des glyphes
        if let Some(c) = palette_list(&mods[0], 0x020C_9854) {
            for f in &files {
                if f.kind == 1 && f.path.starts_with("sc/f_rune") && !palettes.contains_key(&f.path) {
                    palettes.insert(f.path.clone(), PagePalette { colors: c.clone(), blocks: vec![], default_group: 0, source: "palette des icônes de glyphes arm9:020c9854 (YR9E)".into() });
                }
            }
        }
    }
    for (path, (d, colors, source)) in &idx_links.pages {
        if !palettes.contains_key(path) || *d == 0 {
            let mut blocks = vec![];
            if let Some(i) = pages.get(path).filter(|i| idx_links.quarters.contains(path) && !i.bpp8 && i.width == 128 && i.height == 128) {
                let bw = i.width / 16;
                blocks = (0..bw * (i.height / 16)).map(|b| (((b % bw) >= bw / 2) as i16) + 2 * ((b / bw >= bw / 2) as i16)).collect();
            }
            palettes.insert(path.clone(), PagePalette { colors: colors.clone(), blocks, default_group: 0, source: source.clone() });
        }
    }

    // --- Listes de chargement des ennemis : la palette y est donnée sans ambiguïté (la 1re liste gagne quand une
    // page sert à plusieurs ennemis de couleurs différentes).
    let mut al_sprites: HashMap<String, (Vec<(Vec<u16>, String)>, Vec<String>)> = HashMap::new();
    {
        // page -> palettes des listes où elle paraît
        let mut per_page: HashMap<String, Vec<(Vec<u16>, String)>> = HashMap::new();
        let mut order = Vec::new();
        for (c, src, pg, sp) in asset_lists(&mods, &files) {
            for s in &sp {
                let e = al_sprites.entry(s.clone()).or_insert_with(|| (vec![], pg.clone()));
                e.0.push((c.clone(), src.clone()));
            }
            for p in pg {
                let e = per_page.entry(p.clone()).or_default();
                if e.is_empty() {
                    order.push(p);
                }
                e.push((c.clone(), src.clone()));
            }
        }
        // une seule palette : elle gagne ; plusieurs (variantes de couleur d'un même ennemi) : la page garde celle
        // déjà trouvée (celle du sprite qui la liste), sinon la 1re
        for p in order {
            let l = &per_page[&p];
            let same = l.iter().all(|x| x.0 == l[0].0);
            if same || !palettes.contains_key(&p) {
                palettes.insert(p, PagePalette { colors: l[0].0.clone(), blocks: vec![], default_group: 0, source: l[0].1.clone() });
            }
        }
    }

    // --- Sprites : l'adresse du sprite apparaît dans le code avec sa liste de pages et sa palette.
    let mut sprites = HashMap::new();
    let all_pages: Vec<&String> = {
        let mut v: Vec<&String> = files.iter().filter(|f| f.kind == 1 && f.path.starts_with("sc")).map(|f| &f.path).collect();
        v.sort();
        v
    };
    for f in files.iter().filter(|f| f.path.starts_with("so/")) {
        let mut link = SpriteLink::default();
        let mut best_gl: Option<(usize, &Vec<String>)> = None;
        let mut best_pal: Option<(usize, Vec<u16>, String)> = None;
        for &(mi, o) in refs.get(&f.ram).into_iter().flatten() {
            let m = &mods[mi];
            for dist in 1..=8usize {
                for k in [dist as isize, -(dist as isize)] {
                    let Some(oo) = (o as isize + 4 * k).try_into().ok() else { continue };
                    let Some(v) = u32_at(&m.data, oo) else { continue };
                    if let Some((gmi, names)) = gfx_lists.get(&v) {
                        if (*gmi == mi || *gmi == 0) && best_gl.map(|b| dist < b.0).unwrap_or(true) {
                            best_gl = Some((dist, names));
                        }
                    }
                }
            }
            if let Some(p) = near_palette(mi, o) {
                if best_pal.as_ref().map(|b| p.0 < b.0).unwrap_or(true) {
                    best_pal = Some(p);
                }
            }
        }
        if let Some((_, names)) = best_gl {
            link.pages = names.clone();
            link.source = "liste de pages dans le code".into();
        } else {
            // même nom : p_xxx.dat -> f_xxx??.dat
            let s = f.path.rsplit('/').next().unwrap_or("").trim_start_matches("p_").trim_end_matches(".dat").to_string();
            link.pages = all_pages
                .iter()
                .filter(|p| {
                    let b = p.rsplit('/').next().unwrap_or("");
                    b.strip_prefix("f_").and_then(|r| r.strip_prefix(s.as_str())).map(|r| r.trim_end_matches(".dat").chars().all(|c| c.is_ascii_hexdigit() || c == '_')).unwrap_or(false)
                })
                .map(|p| (*p).clone())
                .collect();
            // p_xxx_p.dat -> f_xxx??_p.dat (variante : suffixe après le n° de page)
            if let Some((base, suf)) = s.rsplit_once('_').filter(|(b, x)| x.len() == 1 && !b.is_empty() && link.pages.is_empty()) {
                let tail = format!("_{suf}.dat");
                link.pages = all_pages
                    .iter()
                    .filter(|p| {
                        let b = p.rsplit('/').next().unwrap_or("");
                        b.strip_prefix("f_").and_then(|r| r.strip_prefix(base)).and_then(|r| r.strip_suffix(tail.as_str())).map(|m| !m.is_empty() && m.chars().all(|c| c.is_ascii_hexdigit())).unwrap_or(false)
                    })
                    .map(|p| (*p).clone())
                    .collect();
            }
            link.source = "pages du même nom".into();
        }
        if let Some((d, c, src)) = idx_links.sprites.get(&f.path) {
            if best_pal.as_ref().map(|b| *d < b.0).unwrap_or(true) {
                best_pal = Some((*d, c.clone(), src.clone()));
            }
        }
        if let Some((pals, pg)) = al_sprites.get(&f.path) {
            // pages : celles de la liste de chargement quand le code ni le nom n'en donnent
            if link.pages.is_empty() && !pg.is_empty() {
                link.pages = pg.clone();
                link.source = "pages de la liste de chargement".into();
            }
            // plusieurs listes (variantes de couleur) : garder la palette trouvée si elle en est une
            if !best_pal.as_ref().map(|b| pals.iter().any(|x| x.0 == b.1)).unwrap_or(false) {
                if let Some((c, src)) = pals.first() {
                    best_pal = Some((0, c.clone(), src.clone()));
                }
            }
        }
        if let Some(p) = &best_pal {
            link.source = format!("{}, palette {}", link.source, p.2);
        }
        link.colors = best_pal.map(|p| p.1).or_else(|| link.pages.iter().find_map(|p| palettes.get(p)).map(|p| p.colors.clone()));
        sprites.insert(f.path.clone(), link);
    }
    // pages sans palette mais montrées par un sprite qui en a une
    let mut from_sprites: Vec<(&String, &SpriteLink)> = sprites.iter().filter(|(_, l)| l.colors.is_some()).collect();
    from_sprites.sort_by_key(|(p, _)| p.as_str());
    for (sp, l) in from_sprites {
        for p in &l.pages {
            if !palettes.contains_key(p) {
                palettes.insert(p.clone(), PagePalette { colors: l.colors.clone().unwrap_or_default(), blocks: vec![], default_group: 0, source: format!("sprite {sp}") });
            }
        }
    }
    // pages sans palette : celle d'une page sœur (même nom sans les chiffres de fin)
    let mut by_stem: HashMap<(String, String), PagePalette> = HashMap::new();
    let mut keys: Vec<&String> = palettes.keys().collect();
    keys.sort();
    for p in keys {
        let pal = &palettes[p];
        let dir = p.split('/').next().unwrap_or("").to_string();
        by_stem.entry((dir, stem(p))).or_insert_with(|| pal.clone());
    }
    for f in &files {
        if f.kind == 1 && !palettes.contains_key(&f.path) {
            let dir = f.path.split('/').next().unwrap_or("").to_string();
            if let Some(p) = by_stem.get(&(dir, stem(&f.path))) {
                let mut p = p.clone();
                p.source = format!("page sœur ({})", p.source);
                palettes.insert(f.path.clone(), p);
            }
        }
    }

    icon_groups(&mods, &files, &pages, &mut palettes);

    // groupe de couleurs de chaque bloc 16x16 des pages de sprites : celui des morceaux du sprite qui le montrent
    // (même palette que la page seulement)
    if let Ok(fs) = nds_nitro::nitrofs::read(rom) {
        let mut votes: HashMap<String, Vec<HashMap<u16, u32>>> = HashMap::new();
        let mut sp_names: Vec<&String> = sprites.keys().collect();
        sp_names.sort();
        for sp in sp_names {
            let l = &sprites[sp];
            let Some(colors) = &l.colors else { continue };
            let Some(f) = fs.iter().find(|f| norm(&f.path) == sp.as_str()) else { continue };
            let Some(s) = rom.get(f.start..f.end).and_then(parse_sprite) else { continue };
            let mut parts: Vec<&Part> = s.parts.iter().collect();
            parts.extend(s.frames.iter().flat_map(|fr| fr.parts.iter()));
            for p in parts {
                let Some(name) = l.pages.get(p.page as usize) else { continue };
                let (Some(info), Some(pal)) = (pages.get(name), palettes.get(name)) else { continue };
                if info.bpp8 || pal.colors != *colors || pal.colors.len() <= 16 || (p.palette as usize + 1) * 16 > pal.colors.len() {
                    continue;
                }
                let bw = (info.width / 16) as usize;
                let nb = bw * (info.height / 16) as usize;
                let v = votes.entry(name.clone()).or_insert_with(|| vec![HashMap::new(); nb]);
                let (x0, y0) = (p.gfx_x as u32, p.gfx_y as u32);
                let (x1, y1) = ((x0 + p.width as u32).min(info.width), (y0 + p.height as u32).min(info.height));
                for by in y0 / 16..y1.div_ceil(16) {
                    for bx in x0 / 16..x1.div_ceil(16) {
                        let ov = (x1.min(bx * 16 + 16).saturating_sub(x0.max(bx * 16))) * (y1.min(by * 16 + 16).saturating_sub(y0.max(by * 16)));
                        if let Some(b) = v.get_mut(by as usize * bw + bx as usize) {
                            *b.entry(p.palette as u16).or_default() += ov;
                        }
                    }
                }
            }
        }
        for (name, v) in votes {
            let Some(pal) = palettes.get_mut(&name) else { continue };
            if !pal.blocks.is_empty() {
                continue;
            }
            let mut total: HashMap<u16, u32> = HashMap::new();
            pal.blocks = v
                .iter()
                .map(|b| {
                    for (&g, &n) in b {
                        *total.entry(g).or_default() += n;
                    }
                    b.iter().max_by_key(|(g, n)| (**n, std::cmp::Reverse(**g))).map(|(g, _)| *g as i16).unwrap_or(-1)
                })
                .collect();
            pal.default_group = total.iter().max_by_key(|(g, n)| (**n, std::cmp::Reverse(**g))).map(|(g, _)| *g).unwrap_or(0);
        }
    }
    code_sprite_groups(&mods, &files, &pages, &mut palettes);
    // pages d'une langue (`_e`, `_f`... avant `.dat`) : même rangement que leurs sœurs des autres langues, donc mêmes
    // groupes de couleurs que la sœur qui les a trouvés (même palette)
    let lang_key = |p: &str| -> Option<String> {
        let b = p.strip_suffix(".dat")?.as_bytes();
        let n = b.len();
        (n > 2 && b[n - 2] == b'_' && b"efgijsu".contains(&b[n - 1])).then(|| String::from_utf8_lossy(&b[..n - 1]).to_string())
    };
    let mut lang_blocks: HashMap<String, PagePalette> = HashMap::new();
    let mut keys: Vec<&String> = palettes.keys().collect();
    keys.sort();
    for p in keys {
        if let Some(k) = lang_key(p).filter(|_| !palettes[p].blocks.is_empty()) {
            lang_blocks.entry(k).or_insert_with(|| palettes[p].clone());
        }
    }
    for (p, pal) in palettes.iter_mut() {
        if let Some(src) = lang_key(p).and_then(|k| lang_blocks.get(&k)) {
            if pal.blocks.is_empty() && pal.colors == src.colors {
                pal.blocks = src.blocks.clone();
                pal.default_group = src.default_group;
            }
        }
    }
    // sprites encore sans palette : celle de leurs pages
    for l in sprites.values_mut() {
        if l.colors.is_none() {
            l.colors = l.pages.iter().find_map(|p| palettes.get(p)).map(|p| p.colors.clone());
        }
    }

    Some(CvIndex { modules: mods, files, pages, palettes, sprites })
}

/// Icônes des objets : une feuille d'icônes (u32 0x00100010 = cases de 16x16, deux pointeurs, 0, puis les n° de
/// ses pages) range l'icône k dans la page k / 64, case k % 64. Les tables des objets (fiches de taille fixe dont le
/// 1er u16 est un n° qui se suit) donnent en +2 un u16 : n° d'icône (11 bits bas) et groupe de couleurs (5 bits hauts).
/// Chaque case prend le groupe de son icône.
fn icon_groups(mods: &[Module], files: &[FileEntry], pages: &HashMap<String, PageInfo>, palettes: &mut HashMap<String, PagePalette>) {
    let nf = files.len() as u32;
    let Some(a9) = mods.first() else { return };
    let d = &a9.data;
    let w = |o: usize| u32_at(d, o);
    // feuille d'icônes
    let mut sheet: Vec<String> = Vec::new();
    for o in (0..d.len().saturating_sub(64)).step_by(4) {
        if w(o) != Some(0x0010_0010) {
            continue;
        }
        // n° de pages qui se suivent
        let mut run = Vec::new();
        let mut p = o + 16;
        let first = w(p).unwrap_or(0);
        while let Some(v) = w(p).filter(|&v| v > 0 && v < nf && files[v as usize].kind == 1 && v == first + run.len() as u32) {
            run.push(files[v as usize].path.clone());
            p += 4;
        }
        let ok = run.len() >= 3 && run.iter().all(|r| pages.get(r).map(|i| !i.bpp8 && i.width == 128 && i.height == 128).unwrap_or(false) && stem(r) == stem(&run[0]));
        if ok && run.len() > sheet.len() {
            sheet = run;
        }
    }
    if sheet.is_empty() {
        return;
    }
    let nicons = 64 * sheet.len() as u32;
    let mut votes: Vec<HashMap<u16, u32>> = vec![HashMap::new(); nicons as usize];
    for stride in (0xc..=0x40usize).step_by(4) {
        let mut o = 0usize;
        while o + stride * 12 <= d.len() {
            let v0 = u16_at(d, o).unwrap_or(0);
            let mut n = 0usize;
            while u16_at(d, o + stride * n) == Some(v0.wrapping_add(n as u16)) {
                n += 1;
            }
            let fields: Vec<u16> = (0..n).filter_map(|k| u16_at(d, o + stride * k + 2)).collect();
            if n >= 12 && fields.iter().all(|&v| (1..16).contains(&(v >> 11)) && ((v & 0x7ff) as u32) < nicons) {
                for v in fields {
                    *votes[(v & 0x7ff) as usize].entry(v >> 11).or_default() += 1;
                }
                o += stride * n;
            } else {
                o += 4;
            }
        }
    }
    // groupe des cases sans icône connue : le plus courant
    let mut total: HashMap<u16, u32> = HashMap::new();
    for v in &votes {
        for (&g, &n) in v {
            *total.entry(g).or_default() += n;
        }
    }
    let common = total.iter().max_by_key(|(g, n)| (**n, std::cmp::Reverse(**g))).map(|(g, _)| *g);
    for (pi, name) in sheet.iter().enumerate() {
        let Some(pal) = palettes.get_mut(name) else { continue };
        if pal.colors.len() < 32 {
            continue;
        }
        let ng = (pal.colors.len() / 16) as u16;
        let blocks: Vec<i16> = (0..64)
            .map(|b| votes[pi * 64 + b].iter().filter(|(g, _)| **g < ng).max_by_key(|(g, n)| (**n, std::cmp::Reverse(**g))).map(|(g, _)| *g as i16).unwrap_or(-1))
            .collect();
        if let Some(g) = common.filter(|&g| g < ng) {
            pal.blocks = blocks;
            pal.default_group = g;
            pal.source = format!("{} ; groupes par les tables des objets", pal.source);
        }
    }
}

/// Sprites rangés dans le programme (menus, écrans fixes) : un descripteur (nombre d'images u16, u16, pointeur vers
/// les images) dont les images (12 octets : u8, u8, nombre de zones, nombre de morceaux, pointeur des zones, pointeur
/// des morceaux) pointent vers des morceaux de 16 octets comme ceux des sprites `so/`. Le pointeur du descripteur est
/// rangé à 4 mots au plus d'une suite de n° de pages : le n° de page des morceaux y renvoie. Chaque bloc 16x16 de ces
/// pages prend le groupe de couleurs des morceaux qui le montrent.
fn code_sprite_groups(mods: &[Module], files: &[FileEntry], pages: &HashMap<String, PageInfo>, palettes: &mut HashMap<String, PagePalette>) {
    let nf = files.len() as u32;
    let find = |mi: usize, a: u32, len: usize| -> Option<&Module> { [&mods[mi], &mods[0]].into_iter().find(|x| x.has(a, len)) };
    let mut votes: HashMap<String, Vec<HashMap<u16, u32>>> = HashMap::new();
    for (mi, m) in mods.iter().enumerate() {
        let nw = m.data.len() / 4;
        let w = |k: usize| u32_at(&m.data, 4 * k).unwrap_or(0);
        for k in 0..nw {
            let v = w(k);
            if v & 3 != 0 || !(0x0200_0000..0x0240_0000).contains(&v) {
                continue;
            }
            let Some(dm) = find(mi, v, 8) else { continue };
            let (c, fptr) = (dm.u32(v).unwrap_or(0), dm.u32(v + 4).unwrap_or(0));
            let n = (c & 0xffff) as usize;
            if !(1..=64).contains(&n) || c >> 16 > 4 {
                continue;
            }
            let Some(fm) = [dm, &mods[0]].into_iter().find(|x| x.has(fptr, 12 * n)) else { continue };
            let mut parts: Vec<(u8, u8, u32, u32, u32, u32)> = Vec::new();
            let ok = (0..n).all(|i| {
                let f = fptr + 12 * i as u32;
                let (b0, pp) = (fm.u32(f).unwrap_or(0), fm.u32(f + 8).unwrap_or(0));
                let np = (b0 >> 24) as usize;
                if np == 0 || np > 128 {
                    return false;
                }
                let Some(pm) = [fm, &mods[0]].into_iter().find(|x| x.has(pp, 16 * np)) else { return false };
                (0..np).all(|j| {
                    let Some(b) = pm.bytes(pp + 16 * j as u32, 16) else { return false };
                    let (gx, gy, pw, ph) = (u16_at(b, 4).unwrap_or(0) as u32, u16_at(b, 6).unwrap_or(0) as u32, u16_at(b, 8).unwrap_or(0) as u32, u16_at(b, 10).unwrap_or(0) as u32);
                    let ok = (1..=256).contains(&pw) && (1..=256).contains(&ph) && pw % 8 == 0 && ph % 8 == 0 && gx + pw <= 256 && gy + ph <= 256 && b[12] < 16 && b[14] < 16;
                    if ok {
                        parts.push((b[12], b[14], gx, gy, pw, ph));
                    }
                    ok
                })
            });
            if !ok {
                continue;
            }
            // une seule suite de n° de pages autour du pointeur
            let is_pg = |j: usize| j < nw && w(j) > 0 && w(j) < nf && files[w(j) as usize].kind == 1;
            let near: Vec<usize> = (k.saturating_sub(4)..=(k + 4).min(nw.saturating_sub(1))).filter(|&j| is_pg(j)).collect();
            if near.is_empty() {
                continue;
            }
            if near.windows(2).any(|p| p[1] != p[0] + 1) {
                continue;
            }
            let run: Vec<String> = near.iter().map(|&j| files[w(j) as usize].path.clone()).collect();
            if parts.iter().any(|p| p.0 as usize >= run.len()) {
                continue;
            }
            for (pg, grp, x0, y0, pw, ph) in parts {
                let name = &run[pg as usize];
                let Some(info) = pages.get(name) else { continue };
                if info.bpp8 {
                    continue;
                }
                let bw = (info.width / 16) as usize;
                let nb = bw * (info.height / 16) as usize;
                let vv = votes.entry(name.clone()).or_insert_with(|| vec![HashMap::new(); nb]);
                let (x1, y1) = ((x0 + pw).min(info.width), (y0 + ph).min(info.height));
                for by in y0 / 16..y1.div_ceil(16) {
                    for bx in x0 / 16..x1.div_ceil(16) {
                        let ov = (x1.min(bx * 16 + 16).saturating_sub(x0.max(bx * 16))) * (y1.min(by * 16 + 16).saturating_sub(y0.max(by * 16)));
                        if let Some(b) = vv.get_mut(by as usize * bw + bx as usize) {
                            *b.entry(grp as u16).or_default() += ov;
                        }
                    }
                }
            }
        }
    }
    for (name, v) in votes {
        let Some(pal) = palettes.get_mut(&name) else { continue };
        let ng = (pal.colors.len() / 16) as u16;
        if !pal.blocks.is_empty() || ng < 2 || v.iter().flat_map(|b| b.keys()).any(|&g| g >= ng) {
            continue;
        }
        let mut total: HashMap<u16, u32> = HashMap::new();
        pal.blocks = v
            .iter()
            .map(|b| {
                for (&g, &n) in b {
                    *total.entry(g).or_default() += n;
                }
                b.iter().max_by_key(|(g, n)| (**n, std::cmp::Reverse(**g))).map(|(g, _)| *g as i16).unwrap_or(-1)
            })
            .collect();
        pal.default_group = total.iter().max_by_key(|(g, n)| (**n, std::cmp::Reverse(**g))).map(|(g, _)| *g).unwrap_or(0);
        pal.source = format!("{} ; groupes par un sprite du programme", pal.source);
    }
}

/// Listes de chargement des ennemis et des boss : couples (valeur u32, sorte u32) terminés par (0xFFFFFFFF, 0) ;
/// sorte 1 = n° de page, 2 = n° de sprite ou de squelette, 3 = adresse de la palette. Rend, pour chaque liste qui a
/// une seule palette : (couleurs, source, pages, sprites).
fn asset_lists(mods: &[Module], files: &[FileEntry]) -> Vec<(Vec<u16>, String, Vec<String>, Vec<String>)> {
    let nf = files.len() as u32;
    let mut out = Vec::new();
    for m in mods {
        let nw = m.data.len() / 4;
        let w = |k: usize| u32_at(&m.data, 4 * k).unwrap_or(0);
        for k in 0..nw.saturating_sub(1) {
            if w(k) != u32::MAX || w(k + 1) != 0 {
                continue;
            }
            let (mut pages, mut sprites, mut pals) = (Vec::new(), Vec::new(), Vec::new());
            let mut j = k;
            while j >= 2 {
                let (v, t) = (w(j - 2), w(j - 1));
                match t {
                    1 if v > 0 && v < nf && files[v as usize].kind == 1 => pages.push(files[v as usize].path.clone()),
                    2 if v > 0 && v < nf && files[v as usize].path.starts_with("so/") => sprites.push(files[v as usize].path.clone()),
                    2 if v > 0 && v < nf && files[v as usize].path.starts_with("jnt/") => {}
                    3 if (0x0200_0000..0x0240_0000).contains(&v) => {
                        // overlays chargés à la même adresse : l'ARM9 d'abord, sinon la plus longue liste valable
                        let c = palette_list(&mods[0], v).map(|c| (c, "arm9".to_string())).or_else(|| {
                            mods.iter().filter(|x| x.has(v, 4)).filter_map(|x| palette_list(x, v).map(|c| (c, x.name.clone()))).max_by_key(|c| c.0.len())
                        });
                        match c {
                            Some((c, name)) => pals.push((c, format!("{name}:{v:08x}"))),
                            None => break,
                        }
                    }
                    _ => break,
                }
                j -= 2;
            }
            if pals.len() == 1 && (!pages.is_empty() || !sprites.is_empty()) {
                let (c, src) = pals.pop().unwrap_or_default();
                pages.reverse();
                sprites.reverse();
                out.push((c, format!("liste de chargement {}:{:08x}, palette {src}", m.name, m.ram + 4 * j as u32), pages, sprites));
            }
        }
    }
    out
}

/// Liens trouvés par les n° de fichiers : chemin -> (distance en mots, couleurs, source).
struct IndexLinks {
    pages: HashMap<String, (usize, Vec<u16>, String)>,
    sprites: HashMap<String, (usize, Vec<u16>, String)>,
    /// Pages dont chaque quart (64x64) prend son groupe de couleurs (0 à 3).
    quarters: std::collections::HashSet<String>,
}

/// Cherche dans le code et les données les n° de fichiers (u32, rang dans la table de l'ARM9) des pages et des
/// sprites, et la palette rangée à côté :
/// - suite de n° de pages (liste d'un menu, d'un écran) : palette juste avant ou juste après la suite (4 mots au
///   plus, un seul mot pour un n° isolé, trop banal sinon), ou près d'un pointeur vers le début de la suite ;
/// - n° de sprite (constante du code, ou champ d'une table d'objets) : palette à 6 mots au plus ;
/// - tableaux parallèles : n n° de sprites, 0, puis n palettes dans le même ordre (acteurs des scènes).
fn index_links(mods: &[Module], files: &[FileEntry], refs: &HashMap<u32, Vec<(usize, usize)>>, is_known: &dyn Fn(u32) -> bool, by_ram: &HashMap<u32, usize>) -> IndexLinks {
    let nfiles = files.len() as u32;
    let kind = |v: u32| if v < nfiles { files[v as usize].kind } else { 0 };
    let mut out = IndexLinks { pages: HashMap::new(), sprites: HashMap::new(), quarters: Default::default() };
    let ov_by_id: HashMap<u32, usize> = mods.iter().enumerate().filter_map(|(i, x)| x.name.strip_prefix("ov").and_then(|n| n.parse().ok()).map(|n| (n, i))).collect();
    let put = |map: &mut HashMap<String, (usize, Vec<u16>, String)>, path: &str, d: usize, c: &[u16], src: String| {
        if map.get(path).map(|b| d < b.0).unwrap_or(true) {
            map.insert(path.to_string(), (d, c.to_vec(), src));
        }
    };
    for (mi, m) in mods.iter().enumerate() {
        let nw = m.data.len() / 4;
        let w = |k: isize| -> Option<u32> {
            if k < 0 {
                None
            } else {
                u32_at(&m.data, 4 * k as usize)
            }
        };
        let pal = |k: isize| -> Option<(Vec<u16>, String)> {
            let v = w(k)?;
            if !(0x0200_0000..0x0240_0000).contains(&v) || is_known(v) || by_ram.contains_key(&v) {
                return None;
            }
            for x in [m, &mods[0]] {
                if x.has(v, 4) {
                    if let Some(c) = palette_list(x, v) {
                        return Some((c, format!("{}:{:08x}", x.name, v)));
                    }
                }
            }
            None
        };
        // couples u16 (n° de sprite, n° de page, dans un ordre ou l'autre) suivis de la palette (murs cassables)
        for k in 0..nw {
            let Some(v) = w(k as isize) else { continue };
            let (mut lo, mut hi) = (v & 0xffff, v >> 16);
            if kind(lo) == 8 && kind(hi) == 1 {
                std::mem::swap(&mut lo, &mut hi);
            }
            if kind(lo) == 1 && kind(hi) == 8 {
                if let Some((c, src)) = pal(k as isize + 1) {
                    let src = format!("couple de n° {}:{:08x}, palette {src}", m.name, m.ram + 4 * k as u32);
                    put(&mut out.pages, &files[lo as usize].path, 1, &c, src.clone());
                    put(&mut out.sprites, &files[hi as usize].path, 1, &c, src);
                }
            }
        }
        let mut k = 0usize;
        while k < nw {
            let v = w(k as isize).unwrap_or(u32::MAX);
            let kd = kind(v);
            if kd != 1 && kd != 8 {
                k += 1;
                continue;
            }
            let s = k;
            let dir = |v: u32| files[v as usize].path.split('/').next().unwrap_or("");
            let mut e_full = s;
            while e_full < nw && w(e_full as isize).map(|x| kind(x) == kd && dir(x) == dir(v)) == Some(true) {
                e_full += 1;
            }
            while k < nw && w(k as isize).map(|x| kind(x) == kd && dir(x) == dir(v) && (kd == 8 || stem(&files[x as usize].path) == stem(&files[v as usize].path))) == Some(true) {
                k += 1;
            }
            let e = k;
            let run: Vec<&str> = (s..e).filter_map(|i| w(i as isize)).map(|v| files[v as usize].path.as_str()).collect();
            let at = |d: usize, i: isize| pal(i).map(|(c, src)| (d, c, format!("n° de fichier {}:{:08x}, palette {src}", m.name, m.ram + 4 * s as u32)));
            if kd == 8 {
                // tableaux parallèles : n° de sprites, 0, palettes
                let n = e - s;
                // palette d'un tableau parallèle : dans n'importe quel module (un acteur a la sienne dans un overlay)
                let pal_any = |k: isize| {
                    pal(k).or_else(|| {
                        let v = w(k)?;
                        mods.iter().filter(|x| x.has(v, 4)).find_map(|x| palette_list(x, v).map(|c| (c, format!("{}:{:08x}", x.name, v))))
                    })
                };
                if n >= 3 && w(e as isize) == Some(0) && (0..n).all(|i| pal_any((e + 1 + i) as isize).is_some()) {
                    for (i, p) in run.iter().enumerate() {
                        if let Some((c, src)) = pal_any((e + 1 + i) as isize) {
                            put(&mut out.sprites, p, 0, &c, format!("table {}:{:08x}, palette {src}", m.name, m.ram + 4 * s as u32));
                        }
                    }
                    continue;
                }
                // n palettes juste avant n n° de sprites : même ordre (pool de constantes d'un menu)
                if n >= 2 && s >= n && (0..n).all(|i| pal((s - n + i) as isize).is_some()) {
                    for (i, p) in run.iter().enumerate() {
                        if let Some((c, src)) = pal((s - n + i) as isize) {
                            put(&mut out.sprites, p, 0, &c, format!("n° de fichier {}:{:08x} (palettes dans le même ordre), palette {src}", m.name, m.ram + 4 * s as u32));
                        }
                    }
                    continue;
                }
                for (i, p) in run.iter().enumerate() {
                    let o = (s + i) as isize;
                    for d in 1..=6usize {
                        if let Some((d, c, src)) = at(d, o + d as isize).or_else(|| at(d, o - d as isize)) {
                            put(&mut out.sprites, p, d, &c, src);
                            break;
                        }
                    }
                }
                continue;
            }
            let n = e_full - s;
            // liste des ennemis : n n° de pages suivis de n pointeurs vers leurs palettes (une par page, 4 groupes :
            // un par quart de page, l'image d'un ennemi fait 64x64)
            if n >= 3 && (0..n).all(|i| pal((e_full + i) as isize).is_some()) {
                let full: Vec<&str> = (s..e_full).filter_map(|i| w(i as isize)).map(|v| files[v as usize].path.as_str()).collect();
                for (i, p) in full.iter().enumerate() {
                    if let Some((c, src)) = pal((e_full + i) as isize) {
                        if c.len() == 64 {
                            out.quarters.insert(p.to_string());
                        }
                        put(&mut out.pages, p, 0, &c, format!("table parallèle {}:{:08x}, palette {src}", m.name, m.ram + 4 * s as u32));
                    }
                }
                k = e_full;
                continue;
            }
            // portraits : n n° de pages suivis de n pointeurs vers des palettes rangées dans de petits overlays
            // chargés à la même adresse ; le n° d'overlay de chaque page est dans un 3e tableau (n u32)
            let ptrs: Vec<u32> = (0..n).filter_map(|i| w((e_full + i) as isize)).filter(|v| (0x0200_0000..0x0240_0000).contains(v)).collect();
            if n >= 3 && ptrs.len() == n && (0..n).all(|i| pal((e_full + i) as isize).is_none()) {
                let ov_of = |id: u32| ov_by_id.get(&id).map(|&i| &mods[i]);
                let check = |xm: &Module, o: usize| -> Option<Vec<(Vec<u16>, String)>> {
                    (0..n)
                        .map(|i| {
                            let ov = ov_of(u32_at(&xm.data, o + 4 * i)?)?;
                            palette_list(ov, ptrs[i]).map(|c| (c, format!("{}:{:08x} (table des overlays {}:{:08x})", ov.name, ptrs[i], xm.name, xm.ram + o as u32)))
                        })
                        .collect()
                };
                // la table des n° d'overlays : pointeur rangé près de celui vers la liste des pages
                let mut found = None;
                'refs: for &(rmi, ro) in refs.get(&(m.ram + 4 * s as u32)).into_iter().flatten() {
                    let rm = &mods[rmi];
                    for d in -4isize..=4 {
                        let Some(t) = usize::try_from(ro as isize + 4 * d).ok().and_then(|oo| u32_at(&rm.data, oo)) else { continue };
                        for xm in [rm, m, &mods[0]] {
                            if xm.has(t, 4 * n) {
                                if let Some(l) = check(xm, (t - xm.ram) as usize) {
                                    found = Some(l);
                                    break 'refs;
                                }
                            }
                        }
                    }
                }
                if let Some(list) = found {
                    let full: Vec<&str> = (s..e_full).filter_map(|i| w(i as isize)).map(|v| files[v as usize].path.as_str()).collect();
                    for (p, (c, src)) in full.iter().zip(list) {
                        put(&mut out.pages, p, 0, &c, format!("portrait {}:{:08x}, palette {src}", m.name, m.ram + 4 * s as u32));
                    }
                    k = e_full;
                    continue;
                }
            }
            // n° isolé : seulement pour sc/, sc2/ (les décors bc/ ont leurs salles)
            // les décors bc/ ont leurs salles ; leurs n° dans les données sont surtout des hasards
            if dir(v) == "bc" {
                continue;
            }
            let maxd = if e - s >= 2 { 4 } else { 1 };
            let mut best: Option<(usize, Vec<u16>, String)> = None;
            for d in 1..=maxd {
                // une fin de liste 0xFFFFFFFF ne compte pas
                let after = if w(e as isize) == Some(u32::MAX) { e as isize + d as isize } else { e as isize - 1 + d as isize };
                if let Some(b) = at(d, after).or_else(|| at(d, s as isize - d as isize)) {
                    best = Some(b);
                    break;
                }
            }
            // n° isolé suivi de l'adresse de sa place en RAM (zone non chargée : sprite, page) puis de la palette
            if best.is_none() && maxd == 1 {
                let slot = w(e as isize).filter(|v| (0x0200_0000..0x0240_0000).contains(v) && !mods.iter().any(|x| x.has(*v, 1)));
                if slot.is_some() {
                    best = at(2, e as isize + 1);
                }
            }
            // n° isolé à côté d'une enveloppe de page en RAM (page chargée image par image dans la même place) : la
            // palette est près d'une autre mention de cette enveloppe dans le même module (4 mots au plus)
            if best.is_none() && maxd == 1 {
                for env in [w(s as isize - 1), w(e as isize)].into_iter().flatten() {
                    let Some(h) = m.bytes(env, 12) else { continue };
                    if h[0] != 0 || !(h[1] == 1 || h[1] == 2) || h[2] == 0 || h[3] != 0 || by_ram.contains_key(&env) {
                        continue;
                    }
                    for &(rmi, ro) in refs.get(&env).into_iter().flatten() {
                        if rmi != mi || ro / 4 == s.wrapping_sub(1) || ro / 4 == e {
                            continue;
                        }
                        for d in 1..=4isize {
                            if let Some(b) = at(3, ro as isize / 4 + d).or_else(|| at(3, ro as isize / 4 - d)) {
                                best = Some(b);
                                break;
                            }
                        }
                        if best.is_some() {
                            break;
                        }
                    }
                }
            }
            // pointeur vers le début de la suite, ou vers l'en-tête juste avant (4 mots au plus)
            let heads: Vec<(usize, usize)> = (0..=if e - s >= 2 { 4u32.min(s as u32) } else { 0 }).flat_map(|b| refs.get(&(m.ram + 4 * (s as u32 - b))).into_iter().flatten().copied()).collect();
            for &(rmi, ro) in &heads {
                // overlays chargés à la même adresse : un pointeur d'un autre overlay ne dit rien
                if rmi != mi && mi != 0 {
                    continue;
                }
                let rm = &mods[rmi];
                for d in 1..=4usize {
                    let hit = [ro as isize + 4 * d as isize, ro as isize - 4 * d as isize].into_iter().find_map(|oo| {
                        let v = u32_at(&rm.data, usize::try_from(oo).ok()?)?;
                        if is_known(v) || by_ram.contains_key(&v) {
                            return None;
                        }
                        [rm, &mods[0]].into_iter().find(|x| x.has(v, 4)).and_then(|x| palette_list(x, v).map(|c| (c, format!("{}:{:08x}", x.name, v))))
                    });
                    if let Some((c, src)) = hit {
                        if best.as_ref().map(|b| d < b.0).unwrap_or(true) {
                            best = Some((d, c, format!("liste de n° {}:{:08x} (pointeur {}:{:08x}), palette {src}", m.name, m.ram + 4 * s as u32, rm.name, rm.ram + ro as u32)));
                        }
                        break;
                    }
                }
            }
            if let Some((d, c, src)) = best {
                for p in &run {
                    put(&mut out.pages, p, d, &c, src.clone());
                }
            }
        }
    }
    out
}

/// Pixels (indices de couleur) d'une page : 4 bpp (2 pixels par octet, bas d'abord) ou 8 bpp ; rangée en lignes
/// ou en tuiles 8x8. Le rangement n'est écrit nulle part : on garde celui qui a le moins de pixels différents de leurs
/// voisins, sans coutures en trop sur les bords des tuiles.
pub fn page_pixels(data: &[u8], bpp8: bool, width: u32) -> Option<(Vec<u8>, u32)> {
    let px: Vec<u8> = if bpp8 { data.to_vec() } else { data.iter().flat_map(|b| [b & 15, b >> 4]).collect() };
    let w = width as usize;
    if w == 0 || px.len() < w * 8 {
        return None;
    }
    let h = px.len() / w;
    let px = &px[..w * h];
    let tw = w / 8;
    let mut tiled = vec![0u8; px.len()];
    for (i, &v) in px.iter().enumerate() {
        let t = i / 64;
        let r = i % 64;
        let (x, y) = (t % tw * 8 + r % 8, t / tw * 8 + r / 8);
        if y < h {
            tiled[y * w + x] = v;
        }
    }
    // Nombre de pixels qui diffèrent de leur voisin (haut et gauche), plus 0,3 x l'excès de différences sur les
    // bords des tuiles 8x8 par rapport à l'intérieur : lire en tuiles une page rangée en lignes fait des coutures
    // à chaque tuile (texte, menus), et la lire en lignes quand elle est en tuiles fait des bandes de 8 pixels.
    let score = |p: &[u8]| -> f64 {
        let (mut vb, mut vi, mut hb, mut hi) = (0usize, 0usize, 0usize, 0usize);
        for y in 0..h {
            for x in 0..w {
                let v = p[y * w + x];
                if y + 1 < h && v != p[(y + 1) * w + x] {
                    if y % 8 == 7 {
                        vb += 1;
                    } else {
                        vi += 1;
                    }
                }
                if x + 1 < w && v != p[y * w + x + 1] {
                    if x % 8 == 7 {
                        hb += 1;
                    } else {
                        hi += 1;
                    }
                }
            }
        }
        let total = (vb + vi + hb + hi) as f64;
        let excess = (vb as f64 * 8.0 - vi as f64 * 8.0 / 7.0) + (hb as f64 * 8.0 - hi as f64 * 8.0 / 7.0);
        total + 0.3 * excess
    };
    let lin = px.to_vec();
    if score(&tiled) < score(&lin) {
        Some((tiled, h as u32))
    } else {
        Some((lin, h as u32))
    }
}

fn gray(i: usize, bpp8: bool) -> u16 {
    let v = if bpp8 { (i * 31 / 255) as u16 } else { (i * 31 / 15) as u16 };
    v | v << 5 | v << 10
}

/// Image d'une page `sc/`, `sc2/` ou `bc/` (128x128 le plus souvent) avec sa palette trouvée par [`index`] ; la
/// couleur 0 de chaque groupe est transparente. Sans palette connue : niveaux de gris.
pub fn render_page(idx: &CvIndex, path: &str, data: &[u8]) -> Option<Rgba> {
    let path = norm(path);
    let info = *idx.pages.get(path)?;
    let (px, h) = page_pixels(data, info.bpp8, info.width)?;
    let w = info.width;
    let pal = idx.palettes.get(path);
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let v = px[(y * w + x) as usize] as usize;
            let c = match pal {
                Some(p) if info.bpp8 => {
                    let base = (p.default_group as usize * 16) % p.colors.len().max(1);
                    p.colors.get((base + v) % p.colors.len().max(1)).copied().unwrap_or(0)
                }
                Some(p) => {
                    let bi = ((y / 16) * (w / 16) + x / 16) as usize;
                    let g = p.blocks.get(bi).copied().filter(|&g| g >= 0).map(|g| g as usize).unwrap_or(p.default_group as usize);
                    p.colors.get(g * 16 + v).or_else(|| p.colors.get(v)).copied().unwrap_or(0)
                }
                None => gray(v, info.bpp8),
            };
            let o = ((y * w + x) * 4) as usize;
            out[o..o + 4].copy_from_slice(&rgb555(c, if v == 0 { 0 } else { 255 }));
        }
    }
    Some(Rgba { width: w, height: h, data: out })
}

/// Un morceau d'image d'un sprite.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub x: i16,
    pub y: i16,
    pub gfx_x: u16,
    pub gfx_y: u16,
    pub width: u16,
    pub height: u16,
    pub page: u8,
    /// bit 0 : retourné verticalement, bit 1 : horizontalement.
    pub flags: u8,
    pub palette: u8,
}

/// Zone de collision d'une image : x, y (i16), largeur, hauteur (u16).
#[derive(Clone, Copy, Debug)]
pub struct Hitbox {
    pub x: i16,
    pub y: i16,
    pub width: u16,
    pub height: u16,
}

#[derive(Clone, Debug)]
pub struct Frame {
    pub parts: Vec<Part>,
    pub hitboxes: Vec<Hitbox>,
}

#[derive(Clone, Debug)]
pub struct Sprite {
    pub parts: Vec<Part>,
    pub frames: Vec<Frame>,
    /// Animations : (n° d'image, durée en 1/60 s).
    pub animations: Vec<Vec<(u16, u16)>>,
}

/// Sprite `so/` : magie 0xBEEFF00D, puis décalages : morceaux (+4), zones de collision (+8), images (+0xC),
/// étapes d'animation (+0x10), animations (+0x14) ; nombre d'images (+0x24) et d'animations (+0x28).
/// Morceau (16 octets) : x, y (i16), x, y dans la page, largeur, hauteur (u16), n° de page, retournements, groupe de
/// couleurs, 0. Zone (8 octets) : x, y, largeur, hauteur. Image (12 octets) : u8, u8, nombre de zones, nombre de
/// morceaux, décalage de la 1re zone, décalage du 1er morceau (en octets dans leur table). Étape (8 octets) : n° d'image
/// u16, durée u16, u32. Animation (8 octets) : nombre d'étapes, décalage de la 1re étape (octets).
pub fn parse_sprite(b: &[u8]) -> Option<Sprite> {
    if u32_at(b, 0)? != 0xBEEF_F00D {
        return None;
    }
    let parts_off = u32_at(b, 4)? as usize;
    let hit_off = u32_at(b, 8)? as usize;
    let frames_off = u32_at(b, 0xc)? as usize;
    let steps_off = u32_at(b, 0x10)? as usize;
    let anims_off = u32_at(b, 0x14)? as usize;
    let nframes = u32_at(b, 0x24)? as usize;
    // sans étapes ni animations, les deux décalages valent 0
    let nanims = if steps_off == 0 || anims_off == 0 { 0 } else { u32_at(b, 0x28)? as usize };
    if nframes > 4096 || nanims > 4096 || hit_off < parts_off || frames_off < hit_off {
        return None;
    }
    let part = |o: usize| -> Option<Part> {
        Some(Part {
            x: i16_at(b, o)?,
            y: i16_at(b, o + 2)?,
            gfx_x: u16_at(b, o + 4)?,
            gfx_y: u16_at(b, o + 6)?,
            width: u16_at(b, o + 8)?,
            height: u16_at(b, o + 10)?,
            page: u8_at(b, o + 12)?,
            flags: u8_at(b, o + 13)?,
            palette: u8_at(b, o + 14)?,
        })
    };
    let parts: Vec<Part> = (0..(hit_off - parts_off) / 16).map(|i| part(parts_off + 16 * i)).collect::<Option<_>>()?;
    let mut frames = Vec::new();
    for i in 0..nframes {
        let o = frames_off + 12 * i;
        let nh = u8_at(b, o + 2)? as usize;
        let np = u8_at(b, o + 3)? as usize;
        let ho = u32_at(b, o + 4)? as usize;
        let po = u32_at(b, o + 8)? as usize;
        let ps = (0..np).map(|k| part(parts_off.checked_add(po)?.checked_add(16 * k)?)).collect::<Option<Vec<_>>>()?;
        let hs = (0..nh)
            .map(|k| {
                let a = hit_off.checked_add(ho)? + 8 * k;
                Some(Hitbox { x: i16_at(b, a)?, y: i16_at(b, a + 2)?, width: u16_at(b, a + 4)?, height: u16_at(b, a + 6)? })
            })
            .collect::<Option<Vec<_>>>()?;
        frames.push(Frame { parts: ps, hitboxes: hs });
    }
    let mut animations = Vec::new();
    for i in 0..nanims {
        let o = anims_off + 8 * i;
        let n = u32_at(b, o)? as usize;
        let so = u32_at(b, o + 4)? as usize;
        if n > 1024 {
            return None;
        }
        let steps = (0..n)
            .map(|k| {
                let a = steps_off.checked_add(so)? + 8 * k;
                Some((u16_at(b, a)?, u16_at(b, a + 2)?))
            })
            .collect::<Option<Vec<_>>>()?;
        animations.push(steps);
    }
    Some(Sprite { parts, frames, animations })
}

/// Pages décodées d'un sprite (pixels + largeur + hauteur + 8 bpp).
pub struct SpritePage {
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub bpp8: bool,
}

/// Prépare les pages d'un sprite à partir de son lien dans l'index ; `load` rend les octets d'un fichier de la ROM.
pub fn sprite_pages(idx: &CvIndex, sprite_path: &str, load: &dyn Fn(&str) -> Option<Vec<u8>>) -> Vec<Option<SpritePage>> {
    let Some(link) = idx.sprites.get(norm(sprite_path)) else { return vec![] };
    link.pages
        .iter()
        .map(|p| {
            let info = idx.pages.get(p)?;
            let data = load(p)?;
            let (pixels, height) = page_pixels(&data, info.bpp8, info.width)?;
            Some(SpritePage { pixels, width: info.width, height, bpp8: info.bpp8 })
        })
        .collect()
}

/// Dessine une image d'un sprite dans un cadre (x0, y0, largeur, hauteur) commun à toutes ses images.
pub fn render_frame(frame: &Frame, pages: &[Option<SpritePage>], colors: &[u16], bbox: (i32, i32, u32, u32)) -> Rgba {
    let (x0, y0, w, h) = bbox;
    let mut out = vec![0u8; (w * h * 4) as usize];
    for p in frame.parts.iter().rev() {
        let Some(Some(page)) = pages.get(p.page as usize) else { continue };
        for yy in 0..p.height as i32 {
            for xx in 0..p.width as i32 {
                let sx = p.gfx_x as i32 + if p.flags & 2 != 0 { p.width as i32 - 1 - xx } else { xx };
                let sy = p.gfx_y as i32 + if p.flags & 1 != 0 { p.height as i32 - 1 - yy } else { yy };
                if sx < 0 || sy < 0 || sx >= page.width as i32 || sy >= page.height as i32 {
                    continue;
                }
                let v = page.pixels[(sy as u32 * page.width + sx as u32) as usize] as usize;
                if v == 0 {
                    continue;
                }
                let (dx, dy) = (p.x as i32 + xx - x0, p.y as i32 + yy - y0);
                if dx < 0 || dy < 0 || dx >= w as i32 || dy >= h as i32 {
                    continue;
                }
                let ci = if page.bpp8 { v } else { p.palette as usize * 16 + v };
                let c = if colors.is_empty() { gray(v, page.bpp8) } else { colors.get(ci).or_else(|| colors.get(v)).copied().unwrap_or(0) };
                let o = ((dy as u32 * w + dx as u32) * 4) as usize;
                out[o..o + 4].copy_from_slice(&rgb555(c, 255));
            }
        }
    }
    Rgba { width: w, height: h, data: out }
}

/// Cadre commun à toutes les images d'un sprite.
pub fn sprite_bbox(s: &Sprite) -> Option<(i32, i32, u32, u32)> {
    let mut b: Option<(i32, i32, i32, i32)> = None;
    for f in &s.frames {
        for p in &f.parts {
            let (a, c) = (p.x as i32, p.y as i32);
            let (e, d) = (a + p.width as i32, c + p.height as i32);
            b = Some(match b {
                None => (a, c, e, d),
                Some((x0, y0, x1, y1)) => (x0.min(a), y0.min(c), x1.max(e), y1.max(d)),
            });
        }
    }
    let (x0, y0, x1, y1) = b?;
    let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
    if w == 0 || h == 0 || w > 1024 || h > 1024 {
        return None;
    }
    Some((x0, y0, w, h))
}

/// Images d'un sprite `so/` assemblées depuis leurs morceaux, dans l'ordre de ses animations (toutes à la suite,
/// durée en 1/60 s) ; sans animation, chaque image 10/60 s. Les pages et la palette viennent de l'index.
pub fn sprite_frames(idx: &CvIndex, path: &str, data: &[u8], load: &dyn Fn(&str) -> Option<Vec<u8>>) -> Option<Vec<(Rgba, u16)>> {
    let s = parse_sprite(data)?;
    let pages = sprite_pages(idx, path, load);
    let colors = idx.sprites.get(norm(path)).and_then(|l| l.colors.clone()).unwrap_or_default();
    let bbox = sprite_bbox(&s)?;
    let mut out = Vec::new();
    let mut cache: HashMap<u16, Rgba> = HashMap::new();
    let seq: Vec<(u16, u16)> = if s.animations.iter().any(|a| !a.is_empty()) {
        s.animations.iter().flatten().copied().collect()
    } else {
        (0..s.frames.len() as u16).map(|i| (i, 10)).collect()
    };
    for (fi, dur) in seq.into_iter().take(600) {
        let Some(f) = s.frames.get(fi as usize) else { continue };
        let img = cache.entry(fi).or_insert_with(|| render_frame(f, &pages, &colors, bbox)).clone();
        out.push((img, dur.max(1)));
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Squelette `jnt/` (boss) lu.
#[derive(Clone, Debug)]
pub struct Skeleton {
    pub sprite_name: String,
    pub joints: Vec<(i8, u8, u8, u8)>,
    /// Poses : pour chaque articulation (rotation u16, distance u8, nouvelle image u8 ou 0xFF).
    pub poses: Vec<(u16, Vec<(u16, u8, u8)>)>,
    /// Zones : rotation u16, distance, largeur, hauteur, articulation, u8, u8.
    pub hitboxes: Vec<[u8; 8]>,
    pub points: Vec<[u8; 4]>,
    pub draw_order: Vec<u8>,
    /// Animations : (pose, durée en 1/60 s).
    pub animations: Vec<Vec<(u8, u16)>>,
    pub header: [u8; 16],
}

/// Squelette `jnt/` : 0x01 0x23, longueur du nom, nom du sprite (`p_xxx.opd`) sur 0x20 octets ; en 0x20 : u16, x, y
/// (i16), nombres d'articulations (+6), cachées (+7), visibles (+8), zones (+9), poses (+0xA), points (+0xB),
/// animations (+0xC). Puis articulations (4 octets : parent i8, image u8 ou 0xFF, drapeaux, 0), poses (u16 puis
/// 4 octets par articulation : rotation u16 (0x10000 = un tour), distance, image), zones (8 octets), points (4 octets),
/// ordre de dessin (un octet par articulation visible), animations (nombre d'étapes u8, puis pose u8 + durée u16).
pub fn parse_skeleton(b: &[u8]) -> Option<Skeleton> {
    if b.get(0..2)? != [0x01, 0x23] {
        return None;
    }
    let nl = *b.get(2)? as usize;
    let sprite_name = String::from_utf8_lossy(b.get(3..3 + nl.min(0x1d))?).to_string();
    let header: [u8; 16] = b.get(0x20..0x30)?.try_into().ok()?;
    let (nj, nvis, nhit, npose, npt, nanim) =
        (header[6] as usize, header[8] as usize, header[9] as usize, header[10] as usize, header[11] as usize, header[12] as usize);
    let mut o = 0x30;
    let mut joints = Vec::new();
    for _ in 0..nj {
        let j = b.get(o..o + 4)?;
        joints.push((j[0] as i8, j[1], j[2], j[3]));
        o += 4;
    }
    let mut poses = Vec::new();
    for _ in 0..npose {
        let head = u16_at(b, o)?;
        o += 2;
        let mut ch = Vec::new();
        for _ in 0..nj {
            ch.push((u16_at(b, o)?, *b.get(o + 2)?, *b.get(o + 3)?));
            o += 4;
        }
        poses.push((head, ch));
    }
    let mut hitboxes = Vec::new();
    for _ in 0..nhit {
        hitboxes.push(b.get(o..o + 8)?.try_into().ok()?);
        o += 8;
    }
    let mut points = Vec::new();
    for _ in 0..npt {
        points.push(b.get(o..o + 4)?.try_into().ok()?);
        o += 4;
    }
    let draw_order = b.get(o..o + nvis)?.to_vec();
    o += nvis;
    let mut animations = Vec::new();
    for _ in 0..nanim {
        let n = *b.get(o)? as usize;
        o += 1;
        let mut a = Vec::new();
        for _ in 0..n {
            a.push((*b.get(o)?, u16_at(b, o + 1)?));
            o += 3;
        }
        animations.push(a);
    }
    if o != b.len() {
        return None;
    }
    Some(Skeleton { sprite_name, joints, poses, hitboxes, points, draw_order, animations, header })
}

/// Le squelette en texte lisible.
pub fn skeleton_text(b: &[u8]) -> Option<Vec<String>> {
    let s = parse_skeleton(b)?;
    let mut out = vec![
        format!("Squelette pour le sprite {}", s.sprite_name),
        format!("Origine x {} y {}", i16::from_le_bytes([s.header[2], s.header[3]]), i16::from_le_bytes([s.header[4], s.header[5]])),
        format!(
            "{} articulations ({} cachées, {} visibles), {} poses, {} zones, {} points, {} animations",
            s.joints.len(),
            s.header[7],
            s.header[8],
            s.poses.len(),
            s.hitboxes.len(),
            s.points.len(),
            s.animations.len()
        ),
        String::new(),
        "Articulations (parent, image du sprite, drapeaux) :".into(),
    ];
    for (i, j) in s.joints.iter().enumerate() {
        let img = if j.1 == 0xff { "-".to_string() } else { j.1.to_string() };
        out.push(format!("  {i:2} parent {:3} image {img:>3} drapeaux {:#04x}", j.0, j.2));
    }
    out.push(format!("Ordre de dessin : {:?}", s.draw_order));
    for (i, a) in s.animations.iter().enumerate() {
        let steps: Vec<String> = a.iter().map(|(p, d)| format!("pose {p} ({d})")).collect();
        out.push(format!("Animation {i} : {}", steps.join(", ")));
    }
    for (i, (h, p)) in s.poses.iter().enumerate() {
        out.push(format!("Pose {i} ({h:#06x}) :"));
        for (j, (r, d, f)) in p.iter().enumerate() {
            let img = if *f == 0xff { String::new() } else { format!(" image {f}") };
            out.push(format!("  {j:2} angle {:6.1}° distance {d}{img}", *r as f32 * 360.0 / 65536.0));
        }
    }
    out.push("Zones (angle, distance, largeur, hauteur, articulation) :".into());
    for h in &s.hitboxes {
        out.push(format!("  {:6.1}° {} {}x{} art. {} ({:#04x} {:#04x})", u16::from_le_bytes([h[0], h[1]]) as f32 * 360.0 / 65536.0, h[2], h[3], h[4], h[5], h[6], h[7]));
    }
    Some(out)
}

/// Positions (x, y) des articulations d'une pose : chaque articulation est à `distance` de son parent, dans la
/// direction (angle du parent + son angle). Racine en (0, 0).
pub fn pose_positions(s: &Skeleton, pose: usize) -> Option<Vec<(f32, f32, f32)>> {
    let (_, ch) = s.poses.get(pose)?;
    let mut pos: Vec<(f32, f32, f32)> = vec![(0.0, 0.0, 0.0); s.joints.len()];
    for i in 0..s.joints.len() {
        let (r, d, _) = ch[i];
        let parent = s.joints[i].0;
        let (px, py, pa) = if parent >= 0 && (parent as usize) < i { pos[parent as usize] } else { (0.0, 0.0, 0.0) };
        let a = pa + r as f32 * std::f32::consts::TAU / 65536.0;
        pos[i] = (px + d as f32 * a.cos(), py + d as f32 * a.sin(), a);
    }
    Some(pos)
}

/// Animation du squelette en bâtons (articulations visibles en clair, cachées en sombre), une image par étape des
/// animations, durées en 1/60 s. Sert d'aperçu : les images du sprite ne sont pas posées dessus.
pub fn skeleton_frames(b: &[u8]) -> Option<Vec<(Rgba, u16)>> {
    let s = parse_skeleton(b)?;
    let all: Vec<Vec<(f32, f32, f32)>> = (0..s.poses.len()).filter_map(|p| pose_positions(&s, p)).collect();
    let (mut x0, mut y0, mut x1, mut y1) = (0f32, 0f32, 0f32, 0f32);
    for p in all.iter().flatten() {
        x0 = x0.min(p.0);
        y0 = y0.min(p.1);
        x1 = x1.max(p.0);
        y1 = y1.max(p.1);
    }
    let (w, h) = ((x1 - x0) as u32 + 9, (y1 - y0) as u32 + 9);
    if w > 1024 || h > 1024 {
        return None;
    }
    let draw = |pose: &Vec<(f32, f32, f32)>| -> Rgba {
        let mut d = vec![0u8; (w * h * 4) as usize];
        let mut put = |x: f32, y: f32, c: [u8; 4]| {
            let (xi, yi) = ((x - x0 + 4.0) as i32, (y - y0 + 4.0) as i32);
            if xi >= 0 && yi >= 0 && (xi as u32) < w && (yi as u32) < h {
                let o = ((yi as u32 * w + xi as u32) * 4) as usize;
                d[o..o + 4].copy_from_slice(&c);
            }
        };
        for (i, j) in s.joints.iter().enumerate() {
            if j.0 >= 0 && (j.0 as usize) < pose.len() {
                let (a, b2) = (pose[j.0 as usize], pose[i]);
                let n = ((b2.0 - a.0).abs().max((b2.1 - a.1).abs()) as usize).max(1);
                let c = if j.1 == 0xff { [90, 90, 140, 255] } else { [230, 220, 180, 255] };
                for k in 0..=n {
                    let t = k as f32 / n as f32;
                    put(a.0 + (b2.0 - a.0) * t, a.1 + (b2.1 - a.1) * t, c);
                }
            }
        }
        for p in pose {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    put(p.0 + dx as f32, p.1 + dy as f32, [220, 60, 60, 255]);
                }
            }
        }
        Rgba { width: w, height: h, data: d }
    };
    let mut out = Vec::new();
    for a in &s.animations {
        for &(p, dur) in a {
            if let Some(pose) = all.get(p as usize) {
                out.push((draw(pose), dur.max(1)));
            }
        }
    }
    if out.is_empty() {
        for pose in &all {
            out.push((draw(pose), 20));
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}
