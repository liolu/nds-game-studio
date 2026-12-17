//! Essai des règles générales (`generic.rs`) sur les fichiers gardés par `undecoded_survey --dump`.
//!
//! `generic_probe <dossier du relevé>` : lit `survey.tsv` et `dump/`, compte ce que chaque règle reconnaît (fichiers,
//! jeux, exemples), et pour les tables le genre de leurs morceaux.

use nds_nitro::generic;

use std::collections::{BTreeSet, HashMap};

fn main() {
    let base = std::path::PathBuf::from(std::env::args().nth(1).expect("dossier du releve"));
    let text = std::fs::read_to_string(base.join("survey.tsv")).expect("survey.tsv");
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().unwrap().split('\t').collect();
    let col = |name: &str| header.iter().position(|h| *h == name).unwrap();
    let (c_code, c_path, c_dump) = (col("code"), col("path"), col("dump"));
    let mut stats: HashMap<String, (usize, BTreeSet<String>, Vec<String>)> = HashMap::new();
    let mut members: HashMap<String, usize> = HashMap::new();
    let mut n = 0;
    let mut images: Vec<nds_nitro::Rgba> = Vec::new();
    for line in lines {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() <= c_dump || f[c_dump].is_empty() {
            continue;
        }
        let Ok(bytes) = std::fs::read(base.join("dump").join(f[c_dump])) else { continue };
        n += 1;
        let g = generic::guess(&bytes, f[c_path]);
        let label = g.label();
        let rule = label.split(':').take(2).collect::<Vec<_>>().join(":");
        let s = stats.entry(rule).or_default();
        s.0 += 1;
        s.1.insert(f[c_code].to_string());
        if s.2.len() < 4 {
            s.2.push(format!("{}:{}", f[c_code], f[c_path]));
        }
        if g.what == generic::What::Image && images.len() < 16 {
            if let Some(img) = generic::tga(&g.inner).or_else(|| generic::banner(&g.inner).map(|(i, _)| i)) {
                images.push(img);
            }
        }
        if let generic::What::Table(_, list) = &g.what {
            for &(a, b) in list.iter().take(64) {
                let m = generic::guess(&g.inner[a..b], "");
                *members.entry(m.label().split(':').take(2).collect::<Vec<_>>().join(":")).or_default() += 1;
            }
        }
    }
    save_sheet(&images, 4, &base.join("images.png"));
    let mut stats: Vec<_> = stats.into_iter().collect();
    stats.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
    println!("{n} fichiers");
    for (rule, (count, games, ex)) in stats {
        println!("{count:>7} {:>3} jeux  {rule:<36} {}", games.len(), ex.join(" | "));
    }
    let mut members: Vec<_> = members.into_iter().collect();
    members.sort_by(|a, b| b.1.cmp(&a.1));
    println!("morceaux des tables : {members:?}");
}

fn save_sheet(images: &[nds_nitro::Rgba], cols: usize, path: &std::path::Path) {
    if images.is_empty() {
        return;
    }
    let cw = images.iter().map(|i| i.width).max().unwrap_or(1).min(256) as usize;
    let ch = images.iter().map(|i| i.height).max().unwrap_or(1).min(256) as usize;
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
