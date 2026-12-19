//! Essai des formats de Castlevania: Order of Ecclesia : `castlevania_probe <rom> <dossier de sortie>`.
use nds_nitro::castlevania;

use nds_nitro::Rgba;
use std::collections::HashMap;

fn save(path: &str, img: &Rgba) {
    image::save_buffer(path, &img.data, img.width, img.height, image::ExtendedColorType::Rgba8).expect("png");
}

/// Planche : images côte à côte en lignes, fond gris foncé.
fn sheet(imgs: &[Rgba], cols: usize) -> Rgba {
    let cw = imgs.iter().map(|i| i.width).max().unwrap_or(1).min(256);
    let ch = imgs.iter().map(|i| i.height).max().unwrap_or(1).min(256);
    let rows = imgs.len().div_ceil(cols);
    let (w, h) = (cw * cols as u32, ch * rows.max(1) as u32);
    let mut d = vec![0u8; (w * h * 4) as usize];
    for p in d.chunks_exact_mut(4) {
        p.copy_from_slice(&[40, 40, 48, 255]);
    }
    for (k, im) in imgs.iter().enumerate() {
        let (ox, oy) = ((k % cols) as u32 * cw, (k / cols) as u32 * ch);
        for y in 0..im.height.min(ch) {
            for x in 0..im.width.min(cw) {
                let s = ((y * im.width + x) * 4) as usize;
                if im.data[s + 3] == 0 {
                    continue;
                }
                let o = (((oy + y) * w + ox + x) * 4) as usize;
                d[o..o + 4].copy_from_slice(&im.data[s..s + 4]);
            }
        }
    }
    Rgba { width: w, height: h, data: d }
}

/// Recadre une image sur ses pixels visibles.
fn crop(im: &Rgba) -> Rgba {
    let (mut x0, mut y0, mut x1, mut y1) = (im.width, im.height, 0, 0);
    for y in 0..im.height {
        for x in 0..im.width {
            if im.data[((y * im.width + x) * 4 + 3) as usize] != 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x1 <= x0 {
        return Rgba { width: 1, height: 1, data: vec![0; 4] };
    }
    let (w, h) = (x1 - x0, y1 - y0);
    let mut d = Vec::with_capacity((w * h * 4) as usize);
    for y in y0..y1 {
        let s = ((y * im.width + x0) * 4) as usize;
        d.extend_from_slice(&im.data[s..s + (w * 4) as usize]);
    }
    Rgba { width: w, height: h, data: d }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rom = std::fs::read(&args[0]).expect("rom");
    let out = &args[1];
    let fs = nds_nitro::nitrofs::read(&rom).expect("nitrofs");
    let files: HashMap<String, Vec<u8>> = fs.iter().map(|f| (f.path.trim_start_matches('/').to_string(), rom[f.start..f.end].to_vec())).collect();
    let t = std::time::Instant::now();
    let idx = castlevania::index(&rom).expect("index");
    println!("index en {:?} : {} fichiers dans la table, {} pages, {} palettes, {} sprites", t.elapsed(), idx.files.len(), idx.pages.len(), idx.palettes.len(), idx.sprites.len());
    let mut names: Vec<&String> = files.keys().collect();
    names.sort();

    // pages
    for dir in ["sc/", "sc2/", "bc/"] {
        let (mut n, mut ok, mut pal, mut sister, mut room) = (0, 0, 0, 0, 0);
        let mut imgs = Vec::new();
        let mut fails = Vec::new();
        for name in names.iter().filter(|n| n.starts_with(dir)) {
            n += 1;
            match castlevania::render_page(&idx, name, &files[*name]) {
                Some(img) => {
                    ok += 1;
                    if let Some(p) = idx.palettes.get(name.as_str()) {
                        pal += 1;
                        if p.source.starts_with("page s") {
                            sister += 1;
                        }
                        if p.source.starts_with("salle") {
                            room += 1;
                        }
                    }
                    imgs.push(img);
                }
                None => fails.push(name.to_string()),
            }
        }
        println!("{dir} : {n} fichiers, {ok} décodés, {pal} avec palette ({room} par les salles, {sister} par une page sœur), échecs {:?}", &fails[..fails.len().min(5)]);
        for (k, chunk) in imgs.chunks(48).enumerate().take(if dir == "bc/" { 4 } else { 20 }) {
            save(&format!("{out}/{}_{k:02}.png", dir.trim_end_matches('/')), &sheet(chunk, 8));
        }
    }
    // pages choisies (3e argument : préfixes séparés par des virgules)
    if let Some(sel) = args.get(2) {
        let pre: Vec<&str> = sel.split(',').collect();
        let imgs: Vec<Rgba> = names.iter().filter(|n| pre.iter().any(|p| n.starts_with(p))).filter_map(|n| castlevania::render_page(&idx, n, &files[*n])).collect();
        for (k, chunk) in imgs.chunks(24).enumerate() {
            save(&format!("{out}/sel_{k:02}.png"), &sheet(chunk, 6));
        }
    }
    // pages sans palette
    let nopal: Vec<&String> = idx.files.iter().filter(|f| f.kind == 1 && !idx.palettes.contains_key(&f.path)).map(|f| &f.path).collect();
    println!("pages sans palette ({}) : {:?}", nopal.len(), &nopal[..nopal.len().min(30)]);
    std::fs::write(format!("{out}/nopal.txt"), nopal.iter().map(|p| { let i = idx.pages.get(p.as_str()); format!("{p} {:?}", i.map(|i| (i.bpp8, i.width, i.height))) }).collect::<Vec<_>>().join("\n")).ok();
    let mut srcs: Vec<String> = idx.palettes.iter().map(|(p, v)| format!("{p} {}", v.source)).collect();
    srcs.sort();
    std::fs::write(format!("{out}/palsrc.txt"), srcs.join("\n")).ok();
    let mut nos: Vec<&String> = idx.sprites.iter().filter(|(_, l)| l.colors.is_none()).map(|(p, _)| p).collect();
    nos.sort();
    let mut ss: Vec<String> = idx.sprites.iter().map(|(p, l)| format!("{p} {} {:?}", l.source, l.colors.as_ref().map(|c| c.len()))).collect();
    ss.sort();
    std::fs::write(format!("{out}/spritesrc.txt"), ss.join("\n")).ok();
    std::fs::write(format!("{out}/sprite_nopal.txt"),nos.iter().map(|p| format!("{p} {:?}", idx.sprites[p.as_str()].pages)).collect::<Vec<_>>().join("\n")).ok();

    // sprites
    let (mut n, mut ok, mut linked, mut withpal) = (0, 0, 0, 0);
    let mut imgs = Vec::new();
    let mut fails = Vec::new();
    let mut flagstats: HashMap<(u8, u8), usize> = HashMap::new();
    let load = |p: &str| files.get(p).cloned();
    for name in names.iter().filter(|n| n.starts_with("so/")) {
        n += 1;
        let link = idx.sprites.get(name.as_str());
        if link.map(|l| l.source.starts_with("liste")).unwrap_or(false) {
            linked += 1;
        }
        if link.and_then(|l| l.colors.as_ref()).is_some() {
            withpal += 1;
        }
        if let Some(s) = castlevania::parse_sprite(&files[*name]) {
            for p in &s.parts {
                *flagstats.entry((p.flags, p.palette)).or_default() += 1;
            }
        }
        match castlevania::sprite_frames(&idx, name, &files[*name], &load) {
            Some(fr) => {
                ok += 1;
                // trois images différentes par sprite
                let mut seen = 0;
                let step = (fr.len() / 3).max(1);
                for (img, _) in fr.iter().step_by(step) {
                    if seen < 3 {
                        imgs.push(crop(img));
                        seen += 1;
                    }
                }
            }
            None => fails.push(name.to_string()),
        }
    }
    println!("so/ : {n} fichiers, {ok} décodés, {linked} liés par le code, {withpal} avec palette ; échecs ({}) {:?}", fails.len(), &fails[..fails.len().min(8)]);
    let mut fs: Vec<_> = flagstats.into_iter().collect();
    fs.sort_by_key(|x| std::cmp::Reverse(x.1));
    println!("  (retournements, groupe) des morceaux : {:?}", &fs[..fs.len().min(12)]);
    for (k, chunk) in imgs.chunks(48).enumerate().take(24) {
        save(&format!("{out}/so_{k:02}.png", ), &sheet(chunk, 8));
    }

    // sprites choisis (4e argument : noms séparés par des virgules) : 24 images chacun
    if let Some(sel) = args.get(3) {
        for (k, sp) in sel.split(',').enumerate() {
            if let Some(fr) = files.get(sp).and_then(|d| castlevania::sprite_frames(&idx, sp, d, &load)) {
                let step = (fr.len() / 24).max(1);
                let imgs: Vec<Rgba> = fr.iter().step_by(step).take(24).map(|(i, _)| crop(i)).collect();
                save(&format!("{out}/spr_{k:02}.png"), &sheet(&imgs, 6));
            }
        }
    }

    // squelettes
    let (mut n, mut ok) = (0, 0);
    let mut imgs = Vec::new();
    let mut fails = Vec::new();
    for name in names.iter().filter(|n| n.starts_with("jnt/")) {
        n += 1;
        let text = castlevania::skeleton_text(&files[*name]);
        let fr = castlevania::skeleton_frames(&files[*name]);
        match (text, fr) {
            (Some(t), Some(fr)) => {
                ok += 1;
                if ok == 1 {
                    std::fs::write(format!("{out}/{}.txt", name.replace('/', "_")), t.join("\n")).ok();
                }
                imgs.push(fr[0].0.clone());
            }
            _ => fails.push(name.to_string()),
        }
    }
    println!("jnt/ : {n} fichiers, {ok} décodés ; échecs {:?}", fails);
    save(&format!("{out}/jnt.png"), &sheet(&imgs, 8));
}
