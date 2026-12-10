// struct: CarCollisionInfo
// subsystem: car
// size: 0x48
// notes: the info record Car_Collision_Dispatch 0x14473f8e0 builds on its stack (base rsp+0x50) and passes as
// fn(ctx, &info) to the 15 listener slots at CarLive+0x9db8 (0x14473fd28). Listeners: Car_SuspensionDamage_OnCollision,
// Car_FrontWing_OnCollision, Car_BodyDamage_OnCollision, Car_CollisionVfx_OnContact and others.
struct CarCollisionInfo {
    /* 0x00 */ void *car;              // L2 decomp:re/decomp/14473f8e0.c;decomp:re/decomp/144654d10.c;xref:0x144654d6d CarLive of the listening car
    /* 0x18 */ float *point;           // L2 decomp:re/decomp/14473f8e0.c;decomp:re/decomp/144654d10.c;xref:0x144654d77 world contact point (report+0x20)
    /* 0x20 */ float *normal;          // L2 decomp:re/decomp/14473f8e0.c;decomp:re/decomp/1446512c0.c;xref:0x14473f93f,0x14473f955,0x14473fcb6,0x1446514ec,0x144651559 unit normal pointing from the other collider toward this car: report+0x30 for side 0, its negation for side 1 (0x14473f955); Car_BodyDamage_OnCollision drops non-dynamic hits with dot(n, chassis up +0x1a0) > 0.8 (floor under the car)
    /* 0x30 */ void *other_material;   // L2 decomp:re/decomp/14473f8e0.c;decomp:re/decomp/144654d10.c;xref:0x144654d38,0x144654ec1 the other side's material record (u32 code 'CAR_' for a car); MECHANICS damage at + offset + 0x5c
    /* 0x38 */ float impulse;          // L2 decomp:re/decomp/14473f8e0.c;decomp:re/decomp/144654d10.c;xref:0x14473fcc8,0x144654f24,0x144654fb5 report+0x50 times report+0x54 (side 0) or divided by it (side 1)
};
