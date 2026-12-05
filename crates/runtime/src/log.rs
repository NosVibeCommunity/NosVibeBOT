//! The log of NosVibeBOT: what the rest of the app says with `tracing::info!` and
//! `tracing::warn!` goes to the console (when there is one), to `nosvibebot.log` in the data
//! directory (the last run only), and into memory, for the window to show.

use std::{
    collections::VecDeque,
    fmt::{self, Write as _},
    fs::File,
    sync::{Arc, Mutex},
};

use tokio::sync::watch;
use tracing::{
    Event, Subscriber,
    field::{Field, Visit},
};
use tracing_subscriber::{Layer, filter::LevelFilter, layer::Context, layer::SubscriberExt as _, util::SubscriberInitExt as _};

use crate::config::data_dir;

/// How many lines the window can look back.
const MAX_LINES: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// The local time of day, `HH:MM:SS`.
    pub time: String,
    pub level: Level,
    pub text: String,
}

/// The latest lines of the log, in memory.
#[derive(Default)]
pub struct Log {
    /// The lines, and how many were ever logged.
    lines: Mutex<(VecDeque<Line>, u64)>,
    /// Counts the lines ever logged: changes whenever there is a new one.
    count: watch::Sender<u64>,
}

impl Log {
    /// The latest lines, oldest first; at most `limit` of them. Each comes with which
    /// line it is, counted from the first that was ever logged.
    pub fn lines(&self, limit: usize) -> Vec<(u64, Line)> {
        let (lines, logged) = &*self.lines.lock().unwrap();
        numbered(lines, *logged, limit.min(lines.len()))
    }

    /// The lines logged after the first `seen` ones that are still kept, oldest first and
    /// numbered like those of [`Self::lines`], with how many were logged by now: what to
    /// ask with the next time.
    pub fn lines_after(&self, seen: u64) -> (u64, Vec<(u64, Line)>) {
        let (lines, logged) = &*self.lines.lock().unwrap();
        let new = usize::try_from(logged.saturating_sub(seen)).unwrap_or(usize::MAX).min(lines.len());
        (*logged, numbered(lines, *logged, new))
    }

    /// Changes whenever a line is logged.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.count.subscribe()
    }

    fn push(&self, level: Level, text: String) {
        let logged = {
            let (lines, logged) = &mut *self.lines.lock().unwrap();
            if lines.len() == MAX_LINES {
                lines.pop_front();
            }
            lines.push_back(Line { time: time_of_day(), level, text });
            *logged += 1;
            *logged
        };
        self.count.send_replace(logged);
    }
}

/// The last `count` of the lines that are kept, each with which line it is of the `logged` ever logged.
fn numbered(lines: &VecDeque<Line>, logged: u64, count: usize) -> Vec<(u64, Line)> {
    let first = logged - count as u64 + 1;
    lines.iter().skip(lines.len() - count).cloned().enumerate().map(|(index, line)| (first + index as u64, line)).collect()
}

/// The local time of day, `HH:MM:SS`.
#[allow(unsafe_code)]
fn time_of_day() -> String {
    // SAFETY: GetLocalTime only fills in the structure it returns.
    let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:02}:{:02}:{:02}", now.wHour, now.wMinute, now.wSecond)
}

/// Starts logging. Call once, before anything logs; what is logged before is lost.
pub fn init() -> Arc<Log> {
    let log = Arc::new(Log::default());
    // A log file that cannot be made is no reason not to run.
    let file = data_dir().ok().and_then(|dir| File::create(dir.join("nosvibebot.log")).ok());
    let file = file.map(|file| tracing_subscriber::fmt::layer().with_ansi(false).with_target(false).with_writer(Mutex::new(file)));
    let console = tracing_subscriber::fmt::layer().with_target(false).without_time();
    let _ = tracing_subscriber::registry().with(LevelFilter::INFO).with(Capture(log.clone())).with(console).with(file).try_init();
    log
}

/// Keeps what is logged in memory.
struct Capture(Arc<Log>);

impl<S: Subscriber> Layer<S> for Capture {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let level = match *event.metadata().level() {
            tracing::Level::ERROR => Level::Error,
            tracing::Level::WARN => Level::Warn,
            _ => Level::Info,
        };
        let mut text = String::new();
        event.record(&mut Message(&mut text));
        self.0.push(level, text);
    }
}

/// Takes the message out of an event; its other fields are not shown.
struct Message<'a>(&'a mut String);

impl Visit for Message<'_> {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.0, "{value:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_latest_lines_only() {
        let log = Log::default();
        let seen = log.subscribe();
        for n in 0..MAX_LINES + 5 {
            log.push(Level::Info, n.to_string());
        }
        assert_eq!(*seen.borrow(), (MAX_LINES + 5) as u64);
        let lines = log.lines(3);
        // Each with which line it is of all that were ever logged.
        let texts: Vec<(u64, &str)> = lines.iter().map(|(seq, line)| (*seq, line.text.as_str())).collect();
        assert_eq!(texts, [(2003, "2002"), (2004, "2003"), (2005, "2004")]);
        assert_eq!(log.lines(usize::MAX).len(), MAX_LINES);
        assert_eq!(log.lines(usize::MAX)[0].1.text, "5");
    }

    #[test]
    fn whoever_follows_it_gets_each_line_once() {
        let log = Log::default();
        log.push(Level::Info, "before".into());
        let (seen, new) = log.lines_after(0);
        assert_eq!((seen, new.len()), (1, 1));
        assert!(log.lines_after(seen).1.is_empty());

        log.push(Level::Info, "a".into());
        log.push(Level::Warn, "b".into());
        let (seen, new) = log.lines_after(seen);
        assert_eq!(seen, 3);
        assert_eq!(new.iter().map(|(seq, line)| (*seq, line.text.as_str())).collect::<Vec<_>>(), [(2, "a"), (3, "b")]);
        // More than are kept: the latest that are.
        for n in 0..MAX_LINES + 1 {
            log.push(Level::Info, n.to_string());
        }
        assert_eq!(log.lines_after(seen).1.len(), MAX_LINES);
    }

    #[test]
    fn what_is_logged_is_captured_with_its_level() {
        let log = Arc::new(Log::default());
        let subscriber = tracing_subscriber::registry().with(Capture(log.clone()));
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!("game client {} connected", 42);
            tracing::warn!("cannot read {}", "it");
        });
        let lines: Vec<Line> = log.lines(10).into_iter().map(|(_, line)| line).collect();
        assert_eq!((lines[0].level, lines[0].text.as_str()), (Level::Info, "game client 42 connected"));
        assert_eq!((lines[1].level, lines[1].text.as_str()), (Level::Warn, "cannot read it"));
    }
}
