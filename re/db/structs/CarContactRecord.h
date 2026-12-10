// struct: CarContactRecord
// subsystem: car
// size: 0xa0 L2 decomp:re/decomp/1441058e0.c;xref:0x144105c26 (stride of the contact loop in Ne_PhysWorld_RunSolveJobs)
// notes: one solver contact. Ne_PhysWorld_RunSolveJobs calls [tags[0]+0x40](rec) then [tags[1]+0x40](rec)
// (0x144105c37-0x144105c63), then adds the contact to the solve unless flags bit 0 is set (0x144105c65).
// Car_Contact_ModifyVehicle is that callback for CARW and CARB (installed 0x142f06cc5).
struct CarContactRecord {
    /* 0x08 */ void *bodies[2];       // L2 decomp:re/decomp/1440f6e20.c;xref:0x1440f7344,0x1440f7348 rigid bodies of side A/B ([+8]+0x378 read as the COM pointer)
    /* 0x32 */ uint8_t flags;         // L2 decomp:re/decomp/142f04040.c;xref:0x142f04496,0x142f044a7,0x142f049a5,0x142f049c9,0x144105c65 bit 0: the solver drops the contact
    /* 0x38 */ void *objects[2];      // L2 decomp:re/decomp/142f04040.c;xref:0x142f040fc,0x142f04100,0x142f04191,0x142f041b3 collision geoms of side A/B (CarCollisionObject)
    /* 0x48 */ void *tags[2];         // L2 decomp:re/decomp/142f04040.c;xref:0x142f040a8,0x142f040ac,0x142f049de,0x142f049e6,0x1440f73d1,0x1440f73d5 material records of side A/B; u32 4-char code at +0, contact-modify callback at +0x40
    /* 0x64 */ float mass_ratio;      // L2 decomp:re/decomp/142f04040.c;xref:0x142f043fd,0x142f04871,0x1440f74a0,0x1440fc810,0x1440fc852 impulse scale: side A gets x r, side B / r
    /* 0x70 */ float point[4];        // L2 decomp:re/decomp/142f04040.c;xref:0x142f044d3,0x142f04a63,0x1440f74b5 world contact point
    /* 0x80 */ float normal[4];       // L2 decomp:re/decomp/142f04040.c;xref:0x142f04174,0x142f04426,0x142f0449a,0x1440f73f6 contact normal (+0x84 = y)
};
