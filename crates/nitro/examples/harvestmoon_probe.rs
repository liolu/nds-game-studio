use nds_nitro::harvestmoon;

// Essai : `harvestmoon_probe <rom Harvest Moon DS> <dossier de sortie>` : lit chaque fichier de chaque format et
// écrit des planches PNG.

use nds_nitro::Rgba;

fn sheet(images: &[Rgba], width: u32) -> Rgba {
    let mut x = 0;
    let mut y = 0;
    let mut row_h = 0;
    let mut pos = Vec::new();
    for im in images {
        if x > 0 && x + im.width > width {
            x = 0;
            y += row_h + 2;
            row_h = 0;
        }
        pos.push((x, y));
        x += im.width + 2;
        row_h = row_h.max(im.height);
    }
    let h = (y + row_h).max(1);
    let mut out = Rgba { width, height: h, data: [40u8, 40, 60, 255].repeat((width * h) as usize) };
    for (im, (px, py)) in images.iter().zip(pos) {
        for yy in 0..im.height {
            for xx in 0..im.width {
                let (dx, dy) = (px + xx, py + yy);
                if dx >= width || dy >= h {
                    continue;
                }
                let s = ((yy * im.width + xx) * 4) as usize;
                if im.data[s + 3] == 0 {
                    continue;
                }
                let d = ((dy * width + dx) * 4) as usize;
                out.data[d..d + 4].copy_from_slice(&im.data[s..s + 4]);
            }
        }
    }
    out
}

fn scale(im: &Rgba, k: u32) -> Rgba {
    let mut out = Rgba { width: im.width * k, height: im.height * k, data: vec![0; (im.width * k * im.height * k * 4) as usize] };
    for y in 0..out.height {
        for x in 0..out.width {
            let s = (((y / k) * im.width + x / k) * 4) as usize;
            let d = ((y * out.width + x) * 4) as usize;
            out.data[d..d + 4].copy_from_slice(&im.data[s..s + 4]);
        }
    }
    out
}

fn save(dir: &str, name: &str, img: &Rgba) {
    let path = format!("{dir}/{name}.png");
    image::save_buffer(&path, &img.data, img.width, img.height, image::ExtendedColorType::Rgba8).expect("png");
    println!("  -> {path} ({}x{})", img.width, img.height);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rom = std::fs::read(&args[0]).expect("rom");
    let out = &args[1];
    let files = nds_nitro::nitrofs::read(&rom).expect("nitrofs");
    let get = |p: &str| files.iter().find(|f| f.path == p).map(|f| rom[f.start..f.end].to_vec()).unwrap_or_default();
    let game = harvestmoon::obj_palettes(&get("chara/animal.bin"), &get("chara/character.bin"), &get("chara/enemy.bin"), &get("item/break.bin"), &get("effect/effect.bin"));

    // Sons nommés, effect.bin, dropdata.bin (HM_NEW : seulement ces trois)
    {
        let sdat = get("sound/sound_data.sdat");
        let sfiles = nds_nitro::sdat::files(&sdat).unwrap_or_default();
        for p in ["sound/sound_data.sadl", "sound/sound_data.sarc"] {
            let text = get(p);
            let list = if p.ends_with("sadl") { harvestmoon::sadl_entries(&text, &sdat) } else { harvestmoon::sarc_entries(&text, &sdat) };
            let defines = harvestmoon::sound_text(&text).iter().filter(|l| l.starts_with("#define")).count();
            let mut kinds = std::collections::BTreeMap::new();
            let mut same_name = 0;
            for s in &list {
                *kinds.entry(s.kind).or_insert(0) += 1;
                if sfiles.get(s.file).and_then(|f| f.name.as_deref()) == Some(s.name.as_str()) {
                    same_name += 1;
                }
            }
            println!("{p}: {} defines, {} sons retrouves {kinds:?}, nom du membre SDAT identique : {same_name}", defines, list.len());
            for s in list.iter().filter(|s| ["SPRING", "WAVE_BGM_SPRING", "BANK_SE_ALL", "DECIDE", "GC_MINKA2", "GROUP_BGM_SPRING", "WEDDING_BELL", "AGB_ENDING_KARI"].contains(&s.name.as_str())) {
                let f = &sfiles[s.file];
                let secs = match f.ext {
                    "sseq" => (|| {
                        let (bank, volume) = nds_nitro::sdat::sequence_settings(&sdat, f.start)?;
                        let (bank_file, waves) = nds_nitro::sdat::bank_files(&sdat, bank)?;
                        let inst = nds_nitro::sseq::read_bank(bank_file).ok()?;
                        let snd = nds_nitro::sseq::render(nds_nitro::sseq::sequence_data(&sdat[f.start..f.end]).ok()?, 0, &inst, &waves, volume);
                        Some(snd.samples.len() as f32 / snd.channels.max(1) as f32 / snd.rate.max(1) as f32)
                    })(),
                    "strm" => nds_nitro::sdat::read_strm(&sdat[f.start..f.end]).ok().map(|snd| snd.samples.len() as f32 / snd.channels.max(1) as f32 / snd.rate.max(1) as f32),
                    "swar" => nds_nitro::sdat::swar_count(&sdat[f.start..f.end]).ok().map(|n| n as f32),
                    _ => None,
                };
                println!("  {:20} {:5} n{:3} -> membre #{} {:?}.{} joue n{:?} : {secs:?} (s, ou nb d'ondes)", s.name, s.kind, s.number, s.file, f.name, f.ext, s.play);
            }
        }
        let eff = get("effect/effect.bin");
        match harvestmoon::effect_frames(&eff, &game) {
            Some(v) => {
                println!("effect/effect.bin: {} images 16x16", v.len());
                let big: Vec<Rgba> = v.iter().map(|i| scale(i, 3)).collect();
                save(out, "effect", &sheet(&big, 1000));
            }
            None => println!("effect/effect.bin: echec"),
        }
        match harvestmoon::dropdata_lines(&get("map/dropdata.bin")) {
            Some(l) => {
                println!("map/dropdata.bin: {} lignes", l.len());
                for x in l.iter().take(6) {
                    println!("  {x}");
                }
            }
            None => println!("map/dropdata.bin: echec"),
        }
        match harvestmoon::item_icons(&get("item/item.bin")) {
            Some(v) => {
                println!("item/item.bin: {} icones ({} en 32x32)", v.len(), v.iter().filter(|i| i.width == 32).count());
                let big: Vec<Rgba> = v.iter().map(|i| scale(i, 2)).collect();
                save(out, "item_icons", &sheet(&big, 1400));
            }
            None => println!("item/item.bin: echec"),
        }
        if std::env::var("HM_NEW").is_ok() {
            return;
        }
    }
    // HM_MAPS=0,7,8 : seulement ces cartes (essais rapides) ; HM_NOGROUND : sans ground.bin/mapextra.bin
    if let Ok(list) = std::env::var("HM_MAPS") {
        let f = get("map/map.bin");
        let (mut ground, mut extra) = (get("map/ground.bin"), get("map/mapextra.bin"));
        if std::env::var("HM_NOGROUND").is_ok() {
            ground.clear();
            extra.clear();
        }
        for i in list.split(',').filter_map(|v| v.parse::<usize>().ok()) {
            if let Some(img) = harvestmoon::map_image(&f, i, &ground, &extra) {
                save(out, &format!("map_{i}"), &img);
            }
        }
        return;
    }
    // HM_BOYGROUPS : boy.bin avec une couleur unie par groupe (0 rouge, 1 vert, 2 bleu, 3 jaune, 4 magenta, 5 cyan, …)
    if std::env::var("HM_BOYGROUPS").is_ok() {
        let f = get("chara/boy.bin");
        let hues: [[u8; 4]; 8] = [[255, 0, 0, 255], [0, 200, 0, 255], [0, 0, 255, 255], [255, 255, 0, 255], [255, 0, 255, 255], [0, 255, 255, 255], [255, 128, 0, 255], [255, 255, 255, 255]];
        let mut rows: Vec<[[u8; 4]; 16]> = (0..16).map(|i| [hues[i % 8]; 16]).collect();
        // HM_BOYGROUPS=k (k >= 0) : groupe 0 = entrée 0, groupe 1 = entrée k de la table 0x0216064c
        if let Ok(k) = std::env::var("HM_BOYGROUPS").unwrap_or_default().parse::<usize>() {
            let u = |o: usize| u32::from_le_bytes([rom[o], rom[o + 1], rom[o + 2], rom[o + 3]]) as usize;
            let (off, ram) = (u(0x20), u(0x28));
            let entry = |i: usize| harvestmoon::palette_rows(&rom[off + u(off + 0x0216064C - ram + 4 * i) - ram..][..32])[0];
            rows[0] = entry(0);
            rows[1] = entry(k);
        }
        let colors = harvestmoon::ObjColors { ext: Vec::new(), rows };
        let mut frames = Vec::new();
        for i in 0..harvestmoon::chara_sets(&f).len() {
            frames.extend(harvestmoon::chara_frames(&f, i, &colors).unwrap_or_default().into_iter().take(8));
        }
        save(out, &format!("boy_groups{}", std::env::var("HM_BOYGROUPS").unwrap_or_default()), &sheet(&frames, 1024));
        return;
    }
    // Sprites
    for p in ["chara/character.bin", "chara/animal.bin", "chara/enemy.bin", "chara/boy.bin", "chara/extrachar.bin", "item/break.bin"] {
        let f = get(p);
        let sets = harvestmoon::chara_sets(&f);
        let colors = harvestmoon::chara_colors_rom(&f, &game, &rom);
        let (mut ok, mut anims, mut frames) = (0, 0, Vec::new());
        for i in 0..sets.len() {
            if let Some(fr) = harvestmoon::chara_frames(&f, i, &colors) {
                ok += 1;
                frames.extend(fr.into_iter().take(8));
            }
            anims += harvestmoon::chara_animations(&f, i, &colors).map_or(0, |a| a.len());
        }
        println!("{p}: {} blocs, {ok} lus, {anims} animations, palette de fin {} octets", sets.len(), harvestmoon::chara_tail(&f).len());
        save(out, &p.replace('/', "_"), &sheet(&frames, 1024));
    }
    // Une animation de character.bin
    {
        let f = get("chara/character.bin");
        if let Some(a) = harvestmoon::chara_animations(&f, 0, &game) {
            let fr: Vec<Rgba> = a.iter().take(6).flatten().map(|(i, _)| i.clone()).collect();
            save(out, "anim_character_0", &sheet(&fr, 512));
        }
    }
    // Visages
    {
        let f = get("console/face.bin");
        let n = harvestmoon::face_count(&f);
        let mut ok = 0;
        let mut imgs = Vec::new();
        let mut fail = Vec::new();
        for i in 0..n {
            match harvestmoon::face_images(&f, i) {
                Some(v) => {
                    ok += 1;
                    if i < 24 {
                        imgs.push(v[0].clone());
                    }
                    if i == 1 {
                        save(out, "face_1_expressions", &sheet(&v, 800));
                    }
                }
                None => fail.push(i),
            }
        }
        println!("console/face.bin: {n} visages, {ok} lus, echecs {fail:?}");
        save(out, "faces", &sheet(&imgs, 1200));
    }
    // Paquets
    for f in &files {
        let p = f.path.as_str();
        let base = p.rsplit('/').next().unwrap_or(p);
        let pack = ["cons_bg", "cons_obj", "farm_build", "sconmap", "title", "map.bin", "mapextra", "television", "font"].iter().any(|k| base.starts_with(k));
        if !pack {
            continue;
        }
        let b = &rom[f.start..f.end];
        let Some(members) = harvestmoon::pack_members(b) else {
            println!("{p}: pas de table");
            continue;
        };
        let (mut ok, mut imgs, mut fail) = (0, Vec::new(), Vec::new());
        for i in 0..members.len() {
            match harvestmoon::pack_images(b, i) {
                Some(v) => {
                    ok += 1;
                    imgs.extend(v.into_iter().take(6));
                }
                None => fail.push(i),
            }
        }
        println!("{p}: {} elements, {ok} avec images, sans: {:?}", members.len(), &fail[..fail.len().min(12)]);
        if !imgs.is_empty() && !["_E", "_F", "_G", "_I", "_S"].iter().any(|k| base.contains(k)) {
            imgs.truncate(60);
            save(out, &p.replace('/', "_"), &sheet(&imgs, 1100));
        }
    }
    // Cartes avec ground.bin + mapextra.bin
    {
        let f = get("map/map.bin");
        let (ground, extra) = (get("map/ground.bin"), get("map/mapextra.bin"));
        let n = harvestmoon::map_count(&f);
        let (mut ok, mut empty, mut fail, mut small) = (0, 0, Vec::new(), Vec::new());
        for i in 0..n {
            match harvestmoon::map_image(&f, i, &ground, &extra) {
                Some(img) => {
                    ok += 1;
                    if [0, 1, 4, 5, 8, 10, 20, 45, 47, 72, 74, 77, 79, 83].contains(&i) {
                        save(out, &format!("map_{i}"), &img);
                    }
                    if small.len() < 40 && img.width <= 400 {
                        small.push(img);
                    }
                }
                None if u32::from_le_bytes([f[4 * i], f[4 * i + 1], f[4 * i + 2], f[4 * i + 3]]) == 0 => empty += 1,
                None => fail.push(i),
            }
        }
        println!("map/map.bin: {n} cartes, {ok} lues, {empty} vides, echecs {fail:?}");
        save(out, "maps_indoor", &sheet(&small, 1600));
    }
    // Textes
    for p in ["sound/sound_data.sadl", "sound/sound_data.sarc"] {
        let l = harvestmoon::sound_text(&get(p));
        println!("{p}: {} lignes, {:?}", l.len(), &l[..l.len().min(3)]);
    }
    for f in files.iter().filter(|f| f.path.starts_with("message/")) {
        let l = harvestmoon::message_lines(&rom[f.start..f.end]);
        println!("{}: {:?}", f.path, l.map(|l| (l.len(), l.into_iter().take(3).collect::<Vec<_>>())));
    }
}
