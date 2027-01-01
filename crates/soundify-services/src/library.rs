//! Downloads instruments of the list, so that app and plugin can play them.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use soundify_files::{instruments_folder, CatalogEntry, Download, Downloads, SFZ_NAME};

use crate::update::agent;

/// Files fetched at the same time.
const THREADS: usize = 4;
/// Tries for every file.
const TRIES: usize = 3;
const MAX_FILE: u64 = 400_000_000;
/// Beginning of the names of folders that are not complete.
const UNFINISHED: &str = ".download-";
/// Unfinished folders that were not touched for this long belong to no program any more.
const ABANDONED: Duration = Duration::from_secs(24 * 3600);

#[derive(Debug, thiserror::Error)]
enum LibraryError {
    #[error("no connection ({0}); check the internet connection")]
    Network(#[from] ureq::Error),
    #[error("the server answered with error {0}; please try again later")]
    Status(u16),
    #[error("the files could not be saved: {0}")]
    File(#[from] std::io::Error),
    #[error("there is no folder for instruments on this computer")]
    NoFolder,
    #[error("the list of recordings is damaged")]
    Damaged,
    #[error("cancelled")]
    Cancelled,
}

#[derive(Debug, Default)]
struct Job {
    done: AtomicU64,
    cancelled: AtomicBool,
    problem: Mutex<Option<String>>,
}

type Jobs = HashMap<&'static str, Arc<Job>>;

/// All downloads that run or failed.
#[derive(Debug, Default)]
pub struct InstrumentDownloads(Arc<Mutex<Jobs>>);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Downloads for InstrumentDownloads {
    fn start(&self, entry: &'static CatalogEntry) {
        let job = Arc::new(Job::default());
        {
            let mut jobs = lock(&self.0);
            let running = jobs.get(entry.id);
            if running.is_some_and(|job| lock(&job.problem).is_none()) {
                return;
            }
            jobs.insert(entry.id, job.clone());
        }
        let jobs = self.0.clone();
        std::thread::spawn(move || {
            soundify_profiling::register_thread("Instrument download");
            soundify_profiling::zone!("Download instrument");
            match fetch(entry, &job) {
                Ok(()) | Err(LibraryError::Cancelled) => {
                    let mut jobs = lock(&jobs);
                    if jobs.get(entry.id).is_some_and(|j| Arc::ptr_eq(j, &job)) {
                        jobs.remove(entry.id);
                    }
                }
                Err(e) => *lock(&job.problem) = Some(e.to_string()),
            }
        });
    }

    fn stop(&self, entry: &CatalogEntry) {
        if let Some(job) = lock(&self.0).remove(entry.id) {
            job.cancelled.store(true, Ordering::Relaxed);
        }
    }

    fn state(&self, entry: &CatalogEntry) -> Option<Download> {
        let job = lock(&self.0).get(entry.id)?.clone();
        let problem = lock(&job.problem).clone();
        Some(match problem {
            Some(problem) => Download::Failed(problem),
            None => Download::Running(job.done.load(Ordering::Relaxed)),
        })
    }
}

/// Fetches everything into a folder of its own, which gets its final name when it is complete.
fn fetch(entry: &CatalogEntry, job: &Job) -> Result<(), LibraryError> {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let all = instruments_folder().ok_or(LibraryError::NoFolder)?;
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    remove_old(&all);
    let folder = all.join(format!(
        "{UNFINISHED}{}-{}-{n}",
        entry.id,
        std::process::id()
    ));
    std::fs::create_dir_all(&folder)?;
    let result = fetch_into(entry, job, &folder).and_then(|()| {
        let target = all.join(entry.id);
        if entry.is_here() {
            return Ok(());
        }
        Ok(std::fs::rename(&folder, target)?)
    });
    if folder.exists() {
        // Best effort: it is only in the way.
        let _ = std::fs::remove_dir_all(&folder);
    }
    result
}

/// Removes what is left of downloads during which Soundify was closed. Best effort.
fn remove_old(all: &Path) {
    for entry in std::fs::read_dir(all).into_iter().flatten().flatten() {
        let ours = entry.file_name().to_string_lossy().starts_with(UNFINISHED);
        let changed = entry.metadata().and_then(|m| m.modified()).ok();
        let age = changed.and_then(|c| c.elapsed().ok());
        if ours && age.is_some_and(|a| a > ABANDONED) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

fn fetch_into(entry: &CatalogEntry, job: &Job, folder: &Path) -> Result<(), LibraryError> {
    let sfz = folder.join(SFZ_NAME);
    file(&entry.sfz_url(), &sfz, job)?;
    let text = String::from_utf8_lossy(&std::fs::read(&sfz)?).into_owned();
    let recordings = entry.recordings(&text);
    if recordings.is_empty() {
        return Err(LibraryError::Damaged);
    }
    let next = AtomicUsize::new(0);
    let failed = Mutex::new(None);
    let work = || {
        while lock(&failed).is_none() {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some((name, url)) = recordings.get(i) else {
                return;
            };
            if let Err(e) = file(url, &folder.join(name), job) {
                lock(&failed).get_or_insert(e);
            }
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..THREADS {
            scope.spawn(work);
        }
    });
    let failed = failed.into_inner().unwrap_or_else(PoisonError::into_inner);
    failed.map_or(Ok(()), Err)
}

/// Fetches one file, again if the connection breaks.
fn file(url: &str, path: &Path, job: &Job) -> Result<(), LibraryError> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut tries = 0;
    loop {
        tries += 1;
        let mut done = 0;
        match once(url, path, job, &mut done) {
            Err(LibraryError::Cancelled) => return Err(LibraryError::Cancelled),
            Err(e) if tries >= TRIES => return Err(e),
            Err(_) => {
                job.done.fetch_sub(done, Ordering::Relaxed);
            }
            Ok(()) => return Ok(()),
        }
    }
}

fn once(url: &str, path: &Path, job: &Job, done: &mut u64) -> Result<(), LibraryError> {
    let mut response = agent().get(url).call()?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(LibraryError::Status(status));
    }
    let mut body = response.body_mut().with_config().limit(MAX_FILE).reader();
    let mut out = std::fs::File::create(path)?;
    let mut buffer = vec![0; 1 << 16];
    loop {
        if job.cancelled.load(Ordering::Relaxed) {
            return Err(LibraryError::Cancelled);
        }
        let n = body.read(&mut buffer)?;
        if n == 0 {
            return Ok(());
        }
        out.write_all(&buffer[..n])?;
        *done += n as u64;
        job.done.fetch_add(n as u64, Ordering::Relaxed);
    }
}
