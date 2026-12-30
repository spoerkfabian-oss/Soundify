//! A preset file of the first version must load for ever. Never renew the file; add another
//! one when the format changes.

use std::collections::BTreeMap;

use soundify_dsp::ModSource;
use soundify_model::{ParamAccess, ParamId, ParamStore, Preset, SharedState};

#[test]
fn the_first_format_still_loads() {
    let preset = Preset::from_text(include_str!("golden/preset_1.soundify")).unwrap();
    assert_eq!(preset.name(), "Old Sound");
    let (params, shared) = (ParamStore::default(), SharedState::default());
    assert!(preset.apply(&params, &shared).is_empty());
    let keys: BTreeMap<_, _> = ParamId::all()
        .map(|id| (id.spec().key.clone(), id))
        .collect();
    for (key, position) in &preset.positions {
        assert_eq!(params.get(keys[key]), *position, "{key}");
    }
    assert_eq!(params.get(ParamId::MASTER), 0.5);
    let assigned = shared.matrix().assignments();
    assert_eq!(assigned.len(), 1);
    assert_eq!(assigned[0].source, ModSource::Lfo(1));
    assert_eq!(assigned[0].target, ParamId::FILTER_CUTOFF);
    assert!(shared.clips().has_notes(1));
    assert_eq!(
        shared.own_tables().save(0),
        preset.fields.get("osc_a_own_table_data").cloned()
    );
    assert_eq!(shared.instruments().choice(2).unwrap().name, "Xylophone");
}
