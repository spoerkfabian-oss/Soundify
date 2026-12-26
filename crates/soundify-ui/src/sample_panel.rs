//! The recording of one oscillator: choosing it, and a picture of it with places to drag.

use std::sync::Arc;

use egui::{pos2, vec2, Align2, Color32, CursorIcon, Pos2, Rect, Response, Sense, Stroke, Ui};
use egui::{RichText, Vec2};
use soundify_dsp::MAX_SAMPLE_SECONDS;
use soundify_files::{choose_recording, Pending, WavError};
use soundify_model::{OscParam, Oscillator, OwnSample, ParamAccess, ParamId, Ready, SharedState};

use crate::theme;

/// How far from a line the mouse may be to take it.
const REACH: f32 = 10.0;

/// A recording ready to play, and the key it was made at.
type Chosen = (Ready<OwnSample>, Option<u8>);

/// Menu and picture of the recording of one oscillator.
#[derive(Debug)]
pub struct SamplePanel {
    oscillator: Oscillator,
    reading: Option<Pending<Result<Chosen, WavError>>>,
    problem: Option<String>,
    /// The recording that was drawn last, and its outline.
    drawn: Option<(Arc<OwnSample>, Vec<f32>)>,
    /// The place that is being dragged.
    dragged: Option<ParamId>,
}

impl SamplePanel {
    /// Without a recording yet.
    pub fn new(oscillator: Oscillator) -> Self {
        Self {
            oscillator,
            reading: None,
            problem: None,
            drawn: None,
            dragged: None,
        }
    }

    fn id(&self, param: OscParam) -> ParamId {
        ParamId::osc(self.oscillator, param)
    }

    fn import(&mut self) {
        if self.reading.is_none() {
            self.problem = None;
            self.reading = Some(choose_recording(MAX_SAMPLE_SECONDS, |r| {
                let sample = OwnSample::new(&r.name, r.rate, r.frames);
                (Ready::new(Arc::new(sample)), r.root)
            }));
        }
    }

    /// Takes over a file that has been read. Call in every picture.
    pub fn take_file(&mut self, ui: &Ui, params: &dyn ParamAccess, shared: &SharedState) {
        if let Some(reading) = self.reading.take_if(|r| r.is_done()) {
            match reading.finish() {
                Some(Ok((ready, root))) => {
                    let samples = shared.own_samples();
                    samples.set_ready(self.oscillator as usize, Some(ready));
                    // Places in another recording mean nothing.
                    for param in [
                        OscParam::Start,
                        OscParam::End,
                        OscParam::LoopStart,
                        OscParam::Root,
                    ] {
                        let id = self.id(param);
                        params.change(id, id.spec().default);
                    }
                    if let Some(root) = root {
                        let id = self.id(OscParam::Root);
                        params.change(id, id.spec().curve.position(f32::from(root)));
                    }
                }
                Some(Err(e)) => self.problem = Some(e.to_string()),
                None => {}
            }
        }
        if self.reading.is_some() {
            ui.ctx().request_repaint();
        }
        // Also if the picture went away under the mouse: the DAW waits for the end.
        if !ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
            if let Some(id) = self.dragged.take() {
                params.end(id);
            }
        }
    }

    /// Menu with the name of the recording.
    pub fn choose(&mut self, ui: &mut Ui, shared: &SharedState) {
        let samples = shared.own_samples();
        let which = self.oscillator as usize;
        let sample = samples.get(which);
        let name = sample.as_ref().map_or("No recording", |s| s.name());
        egui::ComboBox::from_id_salt(self.id(OscParam::Kind))
            .width(150.0)
            .truncate()
            .selected_text(name)
            .show_ui(ui, |ui| {
                if ui.selectable_label(false, "Import sound…").clicked() {
                    self.import();
                }
                if sample.is_some() && ui.selectable_label(false, "Remove").clicked() {
                    samples.set(which, None);
                }
            })
            .response
            .on_hover_text("The recording this oscillator plays, up to 30 seconds");
    }

    /// The recording with the places in use. `grains`: whether it is cut into grains.
    pub fn picture(
        &mut self,
        ui: &mut Ui,
        size: Vec2,
        params: &dyn ParamAccess,
        shared: &SharedState,
        grains: bool,
        accent: Color32,
    ) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 4.0, theme::WELL);
        let which = self.oscillator as usize;
        let Some(sample) = shared.own_samples().get(which) else {
            let unreadable = shared.own_samples().problem(which).map(|p| p.to_string());
            let (text, color) = match self.problem.clone().or(unreadable) {
                Some(problem) => (problem, theme::WARNING),
                None if self.reading.is_some() => ("Waiting for a file".into(), theme::TEXT_DIM),
                None => (
                    "Click to import WAV, MP3, FLAC, OGG or AIFF".into(),
                    theme::TEXT_DIM,
                ),
            };
            let galley = painter.layout(text, theme::small_font(), color, rect.width() - 16.0);
            painter.galley(rect.center() - 0.5 * galley.size(), galley, color);
            if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.import();
            }
            return;
        };
        let area = rect.shrink2(vec2(6.0, 4.0));
        let x = |part: f32| area.left() + part * area.width();
        let oscillator = self.oscillator;
        let value = |param| params.get(ParamId::osc(oscillator, param));
        let looped = ParamId::osc(self.oscillator, OscParam::LoopMode);
        let looped = matches!(looped.spec().curve.value(params.get(looped)) as i32, 1 | 2);
        let (used, lines) = if grains {
            let spray = self.id(OscParam::Spray);
            let around = spray.spec().curve.value(params.get(spray));
            let start = value(OscParam::Start);
            let used = (start - around).max(0.0)..=(start + around).min(1.0);
            (used, vec![(OscParam::Start, "GRAINS")])
        } else {
            let mut lines = vec![(OscParam::Start, "START"), (OscParam::End, "END")];
            if looped {
                lines.push((OscParam::LoopStart, "LOOP"));
            }
            (value(OscParam::Start)..=value(OscParam::End), lines)
        };
        self.outline(&sample, area.width() as usize, |i, count, height| {
            let part = i as f32 / count as f32;
            let color = if used.contains(&part) {
                accent
            } else {
                theme::faded(accent, 0.3)
            };
            let half = (0.5 * height * area.height()).max(0.5);
            let center = area.center().y;
            let line = Stroke::new(1.0_f32, color);
            painter.vline(x(part), center - half..=center + half, line);
        });
        let places: Vec<(ParamId, f32)> = lines
            .iter()
            .map(|(param, _)| (self.id(*param), x(value(*param))))
            .collect();
        for ((_, name), (id, x)) in lines.iter().zip(&places) {
            let active = self.dragged == Some(*id);
            let color = if active { accent } else { theme::TEXT };
            painter.vline(*x, rect.y_range(), Stroke::new(1.5_f32, color));
            let (align, side) = if *x > rect.center().x {
                (Align2::RIGHT_TOP, -3.0)
            } else {
                (Align2::LEFT_TOP, 3.0)
            };
            let row = if *name == "LOOP" { 12.0 } else { 1.0 };
            let place = pos2(x + side, rect.top() + row);
            painter.text(place, align, *name, theme::small_font(), color);
        }
        if let Some(problem) = &self.problem {
            let font = theme::small_font();
            let width = area.width();
            let galley = painter.layout(problem.clone(), font, theme::WARNING, width);
            let place = area.left_bottom() - vec2(0.0, galley.size().y);
            let behind = Rect::from_min_size(place, galley.size());
            painter.rect_filled(behind, 2.0, theme::WELL);
            painter.galley(place, galley, theme::WARNING);
        }
        self.drag(&response, params, &places, area);
        response.on_hover_ui(|ui| {
            ui.label(RichText::new(sample.name()).strong());
            ui.label(format!("{:.2} s. Drag the lines.", sample.seconds()));
        });
    }

    /// Calls `draw` with the place, the number of places and the loudness.
    fn outline(&mut self, sample: &Arc<OwnSample>, count: usize, draw: impl Fn(usize, usize, f32)) {
        let known =
            |(s, o): &(Arc<OwnSample>, Vec<f32>)| Arc::ptr_eq(s, sample) && o.len() == count;
        if !self.drawn.as_ref().is_some_and(known) {
            self.drawn = Some((sample.clone(), sample.outline(count)));
        }
        if let Some((_, outline)) = &self.drawn {
            for (i, height) in outline.iter().enumerate() {
                draw(i, count, *height);
            }
        }
    }

    fn drag(
        &mut self,
        response: &Response,
        params: &dyn ParamAccess,
        places: &[(ParamId, f32)],
        area: Rect,
    ) {
        let nearest = |mouse: Pos2| {
            let distance = |x: f32| (x - mouse.x).abs();
            places
                .iter()
                .filter(|(_, x)| distance(*x) < REACH)
                .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))
        };
        if response.drag_started() {
            // Where the button went down, not where the mouse is by now.
            let origin = response.ctx.input(|i| i.pointer.press_origin());
            self.dragged = origin.and_then(nearest).map(|(id, _)| *id);
            if let Some(id) = self.dragged {
                params.begin(id);
            }
        }
        let mouse = response.interact_pointer_pos();
        if let (Some(id), Some(mouse), true) = (self.dragged, mouse, response.dragged()) {
            let part = (mouse.x - area.left()) / area.width().max(1.0);
            params.set(id, part.clamp(0.0, 1.0));
        }
        if response.drag_stopped() {
            if let Some(id) = self.dragged.take() {
                params.end(id);
            }
        }
        if self.dragged.is_some() || response.hover_pos().and_then(nearest).is_some() {
            response.ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
    }
}
