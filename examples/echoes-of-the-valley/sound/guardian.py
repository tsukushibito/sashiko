"""石脈 — the stones' pitches in augmentation, then a contracting pulse."""
from production.score import Articulation, Song
from ensemble import BPM, CELLO, DRUM, SHORT, ZITHER, arc, chords, ripples, strings


def guardian():
    s = Song("guardian", "石脈", 20, BPM, 131, room=2.18)
    s.sections = {1: "目覚め", 5: "赤い閃光", 9: "亀裂", 13: "石の巨人", 17: "息を潜めて"}
    bus = "guardian"
    h = chords("""
        Em C Am B
        Em Em/D C B
        F Am C B
        Em C Am D
        Em9 C F B
    """)
    drums = s.part("Granite", "bdrum", bus, 4.8, .04, -12, 0, DRUM, drum=36, forte="thunder")
    wood = s.part("Hollow wood", "loglo", bus, -3, -.32, -11, 0, DRUM, drum=77)
    skin = s.part("Skin", "tumba", bus, -.4, .29, -12, 0, DRUM, drum=64)
    gong = s.part("Gong", "gong", bus, -6, -.05, -9, 0, DRUM, drum=52)
    cym = s.part("Bronze", "crash", bus, -11, .22, -8, 0, DRUM, drum=49)
    low = s.part("Cello spiccato", "spicc", bus, -1, .19, -12, 48, SHORT)
    high = s.part("Violin spiccato", "spicv", bus, -5, -.29, -11, 48, SHORT)
    zither = s.part("Dan tranh", "zither", bus, -5, .33, -12, 107, ZITHER)
    horn = s.part("Horn", "horn", bus, -1.9, -.13, -11, 60, CELLO)
    trem = s.part("Tremolo", "trem", bus, -7, .25, -9, 44,
                  Articulation(attack=.27, release=.41, bloom=.7, lead_ms=113, low=180))
    cello, viola, violins = strings(s, bus)
    for bar, notes in enumerate(h, 1):
        # Three + three + two. Withdraw individual accents before the next cycle.
        accent = (5, 0, 4, -3)[(bar-1)%4]
        if bar < 17:
            for j, step in enumerate("01021012" if bar % 4 else "0.21.012"):
                if step != ".":
                    v = (96, 55, 67, 87, 60, 69, 90, 58)[j]+accent
                    if bar not in (9, 10) or j in (0, 3, 6):
                        low.add(bar, j*.5, notes[int(step)], .5, v)
                    if 5 <= bar <= 16 and j in (0, 3, 6):
                        high.add(bar, j*.5, notes[int(step)+2]+12, .5, v-5)
            for j in ((0, 3, 6) if bar%4 != 0 else (0, 4, 6, 7)):
                drums.add(bar, j/2, 60, .75, (92 if j == 0 else 72)+accent)
            if bar >= 3:
                for j in ((2, 5, 7) if bar%2 else (2, 3, 7)):
                    wood.add(bar, j/2, 60, .5, 62+accent, -8)
                for j in ((1, 4, 5, 7) if bar%2 else (1, 4, 6)):
                    skin.add(bar, j/2, 60, .5, 77+accent, 14)
        elif bar != 20:
            drums.add(bar, 0, 60, 1, 73)
            low.add(bar, 0, notes[0], .5, 92)
            low.add(bar, 1.5, notes[1], .5, 65)
        if bar in (2, 4, 6, 8, 10, 12, 14, 16, 19):
            ripples(zither, bar, notes, ".2.43.2." if bar%4 else "24.34.52", 64, 1)
        if bar in (4, 8, 12, 16, 20):
            for j, v in enumerate((44, 55, 64, 81)):
                skin.add(bar, 3+j/4, 60, .25, v)
        if bar in (8, 16):
            for j in range(4):
                wood.add(bar, 1+j/4, 60, .25, 52+7*j)
            drums.add(bar, 3.75, 60, .25, 61)
    for bar in (1, 9, 13):
        gong.add(bar, 0, 60, 6, 89)
    for bar in (5, 13, 17):
        cym.add(bar, 0, 60, 4, 77)
    arc(cello, 1, "E2 C3 A2 B2 E2 D2 C3 B2 F2 A2 C3 B2 E2 C3 A2 D3 E2 C3 F2 B2", 88)
    arc(viola, 1, "G3 E3 E3 F#3 G3 B3 C4 D#4 A3 C4 E4 F#4 G3 G3 E3 F#3 B3 C4 A3 A3", 83)
    arc(violins, 1, "B4 G4 E4 D#4 B4 G4 E4 F#4 A4 E5 G5 F#5 E5 D5 C5 A4 G4 E4 F4 F#4", 76)
    arc(trem, 3, "C5 B4 E5 D5 G5 F#5 A5 E5 C5 B4 E5 G5 A5 F#5 - - C5 B4", 76)
    horn.play(1, """
        B3:1.5 G3:.5 D4:2 | G3 B3:2 - | A3 C4 E4:2 | D#4:2 B3 - |
        E4:1.5 D4:.5 B3 G3 | A3 B3 E4 - | G4:1.5 E4:.5 D4 B3 | D#4:2 F#4:2
    """, velocity=84)
    horn.play(10, "-:2 C4 B3 | G3:2 E3 C3 | F#3:2 A3 B3", velocity=74)
    horn.play(13, """
        B3 G3 D4:2 | G3 B3 E4:2 | C4 E4 A4 G4 | F#4:2 D4 - |
        B3:2 -:2 | -:4 | C4:2 -:2 | B3:3 -
    """, velocity=90)
    return s
