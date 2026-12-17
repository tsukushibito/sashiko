"""Pack Blender 4.5's AgX Base sRGB .cube for a project's camera display recipe."""
import argparse
import hashlib
import os
from pathlib import Path
import struct
from urllib.request import urlopen

SOURCE_SHA256 = "e707a36f3e90ee79bc342332febf91334c02ce3974cac700ece00ca9d4507491"
SOURCE_URL = "https://raw.githubusercontent.com/blender/blender/v4.5.0/release/datafiles/colormanagement/luts/AgX_Base_sRGB.cube"


def prepare_display(package):
    source = os.environ.get("SASHIKO_AGX_CUBE")
    if source:
        data = Path(source).read_bytes()
    else:
        with urlopen(SOURCE_URL, timeout=60) as response:
            data = response.read()
    pack(data, package / "agx-base.rgba16f")
    (package / "display.json").write_text('{"curve":"agx","compensation_ev":0}\n', encoding="utf8")


def pack(data, output):
    data = data.replace(b"\r\n", b"\n")
    if hashlib.sha256(data).hexdigest() != SOURCE_SHA256:
        raise ValueError("expected Blender 4.5 AgX_Base_sRGB.cube")
    _, rows = data.split(b"LUT_3D_SIZE 57\n")
    packed = b"".join(struct.pack("<4e", *map(float, row.split()), 1.0)
                      for row in rows.splitlines() if row.strip())
    if len(packed) != 57**3 * 8:
        raise ValueError("unexpected LUT extent")
    output.write_bytes(packed)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--package", type=Path, help="prepare an AgX automatic exposure display package")
    parser.add_argument("files", nargs="*", type=Path, metavar="PATH")
    args = parser.parse_args()
    if args.package is not None and not args.files:
        prepare_display(args.package)
    elif args.package is None and len(args.files) == 2:
        cube, output = args.files
        pack(cube.read_bytes(), output)
    else:
        parser.error("provide CUBE OUTPUT or --package DIRECTORY")


if __name__ == "__main__":
    main()
