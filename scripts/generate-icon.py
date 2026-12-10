"""Render the Azimuth compass/azimuth emblem as a 1024x1024 RGBA PNG (no deps).

Usage:
    python3 scripts/generate-icon.py /tmp/azimuth-icon.png
    pnpm --dir apps/desktop tauri icon /tmp/azimuth-icon.png -o src-tauri/icons
"""
import math, struct, sys, zlib

N = 1024
C = N / 2

def clamp(x, a=0.0, b=1.0):
    return a if x < a else b if x > b else x

def cov(sd):  # signed distance (px) -> coverage, 1px AA
    return clamp(0.5 - sd)

def sd_round_rect(x, y, cx, cy, hw, hh, r):
    qx = abs(x - cx) - (hw - r)
    qy = abs(y - cy) - (hh - r)
    ox, oy = max(qx, 0.0), max(qy, 0.0)
    return math.hypot(ox, oy) + min(max(qx, qy), 0.0) - r

def sd_poly(x, y, pts):  # convex polygon, CCW or CW handled via sign
    # Exact-ish: max of signed distances to edge lines (inside negative)
    d = -1e9
    n = len(pts)
    area = sum(pts[i][0]*pts[(i+1)%n][1] - pts[(i+1)%n][0]*pts[i][1] for i in range(n))
    s = 1 if area > 0 else -1
    for i in range(n):
        x1, y1 = pts[i]; x2, y2 = pts[(i+1) % n]
        ex, ey = x2 - x1, y2 - y1
        L = math.hypot(ex, ey)
        # outward normal for polygon orientation
        nx, ny = (ey / L, -ex / L) if s > 0 else (-ey / L, ex / L)
        d = max(d, (x - x1) * nx + (y - y1) * ny)
    return d

def blend(dst, src, a):
    if a <= 0: return dst
    return tuple(dst[i] * (1 - a) + src[i] * a for i in range(3))

def hexc(h):
    h = h.lstrip('#'); return tuple(int(h[i:i+2], 16) / 255 for i in (0, 2, 4))

BG_A, BG_B = hexc('#3730a3'), hexc('#1e1b4b')
CYAN, CYAN_L, WHITE, IND_L = hexc('#22d3ee'), hexc('#a5f3fc'), hexc('#ffffff'), hexc('#818cf8')

HALF = 412  # 824px body, Apple-style inset
RAD = 186
RING_R, RING_W = 278, 26
AZ, BW, SECT_R = math.radians(52), math.radians(64), 262  # azimuth (from north, clockwise)

def needle(angle_deg, length, width):
    a = math.radians(angle_deg)
    dx, dy = math.sin(a), -math.cos(a)
    px, py = -dy, dx
    tip = (C + dx * length, C + dy * length)
    l = (C + px * width, C + py * width)
    r = (C - px * width, C - py * width)
    return [tip, l, r]

N_NEEDLE = needle(0, 330, 46)
S_NEEDLE = needle(180, 210, 46)
TICKS = []
for deg in (0, 90, 180, 270):
    a = math.radians(deg)
    dx, dy = math.sin(a), -math.cos(a)
    px, py = -dy, dx
    r0, r1, w = RING_R + 30, RING_R + 70, 11 if deg else 15
    TICKS.append([(C + dx*r0 + px*w, C + dy*r0 + py*w), (C + dx*r1 + px*w, C + dy*r1 + py*w),
                  (C + dx*r1 - px*w, C + dy*r1 - py*w), (C + dx*r0 - px*w, C + dy*r0 - py*w)])

rows = []
for j in range(N):
    y = j + 0.5
    row = bytearray([0])
    for i in range(N):
        x = i + 0.5
        body = cov(sd_round_rect(x, y, C, C, HALF, HALF, RAD))
        if body <= 0:
            row += b'\x00\x00\x00\x00'; continue
        t = clamp(((x - (C - HALF)) + (y - (C - HALF))) / (4 * HALF))
        col = tuple(BG_A[k] * (1 - t) + BG_B[k] * t for k in range(3))
        dx, dy = x - C, y - C
        d = math.hypot(dx, dy)
        # subtle inner glow
        col = blend(col, IND_L, 0.10 * clamp(1 - d / 430))
        # sector (antenna beam)
        ang = math.atan2(dx, -dy)  # 0 = north, clockwise
        da = abs((ang - AZ + math.pi) % (2 * math.pi) - math.pi)
        sd_sector = max(d - SECT_R, d * math.sin(min(da - BW / 2, math.pi / 2)) if da > BW / 2 else -(min(d * math.sin(BW / 2 - da), 1e9)))
        col = blend(col, CYAN, 0.38 * cov(sd_sector) * (0.45 + 0.55 * d / SECT_R))
        # compass ring
        col = blend(col, CYAN, 0.95 * cov(abs(d - RING_R) - RING_W / 2))
        for tk in TICKS:
            col = blend(col, CYAN_L, cov(sd_poly(x, y, tk)))
        # needle
        col = blend(col, IND_L, 0.85 * cov(sd_poly(x, y, S_NEEDLE)))
        col = blend(col, WHITE, cov(sd_poly(x, y, N_NEEDLE)))
        # hub
        col = blend(col, BG_B, cov(d - 40))
        col = blend(col, CYAN, cov(d - 24))
        row += bytes([int(clamp(c) * 255 + 0.5) for c in col]) + bytes([int(body * 255 + 0.5)])
    rows.append(bytes(row))

def chunk(tag, data):
    c = struct.pack('>I', len(data)) + tag + data
    return c + struct.pack('>I', zlib.crc32(tag + data) & 0xffffffff)

png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', N, N, 8, 6, 0, 0, 0)) \
    + chunk(b'IDAT', zlib.compress(b''.join(rows), 9)) + chunk(b'IEND', b'')
open(sys.argv[1], 'wb').write(png)
print('wrote', sys.argv[1], len(png), 'bytes')
