// struct: CarCollisionObject
// subsystem: core
// size: ?
// notes: a physics geom (what CarContactRecord.objects point at). The car that owns a car geom is
// [[[[obj+0x150]+0x18]+0x108]+0x458]+8 (Car_Contact_ModifyVehicle 0x142f04104-0x142f04136, 0x142f04191-0x142f041af):
// owner proxy -> its primary geom -> rigid body -> body handle -> handle owner (CarLive).
struct CarCollisionObject {
    /* 0x0e0 */ void *material;       // L2 decomp:re/decomp/142f04040.c;xref:0x142f0420e,0x142f0436d,0x1440cff62 material record (u32 code at +0); written by the convex shape constructor
    /* 0x108 */ void *body;           // L2 decomp:re/decomp/142f04040.c;xref:0x142f0434d,0x142f04116,0x1440c0014 rigid body (null for static geoms); written by Ne_PhysWorld_CreateRigidBody when the geom joins the body
    /* 0x118 */ void *next_in_body;   // L2 decomp:re/decomp/142f04040.c;xref:0x1440bfffe next geom of the same body (list head body+0x360)
    /* 0x150 */ void *owner;          // L2 decomp:re/decomp/142f04040.c;xref:0x142f04104,0x142f04196,0x1440c8bee owner proxy; [owner+0x18] is its primary geom
    /* 0x164 */ uint8_t group;        // L2 decomp:re/decomp/142f04040.c;xref:0x142f041b8,0x1440cff98,0x1440c8949 collision group: 0x13/0x14 loose props, 0x17 contact dropped
};
