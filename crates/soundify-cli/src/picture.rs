//! Draws a sound: the waveform above, below it the frequencies over time.

use anyhow::Result;
use realfft::RealFftPlanner;

use crate::analysis::{decibels, spectrum};
use crate::render::{Stereo, RATE};

const WIDTH: usize = 900;
const WAVE_HEIGHT: usize = 140;
const HEIGHT: usize = 500;
/// Lowest and highest frequency shown; in between every octave has the same height.
const LOWEST: f32 = 30.0;
const HIGHEST: f32 = 20_000.0;
/// Samples per column of the lower part.
const WINDOW: usize = 4096;
/// This far below full level is black.
const DARKEST_DB: f32 = -90.0;

/// What the picture shows, for the one who gets it.
pub const LEGEND: &str = "Picture: waveform above; below it frequencies over time, \
    from 30 Hz at the bottom to 20 kHz at the top (every octave the same height, grey lines \
    at 100 Hz, 1 kHz and 10 kHz), brighter is louder.";

/// The picture as a PNG file.
pub fn draw(sound: &Stereo) -> Result<Vec<u8>> {
    let mono: Vec<f32> = sound
        .left
        .iter()
        .zip(&sound.right)
        .map(|(l, r)| (l + r) / 2.0)
        .collect();
    let mut pixels = vec![[12_u8, 14, 20]; WIDTH * HEIGHT];
    draw_wave(&mut pixels, &mono);
    draw_frequencies(&mut pixels, &mono);
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, WIDTH as u32, HEIGHT as u32);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(pixels.as_flattened())?;
    writer.finish()?;
    Ok(file)
}

fn draw_wave(pixels: &mut [[u8; 3]], mono: &[f32]) {
    let row = |value: f32| {
        let half = (WAVE_HEIGHT - 1) as f32 / 2.0;
        (half - value.clamp(-1.0, 1.0) * half) as usize
    };
    for x in 0..WIDTH {
        let part = &mono[x * mono.len() / WIDTH..(x + 1) * mono.len() / WIDTH];
        let low = part.iter().copied().fold(0.0, f32::min);
        let high = part.iter().copied().fold(0.0, f32::max);
        for y in row(high)..=row(low) {
            pixels[y * WIDTH + x] = [90, 200, 250];
        }
    }
}

fn draw_frequencies(pixels: &mut [[u8; 3]], mono: &[f32]) {
    let rows = HEIGHT - WAVE_HEIGHT;
    let frequency = |row: usize| {
        let place = 1.0 - row as f32 / rows as f32;
        LOWEST * (HIGHEST / LOWEST).powf(place)
    };
    let step = RATE as f32 / WINDOW as f32;
    let mut planner = RealFftPlanner::new();
    for x in 0..WIDTH {
        let centre = x * mono.len() / WIDTH;
        let part = &mono[centre.saturating_sub(WINDOW / 2)..];
        let levels = spectrum(&mut planner, part, WINDOW);
        for row in 0..rows {
            // All measured points that fall into this row; at the bottom several rows share one.
            let from = (frequency(row + 1) / step) as usize;
            let to = ((frequency(row) / step) as usize).max(from);
            let level = levels[from..=to.min(levels.len() - 1)]
                .iter()
                .copied()
                .fold(0.0, f32::max);
            let light = (1.0 - decibels(level) / DARKEST_DB).clamp(0.0, 1.0);
            let line = [100.0, 1_000.0, 10_000.0]
                .iter()
                .any(|f| frequency(row + 1) < *f && *f <= frequency(row));
            pixels[(WAVE_HEIGHT + row) * WIDTH + x] = if line && light < 0.3 {
                [70, 74, 84]
            } else {
                // Black, violet, orange, white.
                [
                    light * 1.6,
                    light * light * 1.2,
                    0.08 + light * (1.0 - light) * 1.6 + light.powi(6),
                ]
                .map(|c| (c.min(1.0) * 255.0) as u8)
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_length_can_be_drawn() {
        for len in [0, 1, 500, 100_000] {
            let sound = Stereo {
                left: vec![2.0; len],
                right: vec![2.0; len],
            };
            assert!(draw(&sound).unwrap().starts_with(b"\x89PNG"));
        }
    }
}
