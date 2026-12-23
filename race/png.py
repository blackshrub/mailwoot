# A picture of one colour, with a size and a colour that belong to its name.
import base64, struct, zlib
def picture(name):
    k = zlib.crc32(name.encode()); w, h = (40, 120, 300, 600, 900, 1200)[k % 6], (30, 60, 100, 200, 400)[k // 6 % 5]
    part = lambda kind, data: struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data))
    rows = (b'\0' + bytes([k >> 8 & 127 | 64, k >> 16 & 127 | 96, k >> 24 & 127 | 64]) * w) * h
    return 'data:image/png;base64,' + base64.b64encode(b'\x89PNG\r\n\x1a\n' + part(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0)) + part(b'IDAT', zlib.compress(rows, 9)) + part(b'IEND', b'')).decode()
