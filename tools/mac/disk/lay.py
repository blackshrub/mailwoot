"""Writes the .DS_Store that tells Finder how the window of a disk looks: its size, its ground, and where the icons stand.
Finder would write it itself, but only for a script that may steer it, and macOS asks the person about that. Python is on every Mac that can sign.

usage: python3 lay.py /Volumes/Mailwoot BOOKMARK    with a bookmark of the ground in base64, as macOS makes it"""
import base64, os, plistlib, struct, sys

GROUND = ".ground/ground.tiff"
# The title bar belongs to the height.
WINDOW = "{{260, 160}, {660, 432}}"
PLACES = {"Mailwoot.app": (170, 196), "Applications": (490, 196)}
# Who lets Finder show hidden files does not see these in the picture.
HIDDEN = [".ground", ".VolumeIcon.icns", ".DS_Store", ".fseventsd", ".Trashes", ".background"]


def since_1904(seconds):
    return seconds + 2082844800


def alias(disk, file):
    """The older way to name a file, which Finder still reads. Apple's `Aliases.h` has the fields."""
    volume, folder, one = os.path.basename(disk), os.path.dirname(file), os.stat(file)
    born = [since_1904(getattr(state, "st_birthtime", state.st_mtime)) for state in (os.stat(disk), one)]
    name, inside = os.path.basename(file), os.path.relpath(file, disk)
    number = [value & 0xffffffff for value in (os.stat(folder).st_ino, one.st_ino)]
    out = struct.pack(">h28pI2shI64pII4s4shhI2s10s", 0, volume.encode(), int(born[0]), b"H+", 5, number[0], name.encode(), number[1], int(born[1]), b"", b"", -1, -1, 0, b"", b"")

    def part(tag, data):
        return struct.pack(">hh", tag, len(data)) + data + b"\0" * (len(data) & 1)

    def wide(text):
        return struct.pack(">h", len(text)) + text.encode("utf-16-be")

    out += part(0, os.path.basename(folder).encode())
    out += part(16, struct.pack(">Q", int(born[0] * 65536))) + part(17, struct.pack(">Q", int(born[1] * 65536)))
    out += part(1, struct.pack(">I", number[0])) + part(2, (volume + ":" + inside.replace("/", ":")).encode())
    out += part(14, wide(name)) + part(15, wide(volume)) + part(18, ("/" + inside).encode()) + part(19, disk.encode()) + struct.pack(">hh", -1, 0)
    return struct.pack(">4shh", b"", len(out) + 8, 2) + out


def record(name, what, data):
    return (name.lower(), what), struct.pack(">I", len(name)) + name.encode("utf-16-be") + what.encode() + data


def blob(data):
    return b"blob" + struct.pack(">I", len(data)) + data


def store(records):
    """One page of a tree, in a file that hands out blocks in powers of two."""
    records = [data for _, data in sorted(records)]
    page = struct.pack(">II", 0, len(records)) + b"".join(records)
    assert len(page) <= 4096
    at = lambda place, power: place | power
    root = struct.pack(">II", 3, 0) + struct.pack(">III", at(2048, 11), at(32, 5), at(4096, 12)) + bytes(4 * 253)
    root += struct.pack(">I", 1) + b"\x04DSDB" + struct.pack(">I", 1)
    for power in range(32):
        free = [] if power < 6 or power in (11, 12, 31) else [1 << power]
        root += struct.pack(">I", len(free)) + b"".join(struct.pack(">I", place) for place in free)
    out = bytearray(8192)
    out[0:32] = b"Bud1" + struct.pack(">III", 2048, 2048, 2048) + struct.pack(">IIII", 0x100C, 0x87, 0x200B, 0)
    out[32:52] = struct.pack(">IIIII", 2, 0, len(records), 1, 4096)
    out[2048:2048 + len(root)] = root
    out[4096:4096 + len(page)] = page
    return struct.pack(">I", 1) + bytes(out)


def main(disk, bookmark):
    plist = lambda data: blob(plistlib.dumps(data, fmt=plistlib.FMT_BINARY))
    look = {
        "viewOptionsVersion": 1, "backgroundType": 2, "backgroundColorRed": 1.0, "backgroundColorGreen": 1.0, "backgroundColorBlue": 1.0,
        "backgroundImageAlias": alias(disk, os.path.join(disk, GROUND)), "gridOffsetX": 0.0, "gridOffsetY": 0.0, "gridSpacing": 100.0, "arrangeBy": "none",
        "showIconPreview": False, "showItemInfo": False, "labelOnBottom": True, "textSize": 13.0, "iconSize": 128.0, "scrollPositionX": 0.0, "scrollPositionY": 0.0,
    }
    bars = {name: False for name in ("ShowStatusBar", "ContainerShowSidebar", "PreviewPaneVisibility", "ShowTabView", "ShowToolbar", "ShowPathbar", "ShowSidebar")}
    records = [
        record(".", "bwsp", plist({**bars, "WindowBounds": WINDOW, "SidebarWidth": 0})), record(".", "icvp", plist(look)),
        record(".", "icvl", b"type" + b"icnv"), record(".", "vSrn", b"long" + struct.pack(">I", 1)),
    ]
    if bookmark:
        records.append(record(".", "pBBk", blob(base64.b64decode(bookmark))))
    for name, (x, y) in {**PLACES, **{name: (x, 900) for x, name in enumerate(HIDDEN, 100)}}.items():
        records.append(record(name, "Iloc", blob(struct.pack(">IIII", x, y, 0xffffffff, 0xffff0000))))
    with open(os.path.join(disk, ".DS_Store"), "wb") as file:
        file.write(store(records))


if __name__ == "__main__":
    main(sys.argv[1].rstrip("/"), sys.argv[2] if len(sys.argv) > 2 else "")
