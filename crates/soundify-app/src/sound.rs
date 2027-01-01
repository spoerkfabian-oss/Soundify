//! Keeps the sound output running.

use std::sync::Arc;
use std::time::{Duration, Instant};

use soundify_model::{Instrument, ParamAccess, ParamStore, SharedState};
use soundify_services::audio::{AudioError, AudioOutput, OutputWish, Render};

/// Pause between attempts to open the sound output again.
const RETRY_AFTER: Duration = Duration::from_secs(2);

/// What the audio thread plays.
struct Player {
    instrument: Instrument,
    params: Arc<ParamStore>,
}

impl Render for Player {
    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.instrument
            .begin_block(|id| self.params.get(id), None, true);
        self.instrument.process(left, right);
    }
}

/// The sound output, reopened by itself after a failure (say, unplugged headphones).
pub struct Sound {
    params: Arc<ParamStore>,
    shared: Arc<SharedState>,
    output: Result<AudioOutput, AudioError>,
    last_try: Instant,
    wish: OutputWish,
}

impl Sound {
    /// Opens the wanted output.
    pub fn new(params: Arc<ParamStore>, shared: Arc<SharedState>, wish: OutputWish) -> Self {
        Self {
            output: open(&wish, &params, &shared),
            params,
            shared,
            last_try: Instant::now(),
            wish,
        }
    }

    /// Call regularly: tries again after a failure.
    pub fn keep_running(&mut self) {
        let broken = self.output.as_ref().map_or(true, AudioOutput::has_failed);
        if broken && self.last_try.elapsed() >= RETRY_AFTER {
            self.reopen();
        }
    }

    /// Opens the output again. The sound stops for a moment.
    pub fn reopen(&mut self) {
        // Closes the old one first: some devices can be open only once.
        self.output = Err(AudioError::NoDevice);
        self.output = open(&self.wish, &self.params, &self.shared);
        self.last_try = Instant::now();
    }

    /// Opens another output, or the same in another way.
    pub fn set_wish(&mut self, wish: OutputWish) {
        self.wish = wish;
        self.reopen();
    }

    /// False if another output plays than the wanted one.
    pub fn is_wanted_device(&self) -> bool {
        self.output
            .as_ref()
            .map_or(true, AudioOutput::is_wanted_device)
    }

    /// Samples per block, if the system tells.
    pub fn block(&self) -> Option<u32> {
        self.output.as_ref().ok()?.block()
    }

    /// Sample rate, or what is wrong.
    pub fn status(&self) -> Result<u32, String> {
        match &self.output {
            Ok(o) if o.has_failed() => Err("the sound output stopped; trying again".into()),
            Ok(o) => Ok(o.sample_rate()),
            Err(e) => Err(e.to_string()),
        }
    }
}

fn open(
    wish: &OutputWish,
    params: &Arc<ParamStore>,
    shared: &Arc<SharedState>,
) -> Result<AudioOutput, AudioError> {
    soundify_profiling::zone!("Open sound output");
    AudioOutput::open(wish, |sample_rate| Player {
        instrument: Instrument::new(sample_rate, shared.clone()),
        params: params.clone(),
    })
}
