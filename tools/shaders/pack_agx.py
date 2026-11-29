"""Pack Blender 4.5's AgX Base sRGB .cube for a project's camera display recipe."""
import argparse
import hashlib
from pathlib import Path
import struct

SOURCE_SHA256 = "e707a36f3e90ee79bc342332febf91334c02ce3974cac700ece00ca9d4507491"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cube", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    data = args.cube.read_bytes().replace(b"\r\n", b"\n")
    if hashlib.sha256(data).hexdigest() != SOURCE_SHA256:
        parser.error("expected Blender 4.5 AgX_Base_sRGB.cube")
    _, rows = data.split(b"LUT_3D_SIZE 57\n")
    packed = b"".join(struct.pack("<4e", *map(float, row.split()), 1.0)
                      for row in rows.splitlines() if row.strip())
    if len(packed) != 57**3 * 8:
        parser.error("unexpected LUT extent")
    args.output.write_bytes(packed)


if __name__ == "__main__":
    main()
