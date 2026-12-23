//! Describes a rendered sound in numbers, for those who cannot hear it.

use realfft::RealFftPlanner;
use serde_json::{json, Value};

use crate::render::{Stereo, RATE};

/// Samples per spectrum for the list of partials: 3 Hz apart.
const WINDOW: usize = 16_384;
/// Partials that are listed at most.
const MOST_PARTIALS: usize = 12;
/// Quieter ones than this below the loudest are left out.
const QUIETEST_DB: f32 = -60.0;

/// Level as decibels, never below -120.
pub fn decibels(level: f32) -> f32 {
    20.0 * level.max(1.0e-6).log10()
}

/// Strength of the frequencies in `samples`, from 0 Hz to half the sample rate. A sine of
/// full level gives about 1.
pub fn spectrum(planner: &mut RealFftPlanner<f32>, samples: &[f32], len: usize) -> Vec<f32> {
    let mut input: Vec<f32> = (0..len)
        .map(|i| {
            let hann = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / len as f32).cos();
            samples.get(i).copied().unwrap_or(0.0) * hann
        })
        .collect();
    let transform = planner.plan_fft_forward(len);
    let mut output = transform.make_output_vec();
    // Fails only if the lengths do not fit, and they come from the transform itself.
    let _ = transform.process(&mut input, &mut output);
    output.iter().map(|c| c.norm() * 4.0 / len as f32).collect()
}

/// Loudness, brightness, width and the strongest partials.
pub fn describe(sound: &Stereo) -> Value {
    let samples = || sound.left.iter().zip(&sound.right);
    let peak = samples().fold(0.0_f32, |p, (l, r)| p.max(l.abs()).max(r.abs()));
    if peak < 1.0e-5 {
        return json!({"silent": true});
    }
    let mean = |f: &dyn Fn(f32, f32) -> f32| {
        samples().map(|(l, r)| f(*l, *r)).sum::<f32>() / sound.left.len() as f32
    };
    let rms = mean(&|l, r| (l * l + r * r) / 2.0).sqrt();
    let middle = mean(&|l, r| ((l + r) / 2.0).powi(2)).sqrt();
    let side = mean(&|l, r| ((l - r) / 2.0).powi(2)).sqrt();

    let loudest = loudest_window(sound);
    let mut planner = RealFftPlanner::new();
    // Both sides on their own: added up, wide sounds would cancel out.
    let of = |planner: &mut _, side: &[f32]| spectrum(planner, &side[loudest..], WINDOW);
    let levels: Vec<f32> = of(&mut planner, &sound.left)
        .iter()
        .zip(of(&mut planner, &sound.right))
        .map(|(l, r)| ((l * l + r * r) / 2.0).sqrt())
        .collect();
    let step = RATE as f32 / WINDOW as f32;
    let energy: f32 = levels.iter().map(|l| l * l).sum();
    let centre = levels
        .iter()
        .enumerate()
        .map(|(i, l)| i as f32 * step * l * l);
    json!({
        "peak_db": round(decibels(peak)),
        "rms_db": round(decibels(rms)),
        "clips": peak > 1.0,
        "brightness_hz": (centre.sum::<f32>() / energy.max(1.0e-12)).round(),
        // 0: the same on both sides, 1: both sides have nothing in common.
        "stereo_width": round(side / middle.max(1.0e-6)),
        "strongest_partials": partials(&levels, step),
    })
}

fn round(value: f32) -> f64 {
    (f64::from(value) * 100.0).round() / 100.0
}

/// Where the loudest [`WINDOW`] samples begin.
fn loudest_window(sound: &Stereo) -> usize {
    let energy = |from: usize| -> f32 {
        let part = from..(from + WINDOW).min(sound.left.len());
        let squares = |side: &[f32]| side[part.clone()].iter().map(|s| s * s).sum::<f32>();
        squares(&sound.left) + squares(&sound.right)
    };
    (0..sound.left.len())
        .step_by(WINDOW / 4)
        .max_by(|a, b| energy(*a).total_cmp(&energy(*b)))
        .unwrap_or(0)
}

/// The highest tips of the spectrum as frequency and level, from low to high.
fn partials(levels: &[f32], step: f32) -> Vec<Value> {
    let mut tips: Vec<(usize, f32)> = (2..levels.len().saturating_sub(2))
        .filter(|&i| levels[i - 2..=i + 2].iter().all(|l| *l <= levels[i]))
        .map(|i| (i, levels[i]))
        .collect();
    tips.sort_by(|a, b| b.1.total_cmp(&a.1));
    let loudest = tips.first().map_or(0.0, |t| t.1);
    tips.truncate(MOST_PARTIALS);
    tips.retain(|t| decibels(t.1 / loudest.max(1.0e-9)) > QUIETEST_DB);
    tips.sort_by_key(|t| t.0);
    tips.iter()
        .map(|(i, level)| {
            // The true tip lies between the measured points, on a parabola through three.
            let [a, b, c] = [levels[i - 1], *level, levels[i + 1]].map(decibels);
            let shift = 0.5 * (a - c) / (a - 2.0 * b + c).min(-1.0e-6);
            let frequency = (*i as f32 + shift.clamp(-0.5, 0.5)) * step;
            json!({"hz": round(frequency), "db": round(decibels(level / loudest))})
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(frequency: f32, level: f32) -> impl Fn(usize) -> f32 {
        move |i| level * (std::f32::consts::TAU * frequency * i as f32 / RATE as f32).sin()
    }

    #[test]
    fn partials_are_found_where_they_are() {
        let (low, high) = (sine(440.0, 0.5), sine(1_000.0, 0.05));
        let left: Vec<f32> = (0..40_000).map(|i| low(i) + high(i)).collect();
        let result = describe(&Stereo {
            right: left.clone(),
            left,
        });
        let list = result["strongest_partials"].as_array().unwrap();
        let near = |v: &Value, wanted: f64| (v.as_f64().unwrap() - wanted).abs() < 0.5;
        assert_eq!(list.len(), 2, "{list:?}");
        assert!(
            near(&list[0]["hz"], 440.0) && near(&list[1]["hz"], 1_000.0),
            "{list:?}"
        );
        assert!(near(&list[1]["db"], -20.0), "{list:?}");
        assert_eq!(result["stereo_width"], 0.0);
    }

    #[test]
    fn nothing_and_very_little_are_no_problem() {
        for len in [0, 1, 100] {
            let silent = Stereo {
                left: vec![0.0; len],
                right: vec![0.0; len],
            };
            assert_eq!(describe(&silent)["silent"], true);
        }
        describe(&Stereo {
            left: vec![1.0],
            right: vec![-1.0],
        });
    }
}
