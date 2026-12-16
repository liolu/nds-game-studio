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
