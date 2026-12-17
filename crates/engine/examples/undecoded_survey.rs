//! Relevé des fichiers que la fenêtre Assets ne sait pas ouvrir, dans toutes les roms : ceux qui finissent en octets
//! bruts (« Not decoded ») ou en erreur. Pour chacun : jeu, chemin, taille, 32 premiers octets, entropie. Puis essai des
//! règles générales de `generic.rs` sur ces fichiers, pour mesurer ce qu'elles rendent lisible.
//!
//! `undecoded_survey <dossier des roms> <dossier de sortie> [--dump] [--decode]`
//!
//! - `--dump` : garde aussi les octets des fichiers (au plus 300 par jeu et extension, 1 Mo chacun) pour les étudier.
//! - `--decode` : essaie l'aperçu sur quelques fichiers « regardables » de chaque sorte, pour relever les erreurs.

#[path = "../../nitro/src/generic.rs"]
mod generic;

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use nds_engine::asset_scan::{choices_for, decode, find_games, read_entry, Entry};
use nds_nitro::{decompress_any, g2d, Kind};

fn entropy(d: &[u8]) -> f64 {
    if d.is_empty() {
        return 0.0;
    }
    let mut n = [0usize; 256];
    for &b in d {
        n[b as usize] += 1;
    }
    let len = d.len() as f64;
    n.iter().filter(|&&c| c > 0).map(|&c| {
        let p = c as f64 / len;
        -p * p.log2()
    }).sum()
}

fn hex(d: &[u8]) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join("")
}

struct Row {
    code: String,
    path: String,
    ext: String,
    status: String,
    size: usize,
    head: String,
    ent: f64,
    guess: String,
    dump: String,
}

fn survey_game(label: &str, rom: &Path, out: &Path, dump: bool, try_decode: bool) -> Vec<Row> {
    let code = label.rsplit_once('(').map(|(_, c)| c.trim_end_matches(')').to_string()).unwrap_or_default();
    let entries = scan_entries(rom);
    let mut rows = Vec::new();
    let mut per_ext: HashMap<String, usize> = HashMap::new();
    let mut tried: HashMap<(String, String), usize> = HashMap::new();
    let mut by_ext: HashMap<String, Vec<(usize, Vec<u8>)>> = HashMap::new();
    let mut raws: Vec<(generic::RawGfx, String, String, Vec<u8>)> = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        let status = match e.kind {
            Kind::Other => "raw".to_string(),
            Kind::Compressed => "compressed".to_string(),
            Kind::Archive => continue,
            k if k.viewable() && try_decode => {
                let key = (e.format(), format!("{k:?}"));
                let n = tried.entry(key).or_default();
                if *n >= 3 {
                    continue;
                }
                *n += 1;
                let mut c = choices_for(&entries, i);
                match decode(&entries, i, &mut c) {
                    Ok(_) => continue,
                    Err(err) => format!("error {k:?}: {}", err.replace(['\t', '\n'], " ")),
                }
            }
            _ => continue,
        };
        let status_is_error = status.starts_with("error");
        let Ok(mut bytes) = read_entry(e) else { continue };
        if e.kind == Kind::Compressed {
            if let Some(out) = decompress_any(&bytes) {
                bytes = out;
            }
        }
        let name = e.member_name.clone().unwrap_or_else(|| e.path.clone());
        let g = generic::guess(&bytes, &name);
        if matches!(g.what, generic::What::Unknown | generic::What::Unpacked) {
            by_ext.entry(e.format()).or_default().push((rows.len(), g.inner.clone()));
        }
        if let generic::What::Raw(kind) = g.what {
            raws.push((kind, e.dir.clone(), name.clone(), g.inner.clone()));
        }
        let mut dump_name = String::new();
        if dump && bytes.len() <= (1 << 20) {
            let n = per_ext.entry(e.format()).or_default();
            if *n < 300 {
                *n += 1;
                let dir = out.join("dump").join(&code);
                let _ = std::fs::create_dir_all(&dir);
                dump_name = format!("{code}/{i:06}.bin");
                let _ = std::fs::write(dir.join(format!("{i:06}.bin")), &bytes);
            }
        }
        rows.push(Row {
            code: code.clone(),
            path: e.path.clone(),
            ext: e.format(),
            status,
            size: bytes.len(),
            head: hex(&bytes[..bytes.len().min(32)]),
            ent: entropy(&bytes[..bytes.len().min(1 << 16)]),
            guess: if status_is_error { format!("error:{}", g.label()) } else { g.label() },
            dump: dump_name,
        });
    }
    // Vote des palettes : toute une extension du jeu
    let mut pal_images = Vec::new();
    for (ext, files) in &by_ext {
        if ext == "(sans nom)" {
            continue;
        }
        if generic::vote_palette(files.iter().map(|(_, b)| b.as_slice())) {
            for (row, bytes) in files {
                rows[*row].guess = format!("vote:palette:{ext}");
                if pal_images.len() < 24 {
                    pal_images.push(g2d::raw_palette(bytes).swatches());
                }
            }
        }
    }
    save_sheet(&pal_images, 8, &out.join(format!("sheets/{code}_votepal.png")));
    // Tuiles brutes nommées : avec la palette nommée du même dossier (le nom le plus proche), sinon en gris
    let mut tiles_images = Vec::new();
    let mut screen_images = Vec::new();
    for (kind, dir, name, bytes) in &raws {
        let near_pal = || {
            raws.iter()
                .filter(|(k, d, _, _)| *k == generic::RawGfx::Palette && d == dir)
                .max_by_key(|(_, _, n, _)| n.chars().zip(name.chars()).take_while(|(a, b)| a == b).count())
                .map(|(_, _, _, b)| g2d::raw_palette(b))
        };
        let near_tiles = || {
            raws.iter()
                .filter(|(k, d, _, _)| *k == generic::RawGfx::Tiles && d == dir)
                .max_by_key(|(_, _, n, _)| n.chars().zip(name.chars()).take_while(|(a, b)| a == b).count())
                .map(|(_, _, _, b)| b.clone())
        };
        match kind {
            generic::RawGfx::Tiles if tiles_images.len() < 24 => {
                let pal = near_pal().unwrap_or_else(|| g2d::Palette { colors: (0..256).map(|i| { let v = (i * 17 % 256) as u8; [v, v, v, 255] }).collect() });
                let t = g2d::raw_tiles(bytes, Some(&pal));
                tiles_images.push(g2d::render_tiles(&t, &pal, 0, 256));
            }
            generic::RawGfx::Screen if screen_images.len() < 12 => {
                if let (Some(pal), Some(tb)) = (near_pal(), near_tiles()) {
                    let t = g2d::raw_tiles(&tb, Some(&pal));
                    screen_images.push(g2d::render_screen(&g2d::raw_screen(bytes), &t, &pal));
                }
            }
            _ => {}
        }
    }
    save_sheet(&tiles_images, 4, &out.join(format!("sheets/{code}_tiles.png")));
    save_sheet(&screen_images, 3, &out.join(format!("sheets/{code}_screens.png")));
    rows
}

fn save_sheet(images: &[nds_nitro::Rgba], cols: usize, path: &Path) {
    if images.is_empty() {
        return;
    }
    let _ = std::fs::create_dir_all(path.parent().unwrap());
    let cw = images.iter().map(|i| i.width).max().unwrap_or(1).min(512) as usize;
    let ch = images.iter().map(|i| i.height).max().unwrap_or(1).min(512) as usize;
    let rows = images.len().div_ceil(cols);
    let (w, h) = (cw * cols, ch * rows);
    let mut buf = vec![40u8; w * h * 4];
    for (n, img) in images.iter().enumerate() {
        let (ox, oy) = ((n % cols) * cw, (n / cols) * ch);
        for y in 0..(img.height as usize).min(ch) {
            for x in 0..(img.width as usize).min(cw) {
                let s = (y * img.width as usize + x) * 4;
                let d = ((oy + y) * w + ox + x) * 4;
                if let Some(src) = img.data.get(s..s + 4) {
                    buf[d..d + 4].copy_from_slice(src);
                }
            }
        }
    }
    let _ = image::RgbaImage::from_raw(w as u32, h as u32, buf).map(|i| i.save(path));
}

fn scan_entries(rom: &Path) -> Vec<Entry> {
    nds_engine::asset_scan::scan(rom)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = PathBuf::from(&args[0]);
    let out = PathBuf::from(&args[1]);
    let dump = args.iter().any(|a| a == "--dump");
    let try_decode = args.iter().any(|a| a == "--decode");
    let only: Option<String> = args.iter().find_map(|a| a.strip_prefix("--only=").map(str::to_string));
    std::fs::create_dir_all(&out).unwrap();
    let mut games = find_games(&root);
    if let Some(o) = &only {
        games.retain(|g| g.label.contains(o.as_str()));
    }
    let queue = Arc::new(Mutex::new(games.into_iter().map(|g| (g.label, g.rom)).collect::<Vec<_>>()));
    let all = Arc::new(Mutex::new(Vec::new()));
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let (queue, all, out) = (queue.clone(), all.clone(), out.clone());
            std::thread::spawn(move || loop {
                let Some((label, rom)) = queue.lock().unwrap().pop() else { break };
                let t = std::time::Instant::now();
                let rows = survey_game(&label, &rom, &out, dump, try_decode);
                eprintln!("{label}: {} non lus ({:.0} s)", rows.len(), t.elapsed().as_secs_f64());
                all.lock().unwrap().extend(rows);
            })
        })
        .collect();
    for t in threads {
        let _ = t.join();
    }
    let rows = all.lock().unwrap();
    let mut text = String::from("code\tpath\text\tstatus\tsize\thead\tentropy\tguess\tdump\n");
    for r in rows.iter() {
        writeln!(text, "{}\t{}\t{}\t{}\t{}\t{}\t{:.2}\t{}\t{}", r.code, r.path, r.ext, r.status, r.size, r.head, r.ent, r.guess, r.dump).unwrap();
    }
    std::fs::write(out.join("survey.tsv"), text).unwrap();
    // Gain des règles : combien de fichiers bruts chaque règle rend lisibles
    let mut gain: HashMap<String, (usize, std::collections::BTreeSet<String>)> = HashMap::new();
    for r in rows.iter() {
        let rule = r.guess.split(':').next().unwrap_or("").to_string();
        let g = gain.entry(rule).or_default();
        g.0 += 1;
        g.1.insert(r.code.clone());
    }
    let mut gain: Vec<_> = gain.into_iter().collect();
    gain.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
    println!("{} fichiers non lus", rows.len());
    for (rule, (n, games)) in gain {
        println!("{rule:<24} {n:>7} fichiers, {:>3} jeux", games.len());
    }
}
