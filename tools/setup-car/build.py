"""Turns Dave Love's 2011 car (CC BY 4.0) into the launcher's setup car: parts, materials, baked shade, no livery."""
import bpy, bmesh, sys, math, struct, random
from mathutils import Vector, bvhtree
src, out = sys.argv[-2:]
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=src)
o = next(o for o in bpy.data.objects if o.type == 'MESH'); me = o.data; M = o.matrix_world
BODY, FWING, RWING, FL, FR, RL, RR, FSUSP, RSUSP, BRAKE, DIFF, FUEL, RFLAP, FFLAP = range(14)
PAINT, CARBON, TREAD, WALL, RIM, DARK, GLASS, CORE = range(8)
MAT = [DARK, PAINT, CARBON, PAINT, GLASS, CARBON, RIM, WALL, TREAD, GLASS, DARK, GLASS] + [DARK] * 10
names = [m.name.split('.')[0] for m in me.materials]
by = {'cockpit': DARK, 'body': PAINT, 'generic_main': CARBON, 'board': CARBON, 'mirrors': GLASS, 'cockpit_cf': CARBON, 'wheel': RIM,
      'tyre_side': WALL, 'Tyre_thread': TREAD, 'CLEARLED': GLASS, 'flag': GLASS}
MAT = [by.get(n, DARK) for n in names]
me.calc_loop_triangles()
co = [M @ v.co for v in me.vertices]; N3 = M.to_3x3()
# loose parts over welded positions
key = {}; ids = []
for p in co: ids.append(key.setdefault(tuple(round(c, 4) for c in p), len(key)))
par = list(range(len(key)))
def find(a):
    while par[a] != a: par[a] = par[par[a]]; a = par[a]
    return a
for e in me.edges:
    a, b = find(ids[e.vertices[0]]), find(ids[e.vertices[1]])
    if a != b: par[a] = b
box = {}
for i, p in enumerate(co):
    r = find(ids[i]); b = box.setdefault(r, [list(p), list(p)])
    for k in range(3): b[0][k] = min(b[0][k], p[k]); b[1][k] = max(b[1][k], p[k])
def part(r, m):
    lo, hi = box[r]; c = [(a + b) / 2 for a, b in zip(lo, hi)]; x = abs(c[0])
    if m in (RIM, WALL, TREAD): 
        f = c[1] < 0; l = c[0] > 0
        return (FL if l else FR) if f else (RL if l else RR)
    if min(abs(lo[0]), abs(hi[0])) > .5 and hi[1] - lo[1] < .4 and (-2.3 < c[1] < -1.8 or 1.05 < c[1] < 1.5) and c[2] < .5 and x > .54:
        return (FL if c[0] > 0 else FR) if c[1] < 0 else (RL if c[0] > 0 else RR)
    if hi[1] < -2.45 and hi[2] < .36 and lo[2] > .135 and hi[0] - lo[0] > .3 and hi[0] - lo[0] < 1: return FFLAP
    if hi[1] < -2.45 and hi[2] < .5: return FWING
    if lo[1] > 1.3 and lo[2] > .84 and hi[0] - lo[0] > .6: return RFLAP
    if lo[1] > 1.15 and hi[2] > .7: return RWING
    if lo[1] > 1.3 and .33 < c[2] and hi[0] - lo[0] > .5: return RWING
    if -2.3 < c[1] < -1.5 and x > .15 and hi[2] < .66 and lo[2] > .12: return FSUSP
    if .7 < c[1] < 1.5 and x > .05 and hi[2] < .62 and lo[2] > .1 and hi[1] - lo[1] < .7: return RSUSP
    return BODY
verts = {}; V = []; T = []
cn = me.corner_normals
for t in me.loop_triangles:
    m = MAT[t.material_index]; tri = []
    for l, v in zip(t.loops, t.vertices):
        n = (N3 @ Vector(cn[l].vector)).normalized(); pt = part(find(ids[v]), m)
        k = (ids[v], tuple(round(c, 1) for c in n), m, pt)
        if k not in verts: verts[k] = len(V); V.append([co[v], n, m, pt, 1.])
        tri.append(verts[k])
    if len(set(tri)) == 3: T.append(tri)
real = len(V)
def add(fn, m, pt, mat=None):
    bm = bmesh.new(); fn(bm)
    if mat: bm.transform(mat)
    bm.normal_update(); bmesh.ops.triangulate(bm, faces=bm.faces)
    for f in bm.faces:
        tri = []
        for v in f.verts:
            sharp = any(e.calc_face_angle(0) > .6 for e in v.link_edges if e.is_manifold)
            n = f.normal if sharp else v.normal
            tri.append(len(V)); V.append([v.co.copy(), n.copy(), m, pt, 1.])
        T.append(tri)
from mathutils import Matrix
def cyl(r, d, x, y, z, m, pt, seg=40):
    add(lambda b: bmesh.ops.create_cone(b, cap_ends=True, segments=seg, radius1=r, radius2=r, depth=d), m, pt,
        Matrix.Translation((x, y, z)) @ Matrix.Rotation(math.pi / 2, 4, 'Y'))
wheels = {}
for pt in (FL, FR, RL, RR):
    ps = [v[0] for v in V[:real] if v[3] == pt and v[2] in (WALL, TREAD)]
    c = [(min(p[k] for p in ps) + max(p[k] for p in ps)) / 2 for k in range(3)]; wheels[pt] = c
    s = 1 if c[0] > 0 else -1
    cyl(.139, .028, c[0] - s * .06, c[1], c[2], CORE, BRAKE); cyl(.06, .05, c[0] - s * .06, c[1], c[2], CORE, BRAKE)
    def cal(b): bmesh.ops.create_cube(b, size=1)
    add(cal, CORE, BRAKE, Matrix.Translation((c[0] - s * .06, c[1] - .115, c[2] + .03)) @ Matrix.Diagonal((.07, .06, .12, 1)))
rl, rr = wheels[RL], wheels[RR]; y, z = rl[1], rl[2]
cyl(.105, .15, 0, y, z, CORE, DIFF); cyl(.075, .24, 0, y, z, CORE, DIFF)
cyl(.018, rl[0] * 2 - .2, 0, y, z, CORE, DIFF, 16)
add(lambda b: bmesh.ops.create_cone(b, cap_ends=True, segments=28, radius1=.06, radius2=.085, depth=.34), CORE, DIFF,
    Matrix.Translation((0, y - .25, z)) @ Matrix.Rotation(-math.pi / 2, 4, 'X'))
def tank(b):
    bmesh.ops.create_cube(b, size=1)
    bmesh.ops.scale(b, vec=(.46, .5, .4), verts=b.verts)
    for v in b.verts:
        if v.co.z > 0: v.co.x *= .72; v.co.y *= .8
    bmesh.ops.bevel(b, geom=list(b.edges), offset=.07, segments=4, affect='EDGES', profile=.5)
add(tank, CORE, FUEL, Matrix.Translation((0, -.22, .33)))
# baked shade: how much of the sky each point sees, the ground included
tree = bvhtree.BVHTree.FromPolygons([v[0] for v in V[:real]], [t for t in T if max(t) < real])
random.seed(4); dirs = []
for i in range(96):
    zz = 1 - 2 * (i + .5) / 96; r = math.sqrt(1 - zz * zz); a = i * 2.399963; dirs.append(Vector((r * math.cos(a), r * math.sin(a), zz)))
for v in V[:real]:
    p, n = v[0], v[1]; got = tot = 0.; o_ = p + n * .004
    for d in dirs:
        w = d.dot(n)
        if w <= .05: continue
        tot += w
        h = tree.ray_cast(o_, d, 1.2)
        if h[0] is None: got += w * (1 if d.z > -.1 else .45)
        else: got += w * min(1, h[3] / 1.2) ** 1.5 * .6
    v[4] = got / tot if tot else 1
floor = []
G = 48
for j in range(G):
    for i in range(G):
        p = Vector(((i / (G - 1) - .5) * 4.4, -.55 + (j / (G - 1) - .5) * 7.2, -.02)); got = tot = 0
        for d in dirs:
            if d.z <= .05: continue
            tot += d.z; h = tree.ray_cast(p, d, 2.5); got += d.z * (1 if h[0] is None else min(1, h[3] / 2.5) ** 1.2 * .7)
        floor.append(int(255 * got / tot))
lo = [min(v[0][k] for v in V) for k in range(3)]; hi = [max(v[0][k] for v in V) for k in range(3)]
S = max(max(abs(a) for a in lo), max(abs(a) for a in hi)); assert len(V) < 65536, len(V)
b = bytearray(b'SWCAR1\0\0'); b += struct.pack('<IIfI', len(V), len(T) * 3, S, G)
for pt in (FL, FR, RL, RR): b += struct.pack('<3f', *wheels[pt])
for p, n, m, pt, ao in V:
    q = [max(-32767, min(32767, round(c / S * 32767))) for c in p]
    b += struct.pack('<3hBB', *q, pt, m); b += struct.pack('<3bB', *[round(c * 127) for c in n], max(0, min(255, round(ao * 255))))
for t in T: b += struct.pack('<3H', *t)
b += bytes(floor); open(out, 'wb').write(b)
cnt = {}
for t in T: cnt[V[t[0]][3]] = cnt.get(V[t[0]][3], 0) + 1
print('INFO', len(V), 'verts', len(T), 'tris', len(b), 'bytes', 'parts', dict(sorted(cnt.items())), 'wheels', {k: [round(c, 3) for c in v] for k, v in wheels.items()}, lo, hi)
