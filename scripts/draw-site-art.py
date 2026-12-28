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
INK, WHITE, SKY, SKY2 = "#07080f", "#fffaf1", "#dbe2ff", "#93a9ff"
SUN, SUN2, SUNPALE = "#ff8f2b", "#c85f0c", "#ffdcb3"
LEAF, LEAF2, LEAFPALE = "#1f4bff", "#1231b5", "#cdd7ff"
RED, RED2, REDPALE = "#e8382c", "#a51d14", "#ffcabd"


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


def lens():
    s = Sheet(560, 560, 3)
    c, r = 220, 176
    with s.at(c, c, 1, 45):  # handle, to the lower right
        s.shape(rect(r + 14, -14, 34, 28), SUN, SUN2, 3.4)
        h = curve([(r + 46, -20), (r + 90, -25), (r + 190, -21), (r + 214, 0), (r + 190, 21), (r + 90, 25), (r + 46, 20)], True)
        s.shape(h, LEAF, LEAF2, 4)
        for k in range(4):
            s.ink(curve([(r + 66 + k * 14, -21), (r + 71 + k * 14, 0), (r + 66 + k * 14, 21)]), 2)
        s.ink(curve([(r + 128, -11), (r + 160, -13), (r + 188, -8)]), 4, "#a9bcff")
    outer, inner = ellipse(c, c, r + 18), ellipse(c, c, r)
    ring = "".join(Sheet._smooth(resample(p, 12)) for p in (outer, inner))
    s.body.append(f'<path fill="{SUN}" fill-rule="evenodd" d="{ring}"/>')
    s.ink(ellipse(c, c, r + 9, None, 25, 165), 6, SUN2, op=0.7)
    s.ink(ellipse(c, c, r + 9, None, 190, 285), 4, "#ffd9ad")
    s.ink(outer, 4.6, closed=True)
    s.ink(inner, 3.6, closed=True)
    s.ink(ellipse(c, c, r - 20, None, 196, 248), 7, WHITE, op=0.9)
    s.ink(ellipse(c, c, r - 20, None, 256, 266), 7, WHITE, op=0.9)
    s.save("lens.svg")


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
            s.shape(e, s.rng.choice([WHITE, SKY, SUNPALE]), None, 2.8, 1, 1)
    stones(188, 352, 8)
    s.shape(ellipse(0, 4, 94, 42), LEAF, LEAF2, 3)
    for x, y, L in ((-50, -10, 40), (8, -16, 40), (-22, 8, 48), (36, 8, 30)):
        s.ink(curve([(x, y), (x + L * 0.25, y - 5), (x + L * 0.5, y), (x + L * 0.75, y + 5), (x + L, y)]), 2.6, WHITE)
    stones(172, 8, 9)


TOKENS = {"usdc": (LEAF, LEAF2), "usdt": (WHITE, None), "wbtc": (SKY2, None), "cirbtc": (RED, RED2)}


def token(s, x, y, kind, r=30):
    """Each token keeps one colour and one mark all the way round the loop."""
    color, edge = TOKENS[kind]
    line = INK if kind in ("usdt", "wbtc") else WHITE
    s.shape(ellipse(x, y, r), color, edge, 3, 0, 0)
    s.ink(ellipse(x, y, r * 0.76, None, 195, 330), 1.8, line)
    if kind == "usdc":
        s.ink([(x - r * 0.3, y), (x + r * 0.3, y)], 3.4, line, 0.3)
        s.ink([(x, y - r * 0.3), (x, y + r * 0.3)], 3.4, line, 0.3)
    elif kind == "usdt":
        s.ink(ellipse(x, y, r * 0.3), 3.2, line, 0.3)
    elif kind == "wbtc":
        for k in (-0.18, 0.18):
            s.ink([(x + k * r, y - r * 0.34), (x + k * r, y + r * 0.34)], 3.4, line, 0.3)
    else:
        for k in (-0.26, 0, 0.26):
            s.ink([(x + k * r, y - r * 0.3), (x + k * r, y + r * 0.3)], 3, line, 0.3)


def robot(s):
    """A wind-up trader: one lens for an eye, a key in its back."""
    s.ink([(-58, 14), (-84, 14)], 6)
    for dy in (-15, 15):
        s.shape(ellipse(-98, 14 + dy, 14, 13), RED, RED2, 3, 0, 0)
    for x in (-26, 26):
        s.shape(rounded(x - 12, 72, 24, 34, 4), SKY2, None, 3, 0, 0)
        s.shape(rounded(x - 20, 100, 46, 18, 8), WHITE, None, 3, 0, 0)
    s.shape(rounded(-58, -30, 116, 106, 12), WHITE, None, 3.6, 0, 0)
    s.hatch(rect(30, -20, 24, 88)[:-1], 62, 8, 1.4)
    s.shape(rounded(-40, -8, 56, 42, 6), SKY, None, 2.6, 0, 0)
    for k in range(3):
        s.ink([(-32, 2 + k * 11), (-32 + (38, 26, 32)[k], 2 + k * 11)], 2.4, LEAF, 0.4)
    s.dots([(-34, 52), (-14, 52), (6, 52)], 4.4, RED)
    s.shape(rect(-14, -46, 28, 16), SKY2, None, 2.8, 0, 0)
    s.shape(rounded(-46, -108, 92, 64, 20), SKY2, None, 3.6, 0, 0)
    s.shape(ellipse(12, -76, 23), WHITE, None, 3.2, 0, 0)
    s.shape(ellipse(14, -76, 12), INK, None, 1, 0, 0)
    s.solid(ellipse(18, -81, 4), WHITE)
    s.ink(curve([(-18, -108), (-24, -128), (-14, -144)]), 3.4)
    s.shape(ellipse(-13, -148, 7.5), RED, RED2, 2.4, 0, 0)
    s.shape(curve([(56, 0), (84, 4), (104, -14)]) + curve([(98, -26), (78, -10), (56, -14)]), SKY2, None, 3, 0, 0)


def loop():
    s = Sheet(1200, 620, 51)
    pools = [(420, 150), (880, 150), (880, 480), (420, 480)]
    runs = [
        ([(176, 214), (212, 146), (300, 128)], "usdc"),
        ([(534, 124), (650, 84), (766, 120)], "usdt"),
        ([(1000, 176), (1096, 310), (1006, 446)], "wbtc"),
        ([(766, 508), (650, 548), (536, 512)], "cirbtc"),
        ([(300, 500), (196, 494), (152, 448)], "usdc"),
    ]
    for pts, _ in runs:
        c = curve(pts)
        s.dashes(c[:-1], 17, 12, 4.4, INK)
        s.arrow(c[-4:], 4.4, INK, 20)
    for x, y in pools:
        with s.at(x, y, 1.02):
            pool(s)
    for pts, kind in runs:
        c = curve(pts)
        x, y = c[len(c) // 2]
        token(s, x, y, kind, 29)
    with s.at(128, 322, 0.98):
        robot(s)
    s.save("loop.svg")


def slices():
    """7.9 cents, cut to scale: gas 56.8%, block fee recipient 39.4%, kept 3.7%."""
    s = Sheet(440, 440, 52)
    cx, cy, r, a = 214, 226, 172, -60.0
    parts = [(0.0449548, LEAF, LEAF2, 0), (0.03118825, WHITE, None, 0), (0.00294595, RED, RED2, 34)]
    total = sum(p[0] for p in parts)
    for part, color, edge, out in parts:
        b = a + 360 * part / total
        m = math.radians((a + b) / 2)
        x, y = cx + out * math.cos(m), cy + out * math.sin(m)
        wedge = [(x, y)] + ellipse(x, y, r, None, a + (0 if out else 1.4), b - (0 if out else 1.4)) + [(x, y)]
        s.solid([(px + 7, py + 11) for px, py in wedge], "#d8700f")
        s.shape(wedge, color, edge, 4, 0, 0)
        if not out:
            s.ink(ellipse(x, y, r * 0.86, None, a + 7, b - 7), 2, WHITE if color == LEAF else INK)
            if color == WHITE:
                s.hatch([(x, y)] + ellipse(x, y, r * 0.8, None, a + 8, b - 8), 58, 13, 1.7)
        a = b
    s.save("slices.svg")


def sealed():
    """A locked box: nobody published what is inside, but the sockets are on the outside."""
    s = Sheet(690, 530, 53)
    x, y, w, h, d = 40, 126, 500, 340, 92
    top = [(x, y), (x + d, y - d * 0.62), (x + w + d, y - d * 0.62), (x + w, y), (x, y)]
    side = [(x + w, y), (x + w + d, y - d * 0.62), (x + w + d, y + h - d * 0.62), (x + w, y + h), (x + w, y)]
    s.wash([(x + 20, y + h - 4), (x + w + d, y + h - 60), (x + w + d + 66, y + h + 2), (x + w + 30, y + h + 28), (x + 30, y + h + 20)], "#ecd7b8", 0, 0)
    s.shape(side, SKY2, None, 4, 0, 0)
    s.hatch(side[:-1], 62, 10, 1.7)
    s.shape(top, SUNPALE, None, 4, 0, 0)
    s.shape(rounded(x, y, w, h, 8), WHITE, None, 4.6, 0, 0)
    s.ink(rounded(x + 13, y + 13, w - 26, h - 26, 6), 1.7)
    s.dots([(x + a, y + b) for a in (25, w - 25) for b in (26, h - 26)], 4.6)
    # padlock across the lid
    s.ink(ellipse(x + 240, y - 8, 34, 42, 180, 360), 11)
    s.ink(ellipse(x + 240, y - 8, 34, 42, 184, 356), 4.5, SKY)
    s.shape(rounded(x + 192, y - 10, 96, 74, 12), SUN, SUN2, 4, 0, 0)
    s.solid(ellipse(x + 240, y + 21, 9), INK)
    s.ink([(x + 240, y + 23), (x + 240, y + 43)], 7)
    # sockets, one shape per venue; the last has nothing written on it
    gx, gy = x + 88, y + 132
    cells = [(LEAF, "two"), (LEAF, "three"), (LEAF, "four"), (SUN, "slot"), (SUN, "tri"), (SUN, "bars"), (RED, "ring"), (WHITE, "blank")]
    for i, (color, kind) in enumerate(cells):
        cx, cy = gx + (i % 4) * 108, gy + (i // 4) * 116
        s.shape(ellipse(cx, cy, 41), color, None, 3.6, 0, 0)
        s.ink(ellipse(cx, cy, 33, None, 200, 300), 2.2, WHITE if color != WHITE else INK)
        ink = INK if color in (SUN, WHITE) else WHITE
        holes = {"two": [(-11, 0), (11, 0)], "three": [(-12, 8), (12, 8), (0, -12)], "four": [(-10, -10), (10, -10), (-10, 10), (10, 10)]}.get(kind, [])
        for hx, hy in holes:
            s.solid(ellipse(cx + hx, cy + hy, 6), ink)
        if kind == "slot":
            s.ink([(cx - 14, cy), (cx + 14, cy)], 9, ink, 0.2)
        elif kind == "tri":
            s.ink([(cx, cy - 13), (cx + 13, cy + 10), (cx - 13, cy + 10), (cx, cy - 13)], 4.4, ink, 0.3)
        elif kind == "bars":
            for k in (-9, 0, 9):
                s.ink([(cx + k, cy - 11), (cx + k, cy + 11)], 4.6, ink, 0.2)
        elif kind == "ring":
            s.ink(ellipse(cx, cy, 13), 5, ink, 0.4)
        elif kind == "blank":
            s.hatch(ellipse(cx, cy, 24), 50, 8, 1.6)
    s.save("sealed.svg")


def tape(s):
    """Raw: a spool of punched tape."""
    strip = curve([(-10, 96), (70, 100), (122, 74), (112, 26), (150, -14), (132, -78)])
    s.ink(strip, 46)
    s.ink(strip, 38, WHITE)
    for i, (px, py) in enumerate(resample(strip, 17)[1:-1]):
        for k in (-1, 0, 1):
            if (i * 5 + k * 3 + i * k) % 4:
                s.solid(ellipse(px + k * 3, py + k * 10, 3.5), INK)
    s.shape(ellipse(-24, 6, 92, 94), WHITE, None, 4.4, 0, 0)
    for r in (78, 65, 53):
        s.ink(ellipse(-24, 6, r, None, 10, 350), 1.9)
    s.shape(ellipse(-24, 6, 39), RED, RED2, 3.6, 0, 0)
    s.shape(ellipse(-24, 6, 11), WHITE, None, 3, 0, 0)
    for t in range(3):
        a = math.radians(30 + t * 120)
        s.solid(ellipse(-24 + 25 * math.cos(a), 6 + 25 * math.sin(a), 5.5), WHITE)


def frame(s):
    """Structure: who called whom."""
    joins = [((0, -74), (-84, 30)), ((0, -74), (88, 24)), ((88, 24), (24, 98)), ((-84, 30), (24, 98))]
    for a, b in joins:
        s.ink([a, b], 11)
        s.ink([a, b], 5, WHITE)
    for x, y, w, color, edge in ((0, -80, 92, LEAF, LEAF2), (-88, 28, 74, WHITE, None), (92, 22, 74, SUN, SUN2), (24, 100, 66, RED, RED2)):
        s.shape(rounded(x - w / 2, y - w * 0.36, w, w * 0.72, 9), color, edge, 4, 0, 0)
        c = INK if color in (WHITE, SUN) else WHITE
        for k in (-0.12, 0.1):
            s.ink([(x - w * 0.3, y + w * k), (x + w * (0.28 if k < 0 else 0.08), y + w * k)], 3.4, c, 0.4)


def swap_tag(s):
    """Meaning: a movement with its name tied to it."""
    token(s, -58, -58, "usdc", 48)
    token(s, 66, 0, "wbtc", 48)
    s.ink(curve([(-4, -92), (44, -96), (74, -60)]), 17, WHITE, 0.5)
    s.arrow(curve([(-4, -92), (44, -96), (74, -60)]), 6, head=19)
    s.ink(curve([(18, 38), (-24, 40), (-56, 4)]), 17, WHITE, 0.5)
    s.arrow(curve([(18, 38), (-24, 40), (-56, 4)]), 6, head=19)
    s.ink(curve([(-52, 40), (-36, 62), (-58, 82)]), 3)
    with s.at(16, 98, 1, -5):
        s.shape([(-78, 0), (-52, -29), (92, -29), (92, 29), (-52, 29), (-78, 0)], WHITE, None, 4, 0, 0)
        s.shape(ellipse(-52, 0, 7), INK, None, 2, 0, 0)
        s.ink([(-28, -8), (74, -8)], 4.4)
        s.ink([(-28, 9), (36, 9)], 4.4, RED)


def dossier(s):
    """Answer: a page with its evidence pinned on."""
    with s.at(0, 6, 1, -4):
        s.shape(rect(-82, -108, 168, 214), SUN, SUN2, 4, 0, 0)
    s.shape(rect(-78, -106, 156, 206), WHITE, None, 4.4, 0, 0)
    for k, w in enumerate((104, 84, 112)):
        s.shape(ellipse(-56, -74 + k * 31, 6.5), (LEAF, RED, SUN)[k], None, 2, 0, 0)
        s.ink([(-38, -74 + k * 31), (-38 + w * 0.88, -74 + k * 31)], 4)
    s.shape(ellipse(24, 52, 41), LEAF, LEAF2, 4, 0, 0)
    s.ink([(4, 53), (19, 68), (46, 36)], 8, WHITE, 0.4)
    s.ink(ellipse(-46, 58, 13), 2.4)
    s.shape(ellipse(0, -110, 11), RED, RED2, 3, 0, 0)


def stages():
    for name, draw, seed in (("raw", tape, 61), ("structure", frame, 62), ("meaning", swap_tag, 63), ("answer", dossier, 64)):
        s = Sheet(340, 320, seed)
        with s.at(150 if name == "raw" else 170, 162, 1.04 if name == "raw" else 1.18):
            draw(s)
        s.save(f"step-{name}.svg")


def moths():
    for fake in (False, True):
        s = Sheet(520, 400, 11)
        with s.at(260, 204, 2.35):
            moth(s, fake, 3)
        s.save("moth-fake.svg" if fake else "moth-real.svg")


def icons():
    s = Sheet(150, 120, 31)
    with s.at(62, 56, 0.56, -6):
        moth(s, True, 4, False)
    s.ink(ellipse(62, 54, 47), 6.5, SUN)
    s.ink(ellipse(62, 54, 51), 2.6, closed=True)
    s.ink(ellipse(62, 54, 43), 2.2, closed=True)
    s.ink([(98, 90), (128, 114)], 11, LEAF)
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


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    lens()
    loop()
    slices()
    sealed()
    stages()
    moths()
    icons()
