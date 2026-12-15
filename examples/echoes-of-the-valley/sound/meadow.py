"""花の方角 — 56 bars. Hearth plays alone at camp. Petals enters without a restart."""
from production.score import Song
from ensemble import BPM, PLUCK, WIND, ZITHER, arc, chords, harpist, keys, ripples, roll, strings


def meadow():
    s = Song("meadow", "花の方角", 56, BPM, 731, room=3.25)
    s.sections = {1: "朝露", 5: "花の方角", 13: "尾根を越える", 21: "渇いた川",
                  29: "風を編む", 37: "もうひとつの道", 45: "見晴らし", 53: "ひと息"}
    h = chords("""
        G6 D/F# C G/B
        C G/B Am Em9 C G6 Am Ds
        G D/F# Em Em/D C Bm Am D
        Em9 Bm C G/B F C/E Am Ds
        C G/B Am Em9 C G6 A Ds
        Em C G D/F# Em9 C Bm B
        C D/C Bm Em Am G/B C Ds
        G6 D/F# C Ds
    """)
    piano = keys(s, "hearth")
    harp = harpist(s, "hearth")
    celli, viola, vln = strings(s, "hearth")
    # Give the player something to hum even when the soloists have left the scene.
    piano.play(1, """
        B4:1.5@73 A4:.5 G4 E5 | D5:2 -:.5 A4:.5 F#4 |
        G4:1.5 E4:.5 D4 G4 | B3:2 -:1.5 D4:.5
    """, velocity=56)
    piano.play(9, "G4 A4:.5 B4:.5 D5:2 | B4:1.5 A4:.5 G4 - | E4:1.5 G4:.5 A4 B4 | A4:3 -", velocity=61)
    piano.play(21, """
        - B4:.5 A4:.5 G4 F#4 | D4:2 - F#4 | E4:1.5 G4:.5 B4 D5 | A4:.5 G4:.5 D4:2 - |
        C5:1.5 G4:.5 A4 E5 | D5:2 C5 G4 | A4:2 G4 E4 | D4:2 -:2
    """, velocity=58)
    piano.play(37, """
        B4:1.5@80 D5:.5 E5 G5 | E5:1.5 D5:.5 B4 G4 |
        A4 B4:.5 D5:.5 B4:1.5 A4:.5 | F#4:2 - D4 |
        E4:.5 G4:.5 B4 E5:1.5 F#5:.5 | G5:2 E5 D5 | F#5:1.5 D5:.5 B4 A4 | F#4:2 D#4:1.5 -:.5
    """, velocity=67)
    piano.play(53, "B4:2 A4 G4 | D5:2 - F#4 | E4:3 - | D4:2 -:2", velocity=51)
    for i, notes in enumerate(h, 1):
        velocity = (47, 54, 51, 49, 53, 44, 40, 57, 56, 49, 57, 60, 54, 43)[(i-1)//4]
        if i not in (4, 12, 28, 44, 52, 56):
            piano.add(i, 0, notes[0], 2.5, velocity+4)
            piano.add(i, .5, notes[1], 1.5, velocity-6, 13)
        else:
            roll(piano, i, 0, notes[:3], velocity, 2.5, 62)
        if 5 <= i <= 20 or 29 <= i <= 36 or 45 <= i <= 52:
            if i not in (9, 10, 11, 12):
                roll(piano, i, 1.5, notes[2:5], velocity-7, 1.5, 31)
                if i % 2:
                    piano.add(i, 3, notes[3], .65, velocity-6)
        if i in (1, 3, 23, 25, 27, 53, 55):
            ripples(harp, i, notes, "..2..43.", velocity-4)
        if 4 <= i <= 20 or 29 <= i <= 52:
            pattern = ("1.3.4.3.", ".23.5.43", "1.3.45.3", "..2..4..")[i%4]
            if 29 <= i <= 36 or 45 <= i < 52:
                pattern = ("12354343", "1.345432", "12343453", "1.325.4.")[i%4]
            ripples(harp, i, notes, pattern, velocity+2)
    arc(celli, 1, "G2 - C3 B2 C3 B2 A2 E2 C3 G2 A2 D3", 52)
    arc(celli, 13, "G2 F#2 E2 D2 C3 B2 A2 D3 E3 B2 C3 B2 F2 E2 A2 D3", 62)
    arc(celli, 29, "C3 B2 A2 E3 C3 G2 A2 D3 E3 C3 G2 F#2 E2 C3 B2 B2", 65)
    arc(celli, 45, "C3 C3 B2 E3 A2 B2 C3 D3 G2 - C3 -", 59)
    arc(viola, 3, "G3 G3 E4 D4 C4 B3 G3 B3 C4 C4/A3", 54)
    arc(viola, 13, "B3 A3 B3 D4 E4 D4 C4 A3 - - G3 D4 C4 G3 E4 C4", 61)
    arc(viola, 29, "E4 D4 C4 B3 G3 B3 C#4 C4 G3 G3 B3 A3 B3 C4 D4 D#4", 67)
    arc(viola, 45, "G3 A3 A3 G3 E4 D4 E4 C4/D4 B3 A3 G3 -", 64)
    arc(vln, 7, "E4 F#4 G4 E4 E4 D4", 48)
    arc(vln, 13, "G4 A4 B4 G4 G4 F#4 E4 F#4 - - - - E4 G4 A4 G4", 57)
    arc(vln, 29, "B4 G4 E4 F#4 G4 A4 E4 D4 E4 G4 D4 F#4 G4 B4 F#4 A4/F#4", 66)
    arc(vln, 45, "E5 D5 A4 B4 G4 F#4 G4 A4 G4 F#4 E4 -", 64)

    flute = s.part("Flute", "flute", "petals", -1.7, -.16, -12, 73, WIND, forte="flute_vib")
    reed = s.part("Clarinet", "clarinet", "petals", -4.3, .13, -12, 71, WIND)
    zither = s.part("Dan tranh", "zither", "petals", -9, .4, -9, 107, ZITHER)
    pizz = s.part("Pizzicato", "pizz", "petals", -5, .19, -10, 45, PLUCK)
    flute.play(4, "-:3 D5:.5 E5:.5", velocity=53)
    flute.play(5, """
        G5:1.5@82 E5:.5 D5 B4 | A4:.5 G4:.5 D5:2 - |
        -:.5 E5:.5 G5 A5:.5 G5:.5 E5 | F#5:2@77 D5 - |
        E5:2 B4 G4 | A4 B4:.5 D5:.5 E5:1.5 -:.5 |
        C5:1.5 B4:.5 A4 E4 | D4:2 -:2
    """, velocity=67)
    reed.play(12, "-:3 A3:.5 D4:.5", velocity=58)
    reed.play(13, """
        G4:1.5 B4:.5 D5 B4 | A4:1.5 F#4:.5 D4 - |
        E4 G4:.5 A4:.5 B4:2 | G4 D4:2 - |
        E4 G4 D5:1.5 E5:.5 | F#5:1.5 D5:.5 B4 - |
        C5 B4:.5 G4:.5 A4 E4 | F#4:2 -:2
    """, velocity=72)
    flute.play(17, "-:2 G5:2 | F#5:2 -:2 | E5:3 - | D5:2 -:2", velocity=51)
    reed.play(25, "-:2 C4 E4 | G4:1.5 E4:.5 C4 - | E4 G4 B4:2 | A4:2 -:2", velocity=57)
    flute.play(28, "-:2 D5 E5", velocity=64)
    flute.play(29, """
        G5:1.5@87 E5:.5 D5 B4 | A4:.5 G4:.5 D5:1.5 -:.5 B4 |
        C5:.5 E5:.5 G5 A5:1.5 G5:.5 | F#5 D5 B4 - |
        E5:.5 G5:.5 B5:1.5 A5:.5 G5 | E5 D5 B4:1.5 -:.5 |
        C#5 E5 B5:1.5 A5:.5 | G5:2 D5 -
    """, velocity=73)
    reed.play(33, "G4:2 E4 G4 | D4:2 -:2 | E4:2 A4:2 | D4:2 -:2", velocity=62)
    reed.play(39, "-:2 G4 B4 | A4:2 -:2 | G4 F#4 E4 B3 | C4:3 - | B3:2 D4 F#4 | A4:2 F#4 -", velocity=53)
    flute.play(45, """
        B5:1.5@87 G5:.5 E5 D5 | A5:1.5 F#5:.5 D5 - |
        D5 B4 D5 F#5 | G5:2 B4 - |
        E5:1.5 C5:.5 B4 A4 | G4 D5 B4:2 | G4:.5 A4:.5 B4 D5 E5 | D5:3 -
    """, velocity=71)
    for bar in (6, 10, 14, 18, 22, 24, 26, 30, 32, 34, 38, 42, 46, 48, 50, 54):
        ripples(zither, bar, h[bar-1], "...3.24." if bar%4 else "..2..43.", 52, 1)
    for bar in (*range(13, 21), *range(29, 37), *range(45, 53)):
        pizz.add(bar, 0, h[bar-1][0], .75, 64)
        if bar%4:
            pizz.add(bar, 2.5, h[bar-1][1], .5, 48)
    return s
