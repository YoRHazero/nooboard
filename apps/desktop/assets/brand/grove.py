"""Make the flexible bough and overhanging canopy with orthographic Cycles lighting.
Blender --background --factory-startup --python grove.py -- <output dir> [scale=2] [layer=all]
One design unit is 1/960 of the clipboard workspace on the bough. Camera
overscan adds 48 pixels above its model. Convert the six rendered PNG layers
with cwebp -m 6 -q 92 and put the WebP files in public/mascot.
"""

import math
from pathlib import Path
import random
import sys

import bpy
from mathutils import Vector

rand = random.uniform
choose = random.choice
sin, cos, pi = math.sin, math.cos, math.pi


def rgb(value):
    return [
        ((int(value[i : i + 2], 16) / 255 + 0.055) / 1.055) ** 2.4 for i in (0, 2, 4)
    ] + [1]


def paint(color):
    if color in materials:
        return materials[color]
    mat = bpy.data.materials.new(color)
    mat.use_nodes = True
    tree = mat.node_tree
    shader = next(n for n in tree.nodes if n.type == "BSDF_PRINCIPLED")
    shader.inputs["Base Color"].default_value = rgb(color)
    shader.inputs["Roughness"].default_value = 0.75
    shader.inputs["Specular IOR Level"].default_value = 0.17
    materials[color] = mat
    return mat


# All points are (right, down, towards viewer). Model in centimetres.
def xyz(p):
    return Vector((p[0], -p[2], -p[1])) * 0.01


def smooth(name, obj, color):
    obj.name = name
    for f in obj.data.polygons:
        f.use_smooth = True
    obj.data.materials.append(paint(color))
    return obj


def ball(center, size, color, angle=0):
    bpy.ops.mesh.primitive_uv_sphere_add(segments=20, ring_count=12, location=xyz(center))
    obj = bpy.context.object
    obj.scale = xyz((size[0], -size[1], -size[2]))
    obj.rotation_euler.y = angle
    return smooth("Seed", obj, color)


def twig(points, color="95653F"):
    curve = bpy.data.curves.new("Stem", "CURVE")
    curve.dimensions = "3D"
    curve.resolution_u = 12
    curve.bevel_depth = 0.01
    curve.bevel_resolution = 5
    curve.use_fill_caps = True
    spline = curve.splines.new("BEZIER")
    spline.bezier_points.add(len(points) - 1)
    for point, (x, y, z, radius) in zip(spline.bezier_points, points):
        point.co = xyz((x, y, z))
        point.handle_left_type = point.handle_right_type = "AUTO"
        point.radius = radius
    obj = bpy.data.objects.new("Stem", curve)
    scene.collection.objects.link(obj)
    obj.data.materials.append(paint(color))


greens = ["64AD70", "409679", "92C657", "ADD052", "6EB35D"]
shade = ["348977", "488F60", "287668", "367D5F"]
tips = ["BAD651", "9DCA50", "D6DA5F"]


def leaf(start, end, w, color, roll=None):
    # Rolled, cupped leaf with a slightly recessed midrib.
    a = Vector(start)
    delta = Vector(end) - a
    roll = rand(-0.76, 0.76) if roll is None else roll
    u = Vector((-delta.y, delta.x, 0)).normalized()
    v = delta.normalized().cross(u)
    side = u * cos(roll) + v * sin(roll)
    up = v * cos(roll) - u * sin(roll)
    bend, curl = w * rand(-0.46, 0.46), w * rand(0.26, 0.83)
    points, faces, vein = [], [], []
    n, m = 17, 12
    for i in range(n + 1):
        t = i / n
        center = a + delta * t + (side * bend + up * curl) * sin(pi * t)
        radius = w * (0.008 + sin(pi * t) ** 0.78 * (1.26 - 0.52 * t))
        if i <= 14 and i % 2 == 0:
            vein.append((*center, w * (0.04 - t * 0.042)))
        for j in range(m + 1):
            s = j * 2 / m - 1
            p = center + radius * (s * side + (0.36 * abs(s) - 0.53 * s * s) * up)
            points.append(xyz(p))
            k = len(points) - 1
            if i and j:
                faces.append((k - m - 2, k - m - 1, k, k - 1))
    mesh = bpy.data.meshes.new("Blade")
    mesh.from_pydata(points, [], faces)
    obj = bpy.data.objects.new("Blade", mesh)
    scene.collection.objects.link(obj)
    smooth("Blade", obj, color)
    obj.modifiers.new("Skin", "SOLIDIFY").thickness = w * 0.00093
    if w > 7:
        twig(vein, "C4DA77" if color not in shade else "7FB865")


def fan(x, y, z, direction, length, count=5, colors=greens, spread=2.9):
    for i in range(count):
        angle = direction + (i / (count - 1) - 0.5) * spread + rand(-0.13, 0.13)
        radius = length * rand(0.62, 1.14)
        end = (x + radius * cos(angle), y + radius * sin(angle), z + rand(-0.34, 0.4) * radius)
        leaf((x, y, z), end, radius * rand(0.21, 0.32), choose(colors))


def flower(x, y, z, r):
    for n in range(5):
        a = 1.25664 * n + 0.23
        ball((x + 0.57 * r * cos(a), y + 0.56 * r * sin(a), z),
             (r * 0.52, r * 0.37, r * 0.24), "FFF9DF", a)
    ball((x, y, z + 0.25 * r), (r * 0.39, r * 0.37, r * 0.29), "FFB326")


def berries(x, y, z, r):
    for i, (dx, dy) in enumerate([(-0.74, -0.24), (0.66, 0.34), (-0.51, 1.18)]):
        a, b = x + r * dx, y + r * dy
        twig([(x, y - 2 * r, z - r, r * 0.1), (a, b, z, r * 0.05)], "A4843C")
        ball((a, b, z + i * 0.36 * r), (r * 0.86, r, r * 0.82),
             ["FFB636", "F79A2C", "FFCC4E"][i], rand(-0.4, 0.4))


def bough():
    # The branch runs well past the window edge. The flat moss at x=161 and
    # x=307 gives the two measured foot contacts at y=184 and y=165.
    twig([(38, 191, 0, 2), (91, 199, 0, 8), (168, 201, 0, 14), (252, 192, 0, 17),
          (319, 188, 0, 21), (407, 193, 0, 28), (497, 172, 0, 37),
          (600, 103, 0, 60), (749, 118, -26, 80), (1010, 121, 0, 94)], "956047")
    # Warm growth ridges and darker furrows follow the grain.
    for line in [
        [(86, 200, 8, 0.2), (161, 204, 13, 1.6), (229, 198, 15, 0.2)],
        [(205, 201, 12, 0.1), (283, 194, 18, 1.4), (346, 196, 21, 0.2)],
        [(244, 205, 10, 0.1), (319, 200, 16, 1.6), (423, 205, 25, 0.1)],
        [(332, 191, 22, 0.2), (403, 198, 27, 2.1), (476, 186, 32, 0.2)],
        [(422, 214, 16, 0.1), (510, 193, 31, 2.3), (592, 144, 44, 0.2)],
        [(456, 191, 32, 0.2), (502, 175, 38, 2.4), (579, 135, 48, 0.1)],
    ]:
        twig(line, "B77E54")
    # A second, slender stem dips below the main branch.
    twig([(520, 162, -12, 22), (445, 200, -4, 15), (422, 238, 3, 8),
          (391, 252, 9, 3.8), (371, 249, 9, 0.6)], "784938")
    twig([(148, 202, 0, 9), (113, 220, 0, 5), (65, 226, 0, 1)], "764735")
    twig([(479, 183, 5, 16), (453, 138, 2, 9), (422, 108, 4, 4),
          (384, 103, 1, 0.7)])
    for x, y, z, a, size in [(51, 194, 0, 3.45, 53), (92, 198, -3, -1.95, 53),
                               (91, 225, 1, 2.25, 43), (416, 111, 3, -2.4, 51),
                               (449, 138, -12, -1.2, 61), (404, 247, 2, 1.65, 49),
                               (469, 213, -20, 1.4, 67), (555, 197, 0, 1.45, 79),
                               (518, 137, -5, -1.65, 88), (607, 203, -15, 1.6, 95)]:
        fan(x, y, z, a, size, 6, shade)
        fan(x, y, z + 14, a - 0.26, size * 0.82)
    ball((163, 192, 2), (63, 8, 14), "96B84F", -0.04)
    ball((307, 177, 4), (86, 12, 21), "9EBD52")
    for x, y, z, r in [(78, 191, 7, 20), (109, 191, 8, 21), (215, 185, 6, 26),
                        (243, 180, 9, 21), (380, 178, 11, 30), (431, 168, 12, 44),
                        (482, 154, 19, 35), (557, 126, 20, 64)]:
        for _ in range(8):
            s = r * rand(0.32, 0.69)
            ball((x + rand(-0.74, 0.74) * r, y - rand(-0.16, 0.24) * r, z + rand(0, 8)),
                 (s, s * rand(0.65, 0.85), s * 0.8), choose(["82AD48", "A9BE46", "86AF4D"]))
        fan(x, y - 3, z + r * 0.45, -1.54, r + 7, 5, choose([tips, greens]))
    for x, y, z, a, size in [(96, 195, 19, 2.14, 30), (199, 194, 19, 1.5, 20),
                               (380, 185, 29, 1.28, 31), (446, 197, 38, 1.22, 55),
                               (487, 165, 43, 0.2, 52), (520, 130, 58, 2.66, 78),
                               (559, 178, 61, 1.04, 88), (665, 200, 67, 1.79, 90)]:
        fan(x, y, z, a, size, 5, greens)
    # Leaves along the long stretch of bark revealed on wide screens.
    for i in range(8):
        x = 614 + i * 56
        y = 116 + sin(i * 1.9) * 24
        fan(x, y, 98, -1.68, rand(72, 108), 7, shade)
        fan(x, y, 102, 1.35, rand(76, 112), 6, greens)
        fan(x - 20, y, 126, rand(-3, 3), rand(52, 76), 6, greens)
    berries(440, 224, 49, 10)
    berries(78, 208, 32, 7)
    for p in [(105, 184, 30, 8), (118, 190, 28, 5), (209, 183, 32, 7),
              (230, 179, 33, 4), (371, 180, 39, 7), (387, 169, 36, 11),
              (471, 165, 57, 12), (488, 167, 61, 7), (533, 159, 67, 15)]:
        flower(*p)


def canopy():
    twig([(582, 110, 0, 36), (430, 59, 0, 22), (305, 43, 2, 15),
          (196, 78, 0, 10), (103, 83, 2, 5), (43, 115, 0, 1)])
    twig([(380, 60, -4, 17), (268, 112, -2, 6), (250, 165, 0, 1.4)])
    twig([(516, 156, -10, 21), (380, 153, 0, 7), (318, 189, 1, 0.7)])
    for n in range(15):
        x = 90 + n * 31
        fan(x, 49 + rand(-10, 12), -26, 1.54, rand(62, 111), 7, shade)
        fan(x, 40, 6, 1.62, rand(75, 112), 6, greens)
    for x, y, z, a, size in [(54, 106, 9, 2.53, 50), (114, 87, 14, 1.94, 70),
                               (160, 73, 27, 1.03, 69), (203, 65, 29, 2.54, 61),
                               (253, 144, 2, 1.8, 54), (279, 115, 16, 1.12, 59),
                               (335, 173, 7, 2.2, 56), (415, 146, 0, 1.44, 108),
                               (470, 155, 8, 0.8, 143), (434, 114, 13, 1.91, 87),
                               (358, 85, 23, 2.55, 79), (310, 65, 45, 1.7, 65),
                               (225, 47, 53, 1.71, 68), (402, 43, 55, 1.45, 112)]:
        fan(x, y, z, a, size, 5, shade if z < 10 else greens)
        fan(x, y, z + 26, a + 0.2, size * 0.74, 4, greens if z < 25 else tips)
    for x in range(87, 536, 48):
        fan(x, 36, -20, -1.7, 96, 6, shade)
        fan(x + 28, 3, 62, 1.5, 54, 5, greens)
    berries(212, 124, 36, 12)
    berries(374, 162, 38, 10)


def valley():
    # Linked meshes keep the distant forest light enough to author on CPU.
    bpy.ops.mesh.primitive_uv_sphere_add(segments=24, ring_count=16)
    source = bpy.context.object
    source.hide_render = True
    for p in source.data.polygons:
        p.use_smooth = True
    crowns = {}

    def crown(x, y, z, w, h, color, angle=0):
        if color not in crowns:
            mesh = source.data.copy()
            mesh.materials.append(paint(color))
            crowns[color] = mesh
        obj = bpy.data.objects.new("Crown", crowns[color])
        scene.collection.objects.link(obj)
        obj.location = xyz((x, y, z))
        obj.scale = (w / 100, w / 130, h / 100)
        obj.rotation_euler.y = angle

    for cx, y, w in [(12, 125, 192), (420, 68, 360), (947, 128, 240),
                     (1120, 108, 152), (1300, 140, 180)]:
        for i in range(32):
            x = rand(-1,1)
            r = (1.2 - abs(x)) * rand(0.21, 0.66) * w
            crown(cx + w * x, y + 70 + rand(10,25), -180 + rand(-40, 0),
                  r * 0.87, r, "AED9C7")
    for i, palette in enumerate([["78B6A9", "76AD9A", "7BB9AD"],
                                 ["4E9275", "659E66", "8DB755", "55955F"],
                                 ["3A773E", "558832", "347F55"]]):
        for x in range(-42, 1170, 10 + i * 4):
            y = 197 + 59 * i + 25 * sin(x / 67 + i * 2.62) - 26 * cos(x / 113 + i) + rand(-9,9)
            z = i * 117 + rand(-15, 15)
            w = rand(15, 35) + 6 * i
            crown(x, y + 90, z, w * 1.6, 119, choose(palette))
            for j in range(4):
                h = w * rand(0.8, 1.22)
                dx = x + rand(-w * 0.5, w * 0.5)
                if j == 0 and rand(0, 1) > 0.49:
                    crown(dx, y - 27, z + 10, w * 0.32, h * 1.52, palette[0], rand(-0.09, 0.09))
                else:
                    crown(dx, y + rand(-12, 21), z + j * 12, w * 0.78, h, choose(palette))


def clouds():
    for x, y, w in [(85, 112, 185), (595, 107, 103), (960, 66, 147), (1120, 88, 94)]:
        for n in range(14):
            a = rand(-1, 1)
            r = (1.12 - abs(a)) * w * rand(0.14, 0.39)
            ball((x + a*w, y + rand(-4, 4), rand(-12, 3)), (r * 1.42, r, r), "FFFBEC")
        ball((x, y + 6, 7), (w * 1.27, 0.057 * w, w * 0.11), "FFFDF5")


def light(direction, color, power, angle):
    bpy.ops.object.light_add(type="SUN", location=direction)
    sun = bpy.context.object
    sun.rotation_euler = (-Vector(direction)).to_track_quat("-Z", "Y").to_euler()
    sun.data.color = rgb(color)[:3]
    sun.data.energy = power
    sun.data.angle = angle
    return sun.data


if __name__ == "__main__":
    args = sys.argv[sys.argv.index("--") + 1 :]
    output = Path(args[0])
    scale = int(args[1]) if len(args) > 1 else 2
    layer = args[2] if len(args) > 2 else "all"
    for build, w, h in [(bough, 960, 396), (canopy, 540, 360), (valley, 1120, 370), (clouds, 1120, 153)]:
        if layer not in ("all", build.__name__):
            continue
        bpy.ops.wm.read_factory_settings(use_empty=True)
        scene = bpy.context.scene
        materials = {}
        random.seed(27)
        build()
        scene.render.engine = "CYCLES"
        scene.cycles.samples = 12 if scale > 1 else 6
        scene.cycles.max_bounces = 3
        scene.cycles.use_denoising = True
        scene.render.resolution_x = w * scale
        scene.render.resolution_y = h * scale
        scene.render.resolution_percentage = 100
        scene.render.film_transparent = True
        scene.render.image_settings.color_mode = "RGBA"
        scene.view_settings.view_transform = "Khronos PBR Neutral"
        scene.world = bpy.data.worlds.new("Open air")
        scene.world.use_nodes = True
        bg = next(n for n in scene.world.node_tree.nodes if n.type == "BACKGROUND")
        bg.inputs[0].default_value = rgb("E6F5FF")
        bg.inputs[1].default_value = 0.69
        key = light((-5, -4, 7), "FFF2CA", 2.5, 0.26)
        rim = light((-4, 6, 4), "FFF4BF", 3.2, 0.52)
        dx = -60 if build == canopy else 0
        dy = 48 if build == bough else 0
        bpy.ops.object.camera_add(location=(w / 200 + dx / 100, -20, -h / 200 + dy / 100),
                                  rotation=(pi / 2, 0, 0))
        scene.camera = bpy.context.object
        scene.camera.data.type = "ORTHO"
        scene.camera.data.ortho_scale = w / 100
        scene.render.filepath = str(output / (build.__name__ + ".png"))
        bpy.ops.render.render(write_still=True)
        if build in (canopy, bough):
            key.color = rgb("98C1FF")[:3]
            key.energy = 1.5
            rim.color = rgb("E6EDFF")[:3]
            rim.energy = 4.0
            bg.inputs[0].default_value = rgb("5888D6")
            scene.render.filepath = str(output / (build.__name__ + "-night.png"))
            bpy.ops.render.render(write_still=True)
