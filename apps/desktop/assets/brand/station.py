"""Blender --background --factory-startup --python station.py -- <out> [scale] [layer]
Render the telegraph office in the same orthographic light as the Grove.
Cotton's live line is a separate layer at (260, 211) on the 520 x 300 lookout.
"""
from math import pi, sin, cos, radians
from pathlib import Path
from random import seed, uniform
import sys
import bpy

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).parent))
import grove
from grove import ball, fan, flower, leaf, light, paint, rgb, twig, xyz

args = sys.argv[sys.argv.index("--") + 1:]
out = Path(args[0])
scale = int(args[1]) if len(args) > 1 else 2
wood, dark, oak = "BA7547", "7C422C", "EDB36B"
brass, gold, green, pine = "D8933E", "FFCF76", "307760", "183D3B"


def finish(obj, color, radius):
    obj.data.materials.append(paint(color))
    bevel = obj.modifiers.new("Rounded edges", "BEVEL")
    bevel.width, bevel.segments, bevel.harden_normals = radius / 100, 5, True
    obj.modifiers.new("Normals", "WEIGHTED_NORMAL")


def box(p, size, color, radius=2, tilt=0):
    bpy.ops.mesh.primitive_cube_add(size=1, location=xyz(p))
    obj = bpy.context.object
    obj.dimensions = [d / 100 for d in (size[0], size[2], size[1])]
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    obj.rotation_euler[1] = tilt
    finish(obj, color, radius)


def drum(x, y, z, r, h, color, radius=1):
    bpy.ops.mesh.primitive_cylinder_add(vertices=56, radius=r/100, depth=h/100, location=xyz((x,y,z)))
    finish(bpy.context.object, color, radius)


def lookout():
    # Distant line shack with gabled roof, lamp and antenna.
    for x in [380,425]:
        box((x,253,-55),(7,67,6),"725443")
    for sign in [-1,1]:
        box((402,261,-50),(6,53,5),wood,1,sign*.94)
    box((403,211,-48),(60,50,30),"DE9A55")
    for y in range(194,234,7):
        box((403,y,-30),(61,6,2),"FBB962",.6)
    box((403,186,-49),(43,43,30),oak,1,pi/4)
    for sign in [-1,1]:
        box((403+sign*21,179,-40),(56,11,53),pine,3,sign*.68)
        box((403+sign*21,176,-40),(56,6,55),green,2,sign*.68)
    box((403,211,-23),(38,24,6),dark)
    for x in (392,403,414):
        box((x,211,-19),(9,18,2),"FFDD85",1)
    box((403,238,-32),(85,7,56),dark)
    box((403,234,-30),(88,4,57),oak)
    for x in (369,436):
        box((x,215,-32),(4,35,8),dark)
    box((441,179,-32),(3,112,6),dark)
    for i in range(3):
        box((441,126+i*8,-32),(24-i*4,2,3),pine,.6)
    ball((441,121,-32),(3.7,3.7,3.7),"F69C48")
    # A cedar upright and celadon ceramic insulators.
    box((92,189,-38),(16,162,20),dark,4)
    box((89,189,-28),(10,168,8),wood,3)
    for y in (133,171):
        box((92,y,-21),(84,10,14),wood)
        for x in (61,123):
            drum(x,y-11,-19,3,14,dark)
            drum(x,y-18,-19,7,11,"7DB7A2",3)
            drum(x,y-15,-19,8,4,"ADDFBA",1.6)
            if x == 123 and y == 133:
                twig([(x,y-19,-22,1.35),(215,142,-36,1.1),(355,147,-40,1),(441,139,-39,.75)],pine)
            if x == 61:
                twig([(x,y-19,-22,1.3),(25,y-33,-17,1)],pine)
        ball((92,y,-12),(3,3,2),gold)
    # Jambs and sill stand proud of the line, with little brass mountings.
    for sign in [-1,1]:
        x = 260+sign*235
        box((x,150,15),(25,268,36),dark,9)
        box((x,151,37),(21,274,23),wood,8)
        box((x-sign*11,150,34),(6,249,17),oak,3)
        for y in [68,235]:
            box((x,y,49),(21,9,3),brass)
            ball((x,y,51),(2.7,2.7,1.8),gold)
    box((260,25,26),(493,29,58),wood,10)
    box((260,32,53),(477,8,7),oak,3)
    box((260,18,39),(501,20,48),"D89553",7)
    box((260,277,55),(505,28,81),dark,8)
    box((260,268,64),(516,25,90),wood,8)
    box((260,259,70),(519,12,94),oak,6)
    for i in range(14):
        x=uniform(24,441)
        y=uniform(268,275)
        twig([(x,y,110,.1),(x+24,y+uniform(-2,2),110,.65),(x+54,y,110,.1)],"9C583B")
    for x,y,a,len_ in [(29,62,1.6,52),(46,49,1.0,51),(75,30,.8,58),(109,23,.3,47),
                       (29,98,1.36,36),(488,26,1.8,53),(454,21,2.55,62),(481,60,1.12,40),
                       (42,258,-1.2,58),(77,258,-1.47,38),(490,258,-2,53),(462,261,-2.35,30)]:
        fan(x,y,65,a,len_,6,grove.shade,2.1)
        fan(x,y,91,a,len_*.78,5,grove.greens,2.9)
    for x,y,r in [(64,54,10),(93,39,7),(47,84,7),(464,47,8),(483,62,6),(62,236,8)]:
        flower(x,y,112,r)


def telegraph():
    # Ebonite feet, walnut plinth and enamel base.
    for x in [-108,108]:
        for z in [-49,49]:
            drum(x,31,z,12,13,pine,3)
    box((0,18,0),(269,27,137),dark,11)
    box((0,10,0),(273,21,140),wood,9)
    box((0,2,0),(262,12,128),oak,6)
    box((0,-5,0),(248,10,119),pine,4)
    box((0,-10,0),(242,6,115),green,3)
    for x in [-110,110]:
        for z in [-47,47]:
            drum(x,-14,z,6,4,gold)
            box((x,-16,z),(7,1,1.4),dark,.5,.08)
    # Binding posts, rear cable, and a steel return spring.
    for z in [-31,31]:
        drum(88,-17,z,15,8,brass)
        drum(88,-24,z,10,10,gold)
        drum(88,-37,z,7,23,brass)
        for i in range(5):
            drum(88,-45-i*2,z,13,2.2,brass if i%2 else gold)
        drum(88,-56,z,9,5,"184338",2)
    twig([(88,-34,-31,4),(141,-33,-31,4),(175,0,4,4),(155,23,50,4),
          (145,19,3,4),(171,14,-50,4),(125,22,-92,4),(55,18,-103,4),(2,18,-74,4)],"2A3C36")
    for x in [-62,60]:
        drum(x,-19,0,13,12,brass)
        drum(x,-28,0,8,12,gold)
    for i in range(7):
        drum(35,-18-i*4,0,10,3.7,"EDB065",1.7)
    box((6,-48,0),(157,12,18),brass,4)
    box((6,-53,0),(156,4,17),gold,2)
    for z in [-19,19]:
        drum(-3,-18,z,14,9,brass,3)
        box((-3,-36,z),(20,39,13),gold,5)
        ball((-3,-49,z),(10,10,10),brass)
    drum(-3,-61,0,12,9,brass,3)
    drum(-3,-67,0,10,5,gold,2)
    drum(60,-50,0,6,32,brass)
    drum(60,-65,0,11,9,gold,2)
    drum(-72,-52,0,12,20,brass)
    drum(-72,-63,0,21,11,pine,5)
    drum(-72,-75,0,32,18,"163736",8)
    drum(-72,-82,0,30,9,"275451",4)
    drum(-72,-87,0,21,1,"356860",.4)
    box((5,12,70),(78,14,3),gold,1.2)
    for x in [-29,39]:
        ball((x,12,72),(2,2,1),dark)
    for i,x in enumerate([-16,-6,4,14,24]):
        box((x,12,72),(7 if i%3 else 3,3,2),dark,1)
    bpy.ops.object.empty_add(type="PLAIN_AXES")
    root=bpy.context.object
    for obj in list(grove.scene.objects):
        if obj!=root:
            obj.parent=root
    root.rotation_euler=(radians(29),radians(-5),radians(19))
    root.location=xyz((188,142,0))


for build,w,h in [(lookout,520,300),(telegraph,400,246)]:
    if len(args)>2 and args[2]!=build.__name__:
        continue
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene=grove.scene=bpy.context.scene
    grove.materials={}
    seed(113)
    for color in (brass,gold):
        shader=next(n for n in paint(color).node_tree.nodes if n.type=="BSDF_PRINCIPLED")
        shader.inputs["Metallic"].default_value=.52
        shader.inputs["Roughness"].default_value=.32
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
    if build==lookout:
        bg.inputs[0].default_value=rgb("678CAF")
        key.color=rgb("FFBD7E")[:3]
        key.energy=1.15
        glow=next(n for n in paint("FFDD85").node_tree.nodes if n.type=="BSDF_PRINCIPLED")
        glow.inputs["Emission Color"].default_value=rgb("FFB653")
        glow.inputs["Emission Strength"].default_value=1.8
        rim_light.color=rgb("9AD4F9")[:3]
        scene.render.filepath=str(out/"lookout-night.png")
        bpy.ops.render.render(write_still=True)
