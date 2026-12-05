"""Generates the FormForge icons (PNG sizes + a multi-size .ico) with no
third-party dependencies. Run from the project root:  python tools/make_icons.py
The badge: an orange spur gear with a blue robot-arm link pivoting on it, on a dark tile."""

import math
import os
import struct
import zlib

S = 256


def png_bytes(w, h, rgba):
    raw = b"".join(b"\x00" + bytes(rgba[y * w * 4:(y + 1) * w * 4]) for y in range(h))

    def chunk(tag, data):
        c = struct.pack(">I", len(data)) + tag + data
        return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def sd_round_rect(px, py, x0, y0, x1, y1, r):
    cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
    hx, hy = (x1 - x0) / 2 - r, (y1 - y0) / 2 - r
    qx, qy = abs(px - cx) - hx, abs(py - cy) - hy
    return math.hypot(max(qx, 0), max(qy, 0)) + min(max(qx, qy), 0) - r


def sd_segment(px, py, ax, ay, bx, by, r):
    pax, pay, bax, bay = px - ax, py - ay, bx - ax, by - ay
    h = max(0.0, min(1.0, (pax * bax + pay * bay) / (bax * bax + bay * bay)))
    return math.hypot(pax - bax * h, pay - bay * h) - r


def sd_gear(px, py, cx, cy, r_root, h, teeth):
    """Approximate distance to a spur gear outline (radial distance, good enough for anti-aliasing)."""
    dx, dy = px - cx, py - cy
    r = math.hypot(dx, dy)
    ph = (math.atan2(dy, dx) / (2 * math.pi) * teeth) % 1.0
    # trapezoid teeth: flat top 30%, flanks 20% each
    if ph < 0.15 or ph > 0.85:
        k = 0.0
    elif 0.35 <= ph <= 0.65:
        k = 1.0
    elif ph < 0.35:
        k = (ph - 0.15) / 0.2
    else:
        k = (0.85 - ph) / 0.2
    return r - (r_root + h * k)


GEAR = (104, 150, 64, 18, 10)
LINK = ((104, 150), (196, 62))


def layers(px, py):
    """Yield (signed distance, rgb) for each shape back to front."""
    t = py / S
    bg = (int(40 - 12 * t), int(46 - 12 * t), int(58 - 12 * t))
    yield sd_round_rect(px, py, 6, 6, 250, 250, 46), bg
    cx, cy, rr, h, z = GEAR
    yield sd_gear(px, py, cx, cy, rr, h, z) - 3, (18, 20, 24)
    yield sd_gear(px, py, cx, cy, rr, h, z), (240, 140, 40)
    yield math.hypot(px - cx, py - cy) - 30, (205, 110, 25)
    # the robot link over the gear
    (ax, ay), (bx, by) = LINK
    yield sd_segment(px, py, ax, ay, bx, by, 25), (18, 20, 24)
    yield sd_segment(px, py, ax, ay, bx, by, 21), (90, 165, 245)
    for (hx, hy) in LINK:
        yield math.hypot(px - hx, py - hy) - 9, bg
    # a lightening hole in the middle of the link
    yield math.hypot(px - (ax + bx) / 2, py - (ay + by) / 2) - 6, (60, 120, 190)


def render():
    img = bytearray(S * S * 4)
    for y in range(S):
        for x in range(S):
            px, py = x + 0.5, y + 0.5
            r = g = b = a = 0.0
            for d, (cr, cg, cb) in layers(px, py):
                cov = max(0.0, min(1.0, 0.5 - d))
                if cov <= 0:
                    continue
                # "over" compositing, premultiplied
                r = cr / 255 * cov + r * (1 - cov)
                g = cg / 255 * cov + g * (1 - cov)
                b = cb / 255 * cov + b * (1 - cov)
                a = cov + a * (1 - cov)
            i = (y * S + x) * 4
            if a > 0:
                img[i:i + 4] = bytes([round(r / a * 255), round(g / a * 255), round(b / a * 255), round(a * 255)])
    return img


def downscale(img, n):
    f = S // n
    out = bytearray(n * n * 4)
    for y in range(n):
        for x in range(n):
            acc = [0, 0, 0, 0]
            for yy in range(y * f, y * f + f):
                for xx in range(x * f, x * f + f):
                    i = (yy * S + xx) * 4
                    al = img[i + 3]
                    for c in range(3):
                        acc[c] += img[i + c] * al
                    acc[3] += al
            o = (y * n + x) * 4
            if acc[3]:
                out[o:o + 4] = bytes([acc[0] // acc[3], acc[1] // acc[3], acc[2] // acc[3], acc[3] // (f * f)])
    return out


def main():
    out_dir = os.path.join("assets", "icons")
    os.makedirs(out_dir, exist_ok=True)
    big = render()
    pngs = {}
    for n in [256, 64, 48, 32, 16]:
        data = png_bytes(n, n, big if n == S else downscale(big, n))
        pngs[n] = data
        with open(os.path.join(out_dir, f"formforge-{n}.png"), "wb") as f:
            f.write(data)
    sizes = [16, 32, 48, 64, 256]
    header = struct.pack("<HHH", 0, 1, len(sizes))
    offset = 6 + 16 * len(sizes)
    entries, blobs = b"", b""
    for n in sizes:
        d = pngs[n]
        entries += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(d), offset)
        offset += len(d)
        blobs += d
    with open(os.path.join(out_dir, "formforge.ico"), "wb") as f:
        f.write(header + entries + blobs)
    print("icons written to", out_dir)


if __name__ == "__main__":
    main()
