//! Essai du lecteur Children of Mana : `childrenofmana_probe <rom> <dossier de sortie>`.
#[allow(dead_code)]
use nds_nitro::childrenofmana;

use nds_nitro::Rgba;
use std::collections::HashMap;
use std::fmt::Write as _;

const CELL: u32 = 128;

fn blit_fit(sheet: &mut Rgba, img: &Rgba, x0: u32, y0: u32, cell: u32) {
    if img.width == 0 || img.height == 0 {
        return;
    }
    // Agrandi (entier) ou réduit pour tenir dans la case
    let scale = (cell as f32 / img.width.max(img.height) as f32).min(4.0);
    let scale = if scale >= 1.0 { scale.floor() } else { scale };
    let (w, h) = (((img.width as f32 * scale) as u32).max(1), ((img.height as f32 * scale) as u32).max(1));
    for y in 0..h.min(cell) {
        for x in 0..w.min(cell) {
            let sx = ((x as f32 / scale) as u32).min(img.width - 1);
            let sy = ((y as f32 / scale) as u32).min(img.height - 1);
            let s = ((sy * img.width + sx) * 4) as usize;
            let a = img.data[s + 3] as u32;
            let d = (((y0 + y) * sheet.width + x0 + x) * 4) as usize;
            for i in 0..3 {
                sheet.data[d + i] = ((img.data[s + i] as u32 * a + sheet.data[d + i] as u32 * (255 - a)) / 255) as u8;
            }
        }
    }
}

fn save_sheets(out: &str, name: &str, items: &[(String, Rgba)], cols: u32, cell: u32) {
    let mut index = String::new();
    for (n, chunk) in items.chunks((cols * 6) as usize).enumerate() {
        let rows = (chunk.len() as u32).div_ceil(cols);
        let (w, h) = (cols * (cell + 4), rows * (cell + 4));
        let mut sheet = Rgba { width: w, height: h, data: vec![0; (w * h * 4) as usize] };
        for y in 0..h {
            for x in 0..w {
                let c = if ((x / 8) + (y / 8)) % 2 == 0 { 60 } else { 90 };
                let d = ((y * w + x) * 4) as usize;
                sheet.data[d..d + 4].copy_from_slice(&[c, c, c + 20, 255]);
            }
        }
        for (i, (label, img)) in chunk.iter().enumerate() {
            let (cx, cy) = (i as u32 % cols, i as u32 / cols);
            blit_fit(&mut sheet, img, cx * (cell + 4) + 2, cy * (cell + 4) + 2, cell);
            let _ = writeln!(index, "{name}_{n:02}.png [{cy},{cx}] {label} {}x{}", img.width, img.height);
        }
        let path = format!("{out}/{name}_{n:02}.png");
        image::save_buffer(&path, &sheet.data, w, h, image::ExtendedColorType::Rgba8).expect("png");
    }
    std::fs::write(format!("{out}/{name}_index.txt"), index).unwrap();
}

struct Stats {
    files: usize,
    ok: usize,
    errors: Vec<String>,
}

impl Stats {
    fn new() -> Self {
        Stats { files: 0, ok: 0, errors: Vec::new() }
    }
    fn print(&self, name: &str) {
        println!("{name} : {} fichiers, {} lus, {} ratés", self.files, self.ok, self.files - self.ok);
        for e in self.errors.iter().take(8) {
            println!("    {e}");
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rom = std::fs::read(&args[0]).expect("rom");
    let out = &args[1];
    std::fs::create_dir_all(out).unwrap();
    let files = nds_nitro::nitrofs::read(&rom).expect("nitrofs");
    let by_name: HashMap<String, &[u8]> = files.iter().map(|f| (f.path.to_lowercase(), &rom[f.start..f.end])).collect();
    let get = |p: &str| by_name.get(&p.to_lowercase()).copied();
    let stem = |p: &str| p[..p.rfind('.').unwrap_or(p.len())].to_string();
    let with_ext = |ext: &str| files.iter().filter(move |f| f.path.to_lowercase().ends_with(ext)).map(|f| f.path.clone()).collect::<Vec<_>>();

    // --- .ntft
    let table = childrenofmana::effect_textures(get("EffectParameter.dpk").unwrap_or(&[]), get("MultiEffectParameter.dpk").unwrap_or(&[]));
    println!("tables d'effets : {} textures", table.len());
    let mut st = Stats::new();
    let (mut known, mut guessed) = (Vec::new(), Vec::new());
    let mut wm = Vec::new();
    for path in with_ext(".ntft") {
        st.files += 1;
        let s = stem(&path);
        let ntft = get(&path).unwrap();
        // Palette : même nom, sinon celle que la table d'effets donne
        let name = s.rsplit('/').next().unwrap().to_string();
        let pal_name = table.iter().find(|e| e.texture.eq_ignore_ascii_case(&name) && !e.palette.is_empty()).map(|e| e.palette.clone());
        let ntfp = get(&format!("{s}.ntfp")).or_else(|| pal_name.and_then(|p| get(&format!("{p}.ntfp"))));
        let npap = table.iter().find(|e| e.texture.eq_ignore_ascii_case(&name) && !e.palette_anim.is_empty()).and_then(|e| get(&format!("{}.npap", e.palette_anim)));
        let (info, sure) = childrenofmana::ntft_info(&s, ntft.len(), ntfp.map_or(0, |p| p.len()), get(&format!("{s}.nst")), &table);
        let result = match (ntfp, npap) {
            (Some(p), _) => childrenofmana::render_ntft(ntft, p, info),
            (None, Some(a)) => childrenofmana::render_npap(ntft, a, info).map(|f| f[0].0.clone()),
            (None, None) => Err("pas de palette".into()),
        };
        match result {
            Ok(img) => {
                st.ok += 1;
                let label = format!("{path} f{} {}", info.format, if sure { "table" } else { "DEVINE" });
                if path.starts_with("WorldMap/") {
                    wm.push((label, img));
                } else if sure {
                    known.push((label, img));
                } else {
                    guessed.push((label, img));
                }
            }
            Err(e) => st.errors.push(format!("{path} : {e}")),
        }
    }
    st.print(".ntft");
    println!("  taille connue {} , devinée {} , carte {}", known.len(), guessed.len(), wm.len());
    save_sheets(out, "ntft_table", &known, 6, CELL);
    save_sheets(out, "ntft_devine", &guessed, 6, CELL);
    save_sheets(out, "ntft_worldmap", &wm, 8, 64);

    // .npap : animations de palette
    let mut st = Stats::new();
    let mut frames_out = Vec::new();
    for path in with_ext(".npap") {
        st.files += 1;
        let name = stem(&path);
        let Some(e) = table.iter().find(|e| e.palette_anim.eq_ignore_ascii_case(&name)) else {
            st.errors.push(format!("{path} : aucune texture ne l'utilise"));
            continue;
        };
        let Some(ntft) = get(&format!("{}.ntft", e.texture)) else {
            st.errors.push(format!("{path} : pas de {}.ntft", e.texture));
            continue;
        };
        let info = childrenofmana::effect_info(&e.texture, ntft.len(), &table).unwrap_or(e.info);
        match childrenofmana::render_npap(ntft, get(&path).unwrap(), info) {
            Ok(f) => {
                st.ok += 1;
                for (i, (img, _)) in f.into_iter().enumerate() {
                    frames_out.push((format!("{path} #{i}"), img));
                }
            }
            Err(err) => st.errors.push(format!("{path} : {err}")),
        }
    }
    st.print(".npap");
    save_sheets(out, "npap", &frames_out, 10, 64);

    // .nst
    let mut st = Stats::new();
    let mut nst_out = Vec::new();
    for path in with_ext(".nst") {
        st.files += 1;
        let s = stem(&path);
        let nst = get(&path).unwrap();
        match (childrenofmana::nst_info(nst), get(&format!("{s}.ntfp"))) {
            (Some((info, data)), Some(p)) => match childrenofmana::render_ntft(data, p, info) {
                Ok(img) => {
                    st.ok += 1;
                    nst_out.push((format!("{path} {info:?}"), img));
                }
                Err(e) => st.errors.push(format!("{path} : {e}")),
            },
            _ => st.errors.push(format!("{path} : en-tête ou palette")),
        }
    }
    st.print(".nst");
    save_sheets(out, "nst", &nst_out, 5, CELL);

    // --- Animations
    // Index : nom de texture -> fichiers .nsbtx / .nsbmd qui l'ont
    let mut tex_index: HashMap<String, Vec<String>> = HashMap::new();
    for path in with_ext(".nsbtx").into_iter().chain(with_ext(".nsbmd")) {
        for n in childrenofmana::texture_names(get(&path).unwrap()) {
            tex_index.entry(n).or_default().push(path.clone());
        }
    }
    let mut borrowed = 0;
    for (ext, kind) in [(".nsbtp", 0), (".nsbma", 1), (".nsbva", 2)] {
        let mut st = Stats::new();
        let mut sheet = Vec::new();
        let mut text = String::new();
        for path in with_ext(ext) {
            st.files += 1;
            let s = stem(&path);
            let file = get(&path).unwrap();
            let md = get(&format!("{s}.nsbmd"));
            let tx = get(&format!("{s}.nsbtx"));
            let mut model_libs: Vec<&[u8]> = tx.into_iter().collect();
            if let Some(m) = md {
                let mut extra: Vec<String> = childrenofmana::missing_textures(m, &model_libs).into_iter().filter_map(|n| tex_index.get(&n).and_then(|v| v.iter().find(|p| **p != format!("{s}.nsbmd")).cloned())).collect();
                extra.sort();
                extra.dedup();
                model_libs.extend(extra.iter().filter_map(|p| get(p)));
            }
            let result = match kind {
                0 => {
                    let mut libs: Vec<&[u8]> = tx.into_iter().chain(md).collect();
                    let own: Vec<String> = libs.iter().flat_map(|l| childrenofmana::texture_names(l)).collect();
                    let mut extra: Vec<String> = childrenofmana::btp_texture_names(file).into_iter().filter(|n| !own.contains(n)).filter_map(|n| tex_index.get(&n).and_then(|v| v.first().cloned())).collect();
                    extra.sort();
                    extra.dedup();
                    if !extra.is_empty() {
                        borrowed += 1;
                    }
                    libs.extend(extra.iter().filter_map(|p| get(p)));
                    for l in childrenofmana::btp_text(file) {
                        let _ = writeln!(text, "{l}");
                    }
                    childrenofmana::render_btp(file, &libs)
                }
                1 => {
                    for l in childrenofmana::bma_text(file) {
                        let _ = writeln!(text, "{l}");
                    }
                    md.ok_or("pas de .nsbmd".to_string()).and_then(|m| childrenofmana::render_bma(file, m, &model_libs, 128, 12))
                }
                _ => {
                    for l in childrenofmana::bva_text(file) {
                        let _ = writeln!(text, "{l}");
                    }
                    md.ok_or("pas de .nsbmd".to_string()).and_then(|m| childrenofmana::render_bva(file, m, &model_libs, 128, 12))
                }
            };
            match result {
                Ok(frames) => {
                    st.ok += 1;
                    let n = frames.len();
                    for (i, (img, d)) in frames.into_iter().enumerate().take(12) {
                        sheet.push((format!("{path} {i}/{n} {d}"), img));
                    }
                }
                Err(e) => st.errors.push(format!("{path} : {e}")),
            }
        }
        st.print(ext);
        if kind == 0 {
            println!("  dont {borrowed} avec des textures prises dans un autre fichier");
        }
        std::fs::write(format!("{out}/{}.txt", &ext[1..]), text).unwrap();
        save_sheets(out, &ext[1..], &sheet, 12, 96);
    }
}
