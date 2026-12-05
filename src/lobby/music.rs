//! Three looping songs, played to everyone in the lobby as note block sounds.

use std::sync::{LazyLock, Weak};
use std::thread;
use std::time::{Duration, Instant};

use super::Lobby;
use super::packets::sound_packet;

pub const EYE_HEIGHT: f64 = 1.62;

pub struct Hit {
    pub sound: &'static str,
    pub volume: f32,
    pub pitch: f32,
}

/// An instrument. `lowest` is the semitone (counted from C0) that plays at half pitch.
struct Voice {
    sound: &'static str,
    lowest: i32,
    volume: f32,
}

struct Drum {
    sound: &'static str,
    pitch: f32,
    volume: f32,
    pattern: &'static str,
}

/// One bar: the melody, the chord (`a | b` changes halfway) and the bass notes.
type Bar = (&'static str, &'static str, &'static str);

struct Song {
    beat: Duration,
    leads: &'static [Voice],
    keys: Voice,
    comp: &'static [&'static str],
    bass: &'static str,
    drums: &'static [Drum],
    bars: &'static [Bar],
}

pub struct Tune {
    pub beat: Duration,
    pub steps: Vec<Vec<Hit>>,
}

const fn voice(sound: &'static str, lowest: i32, volume: f32) -> Voice {
    Voice { sound, lowest, volume }
}

const VIBES: Voice = voice("minecraft:block.note_block.iron_xylophone", 54, 0.45);
const FLUTE: Voice = voice("minecraft:block.note_block.flute", 66, 0.4);
const PIANO: Voice = voice("minecraft:block.note_block.harp", 54, 0.5);
const BELLS: Voice = voice("minecraft:block.note_block.bell", 66, 0.3);
const RHODES: Voice = voice("minecraft:block.note_block.pling", 54, 0.15);
const GUITAR: Voice = voice("minecraft:block.note_block.guitar", 42, 0.22);
const BASS: Voice = voice("minecraft:block.note_block.bass", 30, 0.45);

const HAT: &str = "minecraft:block.note_block.hat";
const KICK: &str = "minecraft:block.note_block.basedrum";
const SNARE: &str = "minecraft:block.note_block.snare";

const BOSSA: Song = Song {
    beat: Duration::from_millis(240),
    leads: &[VIBES, FLUTE],
    keys: RHODES,
    comp: &["x..x..x.", "..x..x.."],
    bass: "1..b3..d",
    drums: &[Drum { sound: HAT, pitch: 1.4, volume: 0.12, pattern: "xXxXxXxX" }],
    bars: &[
        ("G4 . . E5 . . D5 .", "E4 G4 B4", "C2 C2 G2 G2"),
        ("C5 . . . . A4 . C5", "C4 E4 G4", "A1 A1 E2 E2"),
        ("D5 . . F5 . . E5 .", "F4 A4 C5", "D2 D2 A2 A2"),
        ("D5 . . . . B4 . .", "B3 F4 A4", "G1 G1 D2 D2"),
        ("G4 . . E5 . . D5 .", "E4 G4 B4", "C2 C2 G2 G2"),
        ("C5 . . . . E5 . C5", "C4 E4 G4", "A1 A1 E2 E2"),
        ("A4 . . D5 . . F5 .", "F4 A4 C5", "D2 D2 A2 A2"),
        ("E5 . D5 . B4 . . .", "B3 F4 A4", "G1 G1 D2 D2"),
        ("A4 . . C5 . . E5 .", "E4 A4 C5", "F2 F2 C3 C3"),
        ("D5 . . . . B4 . G4", "D4 G4 B4", "E2 E2 B2 B2"),
        ("A4 . . C5 . . F5 .", "F4 A4 C5", "D2 D2 A2 A2"),
        ("E5 . . D5 . . . .", "B3 F4 A4", "G1 G1 D2 D2"),
        ("G4 . . B4 . . D5 .", "D4 G4 B4", "E2 E2 B2 B2"),
        ("C#5 . . . . E5 . C#5", "C#4 G4 B4", "A1 A1 E2 E2"),
        ("D5 . . F5 . D5 . B4", "F4 A4 C5 | B3 F4 A4", "D2 D2 G1 D2"),
        ("C5 . . . G4 . . .", "E4 A4 D5", "C2 C2 G2 G2"),
    ],
};

const WALTZ: Song = Song {
    beat: Duration::from_millis(200),
    leads: &[PIANO, BELLS],
    keys: RHODES,
    comp: &["..x.x."],
    bass: "1..b..",
    drums: &[Drum { sound: HAT, pitch: 1.6, volume: 0.1, pattern: "X.x.x." }],
    bars: &[
        ("A4 . C5 . E5 .", "A3 C4 E4", "F2 C3"),
        ("D5 . . . C5 .", "A3 C4 F4", "D2 A2"),
        ("Bb4 . D5 . F5 .", "Bb3 D4 F4", "G2 D3"),
        ("E5 . . . . .", "Bb3 E4 G4", "C2 G2"),
        ("E5 . C5 . A4 .", "G3 C4 E4", "A1 E2"),
        ("F5 . . . D5 .", "A3 C4 F4", "D2 A2"),
        ("Bb4 . A4 . G4 .", "Bb3 D4 F4", "G2 D3"),
        ("C5 . . . . .", "Bb3 E4 G4", "C2 G2"),
        ("A4 . C5 . F5 .", "A3 C4 E4", "F2 C3"),
        ("Eb5 . . . C5 .", "A3 Eb4 G4", "F2 C3"),
        ("D5 . F5 . D5 .", "A3 D4 F4", "Bb1 F2"),
        ("Db5 . . . Bb4 .", "G3 Db4 F4", "Bb1 F2"),
        ("C5 . E5 . C5 .", "G3 C4 E4", "A1 E2"),
        ("F#5 . . . D5 .", "F#3 C4 E4", "D2 A2"),
        ("Bb4 . D5 . E5 .", "Bb3 D4 F4 | Bb3 E4 G4", "G2 C3"),
        ("F5 . . . . .", "A3 D4 F4", "F2 C3"),
    ],
};

const LOUNGE: Song = Song {
    beat: Duration::from_millis(260),
    leads: &[FLUTE, VIBES],
    keys: GUITAR,
    comp: &["..x...x."],
    bass: "1..a..2.",
    drums: &[
        Drum { sound: HAT, pitch: 1.4, volume: 0.08, pattern: "xxxxxxxx" },
        Drum { sound: KICK, pitch: 0.8, volume: 0.25, pattern: "X....x.." },
        Drum { sound: SNARE, pitch: 1.3, volume: 0.1, pattern: "..X...X." },
    ],
    bars: &[
        ("F#4 . A4 . . D5 . C#5", "F#3 A3 C#4", "D2 A2"),
        (". . A4 . C#5 . . .", "E3 A3 C#4", "F#2 C#3"),
        ("B4 . D5 . . F#5 . E5", "F#3 B3 D4", "G2 D3"),
        (". . C#5 . E5 . . .", "G3 C#4 E4", "A1 E2"),
        ("D5 . . B4 . D5 . F#5", "A3 D4 F#4", "B1 F#2"),
        ("E5 . . . G#4 . B4 .", "G#3 D4 F#4", "E2 B2"),
        ("D5 . B4 . . G4 . A4", "F#3 B3 D4", "G2 D3"),
        (". . . . E5 . C#5 .", "G3 C#4 E4", "A1 E2"),
        ("F#4 . A4 . . D5 . C#5", "F#3 A3 C#4", "D2 A2"),
        (". . A4 . C#5 . E5 .", "E3 A3 C#4", "F#2 C#3"),
        ("F#5 . . D5 . B4 . D5", "F#3 B3 D4", "G2 D3"),
        ("E5 . . Bb4 . D5 . .", "E3 Bb3 D4", "G2 D3"),
        ("C#5 . A4 . . F#4 . A4", "E3 A3 C#4", "F#2 C#3"),
        ("D#5 . . . B4 . A4 .", "A3 D#4 F#4", "B1 F#2"),
        ("G4 . B4 . E5 . C#5 .", "G3 B3 D4 | G3 C#4 E4", "E2 A1"),
        ("D5 . . . . . A4 .", "F#3 A3 C#4", "D2 A2"),
    ],
};

pub static PLAYLIST: LazyLock<[Tune; 3]> = LazyLock::new(|| [compose(&BOSSA), compose(&WALTZ), compose(&LOUNGE)]);

impl Voice {
    /// The hit for a note such as `C#4` or `Bb3`; panics if the instrument cannot reach it.
    fn play(&self, name: &str, gain: f32) -> Hit {
        let raw = name.as_bytes();
        let mut semitone = b"C D EF G A B".iter().position(|&c| c == raw[0]).map_or(-1, |index| index as i32);
        if name.contains('#') {
            semitone += 1;
        }
        if name[1..].contains('b') {
            semitone -= 1;
        }
        let offset = 12 * (i32::from(raw[raw.len() - 1] - b'0') + 1) + semitone - self.lowest;
        assert!((0..=24).contains(&offset), "lobby: {} cannot play {name}", self.sound);
        Hit { sound: self.sound, volume: self.volume * gain, pitch: 2f64.powf(f64::from(offset - 12) / 12.0) as f32 }
    }
}

fn compose(song: &Song) -> Tune {
    let size = song.bass.len();
    let mut steps = Vec::new();
    for lead in song.leads {
        for (index, &(melody, chord, bass_line)) in song.bars.iter().enumerate() {
            let melody: Vec<&str> = melody.split_whitespace().collect();
            let line: Vec<&str> = bass_line.split_whitespace().collect();
            let (early, late) = chord.split_once('|').unwrap_or((chord, chord));
            let comp = song.comp[index % song.comp.len()].as_bytes();
            for step in 0..size {
                let mut now = Vec::new();
                if melody[step] != "." {
                    now.push(lead.play(melody[step], 1.0));
                }
                if comp[step] == b'x' {
                    let chord = if step >= size / 2 { late } else { early };
                    now.extend(chord.split_whitespace().map(|name| song.keys.play(name, 1.0)));
                }
                match song.bass.as_bytes()[step] {
                    pick @ b'1'..=b'4' => now.push(BASS.play(line[usize::from(pick - b'1')], 1.0)),
                    pick @ b'a'..=b'd' => now.push(BASS.play(line[usize::from(pick - b'a')], 0.6)),
                    _ => {}
                }
                for drum in song.drums {
                    match drum.pattern.as_bytes()[step] {
                        b'X' => now.push(Hit { sound: drum.sound, volume: drum.volume, pitch: drum.pitch }),
                        b'x' => now.push(Hit { sound: drum.sound, volume: drum.volume * 0.6, pitch: drum.pitch }),
                        _ => {}
                    }
                }
                steps.push(now);
            }
        }
    }
    steps.extend((0..size).map(|_| Vec::new()));
    Tune { beat: song.beat, steps }
}

impl Lobby {
    fn play(&self, hits: &[Hit]) {
        for p in self.state().players.values() {
            let data: Vec<u8> = hits.iter().flat_map(|hit| sound_packet(hit, &p.at)).collect();
            if !data.is_empty() {
                p.send([data]);
            }
        }
    }
}

/// Plays the playlist forever on an absolute schedule, until the lobby is gone.
pub fn run(lobby: Weak<Lobby>) {
    let mut next = Instant::now();
    loop {
        for tune in PLAYLIST.iter() {
            for hits in &tune.steps {
                next += tune.beat;
                thread::sleep(next.saturating_duration_since(Instant::now()));
                let Some(lobby) = lobby.upgrade() else { return };
                lobby.play(hits);
            }
        }
    }
}
