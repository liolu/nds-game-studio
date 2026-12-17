use nds_nitro::callofduty;

use nds_nitro::Rgba;
use std::collections::BTreeMap;

fn save_sheet(images: &[Rgba], cols: usize, path: &std::path::Path) {
    if images.is_empty() {
        return;
    }
    let cw = images.iter().map(|i| i.width).max().unwrap_or(1) as usize;
    let ch = images.iter().map(|i| i.height).max().unwrap_or(1) as usize;
    let rows = images.len().div_ceil(cols);
    let (w, h) = (cw * cols, ch * rows);
    let mut buf = vec![40u8; w * h * 4];
    for (n, img) in images.iter().enumerate() {
        let (ox, oy) = ((n % cols) * cw, (n / cols) * ch);
        for y in 0..img.height as usize {
            for x in 0..img.width as usize {
                let s = (y * img.width as usize + x) * 4;
                let d = ((oy + y) * w + ox + x) * 4;
                if let (Some(src), true) = (img.data.get(s..s + 4), d + 4 <= buf.len()) {
                    buf[d..d + 4].copy_from_slice(src);
                }
            }
        }
    }
    image::RgbaImage::from_raw(w as u32, h as u32, buf).unwrap().save(path).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let rom = std::fs::read(&args[1]).expect("rom");
    let out = std::path::PathBuf::from(&args[2]);
    std::fs::create_dir_all(&out).unwrap();
    let fs = nds_nitro::nitrofs::read(&rom).expect("fs");
    let get = |name: &str| fs.iter().find(|f| f.path == name).map(|f| &rom[f.start..f.end]);
    let (info, names, data) = (get("FileInfo.bin").unwrap(), get("FileNames.bin").unwrap(), get("FileData.bin").unwrap());
    let list = callofduty::files(info, names, data.len()).expect("files");
    let covered: usize = list.iter().map(|f| f.end - f.start).sum();
    println!("{} fichiers, {} / {} octets couverts", list.len(), covered, data.len());
    let member = |f: &callofduty::CodFile| {
        let raw = &data[f.start..f.end];
        if f.compressed { callofduty::unpack(raw) } else { raw.to_vec() }
    };
    // Recensement : extension -> têtes (après décompression)
    let mut ext: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    let mut bad_lz = 0;
    for f in &list {
        let x = f.path.rsplit('.').next().unwrap_or("").to_string();
        let m = member(f);
        if f.compressed && m.len() == f.end - f.start && m.first() == Some(&0x10) {
            bad_lz += 1;
        }
        let head: String = m.iter().take(4).map(|&c| if c.is_ascii_graphic() { c as char } else { '.' }).collect();
        *ext.entry(x).or_default().entry(head).or_default() += 1;
    }
    println!("LZ ratés : {bad_lz}");
    for (x, heads) in &ext {
        let mut h: Vec<_> = heads.iter().collect();
        h.sort_by(|a, b| b.1.cmp(a.1));
        println!("  .{x}: {} {:?}", heads.values().sum::<usize>(), &h[..h.len().min(3)]);
    }
    let find = |p: &str| list.iter().find(|f| f.path == p);

    // Son
    if let Some(f) = find("sounds/sound_all.sdat") {
        let m = member(f);
        match nds_nitro::sdat::files(&m) {
            Ok(v) => {
                let mut c: BTreeMap<&str, usize> = BTreeMap::new();
                v.iter().for_each(|x| *c.entry(x.ext).or_default() += 1);
                println!("sound_all.sdat : {} fichiers {:?}, nommés {}", v.len(), c, v.iter().filter(|x| x.name.is_some()).count());
                let mut ok = 0;
                let mut bad = 0;
                for x in v.iter().filter(|x| x.ext == "swar") {
                    let s = &m[x.start..x.end];
                    match nds_nitro::sdat::swar_count(s) {
                        Ok(n) => {
                            for i in 0..n {
                                if nds_nitro::sdat::read_swar(s, i).is_ok() { ok += 1 } else { bad += 1 }
                            }
                        }
                        Err(_) => bad += 1,
                    }
                }
                println!("  ondes SWAR lues {ok}, ratées {bad}");
            }
            Err(e) => println!("sound_all.sdat : {e}"),
        }
    }

    // Niveaux : BTX0 reconstitué + pièces BDL0
    let mut sheet = Vec::new();
    let mut tex_sheet = Vec::new();
    let (mut ok, mut fail, mut total, mut warn) = (0, 0, 0, 0);
    let mut dirs: Vec<String> = list.iter().filter(|f| f.path.starts_with("levels/")).filter_map(|f| f.path.rsplit_once('/').map(|x| x.0.to_string())).collect();
    dirs.dedup();
    for dir in &dirs {
        let part = |n: &str| find(&format!("{dir}/roomset1-{n}.nsbtc")).map(|f| member(f));
        let btx = part("hdr").and_then(|h| callofduty::level_btx0(&h, part("tex").as_deref(), part("tex4").as_deref(), part("tex4pltt").as_deref(), part("pltt").as_deref()));
        if let Some(b) = &btx {
            if tex_sheet.len() < 64 {
                if let Ok(c) = nds_nitro::model3d::read(b) {
                    for (_, img) in nds_nitro::model3d::texture_sheet(&c).into_iter().take(4) {
                        if let Ok(i) = img {
                            tex_sheet.push(i);
                        }
                    }
                } else {
                    println!("{dir}: BTX0 illisible");
                }
            }
        } else {
            println!("{dir}: pas de BTX0");
        }
        for f in list.iter().filter(|f| f.path.starts_with(&format!("{dir}/")) && f.path.ends_with(".nsbmd")) {
            let m = member(f);
            if m.get(0..4) != Some(b"BDL0") {
                continue;
            }
            total += 1;
            match callofduty::bdl_model(&m, btx.as_deref(), &f.path) {
                Some(model) => {
                    ok += 1;
                    if !model.warnings.is_empty() {
                        warn += 1;
                        if warn < 5 {
                            println!("  {}: {:?}", f.path, &model.warnings[..model.warnings.len().min(3)]);
                        }
                    }
                    if std::env::var("COD_BIG").map_or(false, |v| f.path.contains(&v)) {
                        let img = nds_nitro::model3d::render_thumbnail(&model, None, model.min, model.max, 900);
                        save_sheet(&[img], 1, &out.join("big.png"));
                        println!("big: {} parts {} tris {}, textures {}/{}", f.path, model.parts.len(), model.triangle_count, model.materials.iter().filter(|m| m.texture.is_some()).count(), model.materials.len());
                    }
                    if sheet.len() < 48 && (sheet.len() < 24 || total % 5 == 0) {
                        sheet.push(nds_nitro::model3d::render_thumbnail(&model, None, model.min, model.max, 256));
                    }
                }
                None => {
                    fail += 1;
                    if fail < 5 {
                        println!("  BDL0 raté : {}", f.path);
                    }
                }
            }
        }
    }
    // Modèles BMD0 ordinaires : textures dedans ? (sinon BTX0 du niveau)
    let (mut n, mut built, mut missing, mut mats) = (0, 0, 0, 0);
    let mut bmd_sheet = Vec::new();
    for f in list.iter().filter(|f| f.path.ends_with(".nsbmd")) {
        let m = member(f);
        if m.get(0..4) != Some(b"BMD0") {
            continue;
        }
        n += 1;
        let Ok(c) = nds_nitro::model3d::read(&m) else { continue };
        let mut others = Vec::new();
        if let Some((dir, _)) = f.path.rsplit_once('/') {
            let part = |x: &str| find(&format!("{dir}/roomset1-{x}.nsbtc")).map(|f| member(f));
            if let Some(b) = part("hdr").and_then(|h| callofduty::level_btx0(&h, part("tex").as_deref(), part("tex4").as_deref(), part("tex4pltt").as_deref(), part("pltt").as_deref())) {
                if let Ok(bc) = nds_nitro::model3d::read(&b) {
                    others.push(bc);
                }
            }
        }
        for model in nds_nitro::model3d::build_models(&c, &others) {
            built += 1;
            mats += model.materials.len();
            missing += model.materials.iter().filter(|m| m.texture_name.is_some() && m.texture.is_none()).count();
            if missing > 0 && missing < 4 { println!("  {} : {:?}", f.path, model.warnings.first()); }
            if bmd_sheet.len() < 32 && (f.path.contains("skybox") || n % 17 == 0) {
                bmd_sheet.push(nds_nitro::model3d::render_thumbnail(&model, None, model.min, model.max, 256));
            }
        }
    }
    println!("BMD0 : {n} fichiers, {built} modèles, {mats} matériaux dont {missing} sans texture trouvée");
    save_sheet(&bmd_sheet, 8, &out.join("bmd_models.png"));
    // Textes et collisions
    let mut cv_sheet = Vec::new();
    let mut counts: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let mut text = String::new();
    for f in &list {
        let m = member(f);
        let x = f.path.rsplit('.').next().unwrap_or("");
        let lines: Option<Vec<String>> = match x {
            "strl" => callofduty::strl_lines(&m),
            "roo" => callofduty::roo_lines(&m),
            "sd" => callofduty::sd_lines(&m),
            "smb" => callofduty::smb_lines(&m),
            "nslbc_dbg" | "lpc" | "cpsb" => Some(callofduty::strings_lines(&m)),
            "cvhm" => {
                let model = callofduty::cvhm_model(&m, &f.path);
                if let Some(model) = &model {
                    if cv_sheet.len() < 40 && (cv_sheet.len() < 12 || f.start % 7 == 0) {
                        cv_sheet.push(nds_nitro::model3d::render_thumbnail(model, None, model.min, model.max, 256));
                    }
                } else {
                    println!("  cvhm raté : {}", f.path);
                }
                model.map(|_| vec![])
            }
            _ => continue,
        };
        let c = counts.entry(match x { "nslbc_dbg" => "nslbc_dbg", "lpc" => "lpc", "cpsb" => "cpsb", "strl" => "strl", "roo" => "roo", "sd" => "sd", "smb" => "smb", _ => "cvhm" }).or_default();
        c.0 += 1;
        if let Some(l) = lines {
            c.1 += 1;
            if x != "cvhm" && (x != "lpc" || text.len() < 200_000) {
                text += &format!("== {} ({} lignes)\n", f.path, l.len());
                for line in l.iter().take(if x == "strl" { 100_000 } else { 40 }) {
                    text += line;
                    text += "\n";
                }
            }
        }
    }
    println!("lus : {counts:?}");
    if let (Some(c), Some(st)) = (find("credits.crdb"), find("strings.strl")) {
        match callofduty::crdb_lines(&member(c), &member(st)) {
            Some(l) => {
                println!("credits.crdb : {} lignes, {} avec texte", l.len(), l.iter().filter(|x| x.contains("  (")).count());
                text += "== credits.crdb\n";
                text += &l.join("\n");
            }
            None => println!("credits.crdb raté"),
        }
    }
    // Images 2D : NCGR(_) + NSCR, palette choisie par palette_for
    let pals: Vec<&callofduty::CodFile> = list.iter().filter(|f| f.path.starts_with("nitrochr/") && f.path.ends_with(".nclr")).collect();
    let pal_names: Vec<&str> = pals.iter().map(|f| f.path.trim_start_matches("nitrochr/").trim_end_matches(".nclr")).collect();
    let (mut shown, mut nopal, mut bad) = (0, 0, 0);
    let all_pals: Vec<nds_nitro::g2d::Palette> = pals.iter().filter_map(|f| nds_nitro::g2d::read_palette(&member(f)).ok()).collect();
    let mut img_sheet = Vec::new();
    for f in list.iter().filter(|f| f.path.ends_with(".nscr")) {
        let stem = f.path.trim_start_matches("nitrochr/").trim_end_matches(".nscr");
        let Some(chr) = find(&format!("nitrochr/{stem}.ncgr_")).or_else(|| find(&format!("nitrochr/{stem}.ncgr"))) else { bad += 1; continue };
        let (Ok(scr), Ok(tiles)) = (nds_nitro::g2d::read_screen(&member(f)), nds_nitro::g2d::read_tiles(&member(chr))) else { bad += 1; continue };
        let Some(pi) = callofduty::palette_for(stem, &pal_names, &scr, &tiles, &all_pals) else { nopal += 1; continue };
        let pal = &all_pals[pi];
        shown += 1;
        if shown % 4 == 1 && img_sheet.len() < 30 {
            println!("  image {} {stem} <- {}", img_sheet.len(), pal_names[pi]);
            img_sheet.push(callofduty::render_screen_ext(&scr, &tiles, pal));
        }
    }
    if let Ok(stem) = std::env::var("COD_PALTEST") {
        let f = find(&format!("nitrochr/{stem}.nscr")).unwrap();
        let chr = find(&format!("nitrochr/{stem}.ncgr_")).or_else(|| find(&format!("nitrochr/{stem}.ncgr"))).unwrap();
        let (scr, tiles) = (nds_nitro::g2d::read_screen(&member(f)).unwrap(), nds_nitro::g2d::read_tiles(&member(chr)).unwrap());
        let imgs: Vec<Rgba> = all_pals.iter().map(|p| callofduty::render_screen_ext(&scr, &tiles, p)).collect();
        for (i, n) in pal_names.iter().enumerate() { println!("  pal {i} {n}"); }
        save_sheet(&imgs, 8, &out.join("paltest.png"));
    }
    println!("NSCR : {shown} montrées, {nopal} sans palette, {bad} ratées");
    save_sheet(&img_sheet, 6, &out.join("screens.png"));
    println!("nom montré pour un .ncgr_ : {}", callofduty::display_name("nitrochr/x.ncgr_"));
    std::fs::write(out.join("texts.txt"), text).unwrap();
    save_sheet(&cv_sheet, 8, &out.join("cvhm.png"));
    println!("BDL0 : {ok}/{total} lus, {fail} ratés, {warn} avec avertissements");
    save_sheet(&sheet, 8, &out.join("bdl_models.png"));
    save_sheet(&tex_sheet, 8, &out.join("level_textures.png"));
}
