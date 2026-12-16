use nds_nitro::etrian;

use std::collections::BTreeMap;
use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let rom = std::fs::read(&args[1]).expect("rom");
    let out = std::path::PathBuf::from(&args[2]);
    std::fs::create_dir_all(&out).unwrap();
    let files = nds_nitro::nitrofs::read(&rom).expect("fs");
    let get = |name: &str| files.iter().find(|f| f.path == name).map(|f| &rom[f.start..f.end]);
    let (Some(idx), Some(ndx), Some(bin)) = (get("Data/Target.idx"), get("Data/Target.ndx"), get("Data/Target.bin")) else {
        println!("Target.* absents");
        return;
    };
    let paths = etrian::ndx_paths(ndx).expect("ndx");
    let list = etrian::list_files(ndx, idx, bin.len()).expect("list");
    println!("ndx : {} chemins ; idx -> {} fichiers placés ; manquants :", paths.len(), list.len());
    for p in paths.iter().filter(|p| !list.iter().any(|e| &e.path == *p)) {
        println!("  {}", p);
    }
    let mut sorted: Vec<&etrian::Entry> = list.iter().collect();
    sorted.sort_by_key(|e| e.offset);
    let covered: u64 = sorted.iter().map(|e| e.size as u64).sum();
    let overlaps = sorted.windows(2).filter(|w| w[0].offset + w[0].size > w[1].offset).count();
    let in_order = list.windows(2).filter(|w| w[0].offset <= w[1].offset).count();
    println!("octets couverts {} / {} ; chevauchements {} ; ordre .ndx = ordre du .bin pour {}/{}", covered, bin.len(), overlaps, in_order, list.len().saturating_sub(1));
    // Recensement par extension : nombre et têtes.
    let mut ext: BTreeMap<String, (usize, BTreeMap<String, usize>)> = BTreeMap::new();
    for e in &list {
        let x = e.path.rsplit('.').next().unwrap_or("").to_lowercase();
        let d = &bin[e.offset as usize..(e.offset + e.size) as usize];
        let head: String = d.iter().take(4).map(|&c| if c.is_ascii_graphic() { c as char } else { '.' }).collect();
        let s = ext.entry(x).or_default();
        s.0 += 1;
        *s.1.entry(head).or_default() += 1;
    }
    for (x, (n, heads)) in &ext {
        let mut h: Vec<_> = heads.iter().collect();
        h.sort_by(|a, b| b.1.cmp(a.1));
        println!("  .{:8} {:5}  {:?}", x, n, &h[..h.len().min(4)]);
    }
    let mut f = std::fs::File::create(out.join("etrian_ndx.txt")).unwrap();
    for l in etrian::ndx_text(ndx, Some(idx)).unwrap() {
        writeln!(f, "{}", l).unwrap();
    }
    let mut f = std::fs::File::create(out.join("etrian_idx.txt")).unwrap();
    for l in etrian::idx_text(idx, Some(ndx)).unwrap() {
        writeln!(f, "{}", l).unwrap();
    }
    for l in etrian::ndx_text(ndx, Some(idx)).unwrap().iter().take(12) {
        println!("  {}", l);
    }
    for l in etrian::idx_text(idx, Some(ndx)).unwrap().iter().take(8) {
        println!("  {}", l);
    }
}
