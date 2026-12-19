"""Blender --background --factory-startup --python postroom.py -- <output dir> [scale] [layer]
Orthographic scenery for the transfer room. The sill contact is at (270,373).
Keep the opening transparent for live sky, forest, and Cotton. Export with cwebp -q 94.
"""
from math import pi, cos, sin, radians
from pathlib import Path
from random import seed, uniform
import sys
import bpy

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).parent))
import grove
from grove import ball, fan, flower, leaf, light, paint, rgb, twig, xyz

wood, edge, trim, grain = "B67445", "DF9955", "F5C07C", "89482D"
brass, green = "F3AD49", "296754"


def block(at, size, radius, color, tilt=0):
    bpy.ops.mesh.primitive_cube_add(size=1, location=xyz(at))
    obj = bpy.context.object
    obj.dimensions = [d / 100 for d in (size[0], size[2], size[1])]
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    obj.rotation_euler[1] = tilt
    obj.data.materials.append(paint(color))
    bevel = obj.modifiers.new("Worn edges", "BEVEL")
    bevel.width, bevel.segments, bevel.harden_normals = radius / 100, 6, True
    obj.modifiers.new("Normals", "WEIGHTED_NORMAL")
    return obj


def rim(x, y, z, radius, width, color):
    bpy.ops.mesh.primitive_torus_add(major_segments=128, minor_segments=20,
        major_radius=radius / 100, minor_radius=width / 100, location=xyz((x,y,z)),
        rotation=(pi/2,0,0))
    return grove.smooth("Ring", bpy.context.object, color)


def pot(x,y,z,s,color):
    ball((x,y-22*s,z),(28*s,26*s,23*s),color)
    block((x,y-37*s,z), (59*s,10*s,42*s), 5*s, color)
    block((x,y-32*s,z), (52*s,3*s,44*s), 1.4*s, trim)
    for a in [-2.51,-1.65,-0.89]:
        fan(x,y-42*s,z-4,a,40*s,5,grove.shade,1.4)
    fan(x,y-41*s,z+8,-1.55,36*s,6,grove.greens,3.7)
    for dx,dy,r in [(-12,77,9),(9,62,8),(19,83,6)]:
        twig([(x,y-41*s,z+5,1),(x+dx*s,y-dy*s,z+12,.8)],"47743A")
        flower(x+dx*s,y-dy*s,z+15,r*s)


def casement():
    # Wide recessed jamb, turned moulding and wooden pins.
    for r,w,z,c in [(185,24,-9,grain),(179,25,5,wood),(165,8,19,"704332"),
                    (171,7,26,trim),(188,18,22,edge),(203,7,26,wood),
                    (183,4,39,"D28749"),(200,2.2,35,trim)]:
        rim(262,227,z,r,w,c)
    for i in range(11):
        a=i*pi*2/11+.24
        x,y=262+193*cos(a),227+193*sin(a)
        ball((x,y,39),(4.1,4.1,1.5),grain)
        ball((x,y,40),(3.2,3.2,1.9),brass)
    for i in range(35):
        a=uniform(-pi,pi)
        r=uniform(174,198)
        twig([(262+(r+sin(j*.8))*cos(a+j*.045),227+(r+sin(j*.8))*sin(a+j*.045),
               22+(18**2-(r-188)**2)**.5,.16+.47*sin(pi*j/5)) for j in range(6)],"CB8149")
    for x in (105,407):
        block((x,420,3),(31,55,52),8,wood)
        block((x,419,28),(13,41,11),4,edge)
        ball((x,430,35),(3,3,2),brass)
    block((260,396,38),(455,29,107),10,"945534")
    block((260,385,45),(475,26,110),9,"CD834C")
    block((260,377,48),(478,13,111),6,"F0B677")
    for i in range(13):
        x,y=uniform(44,406),uniform(384,395)
        twig([(x,y,100,.12),(x+22,y+uniform(-2,2),100,.7),(x+uniform(40,80),y,100,.1)],"B57042")
    # A jade crock and old field guides, leaving the central sill clear.
    pot(99,371,72,1.18,"4D9580")
    for i,c in enumerate([green,"D99842","65968A"]):
        x,y=426+i*3,361-i*15
        block((x,y,62),(87-i*6,16,62),4,c)
        block((x-3,y,82),(75-i*6,9,26),3,"FFE6B9")
        block((x+31-i*3,y,93),(6,15,6),1.7,c)
    ball((443,309,77),(15,17,12),"B87032")
    ball((443,299,78),(18,10,14),"70402A")
    twig([(443,293,77,2.4),(449,284,79,1.2)],wood)
    leaf((443,297,82),(403,279,78),11,"90B951")
    # Rambling vine over the lintel.
    twig([(59,191,50,1),(81,109,52,3),(167,61,52,4),(235,30,51,1)],"637637")
    for x,y,d,l in [(70,158,2,36),(90,115,2.06,53),(128,83,1.9,53),
                     (166,57,1.4,51),(201,44,1.2,34),(90,116,3.5,33),
                     (139,70,3.4,36),(360,66,1.17,40),(397,97,.76,49)]:
        fan(x,y,54,d,l,5,grove.shade,2.1)
        fan(x,y,67,d,l*.88,4,grove.greens,2.7)
    for x,y,r in [(102,112,11),(127,93,8),(154,80,7),(392,99,10),(408,112,6)]:
        flower(x,y,89,r)


def parcel():
    # Kraft paper, under-folds and twine wrap the same tilted solid.
    block((0,0,0),(182,110,132),7,"D59053")
    block((0,-46,0),(187,26,137),5,"EBA861")
    block((0,-30,0),(182.5,3,132.5),1,"B4753D")
    for x in (-27,):
        twig([(x,53,60,3),(x,50,67,3),(x,-21,69,3),(x,-53,70,3),(x,-60,63,3),
              (x,-61,-57,3),(x,-55,-68,3),(x,25,-68,3)],"315E4C")
    twig([(-91,7,-58,3),(-93,7,49,3),(-90,7,65,3),(-59,7,67,3),
          (72,7,67,3),(90,7,64,3),(93,7,33,3),(93,7,-54,3)],"315E4C")
    twig([(-90,-60,8,3),(-13,-61,8,3),(87,-60,8,3),(94,-55,8,3),(93,50,8,3)],"315E4C")
    for d in (-1,1):
        twig([(-27,-64,7,3.4),(-27+23*d,-82,0,3.7),(-27+43*d,-78,-5,3.4),
              (-27+39*d,-64,14,3),(-27+11*d,-62,16,3)],"3D8569")
        twig([(-27,-65,10,3),(-27+20*d,-62,29,3),(-27+37*d,-61,50,2.8)],"3C785C")
    ball((-27,-65,9),(10,8,8),green)
    block((40,-4,70),(62,39,4),2,"FFF4CF",.095)
    ball((23,-6,73),(8,8,2),"519A79")
    for i,w in enumerate([23,18,26]):
        block((50, -10+i*6,73),(w,2,1),.3,"AC8866",.095)
    leaf((-20,-64,13),(25,-81,19),11,"91B341")
    leaf((-20,-63,14),(4,-96,29),9,"78AD4D")
    flower(-13,-70,31,9)
    bpy.ops.object.empty_add(type="PLAIN_AXES")
    root=bpy.context.object
    for obj in list(grove.scene.objects):
        if obj!=root:
            obj.parent=root
    root.rotation_euler=(radians(22),radians(-5),radians(-23))
    root.location=xyz((160,133,0))


def lamp():
    twig([(95,-2,1,3),(95,110,1,3)],"75492D")
    ball((95,105,1),(10,20,10),brass)
    ball((95,133,1),(34,25,34),green)
    ball((95,162,0),(26,27,26),"FFF2AC")
    bpy.ops.mesh.primitive_cone_add(vertices=96, radius1=.75, radius2=.27, depth=.38,
                                    location=xyz((95,143,1)))
    shade=bpy.context.object
    shade.data.materials.append(paint("317864"))
    shade.modifiers.new("Enamel","BEVEL").width=.035
    for y,r in [(160,72),(121,27)]:
        ring=rim(95,y,1,r,4,brass)
        ring.rotation_euler=(0,0,0)


def render(build, w, h, out, scale, night=False):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene=grove.scene=bpy.context.scene
    grove.materials={}
    seed(93)
    build()
    scene.render.engine="CYCLES"
    scene.cycles.samples=12
    scene.cycles.max_bounces=3
    scene.cycles.use_denoising=True
    scene.render.resolution_x=w*scale
    scene.render.resolution_y=h*scale
    scene.render.resolution_percentage=100
    scene.render.film_transparent=True
    scene.render.image_settings.color_mode="RGBA"
    scene.view_settings.view_transform="Khronos PBR Neutral"
    scene.world=bpy.data.worlds.new("Morning")
    scene.world.use_nodes=True
    bg=next(n for n in scene.world.node_tree.nodes if n.type=="BACKGROUND")
    bg.inputs[0].default_value=rgb("FFF0DB")
    bg.inputs[1].default_value=.62
    key=light((-4,-5,7),"FFF1D3",2.9,.34)
    rim_light=light((-4,4,6),"FFFADD",4,.44)
    bpy.ops.object.camera_add(location=(w/200,-20,-h/200),rotation=(pi/2,0,0))
    scene.camera=bpy.context.object
    scene.camera.data.type="ORTHO"
    scene.camera.data.ortho_scale=max(w,h)/100
    scene.render.filepath=str(out/(build.__name__+".png"))
    bpy.ops.render.render(write_still=True)
    if night:
        bg.inputs[0].default_value=rgb("59709A")
        key.color=rgb("FFBD7E")[:3]
        key.energy=1.6
        rim_light.color=rgb("9AD4F9")[:3]
        scene.render.filepath=str(out/(build.__name__+"-night.png"))
        bpy.ops.render.render(write_still=True)


if __name__ == "__main__":
    args = sys.argv[sys.argv.index("--") + 1:]
    out = Path(args[0])
    scale = int(args[1]) if len(args) > 1 else 2
    for build, w, h in [(casement, 520, 460), (parcel, 320, 260), (lamp, 190, 210)]:
        if len(args) <= 2 or args[2] == build.__name__:
            render(build, w, h, out, scale, night=build == casement)
