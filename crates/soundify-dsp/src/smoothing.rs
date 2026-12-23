//! Removes the steps from knob movements.

/// Follows a target value with a short lag. Advanced once per control block.
#[derive(Debug, Clone, Copy, Default)]
pub struct Smoother {
    value: f32,
}

/// Time a knob movement takes to get about two thirds of the way.
const LAG_SECONDS: f32 = 0.005;
/// Below this distance the target counts as reached; also keeps denormal numbers away.
const CLOSE_ENOUGH: f32 = 1.0e-6;

/// How far smoothers move in a block of `samples`.
pub fn block_coefficient(samples: usize, sample_rate: f32) -> f32 {
    1.0 - (-(samples as f32) / (LAG_SECONDS * sample_rate)).exp()
}

impl Smoother {
    /// Jumps to `target`.
    pub fn snap(&mut self, target: f32) -> f32 {
        self.value = target;
        target
    }

    /// Jumps if `coefficient` is 1, otherwise moves towards `target`.
    pub fn follow(&mut self, target: f32, coefficient: f32) -> f32 {
        if coefficient >= 1.0 {
            self.snap(target)
        } else {
            self.advance(target, coefficient)
        }
    }

    /// Moves towards `target` and returns the new value.
    pub fn advance(&mut self, target: f32, coefficient: f32) -> f32 {
        self.value += (target - self.value) * coefficient;
        if (target - self.value).abs() < CLOSE_ENOUGH {
            self.value = target;
        }
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jump_of_the_target_is_spread_over_time_and_reached_exactly() {
        let mut s = Smoother::default();
        let c = block_coefficient(32, 48_000.0);
        let first = s.advance(1.0, c);
        assert!(first > 0.0 && first < 0.3, "{first}");
        for _ in 0..200 {
            s.advance(1.0, c);
        }
        assert_eq!(s.advance(1.0, c), 1.0);
    }
}
