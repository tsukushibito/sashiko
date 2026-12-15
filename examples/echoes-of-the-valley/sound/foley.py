"""Leather, sand, seed pods, stone and the mass of the guardian."""
import numpy as np

from production.dsp import Layers, filter_audio, frames, modes, noise, sweep, time


def fragments(rng, length, count, pitch):
    """Little independently struck grains. Dense at heel strike, loose at the toe."""
    x = Layers(length)
    for _ in range(count):
        at = .003 + rng.random()**1.8 * length*.82
        decay = rng.uniform(.0009, .0045)
        hz = pitch*rng.uniform(.56, 1.83)
        t = time(.021)
        p = (.49*np.sin(2*np.pi*hz*t)+.27*np.sin(2*np.pi*hz*1.57*t)
             + rng.standard_normal(len(t))) * np.exp(-t/decay)
        x.layer(p, rng.uniform(-23, -9), at, rng.uniform(-.55, .55))
    return filter_audio(x.audio, 430, 7200)


def fabric(rng, length, turn):
    return noise(rng, length, 640, 4800,
                 [(0, 0), (turn*.68, .21), (turn, 1), (turn*1.33, .5), (length, 0)])


def sole(lib, surface, take):
    rng = np.random.default_rng(211+take)
    x = Layers(.57)
    side = .065 if take%2 else -.065
    # Alternate the recorded feet, not just the pan.
    index = take//2 + (take % 2)*3
    hard = surface == "rock"
    base = lib.sample("stone" if hard else "sand", index)
    grass = surface == "grass"
    x.layer(filter_audio(base, 90, 9900 if hard else 3600 if grass else 7100), -3,
            pan=side, width=.25, speed=rng.uniform(.92, 1.075)*(.88 if grass else 1))
    t = time(.22)
    heel = sweep([(0, 181), (.034, 86), (.17, 62)], .22)
    x.layer(heel*np.exp(-t/.038)*np.minimum(1, t/.004), -10 if hard else -8, .007, side)
    x.layer(fabric(rng, .25, .104), -21, .036, -side)
    if hard:
        x.layer(modes(390+take*13, [(1, 1, .032), (1.52, .34, .02)], .16), -16, .01)
        x.layer(fragments(rng, .13, 9, 1930), -23, .014)
    elif grass:
        for i in range(4):
            length = rng.uniform(.084, .19)
            high = rng.uniform(4600, 10800)
            blade = noise(rng, length, 1700, high, [(0, 0), (.026, .72), (.058, 1), (length, 0)])
            x.layer(blade, -16-i*2, .011+i*.038, (i-2)*.14)
        x.layer(fragments(rng, .22, 55, 2900), -17, .028)
    else:
        x.layer(fragments(rng, .26, 130, 1640), -9, .012)
        x.layer(lib.sample("stone", (index+2)%6), -15, .009, side, speed=1.13)
    y = x.finish(-14, -23, .63, .12, 65, 8800)
    # Equalise impact energy, leaving the natural variations in crest factor.
    return y * min(.54, .012/np.sqrt(np.mean(y[:frames(.2)]**2)))


def impact(lib, rng, heavy):
    x = Layers(2.6 if heavy else 1.2)
    x.layer(lib.sample("thunder", 1), -3, speed=.83 if heavy else 1.29)
    x.layer(lib.sample("stone", 2), -7, .008, .06, speed=.59)
    x.layer(fragments(rng, .45, 160, 860), -13, .022)
    x.layer(filter_audio(lib.sample("scrape", offset=.37, seconds=.91), 88, 2000),
            -14, .024, -.12, speed=.72)
    t = time(.8)
    x.layer(sweep([(0, 133), (.08, 62), (.8, 38)], .8)*np.exp(-t/.23), -4, .009)
    if heavy:
        x.layer(lib.sample("gong", seconds=2), -11, .065, speed=.72)
        for i in range(8):
            x.layer(lib.sample("stone", i, seconds=.14), -13-i*2, .14+.083*i,
                    rng.uniform(-.8, .8), speed=rng.uniform(.5, 1.6))
    return x.finish(-8 if heavy else -9, -10, 2.1 if heavy else .9, .33)


def action(lib):
    rng = np.random.default_rng(94181)
    for surface in ("grass", "grit", "rock"):
        for take in range(6):
            yield f"{surface}{take}", sole(lib, surface, take)

    for i in range(3):
        x = Layers(.81)
        x.layer(fabric(rng, .42, .13), -6, 0, -.25)
        x.layer(noise(rng, .46, 143, 1600, [(0, 0), (.09, .55), (.174, 1), (.46, 0)]), -3, .012, .2)
        x.layer(lib.sample("sand", i), -4, .257, .14, speed=.81+.05*i)
        x.layer(lib.sample("brush"), -22, .005, -.19, speed=1.43)
        yield f"dodge{i}", x.finish(-12, -18, .8)
    x = Layers(.58)
    x.layer(fabric(rng, .38, .105), -6)
    x.layer(lib.sample("sand", 2), -5, speed=1.26)
    yield "leap", x.finish(-18, -18, .8)
    x = Layers(.82)
    x.layer(lib.sample("stone", 3), -8, speed=.67)
    x.layer(lib.sample("sand", 4), -4, .032, speed=.91)
    x.layer(lib.sample("bdrum"), -6, .016, speed=1.35)
    x.layer(fabric(rng, .24, .101), -16, .06)
    yield "land", x.finish(-13, -18, .8)

    # Telegraph leads up to the 64-tick strike. The low scrape is audible in
    # headphones, the rising harmonic carries the cue on a small speaker.
    x = Layers(1.12)
    x.layer(lib.sample("loghi", 1), -4)
    x.layer(lib.sample("scrape", offset=.18, seconds=1.1), -8, speed=1.18)
    x.layer(filter_audio(lib.sample("bow", offset=.86, seconds=1.7), 300, 5600), -14, .16, speed=1.2)
    t = time(1.04)
    curve = [(0, 117), (.37, 129), (.86, 207), (1.04, 289)]
    v = sweep(curve, 1.04)
    amp = np.interp(t, [0, .04, .22, .74, .99, 1.04], [0, .73, .27, .61, 1, 0])
    overtone = sweep([(at, hz*3.04) for at, hz in curve], 1.04)
    x.layer((v+.32*overtone)*amp, -5)
    x.layer(modes(784, [(1, 1, .094), (2.15, .28, .07)], .32), -10, .68)
    yield "warning", x.finish(-9, -14, 1.2, .075)
    yield "strike", impact(lib, rng, True)
    yield "hurt", impact(lib, rng, False)

    x = Layers(3.9)
    x.layer(lib.sample("scrape", seconds=2.1), -6, speed=.61)
    x.layer(lib.sample("stone", 1), -8, .1, speed=.63)
    x.layer(lib.sample("stone", 3), -10, .37, speed=.52)
    x.layer(fragments(rng, 1.76, 132, 1070), -12, .14)
    x.layer(lib.sample("gong", seconds=3.5), -5, speed=.76)
    yield "passage", x.finish(-12, -12, 2.9, .9)
