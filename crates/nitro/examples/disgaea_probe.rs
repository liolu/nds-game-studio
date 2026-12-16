//! Essai des formats de Disgaea DS : `disgaea_probe <rom> <dossier de sortie>`.

use nds_nitro::disgaea;

use nds_nitro::Rgba;
use std::collections::BTreeMap;

#[derive(Default)]
struct Stat {
    files: usize,
    ok: usize,
    errors: Vec<String>,
}

impl Stat {
    fn add(&mut self, name: &str, ok: bool, why: &str) {
        self.files += 1;
        if ok {
            self.ok += 1;
        } else if self.errors.len() < 5 {
            self.errors.push(format!("{name}: {why}"));
        }
    }
}

/// Planche : les images côte à côte, `cols` par ligne, cases de la taille de la plus grande (bornée).
fn sheet(images: &[(String, Rgba)], cols: usize, max_cell: u32) -> Option<Rgba> {
    if images.is_empty() {
        return None;
    }
    let cw = images.iter().map(|(_, i)| i.width).max()?.min(max_cell) as usize + 2;
    let ch = images.iter().map(|(_, i)| i.height).max()?.min(max_cell) as usize + 2;
    let cols = cols.min(images.len());
    let rows = images.len().div_ceil(cols);
    let (w, h) = (cw * cols, ch * rows);
    let mut data = vec![40u8; w * h * 4];
    for (n, (_, img)) in images.iter().enumerate() {
        let (bx, by) = ((n % cols) * cw + 1, (n / cols) * ch + 1);
        for y in 0..(img.height as usize).min(ch - 2) {
            for x in 0..(img.width as usize).min(cw - 2) {
                let s = (y * img.width as usize + x) * 4;
                let d = ((by + y) * w + bx + x) * 4;
                let a = img.data[s + 3] as u32;
                for k in 0..3 {
                    data[d + k] = ((img.data[s + k] as u32 * a + 40 * (255 - a)) / 255) as u8;
                }
                data[d + 3] = 255;
            }
        }
    }
    Some(Rgba { width: w as u32, height: h as u32, data })
}

fn save(dir: &str, name: &str, img: &Rgba) {
    let path = format!("{dir}/{name}.png");
    image::save_buffer(&path, &img.data, img.width, img.height, image::ExtendedColorType::Rgba8).expect("png");
    println!("  -> {path} ({}x{})", img.width, img.height);
}

fn ext(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rom = std::fs::read(&args[0]).expect("rom");
    let out = &args[1];
    std::fs::create_dir_all(out).ok();
    let files = nds_nitro::nitrofs::read(&rom).expect("nitrofs");
    let get = |path: &str| files.iter().find(|f| f.path.ends_with(path)).map(|f| &rom[f.start..f.end]);
    let sprts = get("sprts.bin").expect("sprts.bin");
    let chtex = get("chtex.bin").expect("chtex.bin");
    let chclut = get("chclut.bin").expect("chclut.bin");
    // Les armes seules : 7 sortes, formes 0 à 19.
    {
        let mut imgs = Vec::new();
        for kind in 1..=7u8 {
            for id in 0..20u16 {
                if let Some(img) = disgaea::weapon_image(chtex, chclut, sprts, disgaea::Weapon { kind, id }, 0) {
                    imgs.push((String::new(), img));
                }
            }
        }
        println!("armes : {} images", imgs.len());
        for (n, chunk) in imgs.chunks(80).enumerate() {
            if let Some(img) = sheet(chunk, 20, 64) {
                save(out, &format!("weapons_{n}"), &img);
            }
        }
    }
    let mut old_skipped = 0usize;

    let mut stats: BTreeMap<String, Stat> = BTreeMap::new();
    let mut sheets: BTreeMap<String, Vec<(String, Rgba)>> = BTreeMap::new();
    let mut texts: Vec<String> = Vec::new();
    let mut hidden_total = 0usize;
    let mut fails: Vec<String> = Vec::new();
    let mut weapon_shown: BTreeMap<String, usize> = BTreeMap::new();

    // Un fichier seul ou un membre d'archive.
    let one = |name: &str, data: &[u8], group: &str, stats: &mut BTreeMap<String, Stat>, sheets: &mut BTreeMap<String, Vec<(String, Rgba)>>| {
        let key = format!("{group}.{}", ext(name));
        let st = stats.entry(key.clone()).or_default();
        if data.starts_with(b"IMY\0") {
            match disgaea::read_imy(data) {
                Some(img) => {
                    st.add(name, true, "");
                    sheets.entry(key).or_default().push((name.to_string(), img));
                }
                None => st.add(name, false, "imy"),
            }
        } else if data.starts_with(b"MAP") {
            match disgaea::read_mpb(data) {
                Some(img) => {
                    st.add(name, true, "");
                    sheets.entry(key).or_default().push((name.to_string(), img));
                }
                None => st.add(name, false, "map"),
            }
        } else if data.starts_with(b"STRM") {
            let r = nds_nitro::sdat::read_strm(data);
            st.add(name, r.is_ok(), &format!("{:?}", r.err()));
        } else if data.starts_with(b"SWAV") {
            let r = nds_nitro::sdat::read_swav(data);
            st.add(name, r.is_ok(), &format!("{:?}", r.err()));
        } else if data.starts_with(b"DSARC") {
            let r = disgaea::dsarc_entries(data);
            st.add(name, r.is_some(), "dsarc");
        } else if group == "table.dat" {
            let r = disgaea::table_lines(data).unwrap_or_else(|| disgaea::text_lines(data));
            st.add(name, !r.is_empty(), "table");
        } else {
            let packed = nds_nitro::decompress_any(data).is_some();
            st.add(name, false, if packed { "LZ (pas lu)" } else { "inconnu" });
        }
    };

    for f in &files {
        let name = f.path.rsplit('/').next().unwrap_or(&f.path).to_string();
        let data = &rom[f.start..f.end];
        let e = ext(&name);
        match e.as_str() {
            "dat" => {
                let st = stats.entry("root.dat".into()).or_default();
                match disgaea::dsarc_entries(data) {
                    Some(entries) => {
                        st.add(&name, true, "");
                        for en in &entries {
                            one(&en.name, &data[en.start..en.end], &name, &mut stats, &mut sheets);
                        }
                    }
                    None => {
                        let lines = disgaea::text_lines(data);
                        st.add(&name, !lines.is_empty(), "pas une DSARC");
                        texts.push(format!("== {name} : {} lignes", lines.len()));
                        texts.extend(lines.into_iter().take(15));
                    }
                }
            }
            "tbl" => {
                let arc = get(name.trim_end_matches(".tbl"));
                let r = disgaea::tbl_lines(data, arc);
                stats.entry("root.tbl".into()).or_default().add(&name, r.is_some(), "tbl");
                if let Some(lines) = r {
                    texts.push(format!("== {name}"));
                    texts.extend(lines.into_iter().take(4));
                }
            }
            "amd" => {
                let stem = name.trim_end_matches(".amd");
                let st_name = "root.amd (animations)".to_string();
                let Some(amt) = get(&format!("{stem}.amt")) else {
                    stats.entry(st_name).or_default().add(&name, false, "pas de .amt");
                    continue;
                };
                let n = disgaea::amt_entries(amt).map(|v| v.len()).unwrap_or(0);
                stats.entry("root.amt".into()).or_default().add(&name, n > 0, "amt");
                let mut first: Option<(String, Rgba)> = None;
                let best = disgaea::chara_first_animation(data, amt);
                for i in 0..n {
                    old_skipped += disgaea::chara_animation(data, amt, sprts, i).map(|r| r.2.skipped).unwrap_or(0);
                    let r = disgaea::chara_animation_full(data, amt, sprts, chtex, chclut, i, None);
                    let ok = r.as_ref().map(|(_, f, _)| !f.is_empty()).unwrap_or(false);
                    let st = stats.entry(st_name.clone()).or_default();
                    st.add(&format!("{stem}#{i}"), ok, "rien à dessiner");
                    if !ok && !fails.iter().any(|f: &String| f.starts_with(stem)) {
                        fails.push(format!("{stem}#{i}"));
                    }
                    let sk = stats.entry("root.amd (morceaux sautés/dessinés)".into()).or_default();
                    if let Some((id, frames, s)) = r {
                        sk.files += s.drawn + s.skipped;
                        sk.ok += s.drawn;
                        hidden_total += s.hidden;
                        if i == best && !frames.is_empty() {
                            first = Some((format!("{stem}#{id}"), frames[0].0.clone()));
                        }
                        // Toutes les images de quelques animations choisies.
                        // Morceaux sur la palette commune (source 8 à 15) : une image de quelques animations.
                        let common = disgaea::amt_entries(amt)
                            .and_then(|e| e.get(i).copied())
                            .and_then(|e| data.get(e.offset..e.offset + e.size))
                            .and_then(disgaea::amd_animation)
                            .map(|(_, p)| p.iter().any(|p| p.palette_source >= 8))
                            .unwrap_or(false);
                        if common && sheets.get("common_palette").map(|v| v.len()).unwrap_or(0) < 40 && frames.len() > 0 {
                            sheets.entry("common_palette".into()).or_default().push((String::new(), frames[frames.len() / 2].0.clone()));
                        }
                        let wid = disgaea::chara_weapon_kinds(data, amt, i);
                        if ["ch_0001", "ch_0002", "ch_1010", "ch_2010", "ch_5014"].contains(&stem) && !wid.is_empty() && *weapon_shown.entry(stem.to_string()).or_insert(0) < 6 {
                            *weapon_shown.get_mut(stem).unwrap() += 1;
                            // Une image au milieu de l'animation, une par sorte d'arme présente.
                            for k in wid {
                                let w = Some(disgaea::Weapon { kind: k, id: 0 });
                                if let Some((_, fr, _)) = disgaea::chara_animation_full(data, amt, sprts, chtex, chclut, i, w) {
                                    if let Some((img, _)) = fr.get(fr.len() / 2) {
                                        sheets.entry("weapon_held".into()).or_default().push((String::new(), img.clone()));
                                    }
                                }
                            }
                        }
                        if ["ch_0002", "ch_1001", "ch_5014", "ch_4011", "ch_5028"].contains(&stem) && i < 12 {
                            let sh: Vec<(String, Rgba)> = frames.iter().map(|(img, _)| (String::new(), img.clone())).collect();
                            sheets.entry(format!("anim_{stem}")).or_default().extend(sh.into_iter().take(10));
                        }
                    }
                }
                if let Some(f) = first {
                    sheets.entry("chara_first".into()).or_default().push(f);
                }
            }
            "amt" => {}
            "imy" | "mpb" => one(&name, data, "root", &mut stats, &mut sheets),
            "bin" | "fnt" | "lst" => {
                let lines = disgaea::text_lines(data);
                stats.entry(format!("root.{e}")).or_default().add(&name, !lines.is_empty(), "texte");
                texts.push(format!("== {name} : {} lignes", lines.len()));
                texts.extend(lines.into_iter().take(5));
            }
            _ => {
                stats.entry(format!("root.{e}")).or_default().add(&name, false, "?");
            }
        }
    }

    // table.dat en texte, pour lire.
    if let Some(t) = get("table.dat") {
        for en in disgaea::dsarc_entries(t).unwrap_or_default() {
            let d = &t[en.start..en.end];
            let lines = disgaea::table_lines(d).unwrap_or_else(|| disgaea::text_lines(d));
            texts.push(format!("== table.dat/{} : {} lignes", en.name, lines.len()));
            texts.extend(lines.into_iter().take(4));
        }
    }

    println!("animations sans image (1re par fichier) : {fails:?}");
    println!("morceaux sautés sans chtex/chclut : {old_skipped} ; cachés comme le jeu : {hidden_total}");
    println!("format : fichiers / lus / échecs");
    for (k, s) in &stats {
        println!("{k:40} {:6} {:6} {:6}", s.files, s.ok, s.files - s.ok);
        for e in &s.errors {
            println!("      {e}");
        }
    }
    std::fs::write(format!("{out}/texts.txt"), texts.join("\n")).ok();
    for (k, imgs) in &sheets {
        // Plusieurs planches de 48 images au plus.
        for (n, chunk) in imgs.chunks(48).enumerate().take(4) {
            if let Some(img) = sheet(chunk, 8, 256) {
                save(out, &format!("{}_{n}", k.replace(['/', '.', ' ', '(', ')'], "_")), &img);
            }
        }
    }
}
