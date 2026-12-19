//! Chaque fichier d'un ou plusieurs formats d'une rom passe par le code de l'aperçu : ce qu'il donne (image, texte, son,
//! modèle, erreur), compté par format, et une planche PNG des images de chaque format pour les juger à l'œil.
//!
//! `cargo run --release -p nds-engine --example asset_formats -- <rom.nds> <format,format...> [dossier des planches]`

use std::collections::BTreeMap;
use std::path::Path;

use nds_engine::asset_scan::{choices_for, decode, scan, Decoded};
use nds_nitro::Rgba;

#[derive(Default)]
struct Tally {
    count: usize,
    results: BTreeMap<String, usize>,
    examples: Vec<String>,
    images: Vec<Rgba>,
}

fn fit(image: &Rgba, size: u32) -> Rgba {
    let scale = (size as f32 / image.width.max(image.height).max(1) as f32).min(4.0);
    let (w, h) = (((image.width as f32 * scale) as u32).max(1), ((image.height as f32 * scale) as u32).max(1));
    let mut data = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let (sx, sy) = (((x as f32 / scale) as u32).min(image.width - 1), ((y as f32 / scale) as u32).min(image.height - 1));
            let from = ((sy * image.width + sx) * 4) as usize;
            let to = ((y * w + x) * 4) as usize;
            data[to..to + 4].copy_from_slice(&image.data[from..from + 4]);
        }
    }
    Rgba { width: w, height: h, data }
}

fn sheet(images: &[Rgba], path: &Path) {
    const CELL: u32 = 160;
    let columns = 8u32;
    let rows = (images.len() as u32).div_ceil(columns).max(1);
    let (w, h) = (columns * CELL, rows * CELL);
    let mut data = vec![40u8; (w * h * 4) as usize];
    for (n, image) in images.iter().enumerate() {
        let small = fit(image, CELL - 4);
        let (ox, oy) = ((n as u32 % columns) * CELL + 2, (n as u32 / columns) * CELL + 2);
        for y in 0..small.height {
            for x in 0..small.width {
                let from = ((y * small.width + x) * 4) as usize;
                let to = (((oy + y) * w + ox + x) * 4) as usize;
                let alpha = small.data[from + 3] as u32;
                for c in 0..3 {
                    data[to + c] = ((small.data[from + c] as u32 * alpha + 40 * (255 - alpha)) / 255) as u8;
                }
                data[to + 3] = 255;
            }
        }
    }
    let _ = image::save_buffer(path, &data, w, h, image::ColorType::Rgba8);
}

fn first_word(text: &str) -> String {
    text.split([' ', ':', '(']).next().unwrap_or("").to_string()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let entries = scan(Path::new(&args[0]));
    let formats: Vec<&str> = args[1].split(',').collect();
    let out = args.get(2).map(Path::new);
    let mut tallies: BTreeMap<String, Tally> = BTreeMap::new();
    for (i, e) in entries.iter().enumerate() {
        let format = e.format();
        if !formats.contains(&format.as_str()) {
            continue;
        }
        let tally = tallies.entry(format).or_default();
        tally.count += 1;
        let mut c = choices_for(&entries, i);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| decode(&entries, i, &mut c)));
        let (label, detail) = match result {
            Err(_) => ("panique".to_string(), String::new()),
            Ok(Err(error)) => ("erreur".to_string(), error),
            Ok(Ok(Decoded::Image { rgba, info })) => {
                let empty = !rgba.data.chunks_exact(4).any(|p| p[3] != 0);
                if !empty && tally.images.len() < 64 {
                    tally.images.push(rgba.clone());
                }
                (if empty { "image vide".into() } else { "image".into() }, format!("{}x{} {info}", rgba.width, rgba.height))
            }
            Ok(Ok(Decoded::Frames { frames, .. })) => {
                if let Some((image, _)) = frames.first() {
                    if tally.images.len() < 64 {
                        tally.images.push(image.clone());
                    }
                }
                ("animation".into(), format!("{} images", frames.len()))
            }
            Ok(Ok(Decoded::Animated { animation, .. })) => ("animation".into(), format!("{} images", animation.frames.len())),
            Ok(Ok(Decoded::Audio { info, .. })) => ("son".into(), info),
            Ok(Ok(Decoded::Video { info, .. })) => ("video".into(), info),
            Ok(Ok(Decoded::Model { model, .. })) => ("modele".into(), format!("{} triangles", model.triangle_count)),
            Ok(Ok(Decoded::Text { info, lines })) => (format!("texte {}", first_word(&info)), format!("{info} | {}", lines.first().map_or("", |l| l.as_str()))),
        };
        *tally.results.entry(format!("{:?} -> {label}", e.kind)).or_default() += 1;
        if tally.examples.len() < 4 || label == "erreur" && tally.examples.len() < 8 {
            tally.examples.push(format!("{} [{}] {:?} -> {label} {detail}", e.path, e.member_name.as_deref().unwrap_or(""), e.kind));
        }
    }
    for (format, tally) in &tallies {
        println!("== .{format} : {} fichiers", tally.count);
        for (result, n) in &tally.results {
            println!("   {n:5}  {result}");
        }
        for example in &tally.examples {
            println!("     {}", example.chars().take(200).collect::<String>());
        }
        if let Some(dir) = out {
            if !tally.images.is_empty() {
                let _ = std::fs::create_dir_all(dir);
                sheet(&tally.images, &dir.join(format!("{format}.png")));
            }
        }
    }
}
