//! Downloads instruments of the list as the app does, and plays a note on each:
//! `fetch [id]...`, or all without one.

use std::sync::Arc;
use std::time::Duration;

use soundify_dsp::{factory_library, Engine, Multisample, OwnSounds};
use soundify_files::{load_instrument, Download, Downloads, CATALOG};
use soundify_model::{patch, InstrumentSource, ParamId};
use soundify_services::library::InstrumentDownloads;

/// Loudest moment of the lowest, the middle and the highest key, in decibels.
fn levels(playable: &Arc<Multisample>) -> Option<[f32; 3]> {
    let mut sound = patch(|id: ParamId| id.spec().default);
    sound.oscillators[0].kind = 4;
    sound.oscillators[0].unison = 1;
    let (low, high) = playable.keys()?.into_inner();
    Some([low, low + (high - low) / 2, high].map(|key| {
        let mut engine = Engine::new(factory_library(), 48_000.0, sound);
        engine.set_own_sounds(OwnSounds {
            instruments: Some(&[Some(playable.clone()), None, None]),
            ..OwnSounds::default()
        });
        engine.note_on(key, 0.8);
        let (mut left, mut right) = (vec![0.0; 48_000], vec![0.0; 48_000]);
        engine.process(&mut left, &mut right);
        let peak = left
            .iter()
            .chain(&right)
            .fold(1.0e-9_f32, |p, x| p.max(x.abs()));
        (20.0 * peak.log10()).round()
    }))
}

fn main() -> anyhow::Result<()> {
    let wanted: Vec<String> = std::env::args().skip(1).collect();
    let downloads = InstrumentDownloads::default();
    let chosen = |id: &str| wanted.is_empty() || wanted.iter().any(|w| w == id);
    for entry in CATALOG.iter().filter(|e| chosen(e.id)) {
        if !entry.is_here() {
            downloads.start(entry);
        }
        let mut bytes = 0;
        while let Some(state) = downloads.state(entry) {
            match state {
                Download::Running(done) => bytes = bytes.max(done),
                Download::Failed(problem) => anyhow::bail!("{}: {problem}", entry.name),
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let loaded = load_instrument(&InstrumentSource::Catalog(entry.id.into()));
        let loaded = loaded.map_err(anyhow::Error::msg)?;
        println!(
            "{}: {} MB (list: {}), {} zones, keys {:?}, {} missing, {} MB in memory, peaks {:?} dB",
            entry.name,
            bytes / 1_000_000,
            entry.megabytes,
            loaded.playable.zone_count(),
            loaded.playable.keys(),
            loaded.missing,
            loaded.playable.size() / 1_000_000,
            levels(&loaded.playable),
        );
    }
    Ok(())
}
