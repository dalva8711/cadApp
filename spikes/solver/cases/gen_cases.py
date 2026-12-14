#!/usr/bin/env python3
"""Generates the shared solver test sketches S1-S5 (spike C, tasks 1.15-1.16).

Run:  python3 -I spikes/solver/cases/gen_cases.py   (writes S1..S5.json next to this file)

Schema (all lengths in mm, angles in degrees):
  entities:     point {id, x, y} | line {id, p0, p1} | arc {id, center, start, end} (CCW start->end)
                | circle {id, center, radius}
  constraints:  {id, type, ...} with type in coincident, horizontal, vertical, parallel,
                perpendicular, tangent, equal, distance, radius, angle, fixed
  The point/radius values in `entities` are the INITIAL GUESS (design geometry perturbed with
  a fixed seed). `reference` holds the exact design geometry where the solution is unique.
  `drag` (S2, S3): {point, mode_hint, path: [[x, y], ...]}.
"""
import json
import math
import os
import random

HERE = os.path.dirname(os.path.abspath(__file__))


class Sk:
    def __init__(self, name, description):
        self.name = name
        self.description = description
        self.points = {}  # id -> (x, y) exact design
        self.entities = []
        self.constraints = []
        self.circles = {}  # id -> radius
        self.k = 0

    def pt(self, pid, x, y):
        self.points[pid] = (float(x), float(y))
        self.entities.append({"id": pid, "type": "point"})
        return pid

    def line(self, lid, a, b):
        """Line with its own two endpoints (FreeCAD style). a, b are (x, y)."""
        self.pt(lid + ".p0", *a)
        self.pt(lid + ".p1", *b)
        self.entities.append({"id": lid, "type": "line", "p0": lid + ".p0", "p1": lid + ".p1"})
        return lid

    def arc(self, aid, c, s, e):
        self.pt(aid + ".c", *c)
        self.pt(aid + ".s", *s)
        self.pt(aid + ".e", *e)
        self.entities.append({"id": aid, "type": "arc", "center": aid + ".c", "start": aid + ".s", "end": aid + ".e"})
        return aid

    def circle(self, cid, c, r):
        self.pt(cid + ".c", *c)
        self.circles[cid] = float(r)
        self.entities.append({"id": cid, "type": "circle", "center": cid + ".c", "radius": float(r)})
        return cid

    def con(self, typ, cid=None, **kw):
        if cid is None:
            cid = "k%d" % self.k
        self.k += 1
        d = {"id": cid, "type": typ}
        d.update(kw)
        self.constraints.append(d)
        return cid

    def write(self, perturb_mm, seed, expected, reference=True, drag=None, extra=None, ref_exclude=()):
        rng = random.Random(seed)
        ents = []
        for e in self.entities:
            e = dict(e)
            if e["type"] == "point":
                x, y = self.points[e["id"]]
                e["x"] = round(x + rng.uniform(-perturb_mm, perturb_mm), 6)
                e["y"] = round(y + rng.uniform(-perturb_mm, perturb_mm), 6)
            elif e["type"] == "circle":
                e["radius"] = round(e["radius"] + rng.uniform(-perturb_mm, perturb_mm) * 0.5, 6)
            ents.append(e)
        out = {
            "name": self.name,
            "description": self.description,
            "units": "mm, degrees",
            "initial_perturbation_mm": perturb_mm,
            "perturbation_seed": seed,
            "expected": expected,
            "entities": ents,
            "constraints": self.constraints,
        }
        if reference:
            ref = {pid: [x, y] for pid, (x, y) in self.points.items()
                   if not any(pid.startswith(p) for p in ref_exclude)}
            for cid, r in self.circles.items():
                ref[cid + ".r"] = r
            out["reference"] = ref
        if drag is not None:
            out["drag"] = drag
        if extra:
            out.update(extra)
        with open(os.path.join(HERE, self.name + ".json"), "w") as f:
            json.dump(out, f, indent=1)
        print(self.name, "constraints:", len(self.constraints), "entities:", len(self.entities))


def chain_coincident(s, pairs):
    for a, b in pairs:
        s.con("coincident", a=a, b=b)


# ---------------------------------------------------------------- S1
def s1():
    s = Sk("S1", "Fully constrained L-bracket profile: 6 lines, 2 tangent arcs (fillet r5 + rounded top),"
                 " 45 deg chamfer. Exercises coincident, horizontal, vertical, parallel, perpendicular,"
                 " tangent, equal, distance, radius, angle, fixed. DOF = 0.")
    s.line("L1", (5, 0), (60, 0))       # base
    s.line("L2", (60, 0), (60, 10))     # right end
    s.line("L3", (60, 10), (15, 10))    # top of base
    s.arc("A1", (15, 15), (10, 15), (15, 10))  # inner fillet r5 (CCW 180 -> 270 deg)
    s.line("L4", (10, 15), (10, 50))    # inner upright face
    s.arc("A2", (5, 50), (10, 50), (0, 50))    # rounded top r5 (CCW 0 -> 180 deg)
    s.line("L6", (0, 50), (0, 5))       # outer upright face
    s.line("L7", (0, 5), (5, 0))        # chamfer
    s.con("fixed", "fix_L1p0", point="L1.p0", x=5.0, y=0.0)
    chain_coincident(s, [("L1.p1", "L2.p0"), ("L2.p1", "L3.p0"), ("L3.p1", "A1.e"), ("A1.s", "L4.p0"),
                         ("L4.p1", "A2.s"), ("A2.e", "L6.p0"), ("L6.p1", "L7.p0"), ("L7.p1", "L1.p0")])
    s.con("horizontal", line="L1")
    s.con("perpendicular", a="L1", b="L2")
    s.con("parallel", a="L3", b="L1")
    s.con("vertical", line="L4")
    s.con("vertical", line="L6")
    s.con("tangent", a="L3", b="A1")
    s.con("tangent", a="L4", b="A1")
    s.con("tangent", a="L4", b="A2")
    s.con("tangent", a="L6", b="A2")
    s.con("distance", a="L1.p0", b="L1.p1", value=55.0)
    s.con("distance", a="L2.p0", b="L2.p1", value=10.0)
    s.con("distance", a="L6.p0", b="L6.p1", value=45.0)
    s.con("distance", a="L7.p0", b="L7.p1", value=5.0 * math.sqrt(2.0))
    s.con("radius", curve="A1", value=5.0)
    s.con("equal", a="A1", b="A2")
    s.con("angle", a="L1", b="L7", value=-45.0)
    s.write(0.8, 1, {"dof": 0, "redundant": [], "conflicting": []})


# ---------------------------------------------------------------- S2
def plate(s):
    # outer rounded rectangle 100 x 60, r8
    s.line("Lb", (8, 0), (92, 0))
    s.line("Lr", (100, 8), (100, 52))
    s.line("Lt", (92, 60), (8, 60))
    s.line("Ll", (0, 52), (0, 8))
    s.arc("BR", (92, 8), (92, 0), (100, 8))
    s.arc("TR", (92, 52), (100, 52), (92, 60))
    s.arc("TL", (8, 52), (8, 60), (0, 52))
    s.arc("BL", (8, 8), (0, 8), (8, 0))
    chain_coincident(s, [("Lb.p1", "BR.s"), ("BR.e", "Lr.p0"), ("Lr.p1", "TR.s"), ("TR.e", "Lt.p0"),
                         ("Lt.p1", "TL.s"), ("TL.e", "Ll.p0"), ("Ll.p1", "BL.s"), ("BL.e", "Lb.p0")])
    s.con("horizontal", line="Lb")
    s.con("horizontal", line="Lt")
    s.con("vertical", line="Lr")
    s.con("vertical", line="Ll")
    for l, a in [("Lb", "BR"), ("Lr", "BR"), ("Lr", "TR"), ("Lt", "TR"), ("Lt", "TL"), ("Ll", "TL"),
                 ("Ll", "BL"), ("Lb", "BL")]:
        s.con("tangent", a=l, b=a)
    s.con("radius", curve="BR", value=8.0)
    for a in ["TR", "TL", "BL"]:
        s.con("equal", a="BR", b=a)
    s.con("fixed", point="BL.c", x=8.0, y=8.0)
    s.con("distance", a="Ll.p0", b="Lr", value=100.0)
    s.con("distance", a="Lb.p0", b="Lt", value=60.0)
    # 4 holes r3, 15 mm from the edges
    for name, c, lines in [("H1", (15, 15), ("Lb", "Ll")), ("H2", (85, 15), ("Lb", "Lr")),
                           ("H3", (85, 45), ("Lt", "Lr")), ("H4", (15, 45), ("Lt", "Ll"))]:
        s.circle(name, c, 3.0)
        if name == "H1":
            s.con("radius", curve="H1", value=3.0)
        else:
            s.con("equal", a="H1", b=name)
        for l in lines:
            s.con("distance", a=name + ".c", b=l, value=15.0)
    # rectangular pocket 30 x 20 at (35, 20)
    s.line("Pb", (35, 20), (65, 20))
    s.line("Pr", (65, 20), (65, 40))
    s.line("Pt", (65, 40), (35, 40))
    s.line("Pl", (35, 40), (35, 20))
    chain_coincident(s, [("Pb.p1", "Pr.p0"), ("Pr.p1", "Pt.p0"), ("Pt.p1", "Pl.p0"), ("Pl.p1", "Pb.p0")])
    s.con("horizontal", line="Pb")
    s.con("vertical", line="Pr")
    s.con("parallel", a="Pt", b="Pb")
    s.con("perpendicular", a="Pl", b="Pb")
    s.con("distance", a="Pb.p0", b="Pb.p1", value=30.0)
    s.con("distance", a="Pr.p0", b="Pr.p1", value=20.0)
    s.con("distance", a="Pb.p0", b="Ll", value=35.0)
    s.con("distance", a="Pb.p0", b="Lb", value=20.0)
    # 30 deg construction line from the pocket corner
    s.line("Ld", (65, 40), (65 + 10 * math.cos(math.radians(30)), 40 + 10 * math.sin(math.radians(30))))
    s.con("coincident", a="Ld.p0", b="Pt.p0")
    s.con("distance", a="Ld.p0", b="Ld.p1", value=10.0)
    s.con("angle", a="Pb", b="Ld", value=30.0)


def slot(s):
    # horizontal slot, 20 mm between centres, r3; position left FREE (2 DOF) for the drag test
    s.line("Sb", (40, 47), (60, 47))
    s.line("St", (60, 53), (40, 53))
    s.arc("SR", (60, 50), (60, 47), (60, 53))
    s.arc("SL", (40, 50), (40, 53), (40, 47))
    chain_coincident(s, [("Sb.p1", "SR.s"), ("SR.e", "St.p0"), ("St.p1", "SL.s"), ("SL.e", "Sb.p0")])
    s.con("horizontal", line="Sb")
    for l, a in [("Sb", "SR"), ("St", "SR"), ("St", "SL"), ("Sb", "SL")]:
        s.con("tangent", a=l, b=a)
    s.con("radius", curve="SR", value=3.0)
    s.con("equal", a="SL", b="SR")
    s.con("distance", a="SL.c", b="SR.c", value=20.0)


def s2():
    s = Sk("S2", "Mounting plate: rounded 100x60 outline (r8), 4 holes, 30x20 pocket, 30 deg line, and a"
                 " free-floating slot. 68 constraints. DOF = 2 (slot translation). Drag: slot left-arc"
                 " centre along a 200-step Lissajous path (<= 0.5 mm per step).")
    plate(s)
    slot(s)
    path = []
    cx, cy = 40.0, 50.0
    for i in range(1, 201):
        t = 2 * math.pi * i / 200
        path.append([round(cx + 6 * math.sin(t), 9), round(cy + 3 * math.sin(2 * t), 9)])
    s.write(0.8, 2, {"dof": 2, "redundant": [], "conflicting": []},
            drag={"point": "SL.c", "start_from": "solved", "path": path},
            ref_exclude=("Sb.", "St.", "SR.", "SL."))  # slot position is free


# ---------------------------------------------------------------- S3
def s3():
    s = Sk("S3", "Crank-rocker four-bar linkage with a coupler triangle (DOF = 1). Drag the crank pin P"
                 " along a circle of radius 10.5 (0.5 mm OFF the reachable r=10 circle) for 200 steps"
                 " over 270 deg, so a temporary fix is infeasible and the solver must project."
                 " Non-dragged points must move smoothly (no branch flips).")
    A = (0.0, 0.0)
    B = (40.0, 0.0)
    lc, lp, lr, lt = 10.0, 35.0, 30.0, 20.0

    def config(theta):
        P = (lc * math.cos(theta), lc * math.sin(theta))
        dx, dy = B[0] - P[0], B[1] - P[1]
        d = math.hypot(dx, dy)
        a = (lp * lp - lr * lr + d * d) / (2 * d)
        h = math.sqrt(lp * lp - a * a)
        mx, my = P[0] + a * dx / d, P[1] + a * dy / d
        Q = (mx - h * dy / d, my + h * dx / d)  # upper branch
        ux, uy = Q[0] - P[0], Q[1] - P[1]
        L = math.hypot(ux, uy)
        hh = math.sqrt(lt * lt - (L / 2) ** 2)
        R = (P[0] + ux / 2 - hh * uy / L, P[1] + uy / 2 + hh * ux / L)  # apex above coupler
        return P, Q, R

    th0 = math.radians(60)
    P, Q, R = config(th0)
    s.line("G", A, B)
    s.line("crank", A, P)
    s.line("coupler", P, Q)
    s.line("rocker", Q, B)
    s.line("tri1", P, R)
    s.line("tri2", R, Q)
    s.con("fixed", point="G.p0", x=A[0], y=A[1])
    s.con("fixed", point="G.p1", x=B[0], y=B[1])
    chain_coincident(s, [("crank.p0", "G.p0"), ("rocker.p1", "G.p1"), ("crank.p1", "coupler.p0"),
                         ("coupler.p1", "rocker.p0"), ("tri1.p0", "coupler.p0"), ("tri1.p1", "tri2.p0"),
                         ("tri2.p1", "coupler.p1")])
    s.con("distance", a="crank.p0", b="crank.p1", value=lc)
    s.con("distance", a="coupler.p0", b="coupler.p1", value=lp)
    s.con("distance", a="rocker.p0", b="rocker.p1", value=lr)
    s.con("distance", a="tri1.p0", b="tri1.p1", value=lt)
    s.con("distance", a="tri2.p0", b="tri2.p1", value=lt)
    path = []
    prev = (P, Q, R)
    max_step = 0.0
    for i in range(1, 201):
        th = th0 + math.radians(270) * i / 200
        path.append([round(10.5 * math.cos(th), 9), round(10.5 * math.sin(th), 9)])
        cur = config(th)
        for a, b in zip(prev[1:], cur[1:]):
            max_step = max(max_step, math.hypot(a[0] - b[0], a[1] - b[1]))
        prev = cur
    s.write(0.0, 3, {"dof": 1, "redundant": [], "conflicting": []},
            drag={"point": "crank.p1", "start_from": "initial", "path": path,
                  "analytic_max_step_mm_non_dragged": round(max_step, 6)})


# ---------------------------------------------------------------- S4
def s4():
    s = Sk("S4", "Over-constrained 50x30 rectangle. 'k_par' (top parallel to bottom) is REDUNDANT"
                 " (already implied by the two horizontals). 'k_top60' (top length 60) CONFLICTS with"
                 " the bottom length 50 + verticals. Constraint order = order the user added them.")
    s.line("B", (0, 0), (50, 0))
    s.line("R", (50, 0), (50, 30))
    s.line("T", (50, 30), (0, 30))
    s.line("Lf", (0, 30), (0, 0))
    s.con("fixed", point="B.p0", x=0.0, y=0.0)
    chain_coincident(s, [("B.p1", "R.p0"), ("R.p1", "T.p0"), ("T.p1", "Lf.p0"), ("Lf.p1", "B.p0")])
    s.con("horizontal", line="B")
    s.con("horizontal", line="T")
    s.con("vertical", line="R")
    s.con("vertical", line="Lf")
    s.con("distance", a="B.p0", b="B.p1", value=50.0)
    s.con("distance", a="R.p0", b="R.p1", value=30.0)
    s.con("parallel", "k_par", a="T", b="B")
    s.con("distance", "k_top60", a="T.p0", b="T.p1", value=60.0)
    s.write(0.8, 4, {"dof": 0, "redundant": ["k_par"], "conflicting": ["k_top60"]}, reference=False)


# ---------------------------------------------------------------- S5
def s5():
    s = Sk("S5", "Under-constrained: rectangle with fixed corner, H/V and width only (height free = 1 DOF),"
                 " a 30 deg arm of fixed length off the top-right corner (0 DOF added), and a circle with"
                 " only its radius set (position free = 2 DOF). Expected DOF = 3.")
    s.line("B", (0, 0), (40, 0))
    s.line("R", (40, 0), (40, 25))
    s.line("T", (40, 25), (0, 25))
    s.line("Lf", (0, 25), (0, 0))
    s.line("Arm", (40, 25), (40 + 20 * math.cos(math.radians(30)), 25 + 20 * math.sin(math.radians(30))))
    s.circle("C", (20, 12), 5.0)
    s.con("fixed", point="B.p0", x=0.0, y=0.0)
    chain_coincident(s, [("B.p1", "R.p0"), ("R.p1", "T.p0"), ("T.p1", "Lf.p0"), ("Lf.p1", "B.p0")])
    s.con("horizontal", line="B")
    s.con("horizontal", line="T")
    s.con("vertical", line="R")
    s.con("vertical", line="Lf")
    s.con("distance", a="B.p0", b="B.p1", value=40.0)
    s.con("coincident", a="Arm.p0", b="R.p1")
    s.con("distance", a="Arm.p0", b="Arm.p1", value=20.0)
    s.con("angle", a="B", b="Arm", value=30.0)
    s.con("radius", curve="C", value=5.0)
    s.write(0.8, 5, {"dof": 3, "redundant": [], "conflicting": []}, reference=False)


if __name__ == "__main__":
    s1()
    s2()
    s3()
    s4()
    s5()


def scaled(k):
    """S2 replicated k times side by side (x offset 120 mm per copy), for the scaling probe.
    Only copy 0's slot is dragged. Written to cases/scale/S2x<k>.json."""
    src = json.load(open(os.path.join(HERE, "S2.json")))
    ents, cons, ref = [], [], {}
    keys = ("p0", "p1", "center", "start", "end", "a", "b", "line", "curve", "point")
    for i in range(k):
        dx = 120.0 * i
        pre = "c%d/" % i
        for e in src["entities"]:
            e = dict(e)
            e["id"] = pre + e["id"]
            for kk in keys:
                if kk in e:
                    e[kk] = pre + e[kk]
            if e["type"] == "point":
                e["x"] += dx
            ents.append(e)
        for c in src["constraints"]:
            c = dict(c)
            c["id"] = pre + c["id"]
            for kk in keys:
                if kk in c and isinstance(c[kk], str):
                    c[kk] = pre + c[kk]
            if c["type"] == "fixed":
                c["x"] += dx
            cons.append(c)
        for rid, v in src["reference"].items():
            ref[pre + rid] = [v[0] + dx, v[1]] if isinstance(v, list) else v
    out = dict(src)
    out.update(name="S2x%d" % k, entities=ents, constraints=cons, reference=ref,
               expected={"dof": 2 * k, "redundant": [], "conflicting": []})
    out["drag"] = dict(src["drag"], point="c0/" + src["drag"]["point"], path=src["drag"]["path"][:50])
    os.makedirs(os.path.join(HERE, "scale"), exist_ok=True)
    json.dump(out, open(os.path.join(HERE, "scale", "S2x%d.json" % k), "w"))
    print(out["name"], "constraints:", len(cons))


if __name__ == "__main__":
    for k in (5, 10):
        scaled(k)
