"""Ritual sounds use the same stone, transformed by touch, air, distance and scale."""
import numpy as np

from production.dsp import Layers, edges, filter_audio, frames, modes, noise, seamless, time
from production.score import midi
from foley import action


def hz(key):
    return 440 * 2**((midi(key)-69)/12)


def glass(pitch, life=1):
    return modes(hz(pitch), [(1, 1, .41*life), (2.005, .37, .3*life), (2.75, .087, .11*life),
                             (3.99, .15, .17*life), (6.223, .038, .057*life)], 1.86*life, .003)


def lithophone(lib, i):
    pitch = ("G4", "B4", "D5")[i]
    x = Layers(2.13)
    x.layer(filter_audio(lib.sample("tap"), 430, 8900), -12, speed=.62+.048*i)
    x.layer(filter_audio(lib.sample("stone", i, seconds=.11), 720, 7600), -14, .003)
    x.layer(glass(pitch, .83), -2, .003)
    x.layer(modes(hz(pitch), [(.503, .74, .112), (1.43, .36, .06), (2.382, .2, .08)],
                  .52), -13, .006)
    x.layer(glass(pitch, .52), -25, .177, -.47)
    x.layer(glass(pitch, .5), -29, .289, .58)
    return x.finish((-9.8, -12, -9.8)[i], -14, 2.25, .32)


def arpeggio(lib, notes, delay, length, level, width=.3):
    x = Layers(length)
    for i, pitch in enumerate(notes.split()):
        pan = width * (-1)**i
        x.layer(glass(pitch, 1.12), -7-i*.47, delay*i, pan)
        pluck = lib.note("harp", midi(pitch))
        x.layer(edges(pluck[:frames(1.9)].copy(), .003, .43), -6, delay*i+.013, -pan)
    x.layer(lib.sample("chime", offset=.98, seconds=1.6), -19, .016, .35, speed=1.22)
    return x.finish(level, -10, 2.65, min(.58, length*.33))


def ritual(lib):
    rng = np.random.default_rng(7966)
    for i in range(3):
        yield f"stone{i}", lithophone(lib, i)
    for i in range(2):
        x = Layers(3.7)
        x.layer(noise(rng, .65, 230, 3570, [(0, 0), (.057, 1), (.31, .17), (.65, 0)]), -19)
        for j, pitch in enumerate(("D4", "A4", "D5", "B5")):
            p = glass(pitch, 1.5)
            x.layer(p, -4-j*2, j*.04, j*.18-.28)
            x.layer(p, -18-j*2, j*.04+.243, .53-j*.25)
        sheen = lib.sample("bow", offset=2.6+i*.7, seconds=1.6)
        x.layer(edges(sheen, .24, .86), -24, .12, speed=1.19)
        x.layer(lib.sample("bdrum", i), -11, speed=1.2)
        yield f"echo{i}", x.finish(-12, -9, 3.1, .58)
    yield "award", arpeggio(lib, "D5 G5 B5 A5", .093, 2.34, -13)
    yield "seal", arpeggio(lib, "B4 D5 B5", .112, 2.26, -11)
    yield "release", arpeggio(lib, "E4 B4 G5 D6 B5", .175, 3.55, -10)
    yield "relic", arpeggio(lib, "G4 B4 D5 E5 A5 G5", .12, 2.95, -12)
    yield "finale", arpeggio(lib, "B4 G4 D5 G4 B4 D5 G5 A5 B5 D6", .3, 6.8, -12)
    x = Layers(1.34)
    x.layer(lib.sample("loglo", 1), -3, speed=.7)
    x.layer(modes(196, [(1, 1, .14), (1.505, .3, .08)], .64), -6)
    x.layer(glass("D3", .27), -7, .135)
    yield "miss", x.finish(-14, -14, 1.23)
    for name, pitches in (("move", ["B5"]), ("enter", ["G5", "D6"]), ("back", ["D5", "B4"])):
        x = Layers(.54 if name == "move" else .86)
        x.layer(lib.sample("loghi", seconds=.19), -7, speed=1.47)
        for j, p in enumerate(pitches):
            x.layer(glass(p, .16 if name == "move" else .29), -6, .064*j)
        yield name, x.finish(-21 if name == "move" else -17, -18, .74, .12)


def wind(lib):
    """A slow bed independent of map streaming. A pair of distant birds crosses the image."""
    rng = np.random.default_rng(1121)
    length, overlap = 38, 3
    x = Layers(length+overlap)
    t = time(length+overlap)
    for j, (low, high, level, pan) in enumerate(((91, 420, -3, 0), (360, 1370, -6, .48),
                                                  (2300, 8600, -17, -.57), (450, 6100, -14, -.77),
                                                  (2500, 9200, -22, .82))):
        env = .32+.68*np.sin(t*(.19+.064*j)+j*.7)**2
        air = filter_audio(rng.normal(size=len(t)), low, high)
        x.layer(air*env, level, pan=pan)
    x.audio = seamless(x.audio, overlap)
    for pos, offset, pan, gain in ((2.4, 271.3, -.38, -9), (13.9, 252.5, .35, -16),
                                   (20.8, 39.2, .18, -11), (31.2, 275, -.22, -15)):
        birds = lib.sample("birds", offset=offset, seconds=5)
        x.layer(edges(filter_audio(birds, 1300, 11000, 4), .75, 1.3), gain, pos, pan)
    # The overlap already matches phase and level. Do not fade out at the seam.
    return x.audio * (.037/np.abs(x.audio).max())


def effects(lib):
    yield from action(lib)
    yield from ritual(lib)
    yield "wind", wind(lib)
