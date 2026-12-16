use nds_nitro::ratatouille;

use nds_nitro::Rgba;
use std::collections::HashMap;

/// Planche : images mises à l'échelle dans des cases de `cell` pixels.
fn sheet(images: &[(String, Rgba)], cell: u32, cols: u32) -> Rgba {
    let rows = (images.len() as u32).div_ceil(cols).max(1);
    let (w, h) = (cols * cell, rows * cell);
    let mut out = Rgba { width: w, height: h, data: vec![0; (w * h * 4) as usize] };
    // Damier pour voir la transparence
    for y in 0..h {
        for x in 0..w {
            let v = if ((x / 8) + (y / 8)) % 2 == 0 { 90 } else { 120 };
            let i = ((y * w + x) * 4) as usize;
            out.data[i..i + 4].copy_from_slice(&[v, v, v, 255]);
        }
    }
    for (n, (_, img)) in images.iter().enumerate() {
        let (cx, cy) = ((n as u32 % cols) * cell, (n as u32 / cols) * cell);
        let s = (cell as f32 / img.width.max(img.height).max(1) as f32).min(4.0);
        let (dw, dh) = ((img.width as f32 * s) as u32, (img.height as f32 * s) as u32);
        for y in 0..dh.min(cell) {
            for x in 0..dw.min(cell) {
                let (sx, sy) = (((x as f32) / s) as u32, ((y as f32) / s) as u32);
                let si = ((sy.min(img.height - 1) * img.width + sx.min(img.width - 1)) * 4) as usize;
                let c = &img.data[si..si + 4];
                if c[3] == 0 {
                    continue;
                }
                let di = (((cy + y) * w + cx + x) * 4) as usize;
                let a = c[3] as u32;
                for k in 0..3 {
                    out.data[di + k] = ((c[k] as u32 * a + out.data[di + k] as u32 * (255 - a)) / 255) as u8;
                }
            }
        }
    }
    out
}

/// Empreinte d'un modèle (pour vérifier qu'un changement de code ne change rien).
fn model_digest(m: &nds_nitro::model3d::ModelOut) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for part in &m.parts {
        for v in &part.positions { for x in v { x.to_bits().hash(&mut h); } }
        for v in &part.normals { for x in v { x.to_bits().hash(&mut h); } }
        for v in &part.uvs { for x in v { x.to_bits().hash(&mut h); } }
        for v in &part.colors { for x in v { x.to_bits().hash(&mut h); } }
        part.indices.hash(&mut h);
        part.material.hash(&mut h);
        part.lit.hash(&mut h);
    }
    for mat in &m.materials {
        mat.name.hash(&mut h);
        mat.texture.as_ref().map(|t| (t.width, t.height, t.data.clone())).hash(&mut h);
        (mat.repeat_s, mat.repeat_t, mat.mirror_s, mat.mirror_t, mat.alpha.to_bits(), mat.cull_back).hash(&mut h);
    }
    m.warnings.hash(&mut h);
    h.finish()
}

fn save(path: &std::path::Path, img: &Rgba) {
    image::save_buffer(path, &img.data, img.width, img.height, image::ExtendedColorType::Rgba8).expect("png");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rom = std::fs::read(&args[0]).expect("rom");
    let out = std::path::PathBuf::from(&args[1]);
    std::fs::create_dir_all(&out).ok();
    let filter = args.get(2).cloned().unwrap_or_default();
    let files = nds_nitro::nitrofs::read(&rom).expect("nitrofs");
    let by_path: HashMap<String, &[u8]> = files.iter().map(|f| (f.path.to_lowercase(), &rom[f.start as usize..f.end as usize])).collect();
    let ext = |p: &str| p.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    let dir = |p: &str| p.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
    let stem = |p: &str| p.rsplit_once('.').map(|(s, _)| s.to_string()).unwrap_or_default();
    let list = |e: &str| -> Vec<(&String, &[u8])> {
        let mut v: Vec<(&String, &[u8])> = files.iter().filter(|f| ext(&f.path) == e).map(|f| (&f.path, &rom[f.start as usize..f.end as usize])).collect();
        v.sort_by(|a, b| a.0.cmp(b.0));
        v
    };
    let report = |name: &str, total: usize, ok: usize, errors: &[String]| {
        println!("== .{name}: {total} files, {ok} decoded, {} failed", total - ok);
        for e in errors.iter().take(8) {
            println!("   {e}");
        }
    };

    // .tex + .pal
    if filter.is_empty() || filter == "tex" {
        let texs = list("tex");
        let (mut ok, mut errs, mut imgs, mut formats) = (0, Vec::new(), Vec::new(), HashMap::new());
        for (p, b) in &texs {
            let pal = ratatouille::palette_paths(p).iter().find_map(|c| by_path.get(&c.to_lowercase()).copied());
            let info = ratatouille::tex_info(&ratatouille::unpack(b)).map(|i| i.format);
            *formats.entry(info).or_insert(0) += 1;
            match ratatouille::render_tex(b, pal) {
                Some(img) => {
                    ok += 1;
                    if imgs.len() < 2000 {
                        imgs.push((p.to_string(), img));
                    }
                }
                None => errs.push(format!("{p} (pal {})", pal.is_some())),
            }
        }
        report("tex", texs.len(), ok, &errs);
        println!("   formats {:?}", formats);
        // Quelques planches : une par format, puis un échantillon
        for f in 1..=7 {
            let sel: Vec<(String, Rgba)> = texs
                .iter()
                .filter(|(_, b)| ratatouille::tex_info(&ratatouille::unpack(b)).map(|i| i.format) == Some(f))
                .take(48)
                .filter_map(|(p, b)| Some((p.to_string(), ratatouille::render_tex(b, by_path.get(&format!("{}.pal", stem(p)).to_lowercase()).copied())?)))
                .collect();
            if !sel.is_empty() {
                save(&out.join(format!("tex_format{f}.png")), &sheet(&sel, 96, 8));
                println!("   tex_format{f}.png: {}", sel.iter().map(|(p, _)| p.rsplit('/').next().unwrap_or("")).take(8).collect::<Vec<_>>().join(" "));
            }
        }
        let step = (imgs.len() / 64).max(1);
        let sample: Vec<(String, Rgba)> = imgs.iter().step_by(step).take(64).cloned().collect();
        save(&out.join("tex_sample.png"), &sheet(&sample, 96, 8));
        // Palettes sans texture
        let pals = list("pal");
        let mut pal_ok = 0;
        let mut orphans = Vec::new();
        let mut linked = Vec::new();
        for (p, b) in &pals {
            if ratatouille::read_pal(b).is_some() {
                pal_ok += 1;
            }
            if !by_path.contains_key(&format!("{}.tex", stem(p)).to_lowercase()) {
                orphans.push(p.to_string());
                let d = dir(p);
                let names: Vec<&str> = files.iter().filter(|f| dir(&f.path) == d && ext(&f.path) == "tex").map(|f| f.path.rsplit('/').next().unwrap_or("")).collect();
                match ratatouille::texture_for_palette(p, &names) {
                    Some(t) => {
                        let ok = by_path.get(&t.to_lowercase()).and_then(|tb| ratatouille::render_tex(tb, Some(b)));
                        println!("   {p} -> {t} {}", if ok.is_some() { "ok" } else { "ECHEC" });
                        if let Some(img) = ok {
                            linked.push((p.to_string(), img));
                        }
                    }
                    None => println!("   {p} -> (aucune .tex)"),
                }
            }
        }
        if !linked.is_empty() {
            save(&out.join("pal_variants.png"), &sheet(&linked, 96, 8));
        }
        report("pal", pals.len(), pal_ok, &[]);
        println!("   {} palettes sans .tex du meme nom, ex. {:?}", orphans.len(), &orphans[..orphans.len().min(6)]);
    }

    // .hsg
    if filter.is_empty() || filter == "hsg" {
        let hsgs = list("hsg");
        let (mut ok, mut complete, mut errs, mut imgs) = (0, 0, Vec::new(), Vec::new());
        let mut missing = 0;
        let mut skin_imgs: Vec<(String, Rgba)> = Vec::new();
        let mut partial = Vec::new();
        for (p, b) in &hsgs {
            let d = dir(p);
            let un = ratatouille::unpack(b);
            let _ = ratatouille::hsg_textures(b);
            if ratatouille::hsg_meshes(&un).1 {
                complete += 1;
            } else {
                partial.push(p.to_string());
            }
            let model = ratatouille::read_hsg(b, p, |tex, pal| {
                let t = by_path.get(&format!("{d}/{tex}").to_lowercase())?;
                if tex.to_lowercase().ends_with(".ani") {
                    return ratatouille::ani_texture(t);
                }
                let pl = by_path.get(&format!("{d}/{pal}").to_lowercase()).copied();
                ratatouille::render_tex(t, pl)
            });
            match model {
                Some(m) => {
                    ok += 1;
                    println!("DIGEST {p} {:016x}", model_digest(&m));
                    if m.warnings.iter().any(|w| w.contains("introuvables")) {
                        missing += 1;
                        if missing < 6 {
                            println!("   {p}: {:?}", m.warnings);
                        }
                    }
                    let skinned = ratatouille::hsg_meshes(&un).0.iter().any(|x| !x.bones.is_empty());
                    if skinned {
                        let img = nds_nitro::model3d::render_thumbnail(&m, None, m.min, m.max, 256);
                        skin_imgs.push((format!("{p} {}", m.warnings.join(";")), img));
                    }
                    if imgs.len() < 400 {
                        let img = nds_nitro::model3d::render_thumbnail(&m, None, m.min, m.max, 256);
                        imgs.push((p.to_string(), img));
                    }
                }
                None => errs.push(format!("{p}")),
            }
        }
        report("hsg", hsgs.len(), ok, &errs);
        println!("   {complete} lus en entier, {missing} avec textures manquantes ; en partie : {:?}", partial);
        println!("   a os : {}", skin_imgs.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>().join(" | "));
        let big: Vec<(String, Rgba)> = hsgs.iter().filter(|(p, _)| p.contains("remy.hsg") || p.contains("sack.hsg") || p.contains("cheese.hsg") || p.contains("gas_trap.hsg")).filter_map(|(p, b)| {
            let d = dir(p);
            let m = ratatouille::read_hsg(b, p, |tex, pal| {
                let t = by_path.get(&format!("{d}/{tex}").to_lowercase())?;
                if tex.to_lowercase().ends_with(".ani") {
                    return ratatouille::ani_texture(t);
                }
                ratatouille::render_tex(t, by_path.get(&format!("{d}/{pal}").to_lowercase()).copied())
            })?;
            Some((p.to_string(), nds_nitro::model3d::render_thumbnail(&m, None, m.min, m.max, 400)))
        }).collect();
        save(&out.join("hsg_big.png"), &sheet(&big, 400, 2));
        if !skin_imgs.is_empty() {
            save(&out.join("hsg_skinned.png"), &sheet(&skin_imgs, 300, 4));
        }
        for (i, chunk) in imgs.chunks(30).enumerate() {
            save(&out.join(format!("hsg_{i}.png")), &sheet(chunk, 200, 6));
            println!("   hsg_{i}.png: {}", chunk.iter().map(|(p, _)| p.rsplit('/').next().unwrap_or("")).collect::<Vec<_>>().join(" "));
        }
    }


    // .brs + .bts
    if filter.is_empty() || filter == "brs" {
        let only = std::env::var("BRS_ONLY").unwrap_or_default();
        let brss: Vec<_> = list("brs").into_iter().filter(|(p, _)| p.contains(&only)).collect();
        let (mut ok, mut errs, mut imgs) = (0, Vec::new(), Vec::new());
        let (mut anim_files, mut anim_frames) = (0, Vec::new());
        let mut bts_pal: HashMap<String, &[u8]> = HashMap::new();
        for (p, b) in &brss {
            let cands = ratatouille::brs_tiles_paths(p, b);
            let found = cands.iter().find_map(|c| by_path.get(&c.to_lowercase()).map(|t| (c.clone(), *t)));
            match found {
                Some((tp, t)) => {
                    bts_pal.entry(tp.to_lowercase()).or_insert(b);
                    if let Some(frames) = ratatouille::brs_frames(b, t) {
                        anim_files += 1;
                        if anim_frames.len() < 48 {
                            println!("   anim {p}: {} images", frames.len());
                            anim_frames.extend(frames.into_iter().take(12).enumerate().map(|(i, (img, _))| (format!("{p}#{i}"), img)));
                        }
                    }
                    match ratatouille::render_brs(b, t) {
                        Some(img) => {
                            if !only.is_empty() {
                                save(&out.join(format!("one_{}.png", p.replace('/', "_"))), &img);
                            }
                            ok += 1;
                            imgs.push((p.to_string(), img));
                        }
                        None => errs.push(format!("{p} (bts {tp})")),
                    }
                }
                None => errs.push(format!("{p}: pas de bts {:?}", cands)),
            }
        }
        report("brs", brss.len(), ok, &errs);
        println!("   brs animes : {anim_files}");
        for (i, chunk) in anim_frames.chunks(24).enumerate() {
            save(&out.join(format!("brs_anim_{i}.png")), &sheet(chunk, 256, 6));
        }
        for (i, chunk) in imgs.chunks(24).enumerate() {
            save(&out.join(format!("brs_{i}.png")), &sheet(chunk, 256, 6));
            println!("   brs_{i}.png: {}", chunk.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>().join(" "));
        }
        let btss = list("bts");
        let (mut ok, mut errs, mut imgs) = (0, Vec::new(), Vec::new());
        for (p, b) in &btss {
            let pal = bts_pal.get(&p.to_lowercase()).copied();
            match ratatouille::render_bts(b, pal) {
                Some(img) => {
                    ok += 1;
                    if let Ok(one) = std::env::var("BTS_ONLY") {
                        if p.contains(&one) {
                            save(&out.join(format!("one_{}.png", p.replace('/', "_"))), &img);
                        }
                    }
                    imgs.push((p.to_string(), img));
                }
                None => errs.push(format!("{p} (brs {})", pal.is_some())),
            }
        }
        report("bts", btss.len(), ok, &errs);
        for (i, chunk) in imgs.chunks(24).enumerate().take(3) {
            save(&out.join(format!("bts_{i}.png")), &sheet(chunk, 256, 6));
        }
    }

    // .ani (+ .fnt : même conteneur)
    if filter.is_empty() || filter == "ani" {
        let anis = list("ani");
        let (mut ok, mut errs, mut firsts, mut all) = (0, Vec::new(), Vec::new(), Vec::new());
        for (p, b) in &anis {
            let loader = |q: &str| by_path.get(&q.to_lowercase()).map(|x| x.to_vec());
            match ratatouille::ani_frames(b, &loader) {
                Some(frames) => {
                    ok += 1;
                    let durs: Vec<u16> = frames.iter().map(|f| f.1).collect();
                    println!("   {p}: {} images {}x{} durées {:?}", frames.len(), frames[0].0.width, frames[0].0.height, &durs[..durs.len().min(6)]);
                    firsts.push((p.to_string(), frames[0].0.clone()));
                    for (i, (img, _)) in frames.into_iter().enumerate().take(40) {
                        all.push((format!("{p} {i}"), img));
                    }
                }
                None => errs.push(format!("{p} (décompressé : {:?})", ratatouille::decompress(b).map(|d| d.len()))),
            }
        }
        report("ani", anis.len(), ok, &errs);
        save(&out.join("ani_first.png"), &sheet(&firsts, 128, 8));
        for (i, chunk) in all.chunks(48).enumerate() {
            save(&out.join(format!("ani_all_{i}.png")), &sheet(chunk, 128, 8));
        }
    }

    // .fnt + .sts (polices)
    if filter.is_empty() || filter == "fnt" {
        let loader = |q: &str| by_path.get(&q.to_lowercase()).map(|x| x.to_vec());
        let fnts = list("fnt");
        let (mut ok, mut errs, mut imgs) = (0, Vec::new(), Vec::new());
        for (p, b) in &fnts {
            match ratatouille::fnt_sheet(b, &loader) {
                Some(img) => {
                    ok += 1;
                    let text = ratatouille::fnt_text(b).unwrap_or_default();
                    println!("   {p}: {}x{} ; {:?} ; {}", img.width, img.height, ratatouille::fnt_companions(b), text.iter().take(5).cloned().collect::<Vec<_>>().join(" | "));
                    for l in text.iter().skip(6).take(3) {
                        println!("     {l}");
                    }
                    save(&out.join(format!("fnt_{}.png", stem(p).rsplit('/').next().unwrap_or(""))), &img);
                    imgs.push((p.to_string(), img));
                }
                None => errs.push(p.to_string()),
            }
        }
        report("fnt", fnts.len(), ok, &errs);
        let stss = list("sts");
        let (mut ok, mut errs, mut simgs) = (0, Vec::new(), Vec::new());
        for (p, b) in &stss {
            let via_fnt = ratatouille::sts_fnt_path(p).and_then(|f| by_path.get(&f.to_lowercase()).copied()).and_then(|f| ratatouille::fnt_sheet(f, &loader));
            match ratatouille::render_sts(b, None) {
                Some(img) => {
                    ok += 1;
                    println!("   {p}: {}x{} ; .fnt {}", img.width, img.height, via_fnt.is_some());
                    simgs.push((p.to_string(), img));
                }
                None => errs.push(p.to_string()),
            }
        }
        report("sts", stss.len(), ok, &errs);
        if !simgs.is_empty() {
            save(&out.join("sts_tiles.png"), &sheet(&simgs, 400, 2));
        }
    }

    // Textes
    if filter.is_empty() || filter == "text" {
        for (e, f) in [("ass", ratatouille::ass_text as fn(&[u8]) -> Option<Vec<String>>), ("bin", ratatouille::strtab_text), ("tc", ratatouille::tc_text)] {
            let fl = list(e);
            let (mut ok, mut errs) = (0, Vec::new());
            let mut dump = String::new();
            for (p, b) in &fl {
                match f(b) {
                    Some(lines) => {
                        ok += 1;
                        dump += &format!("### {p}\n{}\n", lines.join("\n"));
                    }
                    None => errs.push(p.to_string()),
                }
            }
            report(e, fl.len(), ok, &errs);
            std::fs::write(out.join(format!("{e}.txt")), dump).ok();
        }
    }
}
