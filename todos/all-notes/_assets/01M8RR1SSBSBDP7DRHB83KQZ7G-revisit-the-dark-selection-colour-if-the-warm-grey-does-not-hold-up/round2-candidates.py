"""Candidate fills for round 2: hex and contrast against the dark surface 191919."""
import colorsys
import sys

sys.argv = ["x"]
exec(open(__file__.replace("round2-candidates.py", "contrast.py")).read().split("tint =")[0])

A = {3: 0x331E0B, 4: 0x462100, 5: 0x562800, 6: 0x66350C, 9: 0xF76B15}
B = {3: 0x0D2847, 4: 0x003362, 5: 0x004074}


def over(fg, bg, a):
    return sum(round((fg >> s & 255) * a + (bg >> s & 255) * (1 - a)) << s for s in (16, 8, 0))


def desat(c, f=0.5):
    r, g, b = (c >> 16 & 255) / 255, (c >> 8 & 255) / 255, (c & 255) / 255
    h, l, s = colorsys.rgb_to_hls(r, g, b)
    r, g, b = colorsys.hls_to_rgb(h, l, s * f)
    return round(r * 255) << 16 | round(g * 255) << 8 | round(b * 255)


def show(name, c):
    print(f"{name:42s} {c:06x} {ratio(c, SURFACE):.3f}")


show("n4", N[4])
show("n5", N[5])
show("n6", N[6])
for n in (3, 4, 5):
    for a in (0.35, 0.5, 0.65):
        show(f"n4 + accent{n} {int(a*100)}%", over(A[n], N[4], a))
for n in (4, 5):
    for a in (0.35, 0.5, 0.65):
        show(f"n4 + blue{n} {int(a*100)}%", over(B[n], N[4], a))
for a in (0.05, 0.08, 0.1, 0.15, 0.2):
    show(f"n6 + accent9 {int(a*100)}%", over(A[9], N[6], a))
for a in (0.2, 0.3):
    show(f"n5 + accent5 {int(a*100)}%", over(A[5], N[5], a))
for n in (5, 6):
    show(f"accent{n} sat x0.5", desat(A[n]))
show("n6 + accent6 20%", over(A[6], N[6], 0.2))
show("n6 + accent5 20%", over(A[5], N[6], 0.2))
print("--- more")
for base in (4, 5):
    for a in (0.5, 0.65, 0.8):
        show(f"n{base} + accent6 {int(a*100)}%", over(A[6], N[base], a))
for a in (0.5, 0.65, 0.8):
    show(f"n4 + blue6(104d87) {int(a*100)}%", over(0x104D87, N[4], a))
show("n6 + blue5 35% ", over(B[5], N[6], 0.35))
