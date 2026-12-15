"""The valley ensemble. Quiet felt-like piano, wind soloists and staggered bow changes."""
from production.score import Articulation, midi

BPM = 100   # one note of the stone demonstration per quarter
PIANO = Articulation(gate=1.03, release=1.08, width=.65, jitter_ms=12, low=36, high=6650)
HARP = Articulation(gate=.88, release=1.25, width=.6, jitter_ms=13, low=95, high=8100)
ZITHER = Articulation(gate=.78, release=.5, width=.64, jitter_ms=6, low=280, high=6100)
BOW = Articulation(gate=1.02, attack=.32, release=.53, bloom=.46, width=.79,
                   lead_ms=172, jitter_ms=22, low=70, high=8200)
CELLO = Articulation(gate=1.01, attack=.21, release=.48, bloom=.38, width=.6,
                     lead_ms=118, jitter_ms=15, low=43, high=7600)
WIND = Articulation(gate=.93, attack=.047, release=.105, bloom=.19, width=.46,
                    lead_ms=46, jitter_ms=8, low=164, high=10300)
PLUCK = Articulation(gate=.88, release=.33, width=.68, lead_ms=11, jitter_ms=10, low=56)
SHORT = Articulation(gate=.86, release=.16, width=.7, lead_ms=30, jitter_ms=9)
DRUM = Articulation(gate=1, release=.42, width=.71, jitter_ms=5, low=33, high=12600)

# Bass, interval above it and upper chord tones. Open voicings keep room for the melody.
VOICINGS = {
    "G":   "G2 D3 B3 D4 G4 A4",  "G6":  "G2 D3 B3 E4 G4 B4",
    "G/B": "B2 G3 B3 D4 G4 A4",  "D/F#":"F#2 D3 A3 D4 F#4 A4",
    "C":   "C3 G3 B3 D4 E4 G4",  "C6":  "C3 G3 A3 D4 E4 G4",
    "C/E": "E2 C3 G3 C4 E4 B4",  "Cm":  "C3 G3 Bb3 D4 Eb4 G4",
    "Am":  "A2 E3 G3 B3 C4 E4",  "A":   "A2 E3 A3 C#4 E4 G4",
    "Em":  "E2 B2 G3 D4 E4 B4",  "Em9": "E2 B2 G3 B3 F#4 G4",
    "Em/D":"D2 B2 E3 G3 B3 E4",  "Bm":  "B2 F#3 A3 D4 F#4 B4",
    "D":   "D2 A2 F#3 D4 E4 A4", "Ds":  "D2 A2 G3 C4 D4 G4",
    "D/C": "C3 A3 D4 E4 F#4 A4", "G/D": "D2 G2 B3 D4 G4 B4",
    "F":   "F2 C3 A3 C4 E4 G4",  "B":   "B2 F#3 A3 D#4 F#4 B4",
    "E":   "E2 B2 G#3 B3 E4 G#4","Bm/D":"D2 B2 F#3 A3 D4 F#4",
}


def chords(text):
    return [tuple(midi(x) for x in VOICINGS[symbol].split()) for symbol in text.split()]


def keys(song, stem):
    return song.part("Piano", "piano", stem, -2, -.08, -13, 0, PIANO, forte="piano_mf")


def harpist(song, stem):
    return song.part("Folk harp", "harp", stem, -5.6, .29, -12, 46, HARP)


def strings(song, stem):
    return (
        song.part("Cellos", "cello", stem, -6.4, .16, -8, 48, CELLO),
        song.part("Violas", "viola", stem, -8.7, -.24, -8.6, 48, BOW),
        song.part("Violins", "violin", stem, -9, -.38, -7.8, 48, BOW),
    )


def arc(part, bar, text, strength=68):
    """An explicitly voiced bow line. Each token spans a bar, or two divided bows."""
    for i, token in enumerate(text.split()):
        pitches = token.split("/")
        length = 4 // len(pitches)
        for j, pitch in enumerate(pitches):
            if pitch != "-":
                part.add(bar+i, j*length, pitch, length, strength + (0, 4, 1, -5)[i % 4]-3*j)


def ripples(part, bar, harmony, pattern, strength, octave=0):
    """One eighth per slot. Dots lift the hand. Odd eighths settle behind the beat."""
    for i, token in enumerate(pattern):
        if token != ".":
            accent = (5, -8, -2, -6, 2, -4, 0, -10)[i]
            part.add(bar, i/2, harmony[int(token)]+12*octave, .75 if i%2 else 1,
                     strength+accent, (0, 12, -5, 17, -2, 10, -4, 16)[i])


def roll(part, bar, beat, notes, strength, span=1, spread=26):
    for j, note in enumerate(notes):
        part.add(bar, beat, note, span, strength-2*j, j*spread)
