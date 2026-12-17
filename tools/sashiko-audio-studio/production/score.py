"""Performance-independent notation. Beats are quarter notes, bar numbers start at 1."""
from dataclasses import dataclass, field, replace
from fractions import Fraction
import re

PPQ = 480
NAMES = "C C# D D# E F F# G G# A A# B".split()


def midi(note):
    if isinstance(note, int):
        n = note
    else:
        m = re.fullmatch(r"([A-G])([b#]?)(-?\d)", note)
        if not m:
            raise ValueError(f"bad note: {note}")
        n = 12*(int(m[3])+1) + NAMES.index(m[1]) + {"": 0, "#": 1, "b": -1}[m[2]]
    if not 0 <= n <= 127:
        raise ValueError(f"out of MIDI range: {note}")
    return n


def ticks(beats):
    value = Fraction(str(beats)) * PPQ
    if value.denominator != 1:
        raise ValueError(f"not representable at {PPQ} ppq: {beats}")
    return int(value)


@dataclass(frozen=True)
class Note:
    tick: int
    length: int
    key: int
    velocity: int
    # Performance inflections stay out of the written rhythm.
    delay_ms: float = 0

    def __post_init__(self):
        if self.length <= 0 or self.tick < 0 or not 1 <= self.velocity <= 127:
            raise ValueError(f"invalid note: {self}")
        midi(self.key)


@dataclass(frozen=True)
class Phrase:
    notes: tuple[Note, ...]
    length: int

    def transpose(self, steps):
        return Phrase(tuple(replace(n, key=n.key+steps) for n in self.notes), self.length)

    def invert(self, pivot):
        return Phrase(tuple(replace(n, key=2*midi(pivot)-n.key) for n in self.notes), self.length)

    def reverse(self):
        return Phrase(tuple(replace(n, tick=self.length-n.tick-n.length)
                            for n in reversed(self.notes)), self.length)

    def stretch(self, factor):
        if factor <= 0:
            raise ValueError("positive duration factor required")

        def scale(t):
            return ticks(Fraction(t, PPQ)*Fraction(str(factor)))

        return Phrase(tuple(replace(n, tick=scale(n.tick), length=scale(n.length))
                            for n in self.notes), scale(self.length))


def melody(text, velocity=72, beats=4):
    """D4:1/2 E4:1/2@76 -:1 G4+B4:2. Check complete bars when '|' is used."""
    bars = text.strip().strip("|").split("|")
    notes = []
    cursor = 0
    for bar in bars:
        begin = cursor
        for word in bar.split():
            token, _, strength = word.partition("@")
            chord, _, duration = token.partition(":")
            length = ticks(duration or 1)
            if length <= 0:
                raise ValueError("nonpositive duration")
            if chord != "-":
                for pitch in chord.split("+"):
                    notes.append(Note(cursor, length, midi(pitch), int(strength or velocity)))
            cursor += length
        if len(bars) > 1 and cursor - begin != beats*PPQ:
            raise ValueError(f"expected {beats} beats in {bar!r}, got {(cursor-begin)/PPQ}")
    return Phrase(tuple(notes), cursor)


@dataclass(frozen=True)
class Articulation:
    gate: float = 1
    attack: float = .002
    release: float = .4
    bloom: float = 0
    width: float = .75
    lead_ms: float = 0
    jitter_ms: float = 8
    low: int = 45
    high: int = 14600


@dataclass
class Part:
    name: str
    patch: str
    stem: str
    level: float
    pan: float
    send: float
    program: int
    articulation: Articulation
    beats: int
    notes: list[Note] = field(default_factory=list)
    # Optional high-velocity layer and/or a GM percussion note for export.
    forte: str | None = None
    drum: int | None = None

    def start(self, bar, beat):
        if bar < 1 or not 0 <= beat < self.beats:
            raise ValueError(f"invalid bar/beat: {bar}, {beat}")
        return (bar-1)*self.beats*PPQ + ticks(beat)

    def add(self, bar, beat, pitch, length=1, velocity=72, delay_ms=0):
        self.notes.append(Note(self.start(bar, beat), ticks(length), midi(pitch), velocity, delay_ms))

    def play(self, bar, phrase, *, beat=0, velocity=72, shift=0):
        if isinstance(phrase, str):
            phrase = melody(phrase, velocity, self.beats)
        start = self.start(bar, beat)
        self.notes.extend(replace(n, tick=start+n.tick, key=n.key+shift) for n in phrase.notes)


@dataclass
class Song:
    name: str
    title: str
    bars: int
    bpm: int
    seed: int
    beats: int = 4
    room: float = 2.7
    parts: list[Part] = field(default_factory=list)
    sections: dict[int, str] = field(default_factory=dict)

    @property
    def length(self):
        return self.bars*self.beats*PPQ

    def seconds(self, tick):
        return tick*60/(self.bpm*PPQ)

    def part(self, name, patch, stem, level=0, pan=0, send=-10, program=0,
             articulation=Articulation(), **options):
        if any(p.name == name for p in self.parts):
            raise ValueError(f"duplicate part: {name}")
        part = Part(name, patch, stem, level, pan, send, program, articulation,
                    self.beats, **options)
        self.parts.append(part)
        return part

    def check(self):
        if not self.parts or self.bpm <= 0 or self.bars <= 0 or self.beats <= 0:
            raise ValueError("invalid score")
        if len({p.name for p in self.parts if p.drum is None}) > 15:
            raise ValueError("MIDI export supports up to 15 pitched parts")
        if any(not 1 <= bar <= self.bars for bar in self.sections):
            raise ValueError("section outside the score")
        if not self.name.isidentifier() or any(not p.stem.isidentifier() for p in self.parts):
            raise ValueError("score and stem names must be identifiers")
        for part in self.parts:
            if not part.notes or any(n.tick+n.length > self.length for n in part.notes):
                raise ValueError(f"empty or overlong part: {part.name}")
