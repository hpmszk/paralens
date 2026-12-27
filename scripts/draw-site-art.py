#!/usr/bin/env python3
"""Draw the landing page's illustrations: deploy/site/art/*.svg.

    python3 scripts/draw-site-art.py

Everything is a pen stroke with varying width and a slightly unsteady line, over
washes that don't quite meet the ink. Seeds are fixed, so output is stable.
Standard library only. Words are not drawn here; the page sets them as text.
"""
import math
import random
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "deploy/site/art"
INK, WHITE, SKY, SKY2 = "#18233f", "#ffffff", "#cfe3f0", "#a9cbe0"
SUN, SUN2, SUNPALE = "#ffbf3f", "#e89a1c", "#ffe9b8"
LEAF, LEAF2, LEAFPALE = "#4fae87", "#2b7d5f", "#cdeadd"
RED, RED2, REDPALE = "#ee5a52", "#c2342f", "#ffd6d0"


# --- geometry -------------------------------------------------------------
def curve(pts, closed=False, n=10):
    """Smooth line through every point (Catmull-Rom)."""
    p = list(pts)
    q = [p[-1], *p, p[0], p[1]] if closed else [p[0], *p, p[-1]]
    out = []
    for i in range(1, len(q) - 2):
        a, b, c, d = q[i - 1 : i + 3]
        for k in range(n):
            t = k / n
            out.append(tuple(
                0.5 * (2 * b[j] + (c[j] - a[j]) * t + (2 * a[j] - 5 * b[j] + 4 * c[j] - d[j]) * t * t
                       + (3 * b[j] - a[j] - 3 * c[j] + d[j]) * t**3) for j in (0, 1)))
    out.append(p[0] if closed else p[-1])
    return out


def ellipse(cx, cy, rx, ry=None, a0=0, a1=360, rot=0):
    ry = rx if ry is None else ry
    n = max(10, int(abs(a1 - a0) / 9))
    r = math.radians(rot)
    out = []
    for i in range(n + 1):
        a = math.radians(a0 + (a1 - a0) * i / n)
        x, y = rx * math.cos(a), ry * math.sin(a)
        out.append((cx + x * math.cos(r) - y * math.sin(r), cy + x * math.sin(r) + y * math.cos(r)))
    return out


def rect(x, y, w, h):
    return [(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)]


def rounded(x, y, w, h, r):
    out = []
    for cx, cy, a in ((x + w - r, y + r, -90), (x + w - r, y + h - r, 0), (x + r, y + h - r, 90), (x + r, y + r, 180)):
        out += ellipse(cx, cy, r, r, a, a + 90)
    return out + [out[0]]


def resample(pts, step):
    out, carry = [pts[0]], 0.0
    for (x0, y0), (x1, y1) in zip(pts, pts[1:]):
        d = math.hypot(x1 - x0, y1 - y0)
        s = step - carry
        while s <= d and d:
            out.append((x0 + (x1 - x0) * s / d, y0 + (y1 - y0) * s / d))
            s += step
        carry = (carry + d) % step
    if math.dist(out[-1], pts[-1]) > step * 0.3:
        out.append(pts[-1])
    return out if len(out) > 1 else [pts[0], pts[-1]]


def noise(rng):
    v = [rng.uniform(-1, 1) for _ in range(64)]

    def at(t):
        i, f = int(t) % 64, t % 1
        f = f * f * (3 - 2 * f)
        return v[i] * (1 - f) + v[(i + 1) % 64] * f
    return at


# --- the pen --------------------------------------------------------------
class Sheet:
    def __init__(self, w, h, seed=1, stretch=False):
        self.w, self.h, self.rng, self.body = w, h, random.Random(seed), []
        self.stretch = stretch
        self.tf = [(1, 0, 0, 0)]  # scale, rotation, dx, dy

    def at(self, dx, dy, scale=1, rot=0):
        sheet = self

        class Ctx:
            def __enter__(self): sheet.tf.append((scale, math.radians(rot), dx, dy))
            def __exit__(self, *a): sheet.tf.pop()
        return Ctx()

    def _t(self, pts):
        for s, r, dx, dy in reversed(self.tf):
            c, n = math.cos(r), math.sin(r)
            pts = [(s * (x * c - y * n) + dx, s * (x * n + y * c) + dy) for x, y in pts]
        return pts

    @staticmethod
    def _smooth(p, close=True):
        f = lambda v: f"{v:.1f}".rstrip("0").rstrip(".")
        mid = lambda a, b: ((a[0] + b[0]) / 2, (a[1] + b[1]) / 2)
        ring = p + [p[0]]
        m = mid(p[-1], p[0])
        d = f"M{f(m[0])} {f(m[1])}"
        for a, b in zip(ring, ring[1:]):
            m = mid(a, b)
            d += f"Q{f(a[0])} {f(a[1])} {f(m[0])} {f(m[1])}"
        return d + "Z"

    def ink(self, pts, w=3.2, color=INK, wob=1.0, closed=False, op=None):
        """One pen stroke, drawn as an outline so its width can vary."""
        pts = self._t(pts)
        if closed:  # overshoot the join, as a hand does
            pts = pts + pts[1 : max(2, len(pts) // 28)]
        step = 9 if w < 2 else 8
        p = resample(pts, step)
        nx, nw = noise(self.rng), noise(self.rng)
        o = self.rng.random() * 20
        total = step * (len(p) - 1)
        left, right = [], []
        for i, (x, y) in enumerate(p):
            a, b = p[max(0, i - 1)], p[min(len(p) - 1, i + 1)]
            d = math.dist(a, b) or 1
            ux, uy = -(b[1] - a[1]) / d, (b[0] - a[0]) / d
            s = i * step
            off = nx(o + s / 46) * wob * 1.25
            ends = min(1, 0.45 + min(s, total - s) / (w * 7))
            half = w * (0.5 + 0.17 * nw(o + s / 34)) * ends
            left.append((x + ux * (off + half), y + uy * (off + half)))
            right.append((x + ux * (off - half), y + uy * (off - half)))
        o = f' opacity="{op}"' if op else ""
        self.body.append(f'<path fill="{color}"{o} d="{self._smooth(left + right[::-1])}"/>')

    def wash(self, pts, color, dx=3, dy=2.5, edge=None, op=None):
        """A flat wash that slips a little off the line, with a darker drying edge."""
        s = self.tf[-1][0]
        q = [(x + dx, y + dy) for x, y in self._t(pts)]
        p = resample(q, min(9, sum(map(math.dist, q, q[1:])) / 9))
        nx, ny = noise(self.rng), noise(self.rng)
        p = [(x + nx(i / 5) * 1.5 * min(1, s), y + ny(i / 5) * 1.5 * min(1, s)) for i, (x, y) in enumerate(p)]
        d = self._smooth(p)
        o = f' opacity="{op}"' if op else ""
        e = f' stroke="{edge}" stroke-width="1.6" stroke-opacity=".55"' if edge else ""
        self.body.append(f'<path fill="{color}"{e}{o} d="{d}"/>')

    def solid(self, pts, color=WHITE):
        self.wash(pts, color, 0, 0)

    def shape(self, pts, color=None, edge=None, w=3.2, dx=3, dy=2.5, under=WHITE):
        if under:
            self.solid(pts, under)
        if color:
            self.wash(pts, color, dx, dy, edge)
        self.ink(pts, w, closed=True)

    def hatch(self, poly, angle=55, gap=8, w=1.3, color=INK, wob=0.8, op=None):
        a = math.radians(angle)
        c, s = math.cos(a), math.sin(a)
        r = [(x * c + y * s, -x * s + y * c) for x, y in poly]
        y = min(p[1] for p in r) + gap * 0.6
        while y < max(p[1] for p in r):
            xs = sorted(x0 + (y - y0) * (x1 - x0) / (y1 - y0)
                        for (x0, y0), (x1, y1) in zip(r, r[1:] + r[:1]) if (y0 <= y) != (y1 <= y))
            for x0, x1 in zip(xs[::2], xs[1::2]):
                j = self.rng.uniform(1, 4)
                if x1 - x0 > 7:
                    x0, x1 = x0 + j, x1 - self.rng.uniform(1, 6)
                    self.ink([(x0 * c - y * s, x0 * s + y * c), (x1 * c - y * s, x1 * s + y * c)], w, color, wob, op=op)
            y += gap * self.rng.uniform(0.85, 1.15)

    def dots(self, pts, r=2.2, color=INK):
        for x, y in pts:
            self.solid(ellipse(x, y, r, r * self.rng.uniform(0.85, 1.1)), color)

    def dashes(self, pts, dash=16, gap=11, w=3.2, color=INK):
        p = resample(pts, 4)
        k, on = int(dash / 4), int((dash + gap) / 4)
        for i in range(0, len(p) - 2, on):
            seg = p[i : i + k + 1]
            if len(seg) > 1:
                self.ink(seg, w, color, 0.6)

    def arrow(self, pts, w=3.2, color=INK, head=13):
        self.ink(pts, w, color)
        (x0, y0), (x1, y1) = pts[max(-4, -len(pts))], pts[-1]
        a = math.atan2(y1 - y0, x1 - x0)
        for d in (2.55, -2.55):
            self.ink([(x1, y1), (x1 + head * math.cos(a + d), y1 + head * math.sin(a + d))], w, color, 0.4)

    def save(self, name):
        par = ' preserveAspectRatio="none"' if self.stretch else ""
        svg = f'<svg xmlns="http://www.w3.org/2000/svg" width="{self.w}" height="{self.h}" viewBox="0 0 {self.w} {self.h}"{par}>' + "".join(self.body) + "</svg>\n"
        (OUT / name).write_text(svg)
        print(f"{name:18} {len(svg) / 1024:6.0f} KB")


# --- things ---------------------------------------------------------------
def coin(s, x, y, r=17, color=SUN, edge=SUN2, mark=True):
    s.shape(ellipse(x, y, r), color, edge, 2.8, 2, 2)
    s.ink(ellipse(x, y, r * 0.68, None, 200, 330), 1.5)
    if mark:
        s.ink([(x, y - r * 0.32), (x, y + r * 0.36)], 2.2, wob=0.4)


def prompt(s):
    for a, b in (((-15, -11), (-4, 0)), ((-4, 0), (-15, 11)), ((1, 11), (16, 11))):
        s.ink([a, b], 3.6, WHITE, 0.3)


def ether(s, x, y, r):
    s.shape(ellipse(x, y, r), LEAF, LEAF2, 3, 1, 1)
    k = r / 24
    for a, b in (((0, -15), (-10, 0)), ((-10, 0), (0, 6)), ((0, 6), (10, 0)), ((10, 0), (0, -15)), ((-9, 6), (0, 16)), ((0, 16), (9, 6))):
        s.ink([(x + a[0] * k, y + a[1] * k), (x + b[0] * k, y + b[1] * k)], 2.2, WHITE, 0.2)


def gear(s, x, y, r, teeth=9, color=SKY, edge=SKY2, turn=0):
    pts = []
    for i in range(teeth):
        for f, k in ((-0.30, 1), (-0.17, 1.24), (0.17, 1.24), (0.30, 1)):
            a = (i + f) / teeth * 2 * math.pi + turn
            pts.append((x + r * k * math.cos(a), y + r * k * math.sin(a)))
    s.shape(pts + pts[:1], color, edge, 2.8)
    s.shape(ellipse(x, y, r * 0.36), None, None, 2.4)


def moth(s, fake=False, w=3.0, detail=True):
    """Span 200. The wing tips match on both; only the middle differs."""
    fore = [(5, -20), (30, -50), (66, -72), (101, -79), (103, -62), (90, -34), (64, -10), (32, 1), (6, 0)]
    hind = [(6, 0), (32, 1), (60, 1), (75, 20), (69, 44), (52, 57), (40, 74), (30, 56), (15, 36), (5, 18)]
    for sx in (-1, 1):
        f = [(sx * x, y) for x, y in fore]
        h = [(sx * x, y) for x, y in hind]
        for wing, base, root in ((h, LEAFPALE, (sx * 5, 6)), (f, LEAFPALE, (sx * 4, -10))):
            c = curve(wing, True)
            inner = [(root[0] + (x - root[0]) * 0.84, root[1] + (y - root[1]) * 0.84) for x, y in c]
            mid = [(root[0] + (x - root[0]) * 0.62, root[1] + (y - root[1]) * 0.62) for x, y in c]
            s.solid(c, WHITE)
            s.wash(c, LEAF, 1.5, 1.5, LEAF2)
            s.wash(inner, REDPALE if fake else base, 0, 0)
            s.wash(mid, RED if fake else SUNPALE, 0, 0, RED2 if fake else SUN2)
            if detail:
                s.ink(inner, 1.3, wob=0.5)
                edge = wing[2:-2]
                for x, y in edge:
                    s.ink([(root[0] + (x - root[0]) * k, root[1] + (y - root[1]) * k) for k in (0.18, 0.5, 0.97)], 1.3, wob=0.7)
                e = resample(c, 5)
                for x, y in e[len(e) // 5 : -len(e) // 5 : 1]:
                    k0 = s.rng.uniform(0.9, 0.94)
                    s.ink([(root[0] + (x - root[0]) * k0, root[1] + (y - root[1]) * k0), (x, y)], 1.1, wob=0.2)
            s.ink(c, w, closed=True)
        # tips: the same on both
        s.shape(ellipse(sx * 86, -61, 7.5, 6), SUN, SUN2, 2, 1, 1)
        # middle: an eye on the real one, a cross-barred eye on the copy
        for x, y, r in ((44, -34, 11), (45, 26, 10)):
            x *= sx
            if fake:
                d = [(x, y - r * 1.25), (x + r * 1.15, y), (x, y + r * 1.25), (x - r * 1.15, y), (x, y - r * 1.25)]
                s.shape(d, INK, None, 2, 0, 0)
                s.ink([(x - r * 0.5, y), (x + r * 0.5, y)], 2.4, WHITE, 0.2)
            else:
                s.shape(ellipse(x, y, r), SKY2, None, 2.2, 0, 0)
                s.solid(ellipse(x, y, r * 0.48), INK)
                s.solid(ellipse(x - r * 0.18, y - r * 0.2, r * 0.17), WHITE)
        s.ink(curve([(sx * 2, -31), (sx * 10, -52), (sx * 26, -68), (sx * 40, -72)]), 2)
        if detail:
            for t in range(1, 8):
                x, y = sx * (7 + t * 4.2), -46 - t * 3.6
                s.ink([(x, y), (x + sx * 1, y - 7)], 1.1, wob=0.2)
    s.shape(curve([(0, -34), (7, -26), (8, -12), (6, 0), (8, 16), (6, 36), (0, 50), (-6, 36), (-8, 16), (-6, 0), (-8, -12), (-7, -26)], True), SKY2, None, 2.6, 0, 0)
    for y in (6, 14, 22, 30, 38):
        s.ink(curve([(-6, y), (0, y + 3), (6, y)]), 1.5, wob=0.3)
    s.hatch(ellipse(0, -14, 6.5, 11), 80, 3.4, 1.1, wob=0.3)


def pin(s, x, y):
    s.ink([(x, y), (x + 1, y + 30)], 2.2)
    s.shape(ellipse(x, y - 5, 7), SUN, SUN2, 2.2, 1, 1)


def links(s, x0, y0, x1, y1, n=5):
    """A sagging chain."""
    mid = ((x0 + x1) / 2, max(y0, y1) + 24)
    p = resample(curve([(x0, y0), mid, (x1, y1)]), 1)
    for i in range(n):
        a, b = p[int(len(p) * i / n)], p[min(len(p) - 1, int(len(p) * (i + 1) / n))]
        ang = math.degrees(math.atan2(b[1] - a[1], b[0] - a[0]))
        cx, cy, L = (a[0] + b[0]) / 2, (a[1] + b[1]) / 2, math.dist(a, b)
        ring = ellipse(cx, cy, L * 0.66, 9.5 if i % 2 == 0 else 3.6, 0, 360, ang)
        s.solid(ring, WHITE)
        s.wash(ring, SKY2, 0, 0)
        if i % 2 == 0:
            s.shape(ellipse(cx, cy, L * 0.38, 3.8, 0, 360, ang), SKY, None, 2, 0, 0)
        s.ink(ring, 2.8, closed=True)


GROUND, CD = 434, 46
CRATES = [(70, 226, 214), (390, 200, 186), (676, 246, 238), (1012, 206, 196), (1312, 226, 218)]  # x, width, height


def crate(s, x, w, h, side, top, inside):
    y = GROUND - h
    r = [(x + w, y), (x + w + CD, y - CD * 0.62), (x + w + CD, y + h - CD * 0.62), (x + w, y + h), (x + w, y)]
    t = [(x, y), (x + CD, y - CD * 0.62), (x + w + CD, y - CD * 0.62), (x + w, y), (x, y)]
    s.shape(r, side[0], side[1])
    s.hatch(r[:-1], 62, 8.5, 1.5)
    s.shape(t, top[0], top[1])
    s.shape(rect(x, y, w, h), None, None, 3.8)
    if inside:
        s.ink(rect(x + 11, y + 11, w - 22, h - 22), 2, closed=True)
        return
    for k in (1 / 3, 2 / 3):
        s.ink([(x + 3, y + h * k), (x + w - 3, y + h * k + s.rng.uniform(-2, 2))], 2.4)
    for k in range(3):  # grain
        for _ in range(5):
            gx, gy = x + s.rng.uniform(36, w - 100), y + h * k / 3 + s.rng.uniform(12, h / 3 - 10)
            L = s.rng.uniform(20, 58)
            s.ink(curve([(gx, gy), (gx + L / 2, gy + s.rng.uniform(-3, 3)), (gx + L, gy)]), 1.3, op=0.6)
    for bx in (x + 3, x + w - 29):  # corner boards
        s.shape(rect(bx, y + 3, 26, h - 6), top[0], None, 2.4, 0, 0)
        s.dots([(bx + 13, y + h * k) for k in (0.08, 0.27, 0.40, 0.60, 0.73, 0.92)], 3)
    s.shape(rounded(x + 33, y + h / 2 - 25, w - 66, 50, 7), None, None, 2.8)


def chain_scene(inside):
    W, H = 1600, 520
    s = Sheet(W, H, 7)
    s.body.append(f'<path fill="{SUNPALE if inside else SKY}" d="M0 0H{W}V{H}H0Z"/>')
    s.wash([(-20, GROUND), (W + 20, GROUND), (W + 20, H + 20), (-20, H + 20)], "#f8d68a" if inside else "#b7d4e6", 0, 0)
    s.ink([(-20, GROUND), (W * 0.3, GROUND + 3), (W * 0.62, GROUND - 2), (W + 20, GROUND + 2)], 3.4)
    for _ in range(46):
        x, y = s.rng.uniform(0, W), GROUND + s.rng.uniform(26, 72)
        s.ink([(x, y), (x + s.rng.uniform(16, 70), y + s.rng.uniform(-2, 2))], 1.4, op=0.55)
    for x, w, h in CRATES:
        s.wash([(x + 6, GROUND), (x + w + CD, GROUND - CD * 0.6), (x + w + CD + 58, GROUND + 3), (x + w + 24, GROUND + 20), (x + 14, GROUND + 15)], "#eec063" if inside else "#93b9d1", 0, 0)
    hang = [(x, w, GROUND - h * 0.52) for x, w, h in CRATES]
    links(s, -60, 300, hang[0][0] + 4, hang[0][2])
    for (x0, w0, y0), (x1, _, y1) in zip(hang, hang[1:]):
        links(s, x0 + w0 + CD - 4, y0 - 16, x1 + 4, y1)
    links(s, hang[-1][0] + hang[-1][1] + CD - 4, hang[-1][2] - 16, W + 60, 300)
    for (x, w, h), draw in zip(CRATES, INSIDES):
        crate(s, x, w, h, (SUN, SUN2) if inside else (SKY2, None), (SUNPALE, SUN2) if inside else ("#e6f1f8", None), inside)
        if inside:
            with s.at(x + w / 2, GROUND - h / 2 - 25, h / 262):
                draw(s)
    s.save("chain-inside.svg" if inside else "chain-closed.svg")


def in_upgrade(s):
    # one module slides out of its slot, a new one waits
    s.shape(rect(-82, -46, 78, 92), SKY, SKY2, 3)
    s.shape(rect(-70, -32, 54, 64), "#8fa9bd", None, 2.4, 0, 0)
    s.hatch(rect(-70, -32, 54, 64)[:-1], 45, 7, 1.3)
    with s.at(48, -26, 1, 7):
        s.shape(rounded(-28, -28, 56, 56, 6), LEAF, LEAF2, 3)
        prompt(s)
    s.arrow(curve([(34, 26), (16, 42), (-8, 34)]), 3.2, RED2)


def in_mint(s):
    s.shape(rounded(-74, -76, 98, 40, 6), SKY, SKY2, 3)
    s.shape(rect(-38, -38, 26, 30), SKY2, None, 2.8, 0, 0)
    s.shape(rect(-54, -10, 58, 13), INK, None, 2.4, 0, 0)
    s.ink(curve([(24, -58), (50, -66), (62, -84)]), 5)
    s.shape(ellipse(64, -84, 9), RED, RED2, 2.6, 1, 1)
    s.shape(rect(-82, 48, 164, 16), SKY2, None, 2.8, 0, 0)
    for k in range(3):
        coin(s, -25, 40 - k * 9, 19)
    for x, y in ((30, 34), (58, 38), (48, 14), (74, 20)):
        coin(s, x, y, 13)


def in_swap(s):
    coin(s, -50, -24, 32)
    ether(s, 50, 14, 32)
    s.arrow(curve([(-12, -48), (18, -60), (44, -34)]), 3.6)
    s.arrow(curve([(12, 42), (-22, 54), (-48, 22)]), 3.6)


def in_pause(s):
    s.shape(rounded(-62, -72, 124, 130, 10), SKY, SKY2, 3)
    s.shape(rounded(-22, -54, 44, 92, 20), WHITE, None, 2.8, 0, 0)
    s.ink([(0, -8), (22, -62)], 8)
    s.shape(ellipse(24, -68, 14), RED, RED2, 3, 1, 1)
    s.shape(ellipse(0, -8, 11), SKY2, None, 2.6, 0, 0)
    for x, y in ((-48, -58), (48, 44), (-48, 44)):
        s.shape(ellipse(x, y, 5), None, None, 2)
    s.shape(rect(38, -20, 6, 22), INK, None, 1.5, 0, 0)
    s.shape(rect(50, -20, 6, 22), INK, None, 1.5, 0, 0)


def in_moths(s):
    with s.at(-40, -34, 0.52, -12):
        moth(s, False, 3, False)
    with s.at(40, 30, 0.52, 10):
        moth(s, True, 3, False)


INSIDES = [in_upgrade, in_mint, in_swap, in_pause, in_moths]


def lens():
    s = Sheet(560, 560, 3)
    c, r = 220, 176
    with s.at(c, c, 1, 45):  # handle, to the lower right
        s.shape(rect(r + 14, -14, 34, 28), SUN, SUN2, 3.4)
        h = curve([(r + 46, -20), (r + 90, -25), (r + 190, -21), (r + 214, 0), (r + 190, 21), (r + 90, 25), (r + 46, 20)], True)
        s.shape(h, "#3d5fa8", "#27427c", 4)
        for k in range(4):
            s.ink(curve([(r + 66 + k * 14, -21), (r + 71 + k * 14, 0), (r + 66 + k * 14, 21)]), 2)
        s.ink(curve([(r + 128, -11), (r + 160, -13), (r + 188, -8)]), 4, "#a9c0ee")
    outer, inner = ellipse(c, c, r + 18), ellipse(c, c, r)
    ring = "".join(Sheet._smooth(resample(p, 12)) for p in (outer, inner))
    s.body.append(f'<path fill="{SUN}" fill-rule="evenodd" d="{ring}"/>')
    s.ink(ellipse(c, c, r + 9, None, 25, 165), 6, SUN2, op=0.7)
    s.ink(ellipse(c, c, r + 9, None, 190, 285), 4, "#fff0c9")
    s.ink(outer, 4.6, closed=True)
    s.ink(inner, 3.6, closed=True)
    s.ink(ellipse(c, c, r - 20, None, 196, 248), 7, WHITE, op=0.9)
    s.ink(ellipse(c, c, r - 20, None, 256, 266), 7, WHITE, op=0.9)
    s.save("lens.svg")


def moths():
    for fake in (False, True):
        s = Sheet(520, 400, 11)
        with s.at(260, 210, 2.35):
            moth(s, fake, 3.4)
        pin(s, 260, 170)
        s.save("moth-fake.svg" if fake else "moth-real.svg")


def plate_recipient():
    s = Sheet(480, 400, 21)
    s.wash(ellipse(240, 206, 214, 168), SKY, 0, 0, SKY2)
    with s.at(150, 140, 1.12, -9):
        moth(s, False, 3)
    with s.at(322, 268, 1.12, 8):
        moth(s, True, 3)
    s.save("plate-recipient.svg")


def plate_contract():
    s = Sheet(480, 400, 22)
    s.wash(ellipse(240, 220, 214, 158), SUNPALE, 0, 0, SUN)
    x, y = 96, 184
    back = [(x + 60, y - 38), (x + 286, y - 38), (x + 226, y), (x, y), (x + 60, y - 38)]
    s.shape(back, "#5a6d8f", None, 3, 0, 0)
    s.hatch(back[:-1], 20, 7, 1.4)
    with s.at(190, 146, 1.05):
        gear(s, 0, 0, 38, 10, SKY, SKY2)
    gear(s, 268, 160, 25, 8, LEAF, LEAF2, 0.3)
    with s.at(330, 126, 1, 12):
        s.shape(rounded(-26, -26, 52, 52, 6), RED, RED2, 3)
        prompt(s)
    side = [(x + 226, y), (x + 286, y - 38), (x + 286, y + 112), (x + 226, y + 150), (x + 226, y)]
    s.shape(side, SKY2, None, 3.4)
    s.hatch(side[:-1], 62, 8, 1.4)
    s.shape(rect(x, y, 226, 150), WHITE, None, 3.8, 0, 0)
    for k in (50, 100):
        s.ink([(x + 3, y + k), (x + 223, y + k + 1)], 2.4)
    s.dots([(x + 12, y + k) for k in (14, 38, 63, 88, 113, 137)] + [(x + 214, y + k) for k in (14, 38, 63, 88, 113, 137)], 2.5)
    with s.at(150, 62, 1, -14):  # the lid, thrown off
        lid = [(-104, 6), (-56, -24), (120, -24), (76, 6), (-104, 6)]
        s.shape(lid, SKY, SKY2, 3.4)
        s.shape([(-104, 6), (76, 6), (76, 18), (-104, 18), (-104, 6)], WHITE, None, 2.8, 0, 0)
    s.save("plate-contract.svg")


def wallet(s, color=SKY2, clasp=SUN):
    s.shape(rounded(-52, -34, 104, 70, 10), color, None, 3.4)
    s.ink(curve([(-48, -34), (0, -52), (40, -46), (46, -34)]), 3)
    s.ink([(-44, -22), (44, -23)], 1.6)
    s.shape(rounded(20, -8, 38, 22, 9), clasp, SUN2, 2.8, 1, 1)
    s.dots([(33, 3)], 3)


def pool(s):
    def stones(a0, a1, n):
        for k in range(n):
            a = math.radians(a0 + (a1 - a0) * k / (n - 1))
            rx, ry = s.rng.uniform(15, 23), s.rng.uniform(10, 14)
            e = ellipse(98 * math.cos(a), 44 * math.sin(a), rx, ry, 0, 360, s.rng.uniform(-14, 14))
            s.shape(e, s.rng.choice(["#e6f1f8", SKY, SKY2]), None, 2.8, 1, 1)
    stones(188, 352, 8)
    s.shape(ellipse(0, 4, 94, 42), "#8fd0b4", LEAF2, 3)
    for x, y, L in ((-50, -10, 40), (8, -16, 40), (-22, 8, 48), (36, 8, 30)):
        s.ink(curve([(x, y), (x + L * 0.25, y - 5), (x + L * 0.5, y), (x + L * 0.75, y + 5), (x + L, y)]), 2.6, WHITE)
    stones(172, 8, 9)


def plate_transaction():
    s = Sheet(480, 400, 23)
    s.wash(ellipse(240, 210, 214, 160), LEAFPALE, 0, 0, LEAF)
    out = curve([(96, 238), (84, 170), (120, 104), (182, 80), (238, 84), (272, 104)])
    back = curve([(334, 236), (324, 266), (262, 318), (196, 322), (150, 300)])
    s.dashes(out, 17, 12, 4)
    s.arrow([(262, 96), (270, 102), (277, 109)], 4, head=16)
    s.dashes(back, 17, 12, 4, LEAF2)
    s.arrow([(166, 308), (157, 304), (149, 299)], 4, LEAF2, 16)
    with s.at(336, 168, 1.0):
        pool(s)
    with s.at(100, 276, 1.05):
        wallet(s)
    ether(s, 160, 90, 25)
    coin(s, 268, 314, 25)
    s.save("plate-transaction.svg")


def icons():
    s = Sheet(150, 120, 31)
    with s.at(62, 56, 0.56, -6):
        moth(s, True, 4, False)
    s.ink(ellipse(62, 54, 47), 6.5, SUN)
    s.ink(ellipse(62, 54, 51), 2.6, closed=True)
    s.ink(ellipse(62, 54, 43), 2.2, closed=True)
    s.ink([(98, 90), (128, 114)], 11, "#3d5fa8")
    s.save("icon-recipient.svg")

    def box(s, x, y, w, h, d, c=SKY2):
        r = [(x + w, y), (x + w + d, y - d * 0.6), (x + w + d, y + h - d * 0.6), (x + w, y + h), (x + w, y)]
        s.shape(r, c, None, 2.8)
        s.hatch(r[:-1], 62, 6.5, 1.2)
        s.shape([(x, y), (x + d, y - d * 0.6), (x + w + d, y - d * 0.6), (x + w, y), (x, y)], SUNPALE, None, 2.8, 0, 0)
        s.shape(rect(x, y, w, h), WHITE, None, 3.2, 0, 0)

    s = Sheet(150, 120, 32)
    box(s, 20, 32, 82, 78, 28)
    gear(s, 52, 72, 17, 8, SUN, SUN2)
    gear(s, 82, 90, 10, 7, LEAF, LEAF2, 0.2)
    s.save("icon-contract.svg")

    s = Sheet(150, 120, 33)
    s.dashes(curve([(34, 74), (34, 30), (78, 18), (112, 42)]), 12, 9, 3.4)
    s.arrow([(104, 34), (109, 38), (113, 43)], 3.4, head=12)
    with s.at(38, 88, 0.62):
        wallet(s)
    ether(s, 116, 74, 25)
    s.save("icon-transaction.svg")

    s = Sheet(150, 120, 34)
    box(s, 14, 70, 48, 42, 15)
    box(s, 76, 70, 48, 42, 15, SUN)
    box(s, 44, 27, 48, 42, 15, LEAF)
    s.save("icon-batch.svg")


def ui():
    s = Sheet(600, 400, 41, True)
    s.ink(rect(5, 5, 590, 390), 3.4, wob=1.3, closed=True)
    s.save("frame.svg")
    s = Sheet(240, 60, 42, True)
    b = curve([(6, 9), (60, 5), (180, 6), (234, 8), (236, 30), (233, 53), (180, 55), (60, 54), (7, 53), (4, 30)], True)
    s.wash(b, SUN, 0, 0)
    s.ink(b, 3, closed=True)
    s.save("button.svg")
    s = Sheet(400, 28, 43, True)
    s.ink(curve([(4, 15), (90, 8), (210, 10), (330, 7), (396, 12)]), 7, SUN2)
    s.ink(curve([(60, 22), (180, 17), (350, 19)]), 4, SUN2)
    s.save("underline.svg")
    s = Sheet(1000, 10, 44, True)
    s.ink([(0, 5), (330, 4), (660, 6), (1000, 5)], 2.4)
    s.save("rule.svg")


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    chain_scene(False)
    chain_scene(True)
    lens()
    moths()
    plate_recipient()
    plate_contract()
    plate_transaction()
    icons()
    ui()
