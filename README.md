# motif

A piece of music for each week. Press `g`, and Claude writes this week's piece from your calendar: busy days and quiet ones, travel, meetings, holidays and the season. You get a score (PDF) and an MP3 to play.

Part of the [Fe2O3](https://github.com/isene/fe2o3) suite, built on [crust](https://github.com/isene/crust).

![motif](img/screenshot.png)

## How it works

- Each row is a week, newest first. Enter plays its piece, and Enter again or Esc stops it.
- `g` writes this week's piece. Nothing is written until you press it.
  - It reads the whole week, Monday to Sunday, from [tock](https://github.com/isene/tock) (`tock --agenda`): the day, the time and the title of each event, without places.
  - It counts the week's events and booked hours against the four weeks before it. A usual week gets a small, light piece; a week twice as full or more gets a big, dramatic one.
  - Claude (`claude -p`, no tools, no saved session) writes the score in LilyPond.
  - It adds a title and a few lines on how the music follows the week.
  - lilypond sets the score as a PDF and MIDI. fluidsynth plays the MIDI into sound, and ffmpeg makes the MP3.
  - A score that does not compile goes back to Claude with the errors, up to three tries.
  - It takes a few minutes and goes on if you quit motif. The row shows how far it has come.
- Without tock, Claude writes a piece for the time of year.

The event titles of your week go to Anthropic through Claude. The pieces stay on your machine.

## Keys

| Key | Action |
|---|---|
| `j` / `k`, `DOWN` / `UP` | Move |
| `HOME` / `END` | First / last week |
| `Enter` | Play the week's piece, or stop it |
| `Esc` | Stop the music |
| `g` | Write this week's piece (asks first if it has one) |
| `q` | Quit |

`motif make` writes this week's piece without the list, and `motif make next` writes next week's.

## Files

```
~/.motif/2026-W49/        one folder a week
    piece.mp3  piece.pdf  piece.ly  piece.midi
    about.txt             the title and Claude's notes
    events.txt            the week as Claude got it
    log.txt               each step, with the time
~/.motif/.making-2026-W49/  while it is being written
~/.motif/.failed-2026-W49/  when it failed; log.txt says why
```

## Needs

- [Claude Code](https://claude.com/claude-code) (`claude`), signed in
- `lilypond` (2.24), `fluidsynth` and a General MIDI soundfont (`fluid-soundfont-gm`), `ffmpeg`
- `mpv` or `ffplay` to play
- `tock` for the calendar (optional); 0.2.17 or later to compare with the weeks before

## Build

```bash
git clone https://github.com/isene/motif
git clone https://github.com/isene/crust
cd motif
cargo build --release
ln -sf "$PWD/target/release/motif" ~/bin/motif
```

motif does no work while it waits. A key, the end of a piece or the end of the writing wakes it.

## License

[Unlicense](https://unlicense.org): public domain.
