use nds_nitro::ratatouille_hsa;

use nds_nitro::Rgba;
use std::collections::HashMap;

/// Planche : images mises à l'échelle dans des cases de `cell` pixels.
fn sheet(images: &[Rgba], cell: u32, cols: u32) -> Rgba {
    let rows = (images.len() as u32).div_ceil(cols).max(1);
    let (w, h) = (cols * cell, rows * cell);
    let mut out = Rgba { width: w, height: h, data: vec![0; (w * h * 4) as usize] };
    for y in 0..h {
        for x in 0..w {
            let v = if ((x / 8) + (y / 8)) % 2 == 0 { 90 } else { 120 };
            let i = ((y * w + x) * 4) as usize;
            out.data[i..i + 4].copy_from_slice(&[v, v, v, 255]);
        }
    }
    for (n, img) in images.iter().enumerate() {
        let (cx, cy) = ((n as u32 % cols) * cell, (n as u32 / cols) * cell);
        let s = cell as f32 / img.width.max(img.height).max(1) as f32;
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
    let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
    let dir = |p: &str| p.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();

    // .hat
    let hats: Vec<&&str> = paths.iter().filter(|p| p.to_lowercase().ends_with(".hat")).collect();
    let hat_ok = hats.iter().filter(|p| ratatouille_hsa::hat_text(by_path[&p.to_lowercase()]).is_some()).count();
    println!("== .hat: {} files, {} decoded, {} failed", hats.len(), hat_ok, hats.len() - hat_ok);
    if let Some(p) = hats.iter().find(|p| p.contains("fridge")) {
        for l in ratatouille_hsa::hat_text(by_path[&p.to_lowercase()]).unwrap_or_default() {
            println!("   | {l}");
        }
    }

    // .hsa
    let mut hsas: Vec<&str> = paths.iter().copied().filter(|p| p.to_lowercase().ends_with(".hsa")).collect();
    hsas.sort();
    let (mut text_ok, mut comp_ok, mut anim_ok, mut errs) = (0, 0, 0, Vec::new());
    let mut rows: Vec<Rgba> = Vec::new();
    let mut sheet_n = 0;
    const COLS: usize = 8;
    let mut flush = |rows: &mut Vec<Rgba>, force: bool| {
        if rows.len() >= COLS * 6 || (force && !rows.is_empty()) {
            save(&out.join(format!("hsa_{sheet_n}.png")), &sheet(rows, if filter.is_empty() { 160 } else { 320 }, COLS as u32));
            sheet_n += 1;
            rows.clear();
        }
    };
    for p in &hsas {
        if !filter.is_empty() && !p.contains(filter.as_str()) {
            continue;
        }
        let b = by_path[&p.to_lowercase()];
        let Some(text) = ratatouille_hsa::hsa_text(b) else {
            errs.push(format!("{p}: lecture"));
            continue;
        };
        text_ok += 1;
        let Some((hat_path, hsg_path)) = ratatouille_hsa::hsa_companions(p, &paths, |q| by_path.get(&q.to_lowercase()).map(|b| b.to_vec())) else {
            errs.push(format!("{p}: pas de .hat"));
            continue;
        };
        let (Some(hat), Some(hsg)) = (by_path.get(&hat_path.to_lowercase()), by_path.get(&hsg_path.to_lowercase())) else {
            errs.push(format!("{p}: {hat_path} / {hsg_path} absents"));
            continue;
        };
        comp_ok += 1;
        let d = dir(&hsg_path);
        let size = if filter.is_empty() { 160 } else { 320 };
        if !filter.is_empty() {
            if let Some(m) = nds_nitro::ratatouille::read_hsg(hsg, &hsg_path, |tex, pal| nds_nitro::ratatouille::render_tex(by_path.get(&format!("{d}/{tex}").to_lowercase())?, by_path.get(&format!("{d}/{pal}").to_lowercase()).copied())) {
                println!("   {hsg_path} : boîte {:?} .. {:?}", m.min, m.max);
                // Point le plus bas (pied posé) à chaque image : son glissement vers l'arrière = vitesse de la racine
                if let Some(models) = ratatouille_hsa::hsa_models(b, by_path[&hat_path.to_lowercase()], hsg, &hsg_path, |_, _| None) {
                    let low: Vec<String> = models.iter().map(|m| {
                        let p = m.parts.iter().flat_map(|p| p.positions.iter()).fold([0.0f32, 0.0, f32::MAX], |a, p| if p[2] < a[2] { *p } else { a });
                        format!("{:.3}", p[1])
                    }).collect();
                    println!("   y du point le plus bas : {}", low.join(" "));
                }
                rows.push(nds_nitro::model3d::render_thumbnail(&m, None, m.min, m.max, size));
            }
        }
        let frames = ratatouille_hsa::hsa_frames(b, hat, hsg, &hsg_path, |tex, pal| nds_nitro::ratatouille::render_tex(by_path.get(&format!("{d}/{tex}").to_lowercase())?, by_path.get(&format!("{d}/{pal}").to_lowercase()).copied()), size);
        match frames {
            Some(fr) if !fr.is_empty() => {
                anim_ok += 1;
                {
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    for (img, d) in &fr {
                        (img.width, img.height, &img.data, d).hash(&mut h);
                    }
                    println!("DIGEST {p} {:016x}", h.finish());
                }
                let named = ratatouille_hsa::hsa_text_named(b, Some(hat)).unwrap_or_default();
                println!("   {p} ({} images) -> {hsg_path} ; {}", fr.len(), named.get(3).cloned().unwrap_or_default());
                if !filter.is_empty() {
                    for l in &named {
                        println!("     | {l}");
                    }
                }
                // Une ligne de 8 images régulièrement espacées
                for k in 0..COLS - usize::from(!filter.is_empty()) {
                    let i = if fr.len() == 1 { 0 } else { k * (fr.len() - 1) / (COLS - 1) };
                    rows.push(fr[i].0.clone());
                }
                flush(&mut rows, false);
            }
            _ => errs.push(format!("{p}: pas d'images ({})", text.get(1).cloned().unwrap_or_default())),
        }
    }
    flush(&mut rows, true);
    println!("== .hsa: {} files, {} read, {} with .hat/.hsg, {} animated, {} failed", hsas.len(), text_ok, comp_ok, anim_ok, errs.len());
    for e in errs.iter().take(10) {
        println!("   {e}");
    }
}
