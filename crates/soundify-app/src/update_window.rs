//! Looks for new builds and installs them.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use eframe::egui;
use soundify_services::update::{self, Progress, Release, UpdateError, RELEASES_PAGE};

/// Number of this build; none if it was not built by the release workflow.
pub const BUILD: Option<&str> = option_env!("SOUNDIFY_BUILD");

/// This build's number.
fn current_build() -> Option<u64> {
    BUILD?.parse().ok()
}

/// Name of this build for people.
pub fn build_name() -> String {
    match current_build() {
        Some(n) => format!("Build {n}"),
        None => "Own build".into(),
    }
}

/// Result of work on another thread.
type Pending<T> = Receiver<Result<T, UpdateError>>;

/// One step after the other; at most one is active.
#[derive(Default)]
enum State {
    #[default]
    Idle,
    /// `asked` by the user, who then also wants to hear "nothing new".
    Checking {
        answer: Pending<Release>,
        asked: bool,
    },
    Offer(Release),
    Downloading {
        file: Pending<PathBuf>,
        progress: Arc<Progress>,
    },
    Ready(PathBuf),
    /// Soundify closes when this succeeds.
    Installing(Pending<()>),
    Message(String),
}

/// The updater with its window.
#[derive(Default)]
pub struct Updater {
    state: State,
}

/// What the updater does in the background. Timesaver shows it.
#[derive(Clone, Copy)]
enum Step {
    Look,
    Download,
    Install,
}

/// Runs `work` on its own thread and wakes the window when it is done.
fn in_background<T: Send + 'static>(
    ctx: &egui::Context,
    step: Step,
    work: impl FnOnce() -> Result<T, UpdateError> + Send + 'static,
) -> Pending<T> {
    let (sender, receiver) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        soundify_profiling::register_thread("Update");
        let result = match step {
            Step::Look => {
                soundify_profiling::zone!("Look for updates");
                work()
            }
            Step::Download => {
                soundify_profiling::zone!("Download update");
                work()
            }
            Step::Install => {
                soundify_profiling::zone!("Install update");
                work()
            }
        };
        // Fails only when the app has closed meanwhile; then nobody needs the result.
        let _ = sender.send(result);
        ctx.request_repaint();
    });
    receiver
}

/// What to tell about the newest build. `None`: nothing to say.
fn judge(
    newest: Result<Release, UpdateError>,
    current: Option<u64>,
    asked: bool,
) -> Option<Result<Release, String>> {
    match newest {
        Ok(r) if current.is_none_or(|c| r.build > c) => Some(Ok(r)),
        Ok(_) => asked.then(|| Err("Soundify is up to date.".into())),
        Err(e) => asked.then(|| Err(format!("Could not look for updates: {e}."))),
    }
}

impl Updater {
    /// Looks for a newer build at the start of the app. Own builds do not ask by themselves.
    pub fn check_at_start(&mut self, ctx: &egui::Context) {
        if current_build().is_some() {
            self.check(ctx, false);
        }
    }

    /// Looks for a newer build because the user wants to know.
    pub fn check_now(&mut self, ctx: &egui::Context) {
        if !matches!(self.state, State::Downloading { .. } | State::Installing(_)) {
            self.check(ctx, true);
        }
    }

    fn check(&mut self, ctx: &egui::Context, asked: bool) {
        self.state = State::Checking {
            answer: in_background(ctx, Step::Look, update::newest),
            asked,
        };
    }

    /// Moves on when a background step has finished.
    fn poll(&mut self, ctx: &egui::Context) {
        let next = match &self.state {
            State::Checking { answer, asked } => {
                answer
                    .try_recv()
                    .ok()
                    .map(|newest| match judge(newest, current_build(), *asked) {
                        Some(Ok(release)) => State::Offer(release),
                        Some(Err(message)) => State::Message(message),
                        None => State::Idle,
                    })
            }
            State::Downloading { file, .. } => file.try_recv().ok().map(|result| match result {
                Ok(file) => State::Ready(file),
                Err(UpdateError::Cancelled) => State::Idle,
                Err(e) => State::Message(format!("The update did not work: {e}.")),
            }),
            State::Installing(result) => result.try_recv().ok().map(|result| match result {
                Ok(()) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    State::Idle
                }
                Err(UpdateError::NotRestarted) => State::Message(
                    "The update is installed. Please close Soundify and start it again.".into(),
                ),
                Err(e) => State::Message(format!("The update did not work: {e}.")),
            }),
            _ => None,
        };
        if let Some(next) = next {
            self.state = next;
        }
    }

    /// Draws the window for the current step, if there is something to show.
    pub fn show(&mut self, ctx: &egui::Context) {
        self.poll(ctx);
        let mut next = None;
        let window = |title: &str, content: &mut dyn FnMut(&mut egui::Ui)| {
            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, content);
        };
        match &self.state {
            State::Idle | State::Checking { asked: false, .. } => {}
            State::Checking { asked: true, .. } => window("Updates", &mut |ui| {
                ui.label("Looking for updates…");
                if ui.button("Cancel").clicked() {
                    next = Some(State::Idle);
                }
            }),
            State::Offer(release) => window("Update available", &mut |ui| {
                ui.label(format!(
                    "Build {} is out. You have: {}.",
                    release.build,
                    build_name()
                ));
                ui.weak(&release.notes);
                ui.horizontal(|ui| {
                    if can_install() {
                        if ui.button("Download").clicked() {
                            next = Some(start_download(ctx, release.clone()));
                        }
                    } else if ui.button("Open download page").clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(RELEASES_PAGE));
                        next = Some(State::Idle);
                    }
                    if ui.button("Later").clicked() {
                        next = Some(State::Idle);
                    }
                });
            }),
            State::Downloading { progress, .. } => window("Downloading update", &mut |ui| {
                let (done, total) = progress.bytes();
                let share = done as f32 / total.max(1) as f32;
                let text = format!("{:.1} MB", done as f32 / 1.0e6);
                ui.add(
                    egui::ProgressBar::new(share)
                        .text(text)
                        .desired_width(280.0),
                );
                if ui.button("Cancel").clicked() {
                    progress.cancel();
                    // The thread ends by itself at its next read; nobody waits for it.
                    next = Some(State::Idle);
                }
                ctx.request_repaint();
            }),
            State::Ready(setup) => window("Update ready", &mut |ui| {
                ui.label("Soundify closes, updates itself and starts again.");
                if cfg!(target_os = "linux") {
                    ui.label("Your system will ask for your password.");
                }
                ui.label("Please close your DAW first if it uses the Soundify plugin.");
                ui.horizontal(|ui| {
                    if ui.button("Install now").clicked() {
                        let setup = setup.clone();
                        next = Some(State::Installing(in_background(
                            ctx,
                            Step::Install,
                            move || update::install(&setup),
                        )));
                    }
                    if ui.button("Later").clicked() {
                        next = Some(State::Idle);
                    }
                });
            }),
            State::Installing(_) => window("Updates", &mut |ui| {
                ui.label("Installing the update…");
            }),
            State::Message(text) => window("Updates", &mut |ui| {
                ui.label(text);
                if ui.button("OK").clicked() {
                    next = Some(State::Idle);
                }
            }),
        }
        if let Some(next) = next {
            self.state = next;
        }
    }
}

fn can_install() -> bool {
    std::env::current_exe().is_ok_and(|exe| update::can_install(&exe))
}

fn start_download(ctx: &egui::Context, release: Release) -> State {
    let progress = Arc::new(Progress::default());
    let shared = progress.clone();
    State::Downloading {
        file: in_background(ctx, Step::Download, move || {
            update::download(&release, &shared)
        }),
        progress,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure() -> Result<Release, UpdateError> {
        Err(UpdateError::NothingPublished)
    }

    #[test]
    fn failures_are_reported_only_when_the_user_asked() {
        assert!(judge(failure(), Some(1), false).is_none());
        assert!(matches!(judge(failure(), Some(1), true), Some(Err(_))));
    }
}
