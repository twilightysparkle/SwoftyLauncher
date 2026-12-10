// struct: NePhysBody
// subsystem: core
// size: ?
// notes: rigid body. The car's is [[CarLive+0x558]+0x340]+0x18 (Car_Contact_ModifyVehicle 0x142f04d66-0x142f04d88);
// [[CarLive+0x558]+0x340] is the body handle (Car_Collision listener caller 0x14467c39f-0x14467c3a6).
struct NePhysBody {
    /* 0x180 */ float centre[4];      // L2 decomp:re/decomp/1440c12e0.c;xref:0x1440bfdc1,0x1440bfdcd,0x1440c1341 world centre of mass, read only through com_ptr
    /* 0x210 */ float angular_velocity[4]; // L2 decomp:re/decomp/1440c12e0.c;xref:0x1440c13a8,0x1440c13b0,0x1440c1562
    /* 0x220 */ float linear_velocity[4];  // L2 decomp:re/decomp/1440c12e0.c;xref:0x1440c131d,0x1440c1325,0x142f04379
    /* 0x378 */ float *com_ptr;       // L2 decomp:re/decomp/1440c12e0.c;xref:0x1440bfdcd,0x1440c1335,0x1440f73fe pointer to centre (+0x180), set by Ne_PhysWorld_CreateRigidBody; NOT an inline vector
    /* 0x438 */ float inverse_mass;   // L2 decomp:re/decomp/1440c12e0.c;xref:0x1440c1310
    /* 0x458 */ void *handle;         // L2 decomp:re/decomp/1440c12e0.c;xref:0x1440c07b8,0x142f0411d,0x14467c359 body handle: +0x08 owner (CarLive for a car), +0x18 this body (0x1440c07b4)
    /* 0x46c */ uint32_t flags;       // L2 decomp:re/decomp/1440c12e0.c;xref:0x1440c1306 bit 0 linear impulse applies, bit 1 angular
};
