//! `motif make`: write this week's piece. Claude writes the score in
//! LilyPond from the rest of the week in the calendar; lilypond makes the
//! PDF and MIDI, fluidsynth plays the MIDI into sound, ffmpeg makes the MP3.
//!
//! The work happens in ~/.motif/.making-<week>/. When it is done, that
//! folder becomes ~/.motif/<week>/; when it fails, ~/.motif/.failed-<week>/
//! with log.txt saying why.

use crate::{home, week};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const SOUNDFONTS: &[&str] = &[
    "/usr/share/sounds/sf2/FluidR3_GM.sf2",
    "/usr/share/soundfonts/FluidR3_GM.sf2",
    "/usr/share/sounds/sf2/default-GM.sf2",
    "/usr/share/soundfonts/default.sf2",
    "/opt/homebrew/share/soundfonts/default.sf2",
];

/// Write the piece, and say in the exit code whether it worked.
pub fn run() -> i32 {
    let today = week::today();
    let wk = week::name(today);
    let base = home();
    let work = base.join(format!(".making-{wk}"));
    let _ = fs::create_dir_all(&work);
    let mut log = Log(work.join("log.txt"));
    match compose(&work, today, &mut log) {
        Ok(()) => {
            let done = base.join(&wk);
            let _ = fs::remove_dir_all(&done);
            let _ = fs::rename(&work, &done);
            0
        }
        Err(e) => {
            log.say(&format!("failed: {e}"));
            let failed = base.join(format!(".failed-{wk}"));
            let _ = fs::remove_dir_all(&failed);
            let _ = fs::rename(&work, &failed);
            1
        }
    }
}

/// Lines in log.txt, each with the time.
struct Log(PathBuf);

impl Log {
    fn say(&mut self, what: &str) {
        let t = week::now_local().rem_euclid(86400);
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&self.0) {
            let _ = writeln!(f, "{:02}:{:02} {what}", t / 3600, t / 60 % 60);
        }
    }
}

fn compose(work: &Path, today: i64, log: &mut Log) -> Result<(), String> {
    let font = SOUNDFONTS.iter().find(|f| Path::new(f).is_file())
        .ok_or("no General MIDI soundfont found (install fluid-soundfont-gm)")?;
    let events = events(today);
    fs::write(work.join("events.txt"), &events).map_err(|e| e.to_string())?;
    log.say(&format!("{} events from the calendar; Claude is writing", events.lines().count()));
    let mut ask = prompt(today, &events);
    let mut tries = 0;
    let about = loop {
        tries += 1;
        let answer = claude(&ask)?;
        let (code, about) = split(&answer).ok_or("Claude's answer held no LilyPond block")?;
        fs::write(work.join("piece.ly"), &code).map_err(|e| e.to_string())?;
        log.say(&format!("score written (try {tries}); lilypond is setting it"));
        let out = Command::new("lilypond")
            .args(["-dno-point-and-click", "-l", "ERROR", "-o", "piece", "piece.ly"])
            .current_dir(work).output().map_err(|e| format!("lilypond: {e}"))?;
        if out.status.success() && work.join("piece.midi").is_file() {
            break about;
        }
        let err = String::from_utf8_lossy(&out.stderr);
        let tail: Vec<&str> = err.lines().rev().take(30).collect::<Vec<_>>().into_iter().rev().collect();
        log.say(&format!("lilypond failed:\n{}", tail.join("\n")));
        if tries == 3 {
            return Err("the score did not compile in three tries".into());
        }
        ask = format!(
            "This LilyPond file fails to compile with lilypond {} and these errors:\n\n{}\n\n\
             Send the whole corrected file in one ```lilypond block, then the same Title line and notes.\n\n\
             ```lilypond\n{code}\n```\n{about}",
            lilypond_version(), tail.join("\n")
        );
    };
    fs::write(work.join("about.txt"), about.trim()).map_err(|e| e.to_string())?;
    log.say("fluidsynth is playing the MIDI");
    let ok = Command::new("fluidsynth")
        .args(["-ni", "-q", "-g", "1.0", "-r", "44100", "-F", "piece.wav", font, "piece.midi"])
        .current_dir(work).stdout(Stdio::null()).stderr(Stdio::null())
        .status().is_ok_and(|s| s.success());
    if !ok || !work.join("piece.wav").is_file() {
        return Err("fluidsynth could not render the MIDI".into());
    }
    let ok = Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-i", "piece.wav", "-codec:a", "libmp3lame", "-q:a", "3", "piece.mp3"])
        .current_dir(work).stdout(Stdio::null()).stderr(Stdio::null())
        .status().is_ok_and(|s| s.success());
    let _ = fs::remove_file(work.join("piece.wav"));
    if !ok {
        return Err("ffmpeg could not make the MP3".into());
    }
    log.say("done");
    Ok(())
}

/// The rest of this week in tock, one event a line ("2026-12-05 Sat
/// 19:00-21:00  Choir practice"), without places or calendar names.
/// Empty without tock.
fn events(today: i64) -> String {
    let days = 7 - week::weekday(today);
    let Ok(out) = Command::new("tock").args(["--agenda", &days.to_string()]).stderr(Stdio::null()).output() else {
        return String::new();
    };
    String::from_utf8_lossy(&out.stdout).lines().filter_map(clean).collect::<Vec<_>>().join("\n")
}

/// "2026-12-04 Fri 13:00-13:30  CAB meeting  @ Room 3  (Work, calendar 9,
/// event 522)" keeps its day, time and title only.
fn clean(line: &str) -> Option<String> {
    let mut parts = line.split("  ");
    let (when, what) = (parts.next()?.trim(), parts.next()?.trim());
    (when.len() >= 10 && when.as_bytes()[4] == b'-' && !what.is_empty()).then(|| format!("{when}  {what}"))
}

fn lilypond_version() -> String {
    Command::new("lilypond").arg("--version").output().ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().nth(2).map(str::to_string))
        .unwrap_or_else(|| "2.24.0".into())
}

fn prompt(today: i64, events: &str) -> String {
    let wk = week::name(today);
    let monday = week::monday(&wk).unwrap_or(today);
    let (y, m, d) = week::civil(today);
    let week_text = if events.is_empty() { "(No calendar: write a piece for the time of year.)".to_string() } else { events.to_string() };
    format!(
        "Write a short piece of music in LilyPond for week {wk}, {span} {y}. Today is {y}-{m:02}-{d:02}. \
         Let the music follow the rest of this week, day by day in order: busy days and quiet days, \
         travel, meetings, celebrations and holidays, and the season.\n\n\
         Rules:\n\
         - Start with \\version \"{ver}\" and a \\header with a title you choose and subtitle = \"Week {num}, {span} {y}\".\n\
         - Three to six instruments. Set midiInstrument on every staff, with General MIDI names such as \
         \"violin\", \"cello\", \"flute\", \"clarinet\", \"french horn\", \"acoustic grand\".\n\
         - One to two minutes long.\n\
         - One \\score with \\layout {{ }} and \\midi {{ \\tempo 4 = N }}.\n\
         - Plain LilyPond that compiles with lilypond {ver}: no \\include, no Scheme code.\n\n\
         Answer with the whole file in one ```lilypond block. After the block write one line \
         \"Title: <the title>\", then three to six short lines in plain English on how the music \
         follows the week. Nothing else.\n\nThe week:\n{week_text}\n",
        span = week::span(monday),
        ver = lilypond_version(),
        num = wk[6..].trim_start_matches('0'),
    )
}

/// One headless Claude run: no tools, no hooks, no saved session.
fn claude(ask: &str) -> Result<String, String> {
    let mut child = Command::new("claude")
        .args(["-p", "--no-session-persistence", "--setting-sources", "local", "--tools", ""])
        .current_dir(home())
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().map_err(|e| format!("claude: {e}"))?;
    child.stdin.take().ok_or("claude: no stdin")?.write_all(ask.as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("claude did not answer".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The LilyPond code and the text after it.
fn split(answer: &str) -> Option<(String, String)> {
    let start = answer.find("```lilypond").map(|i| i + 11).or_else(|| answer.find("```").map(|i| i + 3))?;
    let rest = &answer[start..];
    let rest = rest.split_once('\n').map_or(rest, |(_, r)| r);
    let (code, after) = rest.split_once("```")?;
    Some((code.trim().to_string() + "\n", after.trim().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agenda_line_keeps_its_day_time_and_title() {
        assert_eq!(
            clean("2026-12-04 Fri 13:00-13:30  CAB meeting  @ Room 3  (Work, calendar 9, event 522)").as_deref(),
            Some("2026-12-04 Fri 13:00-13:30  CAB meeting")
        );
        assert_eq!(clean("2026-12-06 Sun all day  Advent  (Holidays, calendar 5, event 510)").as_deref(), Some("2026-12-06 Sun all day  Advent"));
        assert_eq!(clean("No events"), None);
    }

    #[test]
    fn the_answer_splits_into_score_and_notes() {
        let a = "Here:\n```lilypond\n\\version \"2.24.0\"\n{ c'4 }\n```\nTitle: Snow\nIt starts quiet.\n";
        let (code, about) = split(a).unwrap();
        assert_eq!(code, "\\version \"2.24.0\"\n{ c'4 }\n");
        assert_eq!(about, "Title: Snow\nIt starts quiet.");
        assert!(split("no code here").is_none());
    }
}
