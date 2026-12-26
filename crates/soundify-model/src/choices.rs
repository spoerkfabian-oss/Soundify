//! Lists that grew after a release. The range of a released parameter never changes, so names
//! that came later belong to a second parameter; its first place means "as the first one".

use soundify_dsp::{WarpMode, FACTORY_NAMES, FILTER_TYPES, WARP_MODES};

use crate::params::{value_of, OscParam, Oscillator, ParamId};
use crate::store::ParamAccess;

/// Names that the released parameters have.
pub(crate) const FIRST_TABLES: usize = 4;
pub(crate) const FIRST_WARPS: usize = 8;
pub(crate) const FIRST_FILTERS: usize = 8;

/// The later names behind `first`.
const fn later<const N: usize>(
    first: &'static str,
    names: &[&'static str],
    skip: usize,
) -> [&'static str; N] {
    let mut out = [first; N];
    let mut i = 1;
    while i < N {
        out[i] = names[skip + i - 1];
        i += 1;
    }
    out
}

pub(crate) const MORE_TABLES: [&str; FACTORY_NAMES.len() - FIRST_TABLES + 1] =
    later("See Wavetable", &FACTORY_NAMES, FIRST_TABLES);
pub(crate) const MORE_WARPS: [&str; WARP_MODES.len() - FIRST_WARPS + 1] =
    later("See Warp Mode", &WARP_MODES, FIRST_WARPS);
pub(crate) const MORE_FILTERS: [&str; FILTER_TYPES.len() - FIRST_FILTERS + 1] =
    later("See Type", &FILTER_TYPES, FIRST_FILTERS);

/// A choice from a list that one or two parameters hold.
#[derive(Debug, Clone, Copy)]
pub struct Choice {
    /// Holds the first `count` places.
    first: ParamId,
    count: usize,
    /// Holds all others.
    more: Option<ParamId>,
    names: &'static [&'static str],
}

impl Choice {
    /// The wavetable of an oscillator.
    pub fn table(oscillator: Oscillator) -> Self {
        Self {
            first: ParamId::osc(oscillator, OscParam::Table),
            count: FIRST_TABLES,
            more: Some(ParamId::osc(oscillator, OscParam::MoreTables)),
            names: &FACTORY_NAMES,
        }
    }

    /// The first (0) or second warp of an oscillator.
    pub fn warp(oscillator: Oscillator, which: usize) -> Self {
        let (first, count, more) = if which == 0 {
            let more = ParamId::osc(oscillator, OscParam::MoreWarps);
            (OscParam::Warp, FIRST_WARPS, Some(more))
        } else {
            (OscParam::Warp2, WARP_MODES.len(), None)
        };
        Self {
            first: ParamId::osc(oscillator, first),
            count,
            more,
            names: &WARP_MODES,
        }
    }

    /// The type of a filter.
    pub fn filter(which: usize) -> Self {
        let p = ParamId::filter(which);
        Self {
            first: p.kind,
            count: FIRST_FILTERS,
            more: Some(p.more_types),
            names: &FILTER_TYPES,
        }
    }

    /// The older of its parameters, to tell choices apart.
    pub fn id(&self) -> ParamId {
        self.first
    }

    /// All names.
    pub fn names(&self) -> &'static [&'static str] {
        self.names
    }

    /// The chosen place; `position` returns knob positions. Real-time safe.
    pub fn get(&self, position: impl Fn(ParamId) -> f32) -> usize {
        let place = |id: ParamId| value_of(id, position(id)).max(0.0) as usize;
        let chosen = match self.more.map(place) {
            None | Some(0) => place(self.first),
            Some(later) => self.count + later - 1,
        };
        // Places kept for later names do the same as the last one.
        chosen.min(self.names.len().saturating_sub(1))
    }

    /// Chooses a place.
    pub fn set(&self, params: &dyn ParamAccess, place: usize) {
        let change = |id: ParamId, place: usize| {
            let position = id.spec().curve.position(place as f32);
            if params.get(id) != position {
                params.change(id, position);
            }
        };
        if place < self.count {
            change(self.first, place);
        }
        if let Some(more) = self.more {
            change(more, (place + 1).saturating_sub(self.count));
        }
    }
}

/// The warps of an oscillator that make one wave for all notes, by their place.
pub fn shared_warps(oscillator: Oscillator, params: &dyn ParamAccess) -> bool {
    [0, 1].into_iter().any(|which| {
        let mode = Choice::warp(oscillator, which).get(|id| params.get(id));
        !matches!(
            WarpMode::from_index(mode),
            WarpMode::Off | WarpMode::Fm | WarpMode::Ring
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ParamStore;

    #[test]
    fn every_place_can_be_chosen_and_found() {
        let params = ParamStore::default();
        let mut choices = vec![Choice::filter(0), Choice::filter(1)];
        for oscillator in Oscillator::ALL {
            choices.push(Choice::table(oscillator));
            choices.extend([0, 1].map(|which| Choice::warp(oscillator, which)));
        }
        for choice in choices {
            for i in (0..choice.names().len()).chain([0]) {
                choice.set(&params, i);
                assert_eq!(choice.get(|id| params.get(id)), i);
                let shown = [Some(choice.first), choice.more]
                    .map(|id| id.map(|id| id.spec().text(params.get(id))));
                let shown_by = usize::from(i >= choice.count);
                assert_eq!(shown[shown_by].as_deref(), Some(choice.names()[i]));
            }
        }
    }

    #[test]
    fn released_parameters_keep_their_names() {
        assert_eq!(FACTORY_NAMES[FIRST_TABLES - 1], "Digital FM");
        assert_eq!(WARP_MODES[FIRST_WARPS - 1], "FM");
        assert_eq!(FILTER_TYPES[FIRST_FILTERS - 1], "Notch 24");
    }
}
