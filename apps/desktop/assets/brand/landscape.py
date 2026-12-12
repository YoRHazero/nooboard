"""Paper scenery for the app. Blender --background --factory-startup --python landscape.py -- <output-directory> [scale]"""

import math
from pathlib import Path
import random
import sys

import bpy
from mathutils import Vector

args = sys.argv[sys.argv.index("--") + 1 :]
output = Path(args[0])
scale = int(args[1]) if len(args) > 1 else 2
# Extend both sides for widescreen, keeping the centre 1120 units undistorted.
width = 2240
left = (1120 - width) // 2
right = left + width


def rgb(value):
    return [
        ((int(value[i : i + 2], 16) / 255 + 0.055) / 1.055) ** 2.4 for i in (0, 2, 4)
    ] + [1]


def paper(day, night):
    color = night if dark else day
    if color not in materials:
        mat = bpy.data.materials.new(color)
        mat.use_nodes = True
        tree = mat.node_tree
        tree.nodes.clear()
        light = tree.nodes.new("ShaderNodeBsdfDiffuse")
        light.inputs["Color"].default_value = rgb(color)
        tree.links.new(
            light.outputs[0], tree.nodes.new("ShaderNodeOutputMaterial").inputs[0]
        )
        materials[color] = mat
    return materials[color]


def cut(name, points, depth, mat, edge=0.48):
    # All coordinates are in the finished illustration's 1120 by 320 design space.
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(
        [(x, -depth, 320 - y) for x, y in points], [], [tuple(range(len(points)))]
    )
    mesh.update()
    if mesh.polygons[0].normal.y > 0:
        mesh.flip_normals()
    shape = bpy.data.objects.new(name, mesh)
    scene.collection.objects.link(shape)
    mesh.materials.append(mat)
    if edge:
        shape.modifiers.new("Card stock", "SOLIDIFY").thickness = edge * 2.2
        bevel = shape.modifiers.new("Cut edge", "BEVEL")
        bevel.width = edge
        bevel.segments = 3


def rectangle(name, x, y, w, h, depth, mat):
    cut(name, [(x, y), (x + w, y), (x + w, y + h), (x, y + h)], depth, mat, 0.18)


def disc(name, x, y, r, depth, mat):
    cut(
        name,
        [
            (x + r * math.cos(t * math.tau / 96), y + r * math.sin(t * math.tau / 96))
            for t in range(96)
        ],
        depth,
        mat,
        min(0.8, r * 0.12),
    )


def ridge(name, tops, depth, mat):
    cut(name, tops + [(tops[-1][0], 370), (tops[0][0], 370)], depth, mat)


def rolling(name, height, depth, mat):
    ridge(name, [(x, height(x)) for x in range(left - 45, right + 50, 4)], depth, mat)


def pine(x, y, h, d, front, shade):
    w = h * 0.235
    outline = [
        (0, 0),
        (0.58, 0.39),
        (0.34, 0.35),
        (0.8, 0.61),
        (0.5, 0.58),
        (1, 0.87),
        (0, 0.92),
    ]

    def half(sign):
        return [(x + sign * a * w, y - h + h * b) for a, b in outline]

    rectangle("Trunk", x - h * 0.032, y - h * 0.26, h * 0.064, h * 0.27, d, shade)
    cut("Fir", half(-1) + half(1)[-2:0:-1], d + 0.55, front, 0.18)
    cut("Fold", half(1), d + 0.95, shade, 0.13)


def cloud(x, y, w, h, d):
    # One long scalloped silhouette, with a little horizontal trailing strip.
    peaks = [
        (0.125, 0.18, 0.16),
        (0.27, 0.21, 0.36),
        (0.45, 0.18, 0.79),
        (0.58, 0.14, 0.95),
        (0.73, 0.16, 0.61),
        (0.91, 0.09, 0.24),
    ]
    points = []
    for j in range(151):
        u = j / 150
        v = max(b * math.sqrt(max(0, 1 - ((u - c) / a) ** 2)) for c, a, b in peaks)
        points.append((x + w * u, y - v * h))
    cut("Cloud bank", points, d, paper("fffcf2", "49647f"), 0.4)


def summit(x, y, w, h, d, light, shadow, ice):
    foot = y + h
    points = [
        (x - w, foot),
        (x - w * 0.64, y + h * 0.59),
        (x - w * 0.53, y + h * 0.51),
        (x - w * 0.38, y + h * 0.31),
        (x - w * 0.29, y + h * 0.28),
        (x - 3, y + 1),
        (x, y),
        (x + 3, y + 1.4),
        (x + w * 0.25, y + h * 0.26),
        (x + w * 0.32, y + h * 0.31),
        (x + w * 0.59, y + h * 0.61),
        (x + w * 0.72, y + h * 0.67),
        (x + w, foot),
    ]
    ridge("Peak", points, d, light)
    fold = [
        (x + w * 0.21, foot),
        (x + w * 0.12, y + h * 0.65),
        (x + w * 0.17, y + h * 0.56),
        (x + w * 0.045, y + h * 0.29),
        (x + w * 0.082, y + h * 0.20),
    ]
    cut("Fold in mountain", points[6:] + fold, d + 1, shadow, 0.28)
    if ice:
        cut(
            "Snow cap",
            points[3:10]
            + [
                (x + w * 0.215, y + h * 0.26),
                (x + w * 0.165, y + h * 0.34),
                (x + w * 0.066, y + h * 0.244),
                (x - w * 0.01, y + h * 0.38),
                (x - w * 0.08, y + h * 0.222),
                (x - w * 0.19, y + h * 0.345),
                (x - w * 0.21, y + h * 0.27),
            ],
            d + 2,
            paper("fafbf4", "9cb4ca"),
            0.24,
        )


def cabin(x, y, s, d):
    def panel(name, coords, z, mat):
        cut(name, [(x + s * a, y + s * b) for a, b in coords], d + z, mat, 0.19)

    panel(
        "Front",
        [(0, 0), (0, -13), (11, -24), (22, -13), (22, 0)],
        1,
        paper("fff6dc", "587390"),
    )
    panel(
        "Gable", [(22, 0), (22, -15), (47, -15), (47, 0)], 1, paper("c8d9dc", "324c69")
    )
    panel(
        "Chimney",
        [(34, -17), (34, -29), (38, -29), (38, -17)],
        1,
        paper("5b7685", "203852"),
    )
    panel(
        "Roof",
        [(9, -25), (37, -25), (51, -12), (22, -12)],
        2,
        paper("456384", "162c48"),
    )
    panel(
        "Eave", [(-3, -12), (9, -25), (12, -25), (0, -12)], 2, paper("7797ab", "9cb7d4")
    )
    panel("Door", [(8, 0), (8, -9), (13, -9), (13, 0)], 3, paper("55758a", "ffc765"))
    for i in [27, 37]:
        rectangle(
            "Window",
            x + s * i,
            y - s * 9,
            s * 5,
            s * 5,
            d + 3,
            paper("f0b459", "ffe198"),
        )


for dark in [False, True]:
    bpy.ops.wm.read_factory_settings(use_empty=True)
    materials = {}
    random.seed(147)
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.samples = 18
    scene.cycles.max_bounces = 2
    scene.cycles.use_denoising = True
    scene.render.resolution_x = width * scale
    scene.render.resolution_y = 320 * scale
    scene.render.resolution_percentage = 100
    scene.view_settings.view_transform = "Standard"
    scene.world = bpy.data.worlds.new("Studio")
    scene.world.use_nodes = True
    background = next(n for n in scene.world.node_tree.nodes if n.type == "BACKGROUND")
    background.inputs[0].default_value = (1, 1, 1, 1)
    background.inputs[1].default_value = 0.62
    bpy.ops.object.light_add(type="SUN", location=(-500, -1200, 800))
    sun = bpy.context.object
    sun.rotation_euler = Vector((0.62, 1, -0.65)).to_track_quat("-Z", "Y").to_euler()
    sun.data.angle = 0.69
    sun.data.energy = 1.77
    bpy.ops.object.camera_add(location=(560, -600, 160), rotation=(math.pi / 2, 0, 0))
    scene.camera = bpy.context.object
    scene.camera.data.type = "ORTHO"
    scene.camera.data.ortho_scale = width
    scene.camera.data.clip_end = 1500
    rectangle("Sky", left - 50, -50, width + 100, 450, 0, paper("dceef7", "1b304a"))
    disc("Moon" if dark else "Sun", 682, 134, 40, 6, paper("ffd187", "fff2c4"))
    if dark:
        for i in range(150):
            x = random.uniform(left, right)
            if 15 < x < 460 or 630 < x < 735:
                continue
            disc(
                "Star",
                x,
                random.uniform(64, 174),
                random.uniform(0.35, 1.25),
                4,
                paper("ffffff", "e8dcbc"),
            )
    random.seed(147)
    cloud(-160, 120, 177, 39, 9)
    cloud(378, 91, 82, 15, 11)
    cloud(541, 153, 145, 24, 11)
    cloud(1260, 84, 139, 25, 8)
    cloud(987, 126, 161, 42, 11)
    rolling(
        "Distant mist",
        lambda x: 177 + 16 * math.sin(x / 128) + 7 * math.sin(x / 38),
        18,
        paper("c4dce7", "36516e"),
    )
    summit(
        -165,
        107,
        200,
        154,
        23,
        paper("9cbfd4", "4b6b87"),
        paper("7da5c2", "34536f"),
        True,
    )
    summit(
        1227,
        121,
        193,
        150,
        18,
        paper("adc8d9", "496b90"),
        paper("8db5ce", "325478"),
        True,
    )
    summit(
        608,
        148,
        139,
        90,
        22,
        paper("b6d0dc", "425e7e"),
        paper("a5c0d3", "314967"),
        False,
    )
    summit(
        996,
        102,
        186,
        117,
        23,
        paper("a4c6da", "496b90"),
        paper("85abc6", "325478"),
        True,
    )
    summit(
        520,
        118,
        164,
        126,
        29,
        paper("9cbfd4", "4b6b87"),
        paper("7da5c2", "34536f"),
        True,
    )
    summit(
        717,
        154,
        154,
        94,
        32,
        paper("a6c8d9", "45688a"),
        paper("8db5ce", "35577b"),
        False,
    )
    summit(
        21,
        166,
        147,
        94,
        27,
        paper("accbdd", "486688"),
        paper("8eb3cf", "365576"),
        False,
    )

    def far(x):
        return 204 + 17 * math.sin(x / 95) - 11 * math.cos(x / 65)

    rolling("Meadow", far, 44, paper("88b6be", "2d4f68"))
    for i in range(92):
        x = random.uniform(-10, 1130)
        if 32 < x < 385:
            continue
        pine(
            x,
            far(x) + 4,
            random.uniform(10, 28),
            41,
            paper("719fad", "28475f"),
            paper("6994a8", "254561"),
        )

    def hill(x):
        return 194 + 40 * math.sin((x - 40) / 322) + 8 * math.sin((x - 42) / 65)

    rolling("Blue ridge", hill, 55, paper("638fa7", "203d56"))
    for x, h in [
        (6, 58),
        (29, 30),
        (378, 37),
        (422, 51),
        (455, 29),
        (570, 48),
        (623, 24),
        (836, 55),
        (892, 46),
        (1027, 33),
        (1051, 51),
        (1106, 68),
    ]:
        pine(
            x, hill(x) + 4, h, 52, paper("557f96", "1c394f"), paper("446d8a", "192f4b")
        )

    def bank(x):
        return 247 - 51 * math.cos(x / 178) + 8 * math.sin(x / 37)

    for x, h in [
        (36, 34),
        (75, 24),
        (139, 13),
        (952, 47),
        (980, 33),
        (1092, 66),
        (1120, 55),
    ]:
        pine(
            x, bank(x) + 1, h, 66, paper("365f76", "162f42"), paper("2a5066", "0f2337")
        )
    cabin(1001, bank(1001) - 6, 0.94, 68)
    cabin(1053, bank(1053) - 3, 0.58, 69)
    rolling("Near ridge", bank, 75, paper("426d82", "1b3346"))

    def front(x):
        return 270 + 19 * math.sin((x - 95) / 160) + 4 * math.cos(x / 36)

    for x, h in [
        (5, 84),
        (32, 71),
        (64, 59),
        (91, 36),
        (1045, 58),
        (1074, 68),
        (1110, 96),
    ]:
        pine(x, front(x), h, 83, paper("305266", "102437"), paper("233f53", "0e1d30"))
    for x in [*range(left, -13, 19), *range(1146, right + 1, 20)]:
        pine(
            x + random.uniform(-8, 8),
            front(x) + 6,
            random.uniform(50, 106),
            83,
            paper("305266", "102437"),
            paper("233f53", "0e1d30"),
        )
    rolling("Foreground", front, 90, paper("2e505e", "142838"))
    rolling(
        "Paper drift",
        lambda x: 255 + 14 * math.sin(x / 78) + 6 * math.sin((x - 20) / 59),
        101,
        paper("c0d5de", "213448"),
    )
    rolling(
        "Fold at the foot",
        lambda x: 283 + 10 * math.sin((x - 80) / 90),
        112,
        paper("eaf0f3", "182534"),
    )
    scene.render.filepath = str(output / ("night.png" if dark else "day.png"))
    bpy.ops.render.render(write_still=True)
