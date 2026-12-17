"""DAW and sheet-music interchange from the same nominal events as the performance."""
from collections import defaultdict
from itertools import groupby
from xml.etree import ElementTree as xml

import mido

from .score import NAMES, PPQ


def midi_file(song, path):
    file = mido.MidiFile(type=1, ticks_per_beat=PPQ, charset="utf-8")
    clock = file.add_track(song.title)
    clock.append(mido.MetaMessage("set_tempo", tempo=mido.bpm2tempo(song.bpm)))
    clock.append(mido.MetaMessage("time_signature", numerator=song.beats, denominator=4))
    cursor = 0
    for bar, label in sorted(song.sections.items()):
        t = (bar-1)*song.beats*PPQ
        clock.append(mido.MetaMessage("marker", text=label, time=t-cursor))
        cursor = t
    clock.append(mido.MetaMessage("end_of_track", time=song.length-cursor))
    channels = iter([*range(9), *range(10, 16)])
    for part in song.parts:
        ch = 9 if part.drum is not None else next(channels)
        track = file.add_track(part.name)
        if ch != 9:
            track.append(mido.Message("program_change", channel=ch, program=part.program))
        events = []
        for n in part.notes:
            key = n.key if part.drum is None else part.drum
            events.extend(((n.tick, n.velocity, key), (n.tick+n.length, 0, key)))
        cursor = 0
        for at, velocity, key in sorted(events):
            track.append(mido.Message("note_on" if velocity else "note_off", channel=ch,
                                      note=key, velocity=velocity, time=at-cursor))
            cursor = at
    file.save(path)


def tag(parent, name, text):
    xml.SubElement(parent, name).text = str(text)


def voices(notes):
    """Greedily separate overlapping parts within a stave. Preserve simultaneous chords."""
    lines = []
    ends = []
    key = lambda n: (n.tick, n.length)
    for (at, length), group in groupby(sorted(notes, key=key), key):
        voice = next((i for i, end in enumerate(ends) if end <= at), len(ends))
        if voice == len(ends):
            ends.append(0)
            lines.append([])
        ends[voice] = at+length
        lines[voice].append((at, at+length, sorted(n.key for n in group)))
    return lines


def write_note(bar, voice, keys, length, left=False, right=False):
    for i, pitch in enumerate(keys or [None]):
        note = xml.SubElement(bar, "note")
        if i:
            xml.SubElement(note, "chord")
        if pitch is None:
            xml.SubElement(note, "rest")
        else:
            p = xml.SubElement(note, "pitch")
            name = NAMES[pitch % 12]
            tag(p, "step", name[0])
            if len(name) == 2:
                tag(p, "alter", 1)
            tag(p, "octave", pitch//12-1)
        tag(note, "duration", length)
        ties = [kind for yes, kind in ((left, "stop"), (right, "start")) if yes]
        for kind in ties:
            xml.SubElement(note, "tie", type=kind)
        tag(note, "voice", voice)
        if ties:
            symbols = xml.SubElement(note, "notations")
            for kind in ties:
                xml.SubElement(symbols, "tied", type=kind)


def sheet(song, path):
    """MusicXML reduction for pitched players. MIDI retains percussion as well."""
    root = xml.Element("score-partwise", version="4.0")
    tag(xml.SubElement(root, "work"), "work-title", song.title)
    parts = xml.SubElement(root, "part-list")
    size = song.beats*PPQ
    for i, p in enumerate(song.parts):
        if p.drum is not None:
            continue
        ident = f"P{i+1}"
        tag(xml.SubElement(parts, "score-part", id=ident), "part-name", p.name)
        part = xml.SubElement(root, "part", id=ident)
        content = defaultdict(list)
        for voice, line in enumerate(voices(p.notes), 1):
            for left, right, keys in line:
                for j in range(left//size, (right-1)//size+1):
                    content[j, voice].append((left-j*size, right-j*size, keys))
        bass = sum(n.key for n in p.notes) < len(p.notes)*55
        for j in range(song.bars):
            bar = xml.SubElement(part, "measure", number=str(j+1))
            if j == 0:
                attr = xml.SubElement(bar, "attributes")
                tag(attr, "divisions", PPQ)
                meter = xml.SubElement(attr, "time")
                tag(meter, "beats", song.beats)
                tag(meter, "beat-type", 4)
                clef = xml.SubElement(attr, "clef")
                tag(clef, "sign", "F" if bass else "G")
                tag(clef, "line", 4 if bass else 2)
                xml.SubElement(bar, "sound", tempo=str(song.bpm))
            ids = sorted(v for (b, v) in content if b == j)
            for index, voice in enumerate(ids or [1]):
                if index:
                    tag(xml.SubElement(bar, "backup"), "duration", size)
                cursor = 0
                for start, end, keys in content[j, voice]:
                    if start > cursor:
                        write_note(bar, voice, [], start-cursor)
                    cursor = min(size, end)
                    write_note(bar, voice, keys, cursor-max(0, start), start<0, end>size)
                if cursor < size:
                    write_note(bar, voice, [], size-cursor)
    xml.indent(root)
    xml.ElementTree(root).write(path, encoding="utf-8", xml_declaration=True)
