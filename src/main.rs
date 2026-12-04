//! motif: a piece of music for each week. Each row is a week; Enter plays
//! its piece, and g asks Claude to write this week's piece from the
//! calendar. Nothing is written until you press g.

mod make;
mod week;

use crust::{style, Crust, Input, Pane, Wake, Waker};
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Where the pieces live: one folder a week, ~/.motif/2026-W49/.
pub fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/tmp".into())).join(".motif")
}

struct Week {
    name: String,
    title: String,
    made: bool,
    making: bool,
    failed: bool,
}

/// The weeks with a piece, newest first, and this week even without one.
fn load() -> Vec<Week> {
    let base = home();
    let this = week::name(week::today());
    let mut names: Vec<String> = fs::read_dir(&base).into_iter().flatten().flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| week::monday(n).is_some() && base.join(n).is_dir())
        .collect();
    if !names.contains(&this) {
        names.push(this);
    }
    names.sort_by(|a, b| b.cmp(a));
    names.into_iter()
        .map(|n| {
            let dir = base.join(&n);
            let title = fs::read_to_string(dir.join("about.txt")).ok()
                .and_then(|t| t.lines().find_map(|l| l.strip_prefix("Title:").map(|s| s.trim().to_string())))
                .unwrap_or_default();
            Week {
                made: dir.join("piece.mp3").is_file(),
                making: base.join(format!(".making-{n}")).is_dir(),
                failed: base.join(format!(".failed-{n}")).is_dir(),
                name: n,
                title,
            }
        })
        .collect()
}

/// The last lines of a log, to show how far the writing has come.
fn log_tail(dir: &str, n: usize) -> String {
    let log = fs::read_to_string(home().join(dir).join("log.txt")).unwrap_or_default();
    let lines: Vec<&str> = log.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

fn on_path(cmd: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
}

/// The player: a child process, and a flag its waiting thread sets when
/// the piece ends, so a stop never signals a process that is gone.
struct Player {
    week: String,
    pid: u32,
    done: Arc<AtomicBool>,
}

struct App {
    weeks: Vec<Week>,
    sel: usize,
    playing: Option<Player>,
    waker: Option<Waker>,
    note: String,
    header: Pane,
    list: Pane,
    detail: Pane,
    footer: Pane,
}

impl App {
    fn new(waker: Option<Waker>) -> App {
        let (cols, rows) = Crust::terminal_size();
        let lw = (cols / 2).min(70);
        let mut list = Pane::new(2, 3, lw, rows.saturating_sub(4), 252, 0);
        list.wrap = false;
        App {
            weeks: load(),
            sel: 0,
            playing: None,
            waker,
            note: String::new(),
            header: Pane::new(1, 1, cols, 1, 255, 54),
            list,
            detail: Pane::new(lw + 5, 3, cols.saturating_sub(lw + 6), rows.saturating_sub(4), 252, 0),
            footer: Pane::new(1, rows, cols, 1, 250, 236),
        }
    }

    fn draw(&mut self) {
        let made = self.weeks.iter().filter(|w| w.made).count();
        self.header.set_text(&format!(" {}   a piece of music for each week   {}",
            style::bold("motif"), style::fg(&format!("{made} made"), 225)));
        self.header.refresh();

        let this = week::name(week::today());
        let playing = self.playing.as_ref().map(|p| p.week.clone()).unwrap_or_default();
        let width = self.list.w as usize;
        let mut rows = Vec::new();
        for (i, w) in self.weeks.iter().enumerate() {
            let mon = week::monday(&w.name).unwrap_or(0);
            let mark = if w.name == playing { style::fg("♪", 46) }
                       else if w.making { style::fg("…", 226) }
                       else if w.failed && !w.made { style::fg("!", 196) }
                       else { " ".into() };
            let label = format!("W{} {}", &w.name[6..], &w.name[..4]);
            let label = style::fg(&label, if w.name == this { 45 } else { 110 });
            let title = if w.made { style::fg(&w.title, 230) }
                        else if w.making { style::fg("being written", 226) }
                        else if w.failed { style::fg("failed: see the log", 196) }
                        else { style::fg("no piece yet: press g", 244) };
            let mut line = format!(" {mark} {label}  {}  {title}", style::fg(&format!("{:<11}", week::span(mon)), 244));
            if i == self.sel {
                let pad = width.saturating_sub(crust::display_width(&line));
                line = style::bg(&format!("{line}{}", " ".repeat(pad)), 237);
            }
            rows.push(line);
        }
        let h = self.list.h as usize;
        if self.sel < self.list.ix { self.list.ix = self.sel; }
        if self.sel >= self.list.ix + h { self.list.ix = self.sel + 1 - h; }
        self.list.set_text(&rows.join("\n"));
        self.list.refresh();

        self.detail.set_text(&self.details());
        self.detail.ix = 0;
        self.detail.refresh();

        let key = |k: &str| style::fg(k, 214);
        let keys = format!(" {} move   {} play / stop   {} stop   {} write this week's piece   {} quit",
            key("j/k"), key("Enter"), key("Esc"), key("g"), key("q"));
        let text = if self.note.is_empty() { keys } else { format!(" {}", style::fg(&self.note, 226)) };
        self.footer.set_text(&text);
        self.footer.refresh();
    }

    /// The right side: the selected week's title, its notes, what it was
    /// made from and where its files are; or how the writing goes.
    fn details(&self) -> String {
        let Some(w) = self.weeks.get(self.sel) else { return String::new() };
        let mon = week::monday(&w.name).unwrap_or(0);
        let dir = home().join(&w.name);
        let mut t = format!("{}\n\n", style::fg(&format!("Week {}, {}, {}", w.name[6..].trim_start_matches('0'), week::span(mon), &w.name[..4]), 45));
        if w.making {
            let since = fs::metadata(home().join(format!(".making-{}", w.name))).and_then(|m| m.modified()).ok()
                .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| { let s = d.as_secs() as i64 + week::now_local() - now_utc(); format!("{:02}:{:02}", s.rem_euclid(86400) / 3600, s.rem_euclid(3600) / 60) })
                .unwrap_or_default();
            t += &format!("{}\n\n", style::fg(&format!("Being written since {since}. It goes on if you quit."), 226));
            t += &style::fg(&log_tail(&format!(".making-{}", w.name), 8), 244);
            t += "\n\n";
        } else if w.failed && !w.made {
            t += &format!("{}\n\n{}\n\n", style::fg("The last try failed. Press g to try again.", 196),
                style::fg(&log_tail(&format!(".failed-{}", w.name), 12), 244));
        }
        if !w.made {
            if !w.making && !w.failed {
                t += "No piece yet. Press g, and Claude writes one from this week in your \
                      calendar (tock). It takes a few minutes and goes on if you quit.\n";
            }
            return t;
        }
        let about = fs::read_to_string(dir.join("about.txt")).unwrap_or_default();
        for line in about.lines() {
            match line.strip_prefix("Title:") {
                Some(title) => t += &format!("{}\n", style::bold(&style::fg(title.trim(), 230))),
                None => t += &format!("{line}\n"),
            }
        }
        let events = fs::read_to_string(dir.join("events.txt")).unwrap_or_default();
        if !events.trim().is_empty() {
            t += &format!("\n{}\n{}\n", style::fg("Made from:", 110), grey(&events));
        }
        let path = |f: &str| grey(&dir.join(f).display().to_string());
        t += &format!("\n{}\n{}\n", path("piece.mp3"), path("piece.pdf"));
        t
    }

    fn play(&mut self) {
        let Some(name) = self.weeks.get(self.sel).map(|w| w.name.clone()) else { return };
        let again = self.playing.as_ref().is_some_and(|p| p.week == name);
        self.stop();
        if again {
            return;
        }
        let mp3 = home().join(&name).join("piece.mp3");
        if !mp3.is_file() {
            self.note = "This week has no piece yet".into();
            return;
        }
        let mut cmd = if on_path("mpv") {
            let mut c = Command::new("mpv");
            c.args(["--no-video", "--really-quiet", "--input-terminal=no"]);
            c
        } else {
            let mut c = Command::new("ffplay");
            c.args(["-nodisp", "-autoexit", "-loglevel", "quiet"]);
            c
        };
        let Ok(mut child) = cmd.arg(&mp3).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else {
            self.note = "Found neither mpv nor ffplay to play it".into();
            return;
        };
        let done = Arc::new(AtomicBool::new(false));
        let (flag, waker, pid) = (done.clone(), self.waker.clone(), child.id());
        std::thread::spawn(move || {
            let _ = child.wait();
            flag.store(true, Ordering::SeqCst);
            if let Some(w) = waker { w.wake(); }
        });
        self.playing = Some(Player { week: name, pid, done });
    }

    fn stop(&mut self) {
        if let Some(p) = self.playing.take() {
            if !p.done.load(Ordering::SeqCst) {
                // SAFETY: a plain signal to our own child, which has not been reaped.
                unsafe { libc::kill(p.pid as libc::pid_t, libc::SIGTERM) };
            }
        }
    }

    /// `g`: start `motif make` in its own process group, so it goes on
    /// when motif quits or the terminal closes.
    fn write_piece(&mut self) {
        let base = home();
        let wk = week::name(week::today());
        if base.join(format!(".making-{wk}")).is_dir() {
            self.note = "This week's piece is being written already".into();
            return;
        }
        if base.join(&wk).join("piece.mp3").is_file() {
            let answer = self.footer.ask_or_cancel("This week has a piece. Write a new one in its place? (y/n) ", "");
            if answer.as_deref().map(str::trim) != Some("y") {
                return;
            }
        }
        let _ = fs::remove_dir_all(base.join(format!(".failed-{wk}")));
        let Ok(exe) = std::env::current_exe() else { return };
        if fs::create_dir_all(base.join(format!(".making-{wk}"))).is_err() {
            self.note = format!("Could not make a folder in {}", base.display());
            return;
        }
        use std::os::unix::process::CommandExt;
        match Command::new(exe).arg("make").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn() {
            Ok(mut child) => {
                let waker = self.waker.clone();
                std::thread::spawn(move || {
                    let _ = child.wait();
                    if let Some(w) = waker { w.wake(); }
                });
                self.note = "Claude is writing this week's piece; it takes a few minutes".into();
            }
            Err(e) => {
                let _ = fs::remove_dir_all(base.join(format!(".making-{wk}")));
                self.note = format!("Could not start: {e}");
            }
        }
        self.weeks = load();
        self.sel = self.weeks.iter().position(|w| w.name == wk).unwrap_or(0);
    }
}

fn now_utc() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Grey text, coloured line by line: the pane starts each line afresh, so
/// one colour around many lines greys only the first.
fn grey(text: &str) -> String {
    text.lines().map(|l| style::fg(l, 244)).collect::<Vec<_>>().join("\n")
}

const HELP: &str = "motif: a piece of music for each week, written by Claude from your calendar.

Usage:
  motif          the list of weeks; Enter plays a piece, g writes this week's
  motif make     write this week's piece now, without the list
  motif make next  write next week's piece
  motif -v       version

It needs claude, lilypond, fluidsynth, a General MIDI soundfont, ffmpeg, and mpv
or ffplay to play. The pieces are kept in ~/.motif/.";

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("make") => {
            let next = std::env::args().nth(2).as_deref() == Some("next");
            std::process::exit(make::run(week::today() + if next { 7 } else { 0 }))
        }
        Some("-v") | Some("--version") => return println!("motif {}", env!("CARGO_PKG_VERSION")),
        Some(_) => return println!("{HELP}"),
        None => {}
    }
    let _ = fs::create_dir_all(home());
    Crust::init();
    Crust::set_app_identity("Motif");
    let mut wake = Wake::new();
    let mut app = App::new(wake.as_ref().map(|w| w.waker()));
    Crust::clear_screen();
    app.draw();
    loop {
        let Some(key) = Input::getchr(None) else { continue };
        let last = app.weeks.len().saturating_sub(1);
        app.note.clear();
        match key.as_str() {
            "WAKE" => { if let Some(w) = wake.as_mut() { w.drain(); } }
            "q" | "Q" => break,
            "j" | "DOWN" => app.sel = (app.sel + 1).min(last),
            "k" | "UP" => app.sel = app.sel.saturating_sub(1),
            "HOME" => app.sel = 0,
            "END" => app.sel = last,
            "ENTER" => app.play(),
            "ESC" => app.stop(),
            "g" => app.write_piece(),
            "RESIZE" => {
                let (sel, playing, waker) = (app.sel, app.playing.take(), app.waker.clone());
                app = App::new(waker);
                (app.sel, app.playing) = (sel, playing);
                Crust::clear_screen();
            }
            _ => {}
        }
        if app.playing.as_ref().is_some_and(|p| p.done.load(Ordering::SeqCst)) {
            app.playing = None;
        }
        app.weeks = load();
        app.sel = app.sel.min(app.weeks.len().saturating_sub(1));
        app.draw();
    }
    app.stop();
    Crust::cleanup();
}

#[cfg(test)]
mod tests {
    use crust::style;

    #[test]
    fn every_line_of_grey_text_is_grey() {
        let want = format!("{}\n{}", style::fg("a", 244), style::fg("b", 244));
        assert_eq!(super::grey("a\nb"), want);
    }
}
