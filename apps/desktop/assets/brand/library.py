"""Blender --background --factory-startup --python library.py -- <output dir> [scale]
Cotton rests on the top book at (260, 314) in a 520 x 460 window.
"""
from math import cos, pi, sin
from pathlib import Path
from random import uniform
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).parent))
import grove
from grove import ball, fan, flower, twig
from postroom import block, brass, edge, grain, green, pot, render, trim, wood


def arch(radius, width, z, color):
    points = [(260 - radius, 386, z, width)]
    for i in range(17):
        a = i * pi / 16
        points.append((260 - radius * cos(a), 225 - radius * sin(a), z, width))
    points.append((260 + radius, 386, z, width))
    twig(points, color)


def spine(x, height, width, color, angle=0):
    # The front face and the gilt bands share a pivot at the base of the book.
    def piece(up, z, w, h, depth, r, material):
        block((x + sin(angle)*up, 383 - cos(angle)*up, z), (w, h, depth), r, material, angle)

    piece(height/2, 71, width, height, 56, 4, color)
    for offset in [10, 15, height-12]:
        piece(offset, 99, width-1, 2.5, 2.5, 1, "F5BC62")
    piece(height-31, 99, width-9, 21, 3, 1.4, "FFE3A9")


def library():
    for size, width, z, color in [(199, 24, -8, grain), (198, 22, 12, wood),
                                  (182, 6, 28, trim), (201, 16, 32, edge),
                                  (216, 5, 34, wood), (207, 2, 47, trim)]:
        arch(size, width, z, color)
    for x in (59, 461):
        for y in (223, 352):
            block((x, y, 28), (50, 16, 46), 5, wood)
            block((x, y-3, 49), (51, 7, 13), 3, trim)
            ball((x, y+3, 53), (4, 4, 2), brass)
        block((x+(-22 if x>260 else 22), 417, 3), (33, 63, 47), 7, wood)
        ball((x+(-22 if x>260 else 22), 432, 29), (4, 4, 2), brass)
    block((260, 409, 36), (475, 29, 90), 9, "8C4D2E")
    block((260, 398, 39), (495, 27, 103), 8, "C58147")
    block((260, 386, 42), (501, 13, 108), 6, trim)
    for _ in range(14):
        x, y = uniform(30, 426), uniform(394, 405)
        twig([(x, y, 91, .12), (x+22, y+uniform(-2,2), 91, .65),
              (x+uniform(42,66), y, 91, .1)], "AE683C")

    spine(55, 110, 26, "357C69")
    spine(82, 131, 24, "AB543A")
    spine(123, 105, 22, "D29236", -.17)
    for x, y, width, color in [(254, 370, 176, green), (268, 348, 162, "BE6346"),
                                (260, 326, 170, "356A78")]:
        block((x,y,61), (width,24,74), 4, color)
        block((x+4,y,94), (width-14,15,15), 3, "FFE8B7")
        block((x-width/2+6,y,99), (12,23,8), 3, color)
        block((x+6,y-3,102), (width-26,1.6,1), .6, "DEB680")
    block((211, 343, 104), (16,41,4), 1.7, "C74835")
    block((211, 363, 103), (11,11,4), 1, "C74835", pi/4)
    pot(430, 385, 72, 1.34, "3B8C79")
    # A trailing vine, leaving the middle of the arch free for the bird.
    for x,y,a,length in [(55,214,1.35,46), (66,177,1.2,54), (87,134,1.5,55),
                         (121,98,1.65,48), (151,65,2.05,47), (189,40,2.36,35),
                         (357,56,1.1,45), (391,79,.96,53), (420,111,1.2,42)]:
        fan(x, y, 59, a, length, 6, grove.shade, 2.6)
        fan(x, y, 82, a, length*.79, 5, grove.greens, 2.7)
    for x,y,r in [(68,185,10), (96,149,7), (133,98,10), (378,79,10), (411,114,8)]:
        flower(x, y, 102, r)


if __name__ == "__main__":
    args = sys.argv[sys.argv.index("--") + 1:]
    render(library, 520, 460, Path(args[0]), int(args[1]) if len(args)>1 else 2, night=True)
