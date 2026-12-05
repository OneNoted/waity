package lobby

import (
	"math"
	"strings"
	"time"
)

const eyeHeight = 1.62

type hit struct {
	sound  string
	volume float32
	pitch  float32
}

type voice struct {
	sound  string
	lowest int
	volume float32
}

type drum struct {
	sound   string
	pitch   float32
	volume  float32
	pattern string
}

type bar struct{ melody, chord, bass string }

type song struct {
	beat  time.Duration
	leads []voice
	keys  voice
	comp  []string
	bass  string
	drums []drum
	bars  []bar
}

type tune struct {
	beat  time.Duration
	steps [][]hit
}

var (
	vibes  = voice{"minecraft:block.note_block.iron_xylophone", 54, 0.45}
	flute  = voice{"minecraft:block.note_block.flute", 66, 0.4}
	piano  = voice{"minecraft:block.note_block.harp", 54, 0.5}
	bells  = voice{"minecraft:block.note_block.bell", 66, 0.3}
	rhodes = voice{"minecraft:block.note_block.pling", 54, 0.15}
	guitar = voice{"minecraft:block.note_block.guitar", 42, 0.22}
	bass   = voice{"minecraft:block.note_block.bass", 30, 0.45}
)

const (
	hat   = "minecraft:block.note_block.hat"
	kick  = "minecraft:block.note_block.basedrum"
	snare = "minecraft:block.note_block.snare"
)

var bossa = song{
	beat:  240 * time.Millisecond,
	leads: []voice{vibes, flute},
	keys:  rhodes,
	comp:  []string{"x..x..x.", "..x..x.."},
	bass:  "1..b3..d",
	drums: []drum{{hat, 1.4, 0.12, "xXxXxXxX"}},
	bars: []bar{
		{"G4 . . E5 . . D5 .", "E4 G4 B4", "C2 C2 G2 G2"},
		{"C5 . . . . A4 . C5", "C4 E4 G4", "A1 A1 E2 E2"},
		{"D5 . . F5 . . E5 .", "F4 A4 C5", "D2 D2 A2 A2"},
		{"D5 . . . . B4 . .", "B3 F4 A4", "G1 G1 D2 D2"},
		{"G4 . . E5 . . D5 .", "E4 G4 B4", "C2 C2 G2 G2"},
		{"C5 . . . . E5 . C5", "C4 E4 G4", "A1 A1 E2 E2"},
		{"A4 . . D5 . . F5 .", "F4 A4 C5", "D2 D2 A2 A2"},
		{"E5 . D5 . B4 . . .", "B3 F4 A4", "G1 G1 D2 D2"},
		{"A4 . . C5 . . E5 .", "E4 A4 C5", "F2 F2 C3 C3"},
		{"D5 . . . . B4 . G4", "D4 G4 B4", "E2 E2 B2 B2"},
		{"A4 . . C5 . . F5 .", "F4 A4 C5", "D2 D2 A2 A2"},
		{"E5 . . D5 . . . .", "B3 F4 A4", "G1 G1 D2 D2"},
		{"G4 . . B4 . . D5 .", "D4 G4 B4", "E2 E2 B2 B2"},
		{"C#5 . . . . E5 . C#5", "C#4 G4 B4", "A1 A1 E2 E2"},
		{"D5 . . F5 . D5 . B4", "F4 A4 C5 | B3 F4 A4", "D2 D2 G1 D2"},
		{"C5 . . . G4 . . .", "E4 A4 D5", "C2 C2 G2 G2"},
	},
}

var waltz = song{
	beat:  200 * time.Millisecond,
	leads: []voice{piano, bells},
	keys:  rhodes,
	comp:  []string{"..x.x."},
	bass:  "1..b..",
	drums: []drum{{hat, 1.6, 0.1, "X.x.x."}},
	bars: []bar{
		{"A4 . C5 . E5 .", "A3 C4 E4", "F2 C3"},
		{"D5 . . . C5 .", "A3 C4 F4", "D2 A2"},
		{"Bb4 . D5 . F5 .", "Bb3 D4 F4", "G2 D3"},
		{"E5 . . . . .", "Bb3 E4 G4", "C2 G2"},
		{"E5 . C5 . A4 .", "G3 C4 E4", "A1 E2"},
		{"F5 . . . D5 .", "A3 C4 F4", "D2 A2"},
		{"Bb4 . A4 . G4 .", "Bb3 D4 F4", "G2 D3"},
		{"C5 . . . . .", "Bb3 E4 G4", "C2 G2"},
		{"A4 . C5 . F5 .", "A3 C4 E4", "F2 C3"},
		{"Eb5 . . . C5 .", "A3 Eb4 G4", "F2 C3"},
		{"D5 . F5 . D5 .", "A3 D4 F4", "Bb1 F2"},
		{"Db5 . . . Bb4 .", "G3 Db4 F4", "Bb1 F2"},
		{"C5 . E5 . C5 .", "G3 C4 E4", "A1 E2"},
		{"F#5 . . . D5 .", "F#3 C4 E4", "D2 A2"},
		{"Bb4 . D5 . E5 .", "Bb3 D4 F4 | Bb3 E4 G4", "G2 C3"},
		{"F5 . . . . .", "A3 D4 F4", "F2 C3"},
	},
}

var lounge = song{
	beat:  260 * time.Millisecond,
	leads: []voice{flute, vibes},
	keys:  guitar,
	comp:  []string{"..x...x."},
	bass:  "1..a..2.",
	drums: []drum{{hat, 1.4, 0.08, "xxxxxxxx"}, {kick, 0.8, 0.25, "X....x.."}, {snare, 1.3, 0.1, "..X...X."}},
	bars: []bar{
		{"F#4 . A4 . . D5 . C#5", "F#3 A3 C#4", "D2 A2"},
		{". . A4 . C#5 . . .", "E3 A3 C#4", "F#2 C#3"},
		{"B4 . D5 . . F#5 . E5", "F#3 B3 D4", "G2 D3"},
		{". . C#5 . E5 . . .", "G3 C#4 E4", "A1 E2"},
		{"D5 . . B4 . D5 . F#5", "A3 D4 F#4", "B1 F#2"},
		{"E5 . . . G#4 . B4 .", "G#3 D4 F#4", "E2 B2"},
		{"D5 . B4 . . G4 . A4", "F#3 B3 D4", "G2 D3"},
		{". . . . E5 . C#5 .", "G3 C#4 E4", "A1 E2"},
		{"F#4 . A4 . . D5 . C#5", "F#3 A3 C#4", "D2 A2"},
		{". . A4 . C#5 . E5 .", "E3 A3 C#4", "F#2 C#3"},
		{"F#5 . . D5 . B4 . D5", "F#3 B3 D4", "G2 D3"},
		{"E5 . . Bb4 . D5 . .", "E3 Bb3 D4", "G2 D3"},
		{"C#5 . A4 . . F#4 . A4", "E3 A3 C#4", "F#2 C#3"},
		{"D#5 . . . B4 . A4 .", "A3 D#4 F#4", "B1 F#2"},
		{"G4 . B4 . E5 . C#5 .", "G3 B3 D4 | G3 C#4 E4", "E2 A1"},
		{"D5 . . . . . A4 .", "F#3 A3 C#4", "D2 A2"},
	},
}

var playlist = []tune{compose(bossa), compose(waltz), compose(lounge)}

func (v voice) play(name string, gain float32) hit {
	semitone := strings.IndexByte("C D EF G A B", name[0])
	if strings.Contains(name, "#") {
		semitone++
	}
	if strings.Contains(name[1:], "b") {
		semitone--
	}
	offset := 12*int(name[len(name)-1]-'0'+1) + semitone - v.lowest
	if offset < 0 || offset > 24 {
		panic("lobby: " + v.sound + " cannot play " + name)
	}
	return hit{v.sound, v.volume * gain, float32(math.Pow(2, float64(offset-12)/12))}
}

func compose(s song) tune {
	size := len(s.bass)
	var steps [][]hit
	for _, lead := range s.leads {
		for index, bar := range s.bars {
			melody := strings.Fields(bar.melody)
			line := strings.Fields(bar.bass)
			early, late, _ := strings.Cut(bar.chord, "|")
			if late == "" {
				late = early
			}
			comp := s.comp[index%len(s.comp)]
			for step := range size {
				var now []hit
				if melody[step] != "." {
					now = append(now, lead.play(melody[step], 1))
				}
				if comp[step] == 'x' {
					chord := early
					if step >= size/2 {
						chord = late
					}
					for _, name := range strings.Fields(chord) {
						now = append(now, s.keys.play(name, 1))
					}
				}
				switch pick := s.bass[step]; {
				case pick >= '1' && pick <= '4':
					now = append(now, bass.play(line[pick-'1'], 1))
				case pick >= 'a' && pick <= 'd':
					now = append(now, bass.play(line[pick-'a'], 0.6))
				}
				for _, d := range s.drums {
					switch d.pattern[step] {
					case 'X':
						now = append(now, hit{d.sound, d.volume, d.pitch})
					case 'x':
						now = append(now, hit{d.sound, d.volume * 0.6, d.pitch})
					}
				}
				steps = append(steps, now)
			}
		}
	}
	return tune{s.beat, append(steps, make([][]hit, size)...)}
}

func (l *Lobby) music() {
	next := time.Now()
	for {
		for _, playing := range playlist {
			for _, hits := range playing.steps {
				next = next.Add(playing.beat)
				time.Sleep(time.Until(next))
				l.mu.Lock()
				for p := range l.players {
					var data []byte
					for _, h := range hits {
						data = append(data, soundPacket(h, p.at)...)
					}
					if len(data) > 0 {
						l.send(p, data)
					}
				}
				l.mu.Unlock()
			}
		}
	}
}
