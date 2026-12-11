//! Les musiques que le jukebox trouve dans des roms, et le temps de décodage du premier morceau.
//! `cargo run --release -p nds-engine --example jukebox_scan -- <rom.nds>...`

use std::path::Path;
use std::time::Instant;

fn main() {
    for rom in std::env::args().skip(1) {
        let path = Path::new(&rom);
        let started = Instant::now();
        let entries = nds_engine::asset_scan::scan(path);
        let tracks = nds_engine::jukebox::music_of(&entries);
        if std::env::var_os("JUKEBOX_DEBUG").is_some() {
            let mut kinds = std::collections::BTreeMap::new();
            for e in &entries {
                kinds.entry(format!("{:?}/{}", e.kind, e.format())).or_insert((0usize, 0usize)).0 += 1;
            }
            for (k, (n, _)) in kinds.iter().filter(|(k, _)| { let k = k.to_lowercase(); k.contains("audio") || k.contains("seq") || k.contains("sound") || k.contains("sdat") || k.contains("strm") || k.contains("adx") || k.contains("sad") || k.contains("mus") || k.contains("bgm") }) {
                println!("   type {k} : {n}");
            }
            let mut sounds: Vec<&nds_engine::asset_scan::Entry> = entries.iter().filter(|e| matches!(e.kind, nds_nitro::Kind::RomSound | nds_nitro::Kind::Audio)).collect();
            sounds.sort_by_key(|e| std::cmp::Reverse(e.size));
            let sizes: Vec<usize> = sounds.iter().map(|e| e.size / 1024).take(40).collect();
            println!("   plus gros sons (Ko) : {sizes:?}");
            for e in entries.iter().filter(|e| matches!(e.kind, nds_nitro::Kind::Sequence | nds_nitro::Kind::Audio)).take(0) {
                println!("   - {:?} {} {} o", e.kind, e.member_name.as_deref().unwrap_or(&e.path), e.size);
            }
        }
        println!("== {rom} : {} morceaux (liste en {:.1} s)", tracks.len(), started.elapsed().as_secs_f32());
        for track in tracks.iter().take(12) {
            println!("   {:<32} {}", track.name, track.id);
        }
        if tracks.len() > 12 {
            println!("   ... et {} autres", tracks.len() - 12);
        }
        // Les premiers morceaux décodés, et le gain que leur donne l'égaliseur de volume (JUKEBOX_DECODE=n, 1 par défaut)
        let decode: usize = std::env::var("JUKEBOX_DECODE").ok().and_then(|n| n.parse().ok()).unwrap_or(1);
        for track in tracks.iter().take(decode) {
            let started = Instant::now();
            match nds_engine::jukebox::decode_track(path, &track.id) {
                Ok(wav) => {
                    let gain = nds_engine::jukebox::loudness_gain(&wav).map_or("-".to_string(), |g| format!("{:+.1} dB", nds_engine::jukebox::gain_db(g)));
                    println!("   {:<32} {} Ko de WAV en {:.1} s, egaliseur {gain}", track.name, wav.len() / 1024, started.elapsed().as_secs_f32());
                }
                Err(e) => println!("   {:<32} erreur {e}", track.name),
            }
        }
    }
}
