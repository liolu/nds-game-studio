//! Formats maison de Harvest Moon DS (ABCE) : sprites `chara/*.bin` et `item/break.bin` (blocs OBJ + palettes en fin de
//! fichier), visages `console/face.bin`, paquets à table d'adresses (`cons_bg`, `cons_obj`, `farm_build`, `sconmap`),
//! textes `message/itemmsg*.bin`, et les deux fichiers texte du son (`sound_data.sadl`, `sound_data.sarc`).

use nds_nitro::Rgba;

fn u16_at(b: &[u8], off: usize) -> Option<usize> {
    b.get(off..off + 2).map(|s| u16::from_le_bytes([s[0], s[1]]) as usize)
}

fn u32_at(b: &[u8], off: usize) -> Option<usize> {
    b.get(off..off + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
}

fn bgr555(v: u16) -> [u8; 4] {
    let c = |x: u16| ((x & 31) as u32 * 255 / 31) as u8;
    [c(v), c(v >> 5), c(v >> 10), 255]
}

/// Une ligne de 16 couleurs.
pub type Row = [[u8; 4]; 16];

/// Lignes de 16 couleurs BGR555 lues à la suite.
pub fn palette_rows(b: &[u8]) -> Vec<Row> {
    b.chunks_exact(32)
        .map(|c| {
            let mut r = [[0u8; 4]; 16];
            for (i, px) in r.iter_mut().enumerate() {
                *px = bgr555(u16::from_le_bytes([c[2 * i], c[2 * i + 1]]));
            }
            r
        })
        .collect()
}

// ------------------------------------------------------------------------------------------------
//  Blocs OBJ (cellules + animations), communs aux sprites, visages et paquets
// ------------------------------------------------------------------------------------------------

const OBJ_SIZES: [[(i32, i32); 4]; 3] = [
    [(8, 8), (16, 16), (32, 32), (64, 64)],
    [(16, 8), (32, 8), (32, 16), (64, 32)],
    [(8, 16), (8, 32), (16, 32), (32, 64)],
];

#[derive(Clone, Copy)]
struct Oam {
    a0: u16,
    a1: u16,
    a2: u16,
}

impl Oam {
    fn size(&self) -> Option<(i32, i32)> {
        let shape = (self.a0 >> 14) as usize;
        (shape < 3).then(|| OBJ_SIZES[shape][(self.a1 >> 14) as usize])
    }
    fn pos(&self) -> (i32, i32) {
        let y = (self.a0 & 0xFF) as i32;
        let x = (self.a1 & 0x1FF) as i32;
        (if x >= 256 { x - 512 } else { x }, if y >= 128 { y - 256 } else { y })
    }
    fn bpp8(&self) -> bool {
        self.a0 & 0x2000 != 0
    }
    fn bytes(&self) -> usize {
        let (w, h) = self.size().unwrap_or((0, 0));
        (w * h) as usize / if self.bpp8() { 1 } else { 2 }
    }
}

/// Cellules (listes d'OBJ) et animations ((durée, n° de cellule), boucle).
struct Bank {
    cells: Vec<Vec<Oam>>,
    anims: Vec<Vec<(u8, u8)>>,
}

/// Cellules : à `base + 4` une table d'u16 (décalages depuis `base + 4`, le premier donne le nombre), chaque cellule =
/// nombre d'OBJ (u16) puis 3 u16 par OBJ (attributs 0, 1, 2 de la DS). Animations à `anim` : table d'u16 (décalages
/// depuis `anim`), chaque animation = nombre d'étapes | 0x8000 (boucle), puis (durée, cellule) en octets.
fn parse_bank(b: &[u8], base: usize, anim: usize, limit: usize) -> Option<Bank> {
    let first = u16_at(b, base + 4)?;
    if first < 2 || first % 2 != 0 || base + 4 + first > limit {
        return None;
    }
    let mut cells = Vec::new();
    for i in 0..first / 2 {
        let at = base + 4 + u16_at(b, base + 4 + 2 * i)?;
        let n = u16_at(b, at)?;
        if n > 128 || at + 2 + 6 * n > limit {
            return None;
        }
        let mut oams = Vec::with_capacity(n);
        for k in 0..n {
            let p = at + 2 + 6 * k;
            oams.push(Oam { a0: u16_at(b, p)? as u16, a1: u16_at(b, p + 2)? as u16, a2: u16_at(b, p + 4)? as u16 });
        }
        cells.push(oams);
    }
    let mut anims = Vec::new();
    if let Some(a0) = u16_at(b, anim) {
        if a0 >= 2 && a0 % 2 == 0 && anim + a0 <= limit {
            for i in 0..a0 / 2 {
                let Some(off) = u16_at(b, anim + 2 * i) else { break };
                let at = anim + off;
                let Some(n) = u16_at(b, at) else { break };
                let n = n & 0x7FFF;
                if n == 0 || n > 256 || at + 2 + 2 * n > limit {
                    continue;
                }
                anims.push((0..n).map(|k| (b[at + 2 + 2 * k], b[at + 3 + 2 * k])).collect());
            }
        }
    }
    Some(Bank { cells, anims })
}

/// Octets de tuiles nécessaires aux cellules avec des n° de tuile en unités de `unit` octets.
fn tiles_needed(bank: &Bank, unit: usize) -> usize {
    bank.cells.iter().flatten().map(|o| (o.a2 & 0x3FF) as usize * unit + o.bytes()).max().unwrap_or(0)
}

/// Les couleurs des OBJ : palettes étendues (8 bpp : 16 emplacements de 256 couleurs, emplacement = groupe de l'OBJ)
/// et lignes de 16 couleurs (4 bpp : ligne = groupe de l'OBJ).
pub struct ObjColors {
    pub ext: Vec<[u8; 4]>,
    pub rows: Vec<Row>,
}

impl ObjColors {
    fn color(&self, o: &Oam, v: u8) -> Option<[u8; 4]> {
        if v == 0 {
            return None;
        }
        let pal = (o.a2 >> 12) as usize;
        if o.bpp8() {
            Some(self.ext.get(pal * 256 + v as usize).copied().unwrap_or([v, v, v, 255]))
        } else {
            Some(self.rows.get(pal).map(|r| r[v as usize]).unwrap_or([v * 17, v * 17, v * 17, 255]))
        }
    }
}

type Rect = (i32, i32, i32, i32);

fn cell_rect(cell: &[Oam]) -> Option<Rect> {
    let mut r: Option<Rect> = None;
    for o in cell {
        let Some((w, h)) = o.size() else { continue };
        let (x, y) = o.pos();
        r = Some(match r {
            None => (x, y, x + w, y + h),
            Some((a, b, c, d)) => (a.min(x), b.min(y), c.max(x + w), d.max(y + h)),
        });
    }
    r
}

fn draw_cell(cell: &[Oam], tiles: &[u8], unit: usize, colors: &ObjColors, rect: Rect) -> Rgba {
    let (x0, y0, x1, y1) = rect;
    let (w, h) = ((x1 - x0).max(1) as u32, (y1 - y0).max(1) as u32);
    let mut out = Rgba { width: w, height: h, data: vec![0; (w * h * 4) as usize] };
    // Le premier OBJ de la liste est devant : on dessine de la fin vers le début
    for o in cell.iter().rev() {
        let Some((ow, oh)) = o.size() else { continue };
        let (ox, oy) = o.pos();
        let base = (o.a2 & 0x3FF) as usize * unit;
        let (hf, vf) = (o.a1 & 0x1000 != 0, o.a1 & 0x2000 != 0);
        let tb = if o.bpp8() { 64 } else { 32 };
        for yy in 0..oh {
            for xx in 0..ow {
                let ti = ((yy / 8) * (ow / 8) + xx / 8) as usize;
                let (px, py) = ((xx % 8) as usize, (yy % 8) as usize);
                let v = if o.bpp8() {
                    tiles.get(base + ti * tb + py * 8 + px).copied()
                } else {
                    tiles.get(base + ti * tb + py * 4 + px / 2).map(|b| (b >> (4 * (px & 1))) & 15)
                };
                let Some(c) = v.and_then(|v| colors.color(o, v)) else { continue };
                let dx = ox + if hf { ow - 1 - xx } else { xx } - x0;
                let dy = oy + if vf { oh - 1 - yy } else { yy } - y0;
                if dx < 0 || dy < 0 || dx as u32 >= w || dy as u32 >= h {
                    continue;
                }
                let i = ((dy as u32 * w + dx as u32) * 4) as usize;
                out.data[i..i + 4].copy_from_slice(&c);
            }
        }
    }
    out
}

fn bank_frames(bank: &Bank, tiles: &[u8], unit: usize, colors: &ObjColors) -> Vec<Rgba> {
    bank.cells
        .iter()
        .map(|c| match cell_rect(c) {
            Some(r) => draw_cell(c, tiles, unit, colors, r),
            None => Rgba { width: 1, height: 1, data: vec![0; 4] },
        })
        .collect()
}

fn bank_animations(bank: &Bank, tiles: &[u8], unit: usize, colors: &ObjColors) -> Vec<Vec<(Rgba, u16)>> {
    bank.anims
        .iter()
        .filter_map(|a| {
            // Un cadre commun à toutes les étapes, pour que l'animation ne saute pas
            let rects: Vec<Rect> = a.iter().filter_map(|(_, c)| bank.cells.get(*c as usize).and_then(|c| cell_rect(c))).collect();
            let r = rects.iter().copied().reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))?;
            Some(
                a.iter()
                    .filter_map(|(d, c)| bank.cells.get(*c as usize).map(|cell| (draw_cell(cell, tiles, unit, colors, r), (*d).max(1) as u16)))
                    .collect(),
            )
        })
        .filter(|v: &Vec<(Rgba, u16)>| !v.is_empty())
        .collect()
}

// ------------------------------------------------------------------------------------------------
//  Sprites chara/*.bin, item/break.bin
// ------------------------------------------------------------------------------------------------

/// Un bloc de sprite à `p` : u16 début des animations, u16 début des tuiles (depuis `p`), puis les cellules (voir
/// `parse_bank`). Les tuiles (n° en unités de 32 octets) vont jusqu'à la fin de la plus haute tuile utilisée : le bloc
/// suivant commence juste après.
fn chara_set(b: &[u8], p: usize) -> Option<(Bank, usize, usize)> {
    let a = u16_at(b, p)?;
    let t = u16_at(b, p + 2)?;
    let c0 = u16_at(b, p + 4)?;
    if c0 < 2 || c0 % 2 != 0 || 4 + c0 > a || a >= t || p + t > b.len() {
        return None;
    }
    let bank = parse_bank(b, p, p + a, p + t)?;
    if bank.cells.is_empty() || bank.anims.is_empty() {
        return None;
    }
    let end = p + t + tiles_needed(&bank, 32);
    if end > b.len() {
        return None;
    }
    Some((bank, p + t, end))
}

/// Les blocs de sprite d'un fichier `chara/*.bin` ou `item/break.bin`, mis bout à bout depuis le début du fichier :
/// (début, fin) de chacun. Ce qui suit le dernier bloc est la palette du fichier (lignes de 16 couleurs), voir
/// `chara_tail`. Le jeu les retrouve par des tables (début, taille) dans arm9 ; on les retrouve en marchant.
pub fn chara_sets(file: &[u8]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut p = 0;
    while let Some((_, _, end)) = chara_set(file, p) {
        out.push((p, end));
        if end <= p {
            break;
        }
        p = end;
    }
    out
}

/// Ce qui suit le dernier bloc : les palettes du fichier (animal 22 lignes, character 95, enemy 10, break 4,
/// extrachar 2, boy aucune).
pub fn chara_tail(file: &[u8]) -> &[u8] {
    let end = chara_sets(file).last().map_or(0, |s| s.1);
    &file[end.min(file.len())..]
}

/// Les palettes des OBJ comme le jeu les charge au démarrage (fonction 0x0212e2bc d'arm9) :
/// palettes étendues 8 bpp (emplacement × 256) : emplacement 0 et lignes 0-5 de l'emplacement 1 = fin d'`animal.bin`
/// (22 lignes) ; fin de `character.bin` : 3 lignes pour un autre écran, puis la ligne 15 des emplacements 1-7, la
/// ligne 14 des emplacements 1-7, la ligne 13 de l'emplacement 1, les lignes 0-9 du 2, 0-13 du 3, du 4 et du 5 ;
/// l'emplacement 6 lignes 0-8 = fin d'`enemy.bin` (sa 10e ligne = groupe 4 bpp n° 10) ; l'emplacement 7 lignes 0-4 =
/// palette d'`effect/effect.bin` (adresse u32 à l'octet 4, 5 lignes), lignes 5-8 = fin d'`item/break.bin`. La ligne
/// 10 de l'emplacement 2 change avec la saison : on met celle du printemps (`character.bin` fin + 0x920).
pub fn obj_palettes(animal: &[u8], character: &[u8], enemy: &[u8], brk: &[u8], effect: &[u8]) -> ObjColors {
    let mut ext = vec![[255u8, 0, 255, 255]; 16 * 256];
    let mut rows: Vec<Row> = vec![[[128, 128, 128, 255]; 16]; 16];
    let mut put = |slot: usize, row: usize, r: &Row| {
        for (i, c) in r.iter().enumerate() {
            ext[slot * 256 + row * 16 + i] = *c;
        }
    };
    for (i, r) in palette_rows(chara_tail(animal)).iter().enumerate().take(32) {
        put(i / 16, i % 16, r);
    }
    let cr = palette_rows(chara_tail(character));
    let mut k = 0;
    let mut next = || {
        k += 1;
        cr.get(k - 1).copied()
    };
    for _ in 0..3 {
        next();
    }
    for s in 1..8 {
        if let Some(r) = next() {
            put(s, 15, &r);
        }
    }
    for s in 1..8 {
        if let Some(r) = next() {
            put(s, 14, &r);
        }
    }
    if let Some(r) = next() {
        put(1, 13, &r);
    }
    for i in 0..10 {
        if let Some(r) = next() {
            put(2, i, &r);
        }
    }
    for s in 3..6 {
        for i in 0..14 {
            if let Some(r) = next() {
                put(s, i, &r);
            }
        }
    }
    // Saison (printemps) : ligne 10 de l'emplacement 2
    if let Some(r) = cr.get(73) {
        put(2, 10, r);
    }
    let er = palette_rows(chara_tail(enemy));
    for (i, r) in er.iter().enumerate().take(9) {
        put(6, i, r);
    }
    if let Some(r) = er.get(9) {
        rows[10] = *r;
    }
    if let Some(po) = u32_at(effect, 4) {
        if let Some(b) = effect.get(po..(po + 0xA0).min(effect.len())) {
            for (i, r) in palette_rows(b).iter().enumerate().take(5) {
                put(7, i, r);
            }
        }
    }
    for (i, r) in palette_rows(chara_tail(brk)).iter().enumerate().take(4) {
        put(7, 5 + i, r);
    }
    ObjColors { ext, rows }
}

/// Couleurs pour un fichier de sprites : celles du jeu (`obj_palettes`), et pour les OBJ 4 bpp la palette de la fin du
/// fichier quand il en a une (`extrachar.bin`) ; `boy.bin` (le joueur) n'en a pas : palette encore inconnue, gris.
pub fn chara_colors(file: &[u8], game: &ObjColors) -> ObjColors {
    let mut rows = game.rows.clone();
    let tail = palette_rows(chara_tail(file));
    if !tail.is_empty() && chara_sets(file).iter().all(|&(p, _)| chara_set(file, p).map_or(false, |(b, _, _)| b.cells.iter().flatten().all(|o| !o.bpp8()))) {
        for (i, r) in tail.iter().enumerate().take(16) {
            rows[i] = *r;
        }
    } else if tail.is_empty() {
        rows = Vec::new();
    }
    ObjColors { ext: game.ext.clone(), rows }
}

/// L'ARM9 de la ROM tel qu'il est chargé : (adresse en RAM, octets). En-tête de la ROM : u32 début à 0x20, adresse
/// de chargement à 0x28, taille à 0x2C (l'ARM9 de ce jeu n'est pas compressé).
fn rom_arm9(rom: &[u8]) -> Option<(usize, &[u8])> {
    let (off, ram, size) = (u32_at(rom, 0x20)?, u32_at(rom, 0x28)?, u32_at(rom, 0x2C)?);
    Some((ram, rom.get(off..off.checked_add(size)?)?))
}

/// Les 3 lignes de couleurs du joueur (`chara/boy.bin`, OBJ 4 bpp des groupes 0, 1 et 2). Elles sont dans l'ARM9 :
/// table de pointeurs à 0x0216064c (une ligne de 16 couleurs par entrée, chargée par la fonction 0x0212e2bc) ;
/// entrées 0, 1, 2 = lignes 0, 1, 2 du garçon. `rom` = la ROM entière. Vide si ce n'est pas la bonne ROM.
pub fn boy_rows(rom: &[u8]) -> Vec<Row> {
    let Some((ram, arm9)) = rom_arm9(rom) else { return Vec::new() };
    let at = |a: usize| a.checked_sub(ram);
    let mut out = Vec::new();
    for i in 0..3 {
        let Some(p) = at(0x0216_064C + 4 * i).and_then(|o| u32_at(arm9, o)).and_then(at) else { return Vec::new() };
        let Some(b) = arm9.get(p..p + 32) else { return Vec::new() };
        if b.chunks_exact(2).any(|c| c[1] & 0x80 != 0) {
            return Vec::new();
        }
        out.extend(palette_rows(b));
    }
    out
}

/// Comme `chara_colors`, mais `boy.bin` (sans palette en fin de fichier) prend les lignes 0-2 du garçon lues dans
/// l'ARM9 de la ROM (`boy_rows`). `rom` = la ROM entière.
pub fn chara_colors_rom(file: &[u8], game: &ObjColors, rom: &[u8]) -> ObjColors {
    let mut c = chara_colors(file, game);
    if chara_tail(file).is_empty() {
        let boy = boy_rows(rom);
        if !boy.is_empty() {
            let mut rows = game.rows.clone();
            rows.resize(rows.len().max(16), [[128, 128, 128, 255]; 16]);
            for (i, r) in boy.iter().enumerate() {
                rows[i] = *r;
            }
            c.rows = rows;
        }
    }
    c
}

/// Les images (cellules) du bloc `set` d'un fichier de sprites.
pub fn chara_frames(file: &[u8], set: usize, colors: &ObjColors) -> Option<Vec<Rgba>> {
    let &(p, end) = chara_sets(file).get(set)?;
    let (bank, t, _) = chara_set(file, p)?;
    Some(bank_frames(&bank, &file[t..end], 32, colors))
}

/// Les animations du bloc `set` : (image, durée en 1/60 s) par étape.
pub fn chara_animations(file: &[u8], set: usize, colors: &ObjColors) -> Option<Vec<Vec<(Rgba, u16)>>> {
    let &(p, end) = chara_sets(file).get(set)?;
    let (bank, t, _) = chara_set(file, p)?;
    Some(bank_animations(&bank, &file[t..end], 32, colors))
}

// ------------------------------------------------------------------------------------------------
//  Visages console/face.bin
// ------------------------------------------------------------------------------------------------

/// `face.bin` : table d'u32 (adresses dans le fichier, la première donne le nombre : 90 visages). Un visage = 2 lignes
/// de palette (0x40 octets) puis 18 u32 = 6 expressions (début des tuiles LZ77, début des cellules, fin), adresses
/// dans le fichier (des visages se partagent des expressions). Tuiles 4 bpp, n° de tuile en unités de 128 octets ;
/// cellules = u32 taille, cellules comme `chara` (2 : regard à droite, à gauche), puis les animations.
pub fn face_count(file: &[u8]) -> usize {
    u32_at(file, 0).map_or(0, |f| if f % 4 == 0 && f <= file.len() { f / 4 } else { 0 })
}

/// Les 6 expressions du visage `index` (cellule 0 de chacune : regard vers la droite).
pub fn face_images(file: &[u8], index: usize) -> Option<Vec<Rgba>> {
    if index >= face_count(file) {
        return None;
    }
    let m = u32_at(file, 4 * index)?;
    let colors = ObjColors { ext: Vec::new(), rows: palette_rows(file.get(m..m + 0x40)?) };
    let mut out = Vec::new();
    for e in 0..6 {
        let (s, c, end) = (u32_at(file, m + 0x40 + 12 * e)?, u32_at(file, m + 0x44 + 12 * e)?, u32_at(file, m + 0x48 + 12 * e)?);
        if !(s < c && c < end && end <= file.len()) {
            return None;
        }
        let tiles = nds_nitro::decompress_any(&file[s..c])?;
        let size = u32_at(file, c)?;
        let bank = parse_bank(file, c, c + 4 + size, end)?;
        let cell = bank.cells.first()?;
        out.push(draw_cell(cell, &tiles, 128, &colors, cell_rect(cell)?));
    }
    Some(out)
}

// ------------------------------------------------------------------------------------------------
//  Paquets à table d'adresses : cons_bg, cons_obj, farm_build, sconmap
// ------------------------------------------------------------------------------------------------

/// Les éléments d'un paquet : table d'u32 au début (adresses dans le fichier, la première donne le nombre) ; chaque
/// élément commence par sa propre table d'u32 (adresses dans le fichier des parties, la dernière = fin), suivie des
/// parties. Un élément sans table (`mapextra.bin`, `sconmap` 0, `farm_build` 9) = une seule partie ; adresse 0 =
/// élément absent (liste vide). Les fichiers « nombre + adresses » (`title/title*.bin`, `console/television.bin`,
/// `font/font.bin`, voir `count_parts`) sont regroupés : palette + tuiles + écrans ou cellules = un élément, toute
/// autre partie seule. Rend pour chaque élément la liste (début, fin) de ses parties ; `None` si ce n'est pas ce format.
pub fn pack_members(file: &[u8]) -> Option<Vec<Vec<(usize, usize)>>> {
    if let Some(parts) = count_parts(file) {
        return Some(group_parts(file, &parts));
    }
    let first = u32_at(file, 0)?;
    if first < 4 || first % 4 != 0 || first > file.len() {
        return None;
    }
    let tops: Vec<usize> = (0..first / 4).filter_map(|i| u32_at(file, 4 * i)).collect();
    let mut sorted = tops.clone();
    sorted.push(file.len());
    sorted.sort_unstable();
    sorted.dedup();
    let mut out = Vec::new();
    for &m in &tops {
        let end = sorted.iter().copied().find(|&x| x > m).unwrap_or(file.len());
        // La première adresse donne la taille de la table de l'élément
        let first = u32_at(file, m).unwrap_or(0);
        let n = first.saturating_sub(m) / 4;
        let offs: Vec<usize> = if first > m && (first - m) % 4 == 0 && first <= end && n <= 256 {
            (0..n).filter_map(|i| u32_at(file, m + 4 * i)).collect()
        } else {
            Vec::new()
        };
        if offs.len() < 2 || offs.windows(2).any(|w| w[0] > w[1]) || offs.iter().any(|&v| v > file.len()) {
            // Élément sans table (adresse 0 = élément absent) : une seule partie
            out.push(if m > 0 && end > m { vec![(m, end)] } else { Vec::new() });
            continue;
        }
        out.push(offs.windows(2).map(|w| (w[0], w[1])).collect());
    }
    Some(out)
}

/// Fichiers « nombre + adresses » (`title/title*.bin`, `console/television.bin`, `font/font.bin`) : u32 nombre N puis
/// N adresses dans le fichier (la première = 4 + 4 N), chaque partie va jusqu'à l'adresse suivante (la dernière jusqu'à
/// la fin du fichier). Rend les parties (début, fin).
fn count_parts(file: &[u8]) -> Option<Vec<(usize, usize)>> {
    let n = u32_at(file, 0)?;
    if n == 0 || n > 4096 || u32_at(file, 4)? != 4 + 4 * n {
        return None;
    }
    let mut a: Vec<usize> = (0..n).map(|i| u32_at(file, 4 + 4 * i)).collect::<Option<_>>()?;
    if a.windows(2).any(|w| w[0] > w[1]) || *a.last()? > file.len() {
        return None;
    }
    a.push(file.len());
    Some(a.windows(2).map(|w| (w[0], w[1])).collect())
}

/// Regroupe les parties d'un fichier « nombre + adresses » en images : palette, tuiles LZ77 puis un ou plusieurs
/// écrans LZ77 (fond) ou des cellules (sprites) ; toute autre partie reste seule.
fn group_parts(file: &[u8], parts: &[(usize, usize)]) -> Vec<Vec<(usize, usize)>> {
    let lz_size = |&(s, e): &(usize, usize)| -> Option<usize> {
        (e > s + 4 && file[s] == 0x10).then(|| u32_at(file, s).map(|v| v >> 8)).flatten()
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < parts.len() {
        let (s, e) = parts[i];
        if is_palette(&file[s..e]) && parts.get(i + 1).and_then(lz_size).is_some() {
            let mut g = vec![parts[i], parts[i + 1]];
            let mut j = i + 2;
            while let Some(p) = parts.get(j) {
                match lz_size(p) {
                    Some(n) if n <= 0x800 && n % 2 == 0 => g.push(*p),
                    _ => break,
                }
                j += 1;
            }
            if g.len() == 2 {
                if let Some(&(cs, ce)) = parts.get(j) {
                    if matches!(classify(file, cs, ce), Part::Cells(_)) {
                        g.push((cs, ce));
                        j += 1;
                    }
                }
            }
            out.push(g);
            i = j;
        } else {
            out.push(if e > s { vec![(s, e)] } else { Vec::new() });
            i += 1;
        }
    }
    out
}

/// Palette, tuiles LZ77, puis écrans LZ77 ou cellules (`title.bin`).
fn group_images(file: &[u8], parts: &[(usize, usize)]) -> Option<Vec<Rgba>> {
    let (ps, pe) = *parts.first()?;
    if parts.len() < 3 || !is_palette(&file[ps..pe]) {
        return None;
    }
    let rows = palette_rows(&file[ps..pe]);
    let (ts, te) = parts[1];
    let Part::Lz(tiles) = classify(file, ts, te) else { return None };
    let mut out = Vec::new();
    for &(s, e) in &parts[2..] {
        match classify(file, s, e) {
            Part::Lz(map) => out.extend(render_bg(&tiles, &map, &rows, None)),
            Part::Cells(bank) => {
                let unit = if tiles_needed(&bank, 128) <= tiles.len() { 128 } else { 32 };
                out.extend(bank_frames(&bank, &tiles, unit, &ObjColors { ext: Vec::new(), rows: rows.clone() }));
            }
            Part::Raw => {}
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Lignes de couleurs en carrés de 8 px (16 par ligne).
fn swatches(rows: &[Row]) -> Rgba {
    let (w, h) = (128usize, rows.len().max(1) * 8);
    let mut out = Rgba { width: w as u32, height: h as u32, data: vec![0; w * h * 4] };
    for (r, row) in rows.iter().enumerate() {
        for (c, col) in row.iter().enumerate() {
            for y in 0..8 {
                for x in 0..8 {
                    let i = ((r * 8 + y) * w + c * 8 + x) * 4;
                    out.data[i..i + 4].copy_from_slice(col);
                }
            }
        }
    }
    out
}

/// Police 1 bit par point, le bit 0 à gauche : `gw` × `gh` points par caractère, en carrés de 8 × 8 (haut gauche,
/// haut droit, bas gauche, bas droit) pour 16 × 16, une ligne d'un octet par rangée pour 8 × 16. 32 caractères par
/// rangée de la planche, blanc sur fond transparent.
fn glyph_sheet(b: &[u8], gw: usize, gh: usize) -> Rgba {
    let size = gw * gh / 8;
    let n = b.len() / size;
    let (cols, rows) = (32usize, n.div_ceil(32).max(1));
    let (w, h) = (cols * gw, rows * gh);
    let mut out = Rgba { width: w as u32, height: h as u32, data: vec![0; w * h * 4] };
    for g in 0..n {
        let base = g * size;
        for y in 0..gh {
            for x in 0..gw {
                let byte = if gw == 16 { base + ((y / 8) * 2 + x / 8) * 8 + y % 8 } else { base + y };
                if b[byte] >> (x % 8) & 1 == 0 {
                    continue;
                }
                let i = (((g / cols) * gh + y) * w + (g % cols) * gw + x) * 4;
                out.data[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
    }
    out
}

/// `font/font.bin` (nombre + 5 adresses) : 0 = table des codes de la petite police (plages de codes, puis n° de
/// caractère par code), 1 = la même pour la police japonaise (codes Shift-JIS), 2 = police 8 × 16 (16 octets par
/// caractère, 150), 3 = police 16 × 16 (32 octets, 3421), 4 = vide. Rend la planche de l'élément 2 ou 3.
fn font_images(file: &[u8], parts: &[Vec<(usize, usize)>], index: usize) -> Option<Vec<Rgba>> {
    if parts.len() != 5 || u32_at(file, 0)? != 5 {
        return None;
    }
    let (s0, _) = *parts[0].first()?;
    if u16_at(file, s0 + 4)? != 0x20 || u16_at(file, s0 + 6)? != 0x7E {
        return None;
    }
    let &(s, e) = parts.get(index)?.first()?;
    match index {
        2 if (e - s) % 16 == 0 => Some(vec![glyph_sheet(&file[s..e], 8, 16)]),
        3 if (e - s) % 32 == 0 => Some(vec![glyph_sheet(&file[s..e], 16, 16)]),
        _ => None,
    }
}

/// Une partie seule : lignes de couleurs suivies d'un bloc de sprite comme `chara` (`television.bin` : 3 lignes,
/// `mapextra.bin` 1-3 : 1 ligne) ; lignes de couleurs seules (carrés) ; une ligne de couleurs puis des tuiles 4 bpp
/// brutes (planche de tuiles, `sconmap` élément 0).
fn loose_images(b: &[u8]) -> Option<Vec<Rgba>> {
    for k in 1..=16 {
        let p = 32 * k;
        if p >= b.len() {
            break;
        }
        if let Some((bank, t, end)) = chara_set(b, p) {
            if end <= b.len() {
                let colors = ObjColors { ext: Vec::new(), rows: palette_rows(&b[..p]) };
                let v = bank_frames(&bank, &b[t..end], 32, &colors);
                if !v.is_empty() {
                    return Some(v);
                }
            }
        }
    }
    if is_palette(b) {
        return Some(vec![swatches(&palette_rows(b))]);
    }
    if b.len() > 64 && b.len() % 32 == 0 && is_palette(&b[..32]) {
        let rows = palette_rows(&b[..32]);
        return Some(vec![tile_sheet(&b[32..], rows.first())]);
    }
    None
}

enum Part {
    Lz(Vec<u8>),
    Cells(Bank),
    Raw,
}

fn classify(file: &[u8], s: usize, e: usize) -> Part {
    let b = &file[s..e];
    if b.first() == Some(&0x10) {
        if let Some(d) = nds_nitro::decompress_any(b) {
            return Part::Lz(d);
        }
    }
    if let Some(size) = u32_at(b, 0) {
        if size > 4 && size + 4 <= b.len() {
            if let Some(bank) = parse_bank(file, s, s + 4 + size, e) {
                return Part::Cells(bank);
            }
        }
    }
    Part::Raw
}

fn is_palette(b: &[u8]) -> bool {
    !b.is_empty() && b.len() % 32 == 0 && b.len() <= 0x200 && b.chunks_exact(2).all(|c| c[1] & 0x80 == 0)
}

/// Les images de l'élément `index` d'un paquet. Suites reconnues :
/// - palette (lignes de 16 couleurs), tuiles LZ77, écran LZ77 (u16 par tuile, 32 tuiles de large) : un fond
///   (`cons_bg`, `sconmap`) ; tuiles 8 bpp si elles suffisent à la plus haute tuile de l'écran, sinon 4 bpp ;
/// - cellules (u32 taille + cellules + animations), palette, tuiles brutes : sprites (`cons_obj`) ;
/// - cellules, tuiles brutes (sans palette, `farm_build`) : gris.
///
/// Le n° de tuile des OBJ est en unités de 128 octets si les tuiles y suffisent, sinon 32.
///
/// Cas particuliers :
/// - `map/map.bin` : chaque élément est une carte, voir `map_image` (ici sans `ground.bin` ni `mapextra.bin` :
///   les cartes d'extérieur gardent des trous là où le jeu met l'herbe de la saison) ;
/// - `farm_build` : les couleurs sont dans le dernier élément (voir `farm_palette`) ;
/// - `cons_bg` : un élément sans palette prend celle de l'élément précédent qui en a une, un élément qui n'a qu'un
///   écran prend aussi ses tuiles ; palette + tuiles sans écran = planche de tuiles ; les écrans 4 bpp donnent des
///   groupes de couleurs 4-6 alors que l'élément n'a que 3 lignes : groupe - plus petit groupe de l'écran ; un
///   élément qui n'a qu'une palette = carrés de couleurs ; l'élément 11 (tuiles + écran, sans palette) reste gris ;
/// - `title/title*.bin` : palette, tuiles, écran(s) (logos, écran titre, panneaux de langue) ou cellules ;
/// - `console/television.bin` : 20 chaînes de télé, chacune 3 lignes de couleurs + un bloc de sprite (3 images 32×16) ;
/// - `map/mapextra.bin` : 0 = couleurs des arbres (12 lignes), 1-3 = 1 ligne + un sprite (barrière, outils…),
///   4 = 4 lignes (cartes 77-78), 5 = vide ;
/// - `font/font.bin` : 2 = police 8×16, 3 = police japonaise 16×16 (planches) ; 0 et 1 = tables de codes (rien).
pub fn pack_images(file: &[u8], index: usize) -> Option<Vec<Rgba>> {
    if is_map_member(file, index) {
        return map_image(file, index, &[], &[]).map(|i| vec![i]);
    }
    let members = pack_members(file)?;
    if let Some(v) = font_images(file, &members, index) {
        return Some(v);
    }
    if count_parts(file).is_some() {
        let parts = members.get(index)?;
        if parts.len() == 1 {
            let (s, e) = parts[0];
            return loose_images(&file[s..e]);
        }
        return group_images(file, parts);
    }
    if let Some(v) = farm_images(file, &members, index) {
        return Some(v);
    }
    if let Some(v) = bg_member_images(file, &members, index) {
        return Some(v);
    }
    if let Some(v) = pack_images_basic(file, &members, index) {
        return Some(v);
    }
    match members.get(index)?.as_slice() {
        [(s, e)] => loose_images(&file[*s..*e]),
        _ => None,
    }
}

/// Élément en 3 parties (palette, tuiles, écran ; parties vides permises) : un fond de `cons_bg`.
fn bg_member_images(file: &[u8], members: &[Vec<(usize, usize)>], index: usize) -> Option<Vec<Rgba>> {
    let parts = members.get(index)?;
    if parts.len() != 3 {
        return None;
    }
    let pal_of = |p: &[(usize, usize)]| -> Option<Vec<Row>> {
        let (s, e) = *p.first()?;
        is_palette(&file[s..e]).then(|| palette_rows(&file[s..e]))
    };
    let tiles_of = |p: &[(usize, usize)]| -> Option<Vec<u8>> {
        let (s, e) = *p.get(1)?;
        if e <= s {
            return None;
        }
        match classify(file, s, e) {
            Part::Lz(d) => Some(d),
            Part::Raw => Some(file[s..e].to_vec()),
            _ => None,
        }
    };
    let screen_of = |p: &[(usize, usize)]| -> Option<Vec<u8>> {
        let (s, e) = *p.get(2)?;
        match (e > s).then(|| classify(file, s, e))? {
            Part::Lz(d) => Some(d),
            _ => None,
        }
    };
    let (s0, e0) = parts[0];
    if e0 > s0 && !is_palette(&file[s0..e0]) {
        return None;
    }
    let (pal, tiles, screen) = (pal_of(parts), tiles_of(parts), screen_of(parts));
    // Un élément complet est lu par la voie ordinaire
    if pal.is_some() && tiles.is_some() && screen.is_some() {
        return None;
    }
    if pal.is_none() && tiles.is_none() && screen.is_none() {
        return None;
    }
    // Ce qui manque vient de l'élément précédent le plus proche qui l'a (même suite de 3 parties)
    let back = |f: &dyn Fn(&[(usize, usize)]) -> bool| members[..index].iter().rev().find(|p| p.len() == 3 && f(p)).cloned();
    let own_pal = pal.is_some();
    let pal = pal.or_else(|| back(&|p| pal_of(p).is_some()).and_then(|p| pal_of(&p)));
    match screen {
        Some(map) => {
            let own_tiles = tiles.is_some();
            let tiles = tiles.or_else(|| back(&|p| tiles_of(p).is_some()).and_then(|p| tiles_of(&p)))?;
            // Écrans seuls à la suite (bandeaux « Right on! », « Tie »… de `cons_bg` 13-17) : la palette empruntée
            // est chargée à la ligne du plus petit groupe utilisé par toute la suite (5), chaque bandeau a sa couleur
            let shift = if !own_pal && !own_tiles {
                let screen_only = |i: usize| members.get(i).map_or(false, |p| p.len() == 3 && pal_of(p).is_none() && tiles_of(p).is_none() && screen_of(p).is_some());
                let (mut a, mut b) = (index, index);
                while a > 0 && screen_only(a - 1) {
                    a -= 1;
                }
                while screen_only(b + 1) {
                    b += 1;
                }
                (a..=b).filter_map(|i| members.get(i).and_then(|p| screen_of(p))).flat_map(|m| min_group(&m)).min()
            } else {
                None
            };
            // Tuiles et écran sans palette (`cons_bg` 11, dos de carte) : sa palette n'est pas dans le fichier, gris
            let pal = if own_tiles && !own_pal { None } else { pal };
            render_bg(&tiles, &map, pal.as_deref().unwrap_or(&[]), shift).map(|i| vec![i])
        }
        None if tiles.is_none() => pal.filter(|_| own_pal).map(|r| vec![swatches(&r)]),
        None => {
            let tiles = tiles?;
            let rows = pal.unwrap_or_default();
            Some(vec![tile_sheet(&tiles, rows.first())])
        }
    }
}

/// Planche de tuiles 4 bpp (16 tuiles de large) avec une ligne de couleurs (gris sans).
fn tile_sheet(tiles: &[u8], row: Option<&Row>) -> Rgba {
    let n = (tiles.len() / 32).max(1);
    let (wt, ht) = (16usize.min(n), n.div_ceil(16));
    let (w, h) = (wt * 8, ht * 8);
    let mut out = Rgba { width: w as u32, height: h as u32, data: vec![0; w * h * 4] };
    for t in 0..tiles.len() / 32 {
        for y in 0..8 {
            for x in 0..8 {
                let v = (tiles[t * 32 + y * 4 + x / 2] >> (4 * (x & 1))) & 15;
                if v == 0 {
                    continue;
                }
                let c = row.map(|r| r[v as usize]).unwrap_or([v * 17, v * 17, v * 17, 255]);
                let i = (((t / 16) * 8 + y) * w + (t % 16) * 8 + x) * 4;
                out.data[i..i + 4].copy_from_slice(&c);
            }
        }
    }
    out
}

/// `farm_build` : 9 bâtiments, chacun 4 variantes (cellules, tuiles brutes) ; le 10e élément (sans table) = 17
/// palettes de 3 lignes (0x60 octets). Le jeu (fonction 0x02024948 d'arm9) prend la palette n° base + variante, base
/// selon le bâtiment : 0, 4, 0, 0, 0, 0, 8, 12, 16.
pub fn farm_palette(file: &[u8], building: usize, variant: usize) -> Option<Vec<Row>> {
    const BASE: [usize; 9] = [0, 4, 0, 0, 0, 0, 8, 12, 16];
    let first = u32_at(file, 0)?;
    if first != 40 {
        return None;
    }
    let last = u32_at(file, 36)?;
    let block = file.get(last..)?;
    if block.len() % 0x60 != 0 || block.len() / 0x60 != 17 {
        return None;
    }
    let k = BASE.get(building)? + variant;
    let k = if k < 17 { k } else { *BASE.get(building)? };
    Some(palette_rows(block.get(k * 0x60..k * 0x60 + 0x60)?))
}

fn farm_images(file: &[u8], members: &[Vec<(usize, usize)>], index: usize) -> Option<Vec<Rgba>> {
    farm_palette(file, 0, 0)?;
    if index == 9 {
        // Le bloc des 17 palettes de 3 lignes : en carrés de couleurs
        let last = u32_at(file, 36)?;
        return Some(vec![swatches(&palette_rows(file.get(last..)?))]);
    }
    let parts = members.get(index)?;
    let mut out = Vec::new();
    for (v, pair) in parts.chunks(2).enumerate() {
        let [(cs, ce), (ts, te)] = pair else { continue };
        let Part::Cells(bank) = classify(file, *cs, *ce) else { continue };
        let pal = farm_palette(file, index, v)?;
        // Les groupes des OBJ commencent au plus petit groupe utilisé
        let minp = bank.cells.iter().flatten().map(|o| (o.a2 >> 12) as usize).min().unwrap_or(0);
        let mut rows = vec![[[128u8, 128, 128, 255]; 16]; 16];
        for (k, r) in pal.iter().enumerate() {
            if let Some(d) = rows.get_mut(minp + k) {
                *d = *r;
            }
        }
        let tiles = &file[*ts..*te];
        let unit = if tiles_needed(&bank, 128) <= tiles.len() { 128 } else { 32 };
        out.extend(bank_frames(&bank, tiles, unit, &ObjColors { ext: Vec::new(), rows }));
    }
    (!out.is_empty()).then_some(out)
}

fn pack_images_basic(file: &[u8], members: &[Vec<(usize, usize)>], index: usize) -> Option<Vec<Rgba>> {
    let parts = members.get(index)?;
    let mut out = Vec::new();
    let mut palette: Option<Vec<Row>> = None;
    let mut i = 0;
    while i < parts.len() {
        let (s, e) = parts[i];
        match classify(file, s, e) {
            Part::Lz(tiles) => {
                // Écran LZ77 qui suit ?
                let screen = parts.get(i + 1).and_then(|&(s2, e2)| match classify(file, s2, e2) {
                    Part::Lz(m) => Some(m),
                    _ => None,
                });
                if let Some(map) = screen {
                    if let Some(img) = render_bg(&tiles, &map, palette.as_deref().unwrap_or(&[]), None) {
                        out.push(img);
                    }
                    i += 2;
                    continue;
                }
            }
            Part::Cells(bank) => {
                let mut j = i + 1;
                let mut rows = None;
                if let Some(&(ps, pe)) = parts.get(j) {
                    if is_palette(&file[ps..pe]) && parts.get(j + 1).is_some() {
                        rows = Some(palette_rows(&file[ps..pe]));
                        j += 1;
                    }
                }
                if let Some(&(ts, te)) = parts.get(j) {
                    let tiles: Vec<u8> = match classify(file, ts, te) {
                        Part::Lz(d) => d,
                        _ => file[ts..te].to_vec(),
                    };
                    let unit = if tiles_needed(&bank, 128) <= tiles.len() { 128 } else { 32 };
                    let colors = ObjColors { ext: Vec::new(), rows: rows.or_else(|| palette.clone()).unwrap_or_default() };
                    out.extend(bank_frames(&bank, &tiles, unit, &colors));
                    i = j + 1;
                    continue;
                }
            }
            Part::Raw => {
                if is_palette(&file[s..e]) {
                    palette = Some(palette_rows(&file[s..e]));
                }
            }
        }
        i += 1;
    }
    (!out.is_empty()).then_some(out)
}

/// Plus petit groupe de couleurs des cases non vides (tuile ≠ 0) d'un écran.
fn min_group(map: &[u8]) -> Option<usize> {
    map.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).filter(|e| e & 0x3FF != 0).map(|e| (e >> 12) as usize).min()
}

fn render_bg(tiles: &[u8], map: &[u8], rows: &[Row], shift: Option<usize>) -> Option<Rgba> {
    let entries: Vec<u16> = map.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    if entries.is_empty() {
        return None;
    }
    // 8 bpp quand les tuiles y suffisent et que la palette couvre leurs valeurs (la palette peut n'avoir que 2
    // lignes : valeurs < 32) ; sinon 4 bpp (`title.bin` : 1 ou 5 lignes, valeurs jusqu'à 0xFF en 8 bpp)
    let max = entries.iter().map(|e| (e & 0x3FF) as usize).max().unwrap_or(0);
    let fits = (max + 1) * 64 <= tiles.len();
    let used = &tiles[..((max + 1) * 64).min(tiles.len())];
    // Icônes de `sconmap` : pixels 0x81-0x8F, leur ligne de couleurs est chargée en ligne 8 : la palette de
    // l'élément (une ligne utile) sert quelle que soit la ligne des pixels
    let mut highs = tiles.iter().filter(|&&v| v != 0).map(|v| v >> 4);
    let h0 = highs.next();
    let one_row = fits && h0.is_some() && highs.all(|h| Some(h) == h0) && h0.map_or(false, |h| h as usize >= rows.len());
    let covered = (used.iter().copied().max().unwrap_or(0) as usize) / 16 < rows.len();
    let bpp8 = fits && (one_row || covered || rows.is_empty());
    // 4 bpp : le jeu charge la palette de l'élément à la ligne du plus petit groupe de l'écran
    let maxp = entries.iter().map(|e| (e >> 12) as usize).max().unwrap_or(0);
    let shift = shift.unwrap_or(if maxp >= rows.len() { entries.iter().map(|e| (e >> 12) as usize).min().unwrap_or(0) } else { 0 });
    let wt = 32usize;
    let ht = entries.len().div_ceil(wt);
    let (w, h) = (wt * 8, ht * 8);
    let mut out = Rgba { width: w as u32, height: h as u32, data: vec![0; w * h * 4] };
    for (i, &e) in entries.iter().enumerate() {
        let (tx, ty) = (i % wt, i / wt);
        let (t, hf, vf, pal) = ((e & 0x3FF) as usize, e & 0x400 != 0, e & 0x800 != 0, (e >> 12) as usize);
        for y in 0..8 {
            for x in 0..8 {
                let (sx, sy) = (if hf { 7 - x } else { x }, if vf { 7 - y } else { y });
                let v = if bpp8 {
                    tiles.get(t * 64 + sy * 8 + sx).copied()
                } else {
                    tiles.get(t * 32 + sy * 4 + sx / 2).map(|b| (b >> (4 * (sx & 1))) & 15)
                };
                let Some(v) = v.filter(|&v| v != 0) else { continue };
                let c = if bpp8 {
                    let row = if one_row { Some(0) } else { Some(v as usize / 16) };
                    row.and_then(|r| rows.get(r)).map(|r| r[v as usize % 16])
                } else {
                    rows.get(pal.wrapping_sub(shift)).map(|r| r[v as usize])
                }
                .unwrap_or([v.wrapping_mul(17), v.wrapping_mul(17), v.wrapping_mul(17), 255]);
                let i = ((ty * 8 + y) * w + tx * 8 + x) * 4;
                out.data[i..i + 4].copy_from_slice(&c);
            }
        }
    }
    Some(out)
}

// ------------------------------------------------------------------------------------------------
//  Cartes map/map.bin
// ------------------------------------------------------------------------------------------------

/// En-tête d'une carte : (largeur, hauteur en cases de 8 px, début des tuiles, palette, écran, fin de l'écran).
fn map_header(file: &[u8], index: usize) -> Option<(usize, usize, usize, usize, usize, usize)> {
    let count = u32_at(file, 0)? / 4;
    if index >= count {
        return None;
    }
    let m = u32_at(file, 4 * index)?;
    if m == 0 {
        return None;
    }
    let a = u32_at(file, m)?;
    let (w, h) = (a & 0xFF, (a >> 8) & 0xFF);
    let n = u32_at(file, m + 28)?;
    let t = u32_at(file, m + 4)?;
    if w == 0 || h == 0 || a >> 16 != 0 || n > 64 || t != m + 32 + if n > 0 { 4 * (n + 1) } else { 0 } {
        return None;
    }
    let (p, s, e) = (u32_at(file, m + 8)?, u32_at(file, m + 12)?, u32_at(file, m + 16)?);
    if !(t < p && p <= s && s < e && e <= file.len()) || file.get(t) != Some(&0x10) || file.get(s) != Some(&0x10) {
        return None;
    }
    Some((w, h, t, p, s, e))
}

fn is_map_member(file: &[u8], index: usize) -> bool {
    map_header(file, index).is_some()
}

/// Nombre d'éléments de `map/map.bin` (table d'u32 au début, la première adresse donne le nombre : 89). Les
/// éléments d'adresse 0 sont vides (48-51, 65-71).
pub fn map_count(file: &[u8]) -> usize {
    u32_at(file, 0).map_or(0, |f| if f % 4 == 0 && f <= file.len() { f / 4 } else { 0 })
}

/// Une carte de `map/map.bin`, en image (largeur × 8, hauteur × 8 px).
///
/// Élément : u32 dimensions (largeur | hauteur << 8, en cases de 8 px), puis adresses dans le fichier : tuiles LZ77,
/// palette, écran LZ77, collisions LZ77 (1 octet par case), autre, fin ; puis un nombre N et N + 1 adresses
/// (objets de la carte). Éléments 0-9 = extérieurs (printemps à automne), 79-88 = les mêmes en hiver, 10+ = intérieurs.
///
/// - Tuiles (96 Ko une fois décompressées) : 0-32 Ko = tuiles 4 bpp de la couche 0 ; à partir de 32 Ko les tuiles
///   des couches 1 et 2, 64 octets par tuile, un octet par point (valeur 0-15).
/// - Écran : 3 couches de largeur × hauteur u16 (n° de tuile, retournements, groupe de couleurs), la couche 0 au fond.
/// - Palette : 30 lignes de 16 couleurs par moment de la journée (4 moments = 3840 octets dehors, 1 dedans) ; le jeu
///   (0x020c9624 / 0x020c968c) copie les lignes 0-13 dans la palette normale À PARTIR DE LA LIGNE 2 (les lignes 0-1
///   servent à l'interface) et 14-29 dans la palette étendue. Couche 0 : groupe g = ligne g - 2 ; couches 1 et 2 :
///   groupe g = ligne 14 + g (même règle dehors et dedans). On prend le 2e moment (jour) quand il y en a 4. Les points
///   transparents des trois couches montrent la couleur 0 (fond).
/// - Le jeu complète la palette et les tuiles avec `map/ground.bin` (herbe et sol de la saison : lignes 12-13,
///   22-29, tuiles 984+ des couches 0-1 et 700+ de la couche 2) et `map/mapextra.bin` (élément 0 : couleur des
///   arbres, lignes 5 et 21) : on prend le printemps (hiver pour 79-88). Sans ces fichiers (`&[]`), des trous restent.
pub fn map_image(file: &[u8], index: usize, ground: &[u8], mapextra: &[u8]) -> Option<Rgba> {
    let (w, h, t, p, s, e) = map_header(file, index)?;
    let mut tiles = nds_nitro::decompress_any(&file[t..p])?;
    let screen = nds_nitro::decompress_any(&file[s..e])?;
    let pal = &file[p..s];
    let n = w * h;
    if screen.len() < n * 6 || pal.len() < 960 {
        return None;
    }
    let blocks = pal.len() / 960;
    let blk = if blocks >= 4 { 1 } else { 0 };
    let mut colors: Vec<u16> = pal[blk * 960..blk * 960 + 960].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    // Compléments du jeu (fonctions 0x020f6390 et 0x020f65ec d'arm9)
    let (map_id, winter) = match index {
        79..=88 => (index - 79, true),
        _ => (index, false),
    };
    let outdoor = map_id < 10;
    // Copie de `len` octets de `src` (pris au moment `blk`, pas `stride`) en couleur n° `dest`
    let mut patch = |src: Option<&[u8]>, stride: usize, dest: usize, len: usize| {
        let Some(src) = src else { return };
        let at = if outdoor { blk * stride } else { stride };
        let Some(b) = src.get(at..at + len) else { return };
        for (k, c) in b.chunks_exact(2).enumerate() {
            if let Some(d) = colors.get_mut(dest + k) {
                *d = u16::from_le_bytes([c[0], c[1]]);
            }
        }
    };
    let lz = |off: usize, len: usize| ground.get(off..off + len).and_then(nds_nitro::decompress_any);
    let mut put_tiles = |data: Option<Vec<u8>>, at: usize| {
        // Le jeu charge ces tuiles après celles de la carte : elles les remplacent
        let Some(d) = data else { return };
        if let Some(dst) = tiles.get_mut(at..at + d.len()) {
            dst.copy_from_slice(&d);
        }
    };
    if !ground.is_empty() {
        if winter {
            patch(ground.get(0x6D5C..0x6D5C + 0x280), 0xA0, 0x190, 0xA0);
            put_tiles(lz(0x5A8C, 0x12CF), 0x158C0);
        } else {
            let common = ground.get(0x53D0..0x55D0);
            patch(common, 0x80, 0xC0, 0x40);
            patch(common.and_then(|c| c.get(0x40..)), 0x80, 0x1C0, 0x40);
            // Printemps : table de saisons d'arm9 (0x0215e264)
            let season = ground.get(0x1160..0x1460);
            patch(season.and_then(|c| c.get(0x20..)), 0xC0, 0x170, 0xA0);
            if outdoor && map_id != 1 {
                patch(season, 0xC0, 0x160, 0x20);
            }
            if outdoor {
                put_tiles(lz(0x3FC4, 0x45B), 0x7B00);
                put_tiles(lz(0x4420, 0xFAE), 0x15AC0);
                put_tiles(lz(0x0000, 0xEC7), 0x13500);
                if map_id != 1 {
                    put_tiles(lz(0x0EC8, 0x295), 0x12F00);
                }
            }
        }
    }
    if !winter && matches!(map_id, 0..=3 | 6 | 7) {
        if let Some(m0) = u32_at(mapextra, 0) {
            patch(mapextra.get(m0..m0 + 0x180), 0x60, 0x150, 0x20);
            if map_id == 0 {
                patch(mapextra.get(m0..m0 + 0x180), 0x60, 0x50, 0x20);
            }
        }
    }
    // Cartes 49-51 du jeu (fichiers 77-78) : ligne 0 et ligne 14 = élément 4 de `mapextra.bin` (4 variantes de 32
    // octets, la première)
    if matches!(index, 77 | 78) {
        if let Some(m4) = u32_at(mapextra, 16) {
            if let Some(b) = mapextra.get(m4..m4 + 32) {
                for (k, c) in b.chunks_exact(2).enumerate() {
                    let v = u16::from_le_bytes([c[0], c[1]]);
                    colors[k] = v;
                    if let Some(d) = colors.get_mut(224 + k) {
                        *d = v;
                    }
                }
            }
        }
    }
    let rgb: Vec<[u8; 4]> = colors.iter().map(|&c| bgr555(c)).collect();
    let row_set: Vec<bool> = colors.chunks(16).map(|r| r.iter().skip(1).any(|&c| c != 0)).collect();
    let (pw, ph) = (w * 8, h * 8);
    let line_of = |base: isize, g: usize| usize::try_from(base + g as isize).ok();
    // Couche 0 (tuiles 4 bpp, palette normale) : le jeu copie les lignes 0-13 du fichier en lignes 2-15 de la palette
    // (0x020c9624 : destination palette + 0x40) : groupe g = ligne g - 2
    let base0: isize = -2;
    // Fond de l'écran (couleur 0 de la ligne 0) sous les trois couches
    // (dehors seulement : dedans la couleur 0 est souvent une couleur-clé, magenta ou cyan)
    let back = if blocks >= 4 { rgb.first().copied().unwrap_or([0, 0, 0, 255]) } else { [0, 0, 0, 0] };
    let mut out = Rgba { width: pw as u32, height: ph as u32, data: back.repeat(pw * ph) };
    for layer in 0..3 {
        for k in 0..n {
            let en = u16::from_le_bytes([screen[2 * (layer * n + k)], screen[2 * (layer * n + k) + 1]]);
            let tile = (en & 0x3FF) as usize;
            if tile == 0 {
                continue;
            }
            let (hf, vf, g) = (en & 0x400 != 0, en & 0x800 != 0, (en >> 12) as usize);
            for y in 0..8 {
                for x in 0..8 {
                    let (sx, sy) = (if hf { 7 - x } else { x }, if vf { 7 - y } else { y });
                    let v = if layer >= 1 {
                        tiles.get(0x8000 + tile * 64 + sy * 8 + sx).map(|b| b & 15)
                    } else {
                        tiles.get(tile * 32 + sy * 4 + sx / 2).map(|b| (b >> (4 * (sx & 1))) & 15)
                    };
                    let Some(v) = v.filter(|&v| v != 0) else { continue };
                    let Some(line) = line_of(if layer == 0 { base0 } else { 14 }, g) else { continue };
                    // Ligne vide dans le fichier (remplie par le jeu, eau animée…) : transparent
                    if !row_set.get(line).copied().unwrap_or(false) {
                        continue;
                    }
                    let Some(c) = rgb.get(line * 16 + v as usize) else { continue };
                    let i = (((k / w) * 8 + y) * pw + (k % w) * 8 + x) * 4;
                    out.data[i..i + 4].copy_from_slice(c);
                }
            }
        }
    }
    Some(out)
}

// ------------------------------------------------------------------------------------------------
//  Textes
// ------------------------------------------------------------------------------------------------

/// `sound_data.sadl` (en-tête C : `#define` des n° de sons) et `sound_data.sarc` (script NITRO-Composer qui a servi à
/// fabriquer `sound_data.sdat`) sont du texte : leurs lignes.
pub fn sound_text(file: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(file).lines().map(|l| l.trim_end().to_string()).collect()
}

/// `message/itemmsg*.bin` : table d'u32 (adresses, la première donne le nombre) de textes terminés par 0 (version
/// anglaise : ASCII ; `itemmsg.bin` est en japonais Shift-JIS, montré tel quel). Une ligne par texte.
pub fn message_lines(file: &[u8]) -> Option<Vec<String>> {
    let first = u32_at(file, 0)?;
    if first < 4 || first % 4 != 0 || first > file.len() {
        return None;
    }
    let mut out = Vec::new();
    for i in 0..first / 4 {
        let s = u32_at(file, 4 * i)?;
        if s == first {
            out.push(format!("{i:03}: (table)"));
            continue;
        }
        let tail = file.get(s..)?;
        let n = tail.iter().position(|&b| b == 0).unwrap_or(tail.len());
        let text: String = tail[..n]
            .iter()
            .map(|&b| match b {
                b'\n' => "\\n".to_string(),
                0x20..=0x7E => (b as char).to_string(),
                _ => format!("<{b:02x}>"),
            })
            .collect();
        out.push(format!("{i:03}: {text}"));
    }
    Some(out)
}

// ------------------------------------------------------------------------------------------------
//  Sons : noms de sound_data.sadl / sound_data.sarc -> fichiers de sound_data.sdat
// ------------------------------------------------------------------------------------------------

/// Un son nommé par `sound_data.sadl` (ou `.sarc`), retrouvé dans `sound_data.sdat`.
#[derive(Clone, Debug, PartialEq)]
pub struct SadlSound {
    /// Le nom du `#define` (`WAVE_BGM_SPRING`, `SPRING`, `GROUP_BGM_SPRING`...).
    pub name: String,
    /// Ce que c'est dans le SDAT : "sseq" (séquence), "ssar" (archive de séquences), "sbnk" (banque), "swar" (archive
    /// d'ondes), "strm" (flux) ou "group" (groupe : son premier membre).
    pub kind: &'static str,
    /// Le n° du `#define` (n° dans sa catégorie du SDAT).
    pub number: usize,
    /// Le n° du fichier dans `nds_nitro::sdat::files(sdat)` (= membre `#n` de l'archive dans F6).
    pub file: usize,
    /// Le n° parmi les fichiers jouables (`sseq` et `strm`, dans l'ordre de `sdat::files`) : `c.anim` de la lecture
    /// d'une archive SDAT entière dans F6. `None` pour une banque ou une archive d'ondes.
    pub play: Option<usize>,
}

// Catégories d'INFO du SDAT : séquences, archives de séquences, banques, ondes, lecteurs, groupes, lecteurs 2, flux
const SDAT_KINDS: [&str; 8] = ["sseq", "ssar", "sbnk", "swar", "", "group", "", "strm"];

/// Les noms du SDAT : (nom, catégorie, n°) par les blocs SYMB et INFO.
fn sdat_symbols(sdat: &[u8]) -> Vec<(String, usize, usize)> {
    let mut out = Vec::new();
    let (Some(symb), Some(info)) = (u32_at(sdat, 0x10), u32_at(sdat, 0x18)) else { return out };
    if symb == 0 || info == 0 || sdat.get(0..4) != Some(b"SDAT") {
        return out;
    }
    for cat in [0usize, 1, 2, 3, 5, 7] {
        let Some(names_at) = u32_at(sdat, symb + 8 + cat * 4) else { continue };
        if names_at == 0 {
            continue;
        }
        let step = if cat == 1 { 8 } else { 4 };
        let Some(count) = u32_at(sdat, symb + names_at) else { continue };
        for i in 0..count.min(65536) {
            let Some(at) = u32_at(sdat, symb + names_at + 4 + i * step) else { break };
            if at == 0 {
                continue;
            }
            let Some(rest) = sdat.get(symb + at..) else { continue };
            let name = String::from_utf8_lossy(&rest[..rest.iter().position(|b| *b == 0).unwrap_or(rest.len())]).into_owned();
            out.push((name, cat, i));
        }
    }
    out
}

/// L'entrée n° `i` de la catégorie `cat` d'INFO (position dans le SDAT).
fn sdat_info(sdat: &[u8], cat: usize, i: usize) -> Option<usize> {
    let info = u32_at(sdat, 0x18)?;
    let table = info + u32_at(sdat, info + 8 + cat * 4)?;
    if i >= u32_at(sdat, table)? {
        return None;
    }
    let e = u32_at(sdat, table + 4 + 4 * i)?;
    (e != 0).then_some(info + e)
}

/// Le n° de fichier de la FAT de l'élément `i` de la catégorie `cat` ; un groupe donne celui de son premier membre
/// (entrée de groupe : u32 nombre, puis 8 octets par membre : u8 type 0 séquence, 1 banque, 2 ondes, 3 archive de
/// séquences ; u32 n°).
fn sdat_fat_id(sdat: &[u8], cat: usize, i: usize) -> Option<usize> {
    let e = sdat_info(sdat, cat, i)?;
    if cat == 5 {
        if u32_at(sdat, e)? == 0 {
            return None;
        }
        let member_cat = match *sdat.get(e + 4)? {
            0 => 0,
            1 => 2,
            2 => 3,
            3 => 1,
            _ => return None,
        };
        return sdat_fat_id(sdat, member_cat, u32_at(sdat, e + 8)?);
    }
    u16_at(sdat, e)
}

fn sadl_lookup(names: &[(String, usize)], sdat: &[u8]) -> Vec<SadlSound> {
    let symbols = sdat_symbols(sdat);
    let files = nds_nitro::sdat::files(sdat).unwrap_or_default();
    let fat = u32_at(sdat, 0x20).unwrap_or(0);
    let mut out = Vec::new();
    for (name, value) in names {
        // Le nom d'abord ; un groupe sans nom dans le SDAT n'est pas cherché par son n° (les catégories se recoupent)
        let Some(&(_, cat, number)) = symbols.iter().find(|(n, _, _)| n == name) else { continue };
        let _ = value;
        let Some(id) = sdat_fat_id(sdat, cat, number) else { continue };
        let Some(start) = u32_at(sdat, fat + 12 + id * 16) else { continue };
        let Some(file) = files.iter().position(|f| f.start == start) else { continue };
        let ext = files[file].ext;
        let play = (ext == "sseq" || ext == "strm").then(|| files[..file].iter().filter(|f| f.ext == "sseq" || f.ext == "strm").count());
        out.push(SadlSound { name: name.clone(), kind: SDAT_KINDS[cat], number, file, play });
    }
    out
}

/// `sound/sound_data.sadl` : en-tête C écrit par NITRO-Composer, une ligne `#define NOM n°` par élément de
/// `sound_data.sdat` (dans l'ordre : `WAVE_*` archives d'ondes 0-48, `BANK_*` banques 0-48, séquences sans préfixe
/// 1-48 = musiques et 100-231 = bruitages, `GC_MINKA2` = le flux, `GROUP_*` groupes 0-47). Chaque nom est cherché dans
/// les noms du SDAT (bloc SYMB, mêmes noms) : rend pour chacun où le trouver (voir `SadlSound`). Les 326 sont
/// retrouvés ; des bruitages partagent un fichier (`DECIDE` et `DECIDE_2`...), un groupe rend son premier membre. Les
/// `#define` absents du SDAT sont sautés.
pub fn sadl_entries(sadl: &[u8], sdat: &[u8]) -> Vec<SadlSound> {
    let names: Vec<(String, usize)> = String::from_utf8_lossy(sadl)
        .lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            (w.next()? == "#define").then_some(())?;
            let name = w.next()?.to_string();
            let value = w.next()?.parse().ok()?;
            Some((name, value))
        })
        .collect();
    sadl_lookup(&names, sdat)
}

/// Comme `sadl_entries` : (nom, n° du fichier dans `nds_nitro::sdat::files(sdat)`), pour jouer le membre `#n`.
pub fn sadl_sounds(sadl: &[u8], sdat: &[u8]) -> Vec<(String, usize)> {
    sadl_entries(sadl, sdat).into_iter().map(|s| (s.name, s.file)).collect()
}

/// `sound/sound_data.sarc` : script NITRO-Composer (`NOM : TYPE, "fichier"` sous `@WAVEARC`, `@BANK`, `@SEQ`,
/// `@SEQARC` ; `NOM = n:` sous `@GROUP`). Les noms trouvés dans le SDAT, comme `sadl_entries`. Dans Harvest Moon DS
/// ce fichier est l'exemple livré avec le SDK (Mario Kart 64 : `WAVE_MK64`, `SEQ_MARIOKART64_TITLE`...) : aucun de
/// ses noms n'est dans `sound_data.sdat`, la liste est vide (ces sons ne sont pas dans la ROM).
pub fn sarc_entries(sarc: &[u8], sdat: &[u8]) -> Vec<SadlSound> {
    let names: Vec<(String, usize)> = String::from_utf8_lossy(sarc)
        .lines()
        .filter_map(|l| {
            let l = l.split(';').next()?.trim();
            if l.is_empty() || l.starts_with('@') {
                return None;
            }
            let cut = l.find([':', '='])?;
            let name = l[..cut].trim();
            (!name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !name.chars().all(|c| c.is_ascii_digit())).then(|| (name.to_string(), 0))
        })
        .collect();
    sadl_lookup(&names, sdat)
}

/// Comme `sarc_entries` : (nom, n° du fichier dans `nds_nitro::sdat::files(sdat)`).
pub fn sarc_sounds(sarc: &[u8], sdat: &[u8]) -> Vec<(String, usize)> {
    sarc_entries(sarc, sdat).into_iter().map(|s| (s.name, s.file)).collect()
}

// ------------------------------------------------------------------------------------------------
//  effect/effect.bin
// ------------------------------------------------------------------------------------------------

/// `effect/effect.bin` : u32 début des tuiles (8), u32 début de la palette (0x6388) ; de 8 à la palette, des OBJ 16×16
/// de 256 octets (4 tuiles 8 bpp de 64 octets, rangement 1D), puis 5 lignes de 16 couleurs (chargées dans la palette
/// étendue OBJ n° 7, voir `obj_palettes`). 100 emplacements : bulles au-dessus des personnages (cœurs, « ! », « ? »,
/// gouttes, notes, « ... », « Zzz », lettres GOOD/BAD...), éclaboussures, étincelles, panier ; les emplacements 52-57
/// sont des OBJ bitmap 16 bits (bit 15 = opaque) : les ombres 16×8, 16×8 et 32×16 ; dans les 90-93, les blocs de 64
/// octets qui ont des octets ≥ 0x50 (au-delà des 80 couleurs) sont 2 tuiles 4 bpp = une image 16×8 (rides dans l'eau,
/// goutte ; couleurs : ligne 0 de la palette du fichier). Les
/// cellules et animations du jeu sont dans son code (pas lues) : les images sont rendues seules, dans l'ordre du
/// fichier, avec la palette OBJ n° 7 de `colors` (`obj_palettes` du jeu ; ses lignes 5-8 viennent de `item/break.bin`).
pub fn effect_frames(effect: &[u8], colors: &ObjColors) -> Option<Vec<Rgba>> {
    let start = u32_at(effect, 0)?;
    let pal = u32_at(effect, 4)?;
    if start < 8 || pal <= start || pal > effect.len() || (pal - start) % 64 != 0 {
        return None;
    }
    let own: Vec<Row> = palette_rows(effect.get(pal..(pal + 0xA0).min(effect.len()))?);
    let color = |v: u8| -> [u8; 4] {
        if let Some(c) = colors.ext.get(7 * 256 + v as usize) {
            if *c != [255, 0, 255, 255] {
                return *c;
            }
        }
        own.get(v as usize / 16).map(|r| r[v as usize % 16]).unwrap_or([v, v, v, 255])
    };
    let tiles = &effect[start..pal];
    let slots: Vec<&[u8]> = tiles.chunks(256).collect();
    // OBJ bitmap : chaque u16 non nul a le bit 15
    let is_bitmap = |d: &[u8]| d.chunks_exact(2).any(|c| c != [0, 0]) && d.chunks_exact(2).all(|c| c == [0, 0] || c[1] & 0x80 != 0);
    let blank = |w: usize, h: usize| Rgba { width: w as u32, height: h as u32, data: vec![0; w * h * 4] };
    let mut out = Vec::new();
    let mut s = 0;
    while s < slots.len() {
        if is_bitmap(slots[s]) {
            // Une suite d'OBJ bitmap : 16×8, 16×8 puis 32×16 (4 emplacements) tant qu'il y a la place
            let mut run = s;
            while run < slots.len() && (is_bitmap(slots[run]) || slots[run].iter().all(|&v| v == 0)) {
                run += 1;
            }
            let bytes = &tiles[s * 256..(run * 256).min(tiles.len())];
            let mut p = 0;
            let mut k = 0;
            while p < bytes.len() {
                let (w, h) = if k < 2 || bytes.len() - p < 1024 { (16, 8) } else { (32, 16) };
                let mut img = blank(w, h);
                for i in 0..w * h {
                    let Some(c) = bytes.get(p + 2 * i..p + 2 * i + 2) else { break };
                    let v = u16::from_le_bytes([c[0], c[1]]);
                    if v & 0x8000 != 0 {
                        let mut px = bgr555(v);
                        px[3] = 160;
                        img.data[i * 4..i * 4 + 4].copy_from_slice(&px);
                    }
                }
                out.push(img);
                p += w * h * 2;
                k += 1;
            }
            s = run;
            continue;
        }
        // Tuiles 4 bpp (rides dans l'eau, goutte) : 2 tuiles de 32 octets = une image 16×8, ligne 0 du fichier
        let unit4 = |q: usize| slots[s].get(q * 64..q * 64 + 64).map_or(false, |t| t.iter().any(|&v| v >= 0x50));
        for q in (0..4).filter(|&q| unit4(q)) {
            let t = &slots[s][q * 64..q * 64 + 64];
            let mut img = blank(16, 8);
            for i in 0..128 {
                let (tile, j) = (i / 64, i % 64);
                let v = (t[tile * 32 + j / 2] >> ((j % 2) * 4)) & 15;
                if v == 0 {
                    continue;
                }
                let c = own.first().map_or([v * 17, v * 17, v * 17, 255], |r| r[v as usize]);
                let d = ((j / 8) * 16 + tile * 8 + j % 8) * 4;
                img.data[d..d + 4].copy_from_slice(&c);
            }
            out.push(img);
        }
        let rest: Vec<usize> = (0..4).filter(|&q| !unit4(q)).collect();
        let any4 = rest.len() < 4;
        let mut img = blank(16, 16);
        let mut used = false;
        for &q in &rest {
            let Some(t) = slots[s].get(q * 64..q * 64 + 64) else { continue };
            for (i, &v) in t.iter().enumerate() {
                if v == 0 {
                    continue;
                }
                used = true;
                let (x, y) = ((q % 2) * 8 + i % 8, (q / 2) * 8 + i / 8);
                let d = (y * 16 + x) * 4;
                img.data[d..d + 4].copy_from_slice(&color(v));
            }
        }
        if used || !any4 {
            out.push(img);
        }
        s += 1;
    }
    Some(out)
}

// ------------------------------------------------------------------------------------------------
//  map/dropdata.bin
// ------------------------------------------------------------------------------------------------

/// `map/dropdata.bin` : les objets semés sur la ferme (fonction 0x020bf9b0 d'arm9). 6 u32 au début = début des 6
/// zones du champ ; chaque zone = 15 tables de 52 octets (une par situation, n° choisi par le jeu dans la table
/// 0x0215be34 d'arm9) ; une table = 26 paires d'octets (minimum, maximum) : le jeu tire un nombre entre les deux pour
/// chaque sorte d'objet. Les paires 0-22 posent les objets n° 3-22, 2, 1, 0 (table 0x0215c088 d'arm9 ; 0-2 et 3-22
/// par deux fonctions différentes), les paires 23-25 ont leurs propres fonctions. Rend un texte lisible : une ligne
/// par table non vide, « sorte : min-max ».
pub fn dropdata_lines(file: &[u8]) -> Option<Vec<String>> {
    const KINDS: [u8; 26] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 2, 1, 0, 255, 23, 3];
    let first = u32_at(file, 0)?;
    if first < 4 || first % 4 != 0 || first > file.len() {
        return None;
    }
    let zones: Vec<usize> = (0..first / 4).filter_map(|i| u32_at(file, 4 * i)).collect();
    let mut out = vec![format!("{} zones, 15 tables de 26 paires (min-max) chacune ; « objet n° » = sorte d'objet posée", zones.len())];
    for (z, &s) in zones.iter().enumerate() {
        let end = zones.get(z + 1).copied().unwrap_or(file.len()).min(file.len());
        if s > end {
            return None;
        }
        out.push(format!("Zone {z} :"));
        for t in 0..(end - s) / 52 {
            let rec = &file[s + 52 * t..s + 52 * t + 52];
            let parts: Vec<String> = (0..26)
                .filter(|&k| rec[2 * k] != 0 || rec[2 * k + 1] != 0)
                .map(|k| {
                    let what = match k {
                        23 => "special 23".to_string(),
                        24 => "special 24".to_string(),
                        25 => "special 25".to_string(),
                        _ => format!("objet {}", KINDS[k]),
                    };
                    format!("{what}: {}-{}", rec[2 * k], rec[2 * k + 1])
                })
                .collect();
            if parts.is_empty() {
                out.push(format!("  table {t:2}: (vide)"));
            } else {
                out.push(format!("  table {t:2}: {}", parts.join(", ")));
            }
        }
    }
    Some(out)
}

// ------------------------------------------------------------------------------------------------
//  item/item.bin
// ------------------------------------------------------------------------------------------------

/// `item/item.bin` : les icônes des objets (outils, minerais, plats, graines, légumes, poissons...), mises bout à bout
/// sans table : chaque icône = tuiles 4 bpp (rangement 1D) puis sa ligne de 16 couleurs (32 octets, couleur 0 =
/// transparente : 0x03E0 vert ou 0x7C1F magenta le plus souvent). Presque toutes font 16×16 (128 + 32 octets) ; une
/// suite au milieu fait 32×32 (512 + 32 octets : légumes et fleurs en grand). On marche : après chaque icône, 32×32 si
/// une ligne de couleurs commence à +512 et pas à +128, sinon 16×16. Vers la fin, un bloc de 96 lignes de couleurs
/// collées (0x11BC0-0x127C0, couleurs de rechange ? pas montrées) est sauté ; une dernière icône le suit. 407 icônes.
pub fn item_icons(file: &[u8]) -> Option<Vec<Rgba>> {
    let transparent = |q: usize| matches!(u16_at(file, q), Some(0x03E0) | Some(0x7C1F));
    let row_ok = |q: usize| q + 32 <= file.len() && (0..16).all(|i| u16_at(file, q + 2 * i).map_or(false, |v| v < 0x8000));
    // Le bloc de lignes de couleurs de la fin : 8 lignes de suite qui commencent par la couleur transparente (la
    // première est encore celle de la dernière icône d'avant)
    let block = (0..file.len() / 32).map(|i| i * 32).find(|&q| (0..8).all(|k| transparent(q + 32 * k) && row_ok(q + 32 * k)));
    let (end, resume) = match block {
        Some(b) => {
            let mut r = b + 32;
            while transparent(r) && row_ok(r) {
                r += 32;
            }
            (b + 32, r)
        }
        None => (file.len(), file.len()),
    };
    let mut out = Vec::new();
    let mut p = 0;
    loop {
        let limit = if p >= resume { file.len() } else { end };
        if p + 160 > limit {
            if p < resume && resume + 160 <= file.len() {
                p = resume;
                continue;
            }
            break;
        }
        let end = limit;
        let size = if !(transparent(p + 128) && row_ok(p + 128)) && transparent(p + 512) && row_ok(p + 512) && p + 544 <= end { 32 } else { 16 };
        let bytes = size * size / 2;
        let row = palette_rows(file.get(p + bytes..p + bytes + 32)?).first().copied()?;
        let mut img = Rgba { width: size as u32, height: size as u32, data: vec![0; size * size * 4] };
        let per_row = size / 8;
        for t in 0..bytes / 32 {
            let tile = &file[p + 32 * t..p + 32 * t + 32];
            for i in 0..64 {
                let v = (tile[i / 2] >> ((i % 2) * 4)) & 15;
                if v == 0 {
                    continue;
                }
                let (x, y) = ((t % per_row) * 8 + i % 8, (t / per_row) * 8 + i / 8);
                let d = (y * size + x) * 4;
                img.data[d..d + 4].copy_from_slice(&row[v as usize]);
            }
        }
        out.push(img);
        p += bytes + 32;
    }
    (!out.is_empty()).then_some(out)
}
