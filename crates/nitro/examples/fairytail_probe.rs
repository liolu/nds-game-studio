use nds_nitro::fairytail;

use std::collections::BTreeMap;

use fairytail::Kind;
use nds_nitro::Rgba;

fn sheet(images: &[Rgba], cell: u32, cols: usize) -> Rgba {
    let cols = cols.max(1);
    let rows = images.len().div_ceil(cols).max(1);
    let (w, h) = (cell * cols as u32, cell * rows as u32);
    let mut out = Rgba { width: w, height: h, data: vec![40; (w * h * 4) as usize] };
    for (i, img) in images.iter().enumerate() {
        if img.width == 0 || img.height == 0 {
            continue;
        }
        let (cx, cy) = ((i % cols) as u32 * cell, (i / cols) as u32 * cell);
        let scale = (cell as f32 / img.width.max(img.height) as f32).min(2.0);
        let (sw, sh) = ((img.width as f32 * scale) as u32, (img.height as f32 * scale) as u32);
        for y in 0..sh.min(cell) {
            for x in 0..sw.min(cell) {
                let (sx, sy) = (((x as f32) / scale) as u32, ((y as f32) / scale) as u32);
                let s = ((sy.min(img.height - 1) * img.width + sx.min(img.width - 1)) * 4) as usize;
                let d = (((cy + y) * w + cx + x) * 4) as usize;
                let px = &img.data[s..s + 4];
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
}

#[derive(Default)]
struct Stat {
    files: usize,
    ok: usize,
    errs: Vec<String>,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = std::path::PathBuf::from(&args[args.len() - 1]);
    std::fs::create_dir_all(&out).unwrap();
    for (gi, rom_path) in args[1..args.len() - 1].iter().enumerate() {
        let rom = std::fs::read(rom_path).expect("rom");
        let files = nds_nitro::nitrofs::read(&rom).expect("fs");
        println!("== {}", rom_path);
        let mut stats: BTreeMap<String, Stat> = BTreeMap::new();
        let mut samples: BTreeMap<String, Vec<Rgba>> = BTreeMap::new();
        let mut push = |k: &str, img: Rgba| {
            let v = samples.entry(k.to_string()).or_default();
            if v.len() < 60 {
                v.push(img);
            }
        };
        for f in &files {
            if !(f.path.starts_with("data/arc") && f.path.ends_with("dat.bin")) {
                continue;
            }
            let bytes = &rom[f.start..f.end];
            let Some(ranges) = fairytail::split_arc(bytes) else {
                println!("  {} : pas une archive", f.path);
                continue;
            };
            let arc = f.path.trim_start_matches("data/").trim_end_matches("dat.bin").to_string();
            let mut ecd_bad = 0;
            let members: Vec<Vec<u8>> = ranges
                .iter()
                .map(|&(s, e)| {
                    let m = &bytes[s..e];
                    if m.starts_with(b"ECD") && fairytail::unpack_ecd(m).is_none() {
                        ecd_bad += 1;
                    }
                    fairytail::member_data(m)
                })
                .collect();
            let kinds: Vec<Kind> = members.iter().map(|m| fairytail::kind(m)).collect();
            let mut census: BTreeMap<&str, usize> = BTreeMap::new();
            for k in &kinds {
                *census.entry(k.ext()).or_default() += 1;
            }
            println!("  {} : {} membres, ECD en échec {}, types {:?}", arc, members.len(), ecd_bad, census);
            let mut anim_sheets = 0;
            for (i, (m, k)) in members.iter().zip(&kinds).enumerate() {
                let key = format!("{}.{}", arc, k.ext());
                let c = fairytail::companions(&kinds, i);
                let get = |j: Option<usize>| j.map(|j| members[j].as_slice());
                let res: Result<Option<Rgba>, String> = match k {
                    Kind::Plt => fairytail::read_palette(m).map(|_| None).ok_or("plt".into()),
                    Kind::Img => fairytail::render_img(m, get(c.plt), 0).map(Some).ok_or("img".into()),
                    Kind::Scr => match (c.imgs.first(), c.plt) {
                        (Some(&ii), Some(p)) => fairytail::render_screen(m, &members[ii], &members[p]).map(Some).ok_or("scr".into()),
                        _ => Err(format!("{} scr sans voisins", i)),
                    },
                    Kind::Pat => {
                        let imgs: Vec<&[u8]> = c.imgs.iter().map(|&j| members[j].as_slice()).collect();
                        match (fairytail::read_cells(m), fairytail::make_vram(&imgs, &c.img_plts.iter().map(|&p| get(p)).collect::<Vec<_>>())) {
                            (Some(cells), Some(vram)) => {
                                let first = cells.iter().filter_map(|o| fairytail::render_cell(o, &vram)).next();
                                Ok(first.map(|c| c.image))
                            }
                            (None, _) => Err(format!("{} pat illisible", i)),
                            (_, None) => Err(format!("{} pat sans img", i)),
                        }
                    }
                    Kind::Tim => {
                        let imgs: Vec<&[u8]> = c.imgs.iter().map(|&j| members[j].as_slice()).collect();
                        let cells = c.pat.and_then(|p| fairytail::read_cells(&members[p]));
                        let vram = fairytail::make_vram(&imgs, &c.img_plts.iter().map(|&p| get(p)).collect::<Vec<_>>());
                        match (fairytail::read_anims(m), cells, vram) {
                            (Some(anims), Some(cells), Some(vram)) => {
                                let mut first = None;
                                let mut frames_all = Vec::new();
                                for a in &anims {
                                    let fr = fairytail::render_anim(a, &cells, &vram);
                                    if first.is_none() {
                                        first = fr.first().map(|f| f.0.clone());
                                    }
                                    if anim_sheets < 4 && frames_all.len() < 40 {
                                        frames_all.extend(fr.into_iter().take(10).map(|f| f.0));
                                    }
                                }
                                if anim_sheets < 4 && frames_all.len() > 4 && members.len() > 0 {
                                    anim_sheets += 1;
                                    save(&out.join(format!("g{}_{}_anim{:04}.png", gi, arc, i)), &sheet(&frames_all, 128, 10));
                                }
                                Ok(first)
                            }
                            (None, _, _) => Err(format!("{} tim illisible", i)),
                            _ => Err(format!("{} tim sans pat/img", i)),
                        }
                    }
                    Kind::Ton => fairytail::ton_text(m).map(|_| None).ok_or("ton".into()),
                    Kind::Attr => fairytail::render_attr(m).map(Some).ok_or("attr".into()),
                    Kind::Font12 => fairytail::render_font12(m).map(Some).ok_or("font".into()),
                    Kind::End => Ok(None),
                    Kind::Data => Ok(None),
                };
                let st = stats.entry(key.clone()).or_default();
                st.files += 1;
                match res {
                    Ok(img) => {
                        st.ok += 1;
                        if let Some(img) = img {
                            if std::env::var("FT_LIST").is_ok() && *k == Kind::Pat { println!("    pat {} {} imgs {:?} plt {:?}", key, i, c.imgs, c.plt); }
                            push(&key, img);
                        }
                    }
                    Err(e) => {
                        if st.errs.len() < 5 {
                            st.errs.push(e)
                        }
                    }
                }
                if *k == Kind::Ton && i < 400 && st.ok == 1 {
                    if let Some(t) = fairytail::ton_text(m) {
                        for l in t.iter().take(3) {
                            println!("    {}", l);
                        }
                    }
                }
            }
        }
        for (k, s) in &stats {
            println!("  {:12} fichiers {:5} lus {:5} échecs {:4} {:?}", k, s.files, s.ok, s.files - s.ok, s.errs);
        }
        for (k, v) in &samples {
            save(&out.join(format!("g{}_{}.png", gi, k.replace('.', "_"))), &sheet(v, 160, 8));
        }
    }
}
