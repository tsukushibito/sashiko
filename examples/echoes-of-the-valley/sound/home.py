"""灯を持ち帰る — the five stone pitches finally belong to the tune."""
from production.score import Song
from ensemble import BPM, WIND, arc, chords, harpist, keys, ripples, roll, strings


def home():
    s = Song("home", "灯を持ち帰る", 24, BPM, 685, room=3.65)
    s.sections = {1: "解ける", 5: "白い息", 9: "光の行列", 17: "焚き火", 21: "遠い鐘"}
    bus = "home"
    piano, harp = keys(s, bus), harpist(s, bus)
    cello, viola, violin = strings(s, bus)
    flute = s.part("Flute", "flute", bus, -3.8, -.23, -10, 73, WIND, forte="flute_vib")
    clay = s.part("Clay flute", "ocarina", bus, -4, .12, -11, 79, WIND)
    h = chords("""
        C G/B Am G/D
        C D/C Bm Em
        C D/C Bm E
        Am G/B Cm Ds
        G6 D/F# Em9 G/D
        C G/B Am Ds
    """)
    piano.play(1, """
        B4:1.5 G4:.5 D5 G4 | B4:2 - D4 |
        E4:1.5 A4:.5 G4 E4 | D4:3 -
    """, velocity=70)
    piano.play(5, "G4:2 - D4 | F#4:2 - E4 | D4:1.5 F#4:.5 B4 A4 | G4:2 -:2", velocity=55)
    piano.play(13, "C5:1.5@81 B4:.5 A4 E4 | G4:2@79 B4 D5 | Eb5:1.5@80 D5:.5 C5 G4 | A4:2 D5:2", velocity=75)
    piano.play(17, """
        B4:1.5 A4:.5 G4 E5 | D5:2 -:.5 A4:.5 F#4 |
        G4:1.5 E4:.5 D4 G4 | B3:2 - G3 |
        G4 E4 B3 D4 | B3:2 -:2 | E4:1.5 D4:.5 C4 A3 | D4:2 -:2
    """, velocity=59)
    for i, notes in enumerate(h, 1):
        v = (49, 57, 66, 63, 52, 45)[(i-1)//4]
        roll(piano, i, 0, notes[:2], v+5, 2, 75)
        if 5 <= i <= 16:
            roll(piano, i, 2, notes[2:5], v, 1.5, 48)
        if i <= 4 or i > 20:
            ripples(harp, i, notes, "...23.4.", v-7)
        else:
            ripples(harp, i, notes, ("1.32453.", "12.35432", "1.2.432.", "123.45.3")[i%4], v)
    arc(cello, 1, "C3 B2 A2 D3 C3 C3 B2 E3 C3 C3 B2 E2 A2 B2 C3 D3 G2 F#2 E2 D2 C3 B2 A2 D3", 64)
    arc(viola, 1, "G3 G3 E3 G3 E4 D4 D4 B3 E4 F#4 D4 B3 C4 D4 Eb4 C4 B3 A3 B3 G3 E4 D4 C4 A3", 67)
    arc(violin, 2, "D4 E4 G4 G4 A4 F#4 B4 B4 A4 A4 G#4 E4 G4 G4 A4 G4 A4 B4 G4 G4 D4 E4 D4", 70)
    clay.play(4, "-:3 D5", velocity=52)
    clay.play(5, """
        E5 G5:1.5 E5:.5 D5 | A5:2 F#5 E5 | D5 B4 D5:2 | G5:2 -:2 |
        B5:1.5 G5:.5 D6 G5 | A5:1.5 F#5:.5 D5 - |
        F#5 A5 B5 D6 | B5:2 G#5:2
    """, velocity=66)
    flute.play(9, """
        B4:1.5 G4:.5 D5 G4 | A4:1.5 D5:.5 F#5 - |
        D5 F#5 A5 F#5 | E5:2 B4 - |
        E5:1.5@84 G5:.5 A5 E5 | D5:2 G5:2 | Bb5:1.5@81 G5:.5 Eb5 D5 | E5:2 F#5:2 |
        G5:3 - | A5:2 F#5 - | B5:1.5 G5:.5 E5 D5 | B4:2 -:2
    """, velocity=67)
    clay.play(21, "B4 G4 D5 G4 | B4:3 -", velocity=43)
    return s
