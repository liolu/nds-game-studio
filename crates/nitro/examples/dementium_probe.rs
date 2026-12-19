use nds_nitro::dementium;

use std::collections::HashMap;

use nds_nitro::model3d::{render_thumbnail, ModelOut};
use nds_nitro::Rgba;

fn sheet(images: &[Rgba], cell: u32, cols: usize) -> Rgba {
    let cols = cols.max(1);
    let rows = images.len().div_ceil(cols).max(1);
    let (w, h) = (cell * cols as u32, cell * rows as u32);
    let mut out = Rgba { width: w, height: h, data: vec![40; (w * h * 4) as usize] };
    for (i, img) in images.iter().enumerate() {
        let (cx, cy) = ((i % cols) as u32 * cell, (i / cols) as u32 * cell);
        let scale = (cell as f32 / img.width.max(img.height).max(1) as f32).min(4.0);
        let (sw, sh) = ((img.width as f32 * scale) as u32, (img.height as f32 * scale) as u32);
        for y in 0..sh.min(cell) {
            for x in 0..sw.min(cell) {
                let (sx, sy) = (((x as f32) / scale) as u32, ((y as f32) / scale) as u32);
                let s = ((sy.min(img.height - 1) * img.width + sx.min(img.width - 1)) * 4) as usize;
                let d = (((cy + y) * w + cx + x) * 4) as usize;
                let px = &img.data[s..s + 4];
                // damier sous la transparence
                let bg = if ((x / 8) + (y / 8)) % 2 == 0 { 90.0 } else { 60.0 };
                let a = px[3] as f32 / 255.0;
                for c in 0..3 {
                    out.data[d + c] = (px[c] as f32 * a + bg * (1.0 - a)) as u8;
                }
                out.data[d + 3] = 255;
            }
        }
    }
    out
}

fn save(path: &std::path::Path, img: &Rgba) {
    image::save_buffer(path, &img.data, img.width, img.height, image::ExtendedColorType::Rgba8).expect("png");
    println!("  -> {}", path.display());
}

fn thumb(m: &ModelOut) -> Rgba {
    render_thumbnail(m, None, m.min, m.max, 256)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rom = std::fs::read(&args[0]).expect("rom");
    let out = std::path::PathBuf::from(&args[1]);
    std::fs::create_dir_all(&out).unwrap();
    let only: Option<String> = args.get(2).cloned();
    let files = nds_nitro::nitrofs::read(&rom).expect("nitrofs");
    let by_path: HashMap<String, &[u8]> = files.iter().map(|f| (f.path.trim_start_matches('/').to_string(), &rom[f.start..f.end])).collect();
    let mut names: Vec<&String> = by_path.keys().collect();
    names.sort();
    let base = |p: &str| p.rsplit('/').next().unwrap_or(p).to_string();
    // Textures traduites (panneaux) : dans la ROM de langue en.srl (une ROM DS complète rangée dans la ROM)
    let srl = by_path.get("en.srl").copied().unwrap_or(&[]);
    let lang: HashMap<String, &[u8]> = nds_nitro::nitrofs::read(srl)
        .map(|fs| fs.iter().filter(|f| f.start <= f.end && f.end <= srl.len()).map(|f| (f.path.trim_start_matches('/').to_string(), &srl[f.start..f.end])).collect())
        .unwrap_or_default();
    println!("en.srl : {} fichiers", lang.len());
    let tex_of = |name: &str| -> Option<Vec<u8>> {
        let key = format!("tex/{name}");
        by_path.get(&key).or_else(|| lang.get(&key)).or_else(|| by_path.get(name)).map(|b| b.to_vec())
    };
    let want = |ext: &str| only.as_deref().is_none_or(|o| o == ext);
    let of_ext = |ext: &str| names.iter().filter(|p| p.to_lowercase().ends_with(ext)).map(|p| p.to_string()).collect::<Vec<_>>();

    // ---- quelques modèles en grand
    if only.as_deref() == Some("big") {
        let mut imgs = Vec::new();
        for n in ["enemy_rg.msh", "enemy_zm.msh", "357.msh", "buzzsaw.msh", "enemy_ah.msh", "enemy_gn.msh"] {
            let m = dementium::read_msh(by_path[n], n, &mut |t| tex_of(t)).unwrap();
            imgs.push(render_thumbnail(&m, None, m.min, m.max, 512));
        }
        save(&out.join("big.png"), &sheet(&imgs, 512, 3));
    }
    // ---- collision posée sur le niveau (essai d'échelle)
    if only.as_deref() == Some("overlay") {
        let mut imgs = Vec::new();
        for lvl in ["a0_000", "a0_005", "b0_004", "i0_01b", "h1_000", "m0_000"] {
            let scn = nds_nitro::decompress_any(by_path[&format!("{lvl}.scn")]).unwrap();
            let col = nds_nitro::decompress_any(by_path[&format!("{lvl}.col")]).unwrap();
            {
                let m = dementium::read_scn(&scn, lvl, &mut |n| tex_of(n)).unwrap();
                let c = dementium::read_col(&col, lvl).unwrap();
                let mut all = nds_nitro::gx_mesh::merge(lvl, vec![m, c]).unwrap();
                all.min = [f32::MAX; 3];
                all.max = [f32::MIN; 3];
                for p in &all.parts {
                    for v in &p.positions {
                        for i in 0..3 {
                            all.min[i] = all.min[i].min(v[i]);
                            all.max[i] = all.max[i].max(v[i]);
                        }
                    }
                }
                imgs.push(render_thumbnail(&all, None, all.min, all.max, 384));
            }
        }
        save(&out.join("overlay.png"), &sheet(&imgs, 384, 3));
    }
    // ---- .tex
    if want("tex") {
        let list = of_ext(".tex");
        let mut imgs = Vec::new();
        let mut fails = Vec::new();
        for p in &list {
            match dementium::read_tex(by_path[p]) {
                Some(i) => imgs.push(i),
                None => fails.push(p.clone()),
            }
        }
        println!(".tex : {} fichiers, {} lus, {} ratés {:?}", list.len(), imgs.len(), fails.len(), &fails[..fails.len().min(5)]);
        for (k, chunk) in imgs.chunks(100).enumerate().take(14) {
            save(&out.join(format!("tex_{k:02}.png")), &sheet(chunk, 96, 10));
        }
    }

    // ---- .msh
    if want("msh") {
        let list = of_ext(".msh");
        let mut thumbs = Vec::new();
        let (mut ok, mut fails, mut missing) = (0, Vec::new(), 0);
        for p in &list {
            match dementium::read_msh(by_path[p], &base(p), &mut |n| tex_of(n)) {
                Ok(m) => {
                    ok += 1;
                    missing += m.warnings.len();
                    if !m.warnings.is_empty() {
                        println!("  {p}: {:?}", m.warnings);
                    }
                    thumbs.push(thumb(&m));
                }
                Err(e) => fails.push(format!("{p}: {e}")),
            }
        }
        println!(".msh : {} fichiers, {} lus, {} ratés {:?}, {} textures manquantes", list.len(), ok, fails.len(), &fails[..fails.len().min(5)], missing);
        for (k, chunk) in thumbs.chunks(40).enumerate() {
            save(&out.join(format!("msh_{k:02}.png")), &sheet(chunk, 256, 8));
        }
    }

    // ---- .anm
    if want("anm") {
        let list = of_ext(".anm");
        let (mut ok, mut fails) = (0, Vec::new());
        let mut rows = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for p in &list {
            let anm = by_path[p];
            let mut done = false;
            for model in dementium::anm_model_name(&base(p)) {
                let Some(msh) = by_path.get(&model) else { continue };
                let Some(anim) = dementium::read_anm(anm, msh, &base(p)) else { continue };
                ok += 1;
                done = true;
                if seen.insert(base(p).split('_').next().unwrap_or("").to_string()) {
                    let m = dementium::read_msh(msh, &model, &mut |n| tex_of(n)).unwrap();
                    let n = anim.frames.len();
                    for k in 0..6 {
                        let f = &anim.frames[(k * n / 6).min(n - 1)];
                        rows.push(render_thumbnail(&m, Some(f), anim.min, anim.max, 160));
                    }
                }
                break;
            }
            if !done {
                fails.push(p.clone());
            }
        }
        println!(".anm : {} fichiers, {} joués, {} ratés {:?}", list.len(), ok, fails.len(), &fails[..fails.len().min(8)]);
        for (k, chunk) in rows.chunks(6 * 8).enumerate() {
            save(&out.join(format!("anm_{k:02}.png")), &sheet(chunk, 160, 6));
        }
    }

    // ---- .scn
    if want("scn") {
        let list = of_ext(".scn");
        let mut thumbs = Vec::new();
        let (mut ok, mut fails) = (0, Vec::new());
        let mut text = Vec::new();
        for p in &list {
            let Some(data) = nds_nitro::decompress_any(by_path[p]) else {
                fails.push(format!("{p}: pas LZ"));
                continue;
            };
            if text.len() < 400 {
                text.push(format!("== {p}"));
                text.extend(dementium::scn_summary(&data));
            }
            match dementium::read_scn(&data, &base(p), &mut |n| tex_of(n)) {
                Ok(m) => {
                    ok += 1;
                    if !m.warnings.is_empty() {
                        println!("  {p}: {} avertissements, ex. {:?}", m.warnings.len(), &m.warnings[..m.warnings.len().min(3)]);
                    }
                    if thumbs.len() < 80 {
                        thumbs.push(render_thumbnail(&m, None, m.min, m.max, 384));
                    }
                }
                Err(e) => fails.push(format!("{p}: {e}")),
            }
        }
        println!(".scn : {} fichiers, {} lus, {} ratés {:?}", list.len(), ok, fails.len(), &fails[..fails.len().min(5)]);
        std::fs::write(out.join("scn.txt"), text.join("\n")).unwrap();
        for (k, chunk) in thumbs.chunks(20).enumerate() {
            save(&out.join(format!("scn_{k:02}.png")), &sheet(chunk, 384, 5));
        }
    }

    // ---- .col
    if want("col") {
        let list = of_ext(".col");
        let mut thumbs = Vec::new();
        let (mut ok, mut fails) = (0, Vec::new());
        for p in &list {
            let Some(data) = nds_nitro::decompress_any(by_path[p]) else {
                fails.push(format!("{p}: pas LZ"));
                continue;
            };
            match dementium::read_col(&data, &base(p)) {
                Ok(m) => {
                    ok += 1;
                    if thumbs.len() < 40 {
                        thumbs.push(render_thumbnail(&m, None, m.min, m.max, 256));
                    }
                    if p.ends_with("a0_000.col") {
                        println!("  a0_000.col boîte {:?} {:?}", m.min, m.max);
                    }
                }
                Err(e) => fails.push(format!("{p}: {e}")),
            }
            if p.ends_with("a0_000.col") {
                let scn = nds_nitro::decompress_any(by_path["a0_000.scn"]).unwrap();
                let m = dementium::read_scn(&scn, "a0_000", &mut |n| tex_of(n)).unwrap();
                println!("  a0_000.scn boîte {:?} {:?}", m.min, m.max);
            }
        }
        println!(".col : {} fichiers, {} lus, {} ratés {:?}", list.len(), ok, fails.len(), &fails[..fails.len().min(5)]);
        for (k, chunk) in thumbs.chunks(20).enumerate() {
            save(&out.join(format!("col_{k:02}.png")), &sheet(chunk, 256, 5));
        }
    }

    // ---- .uva / .msa
    for (ext, f) in [(".uva", dementium::uva_lines as fn(&[u8]) -> Option<Vec<String>>), (".msa", dementium::msa_lines)] {
        if !want(&ext[1..]) {
            continue;
        }
        let list = of_ext(ext);
        let mut text = Vec::new();
        let mut fails = Vec::new();
        for p in &list {
            match f(by_path[p]) {
                Some(lines) => {
                    text.push(format!("== {p}"));
                    text.extend(lines.into_iter().take(12));
                }
                None => fails.push(p.clone()),
            }
        }
        println!("{ext} : {} fichiers, {} lus, ratés {:?}", list.len(), list.len() - fails.len(), fails);
        std::fs::write(out.join(format!("{}.txt", &ext[1..])), text.join("\n")).unwrap();
    }
}
