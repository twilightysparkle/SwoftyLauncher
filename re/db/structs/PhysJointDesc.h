// struct: PhysJointDesc
// subsystem: core
// size: 0x1b0
// notes: descriptor passed in rdx to Ne_PhysWorld_CreateConstrainedBody 0x1440cd9b0. Filled from a ConstraintPT
// template by Ne_PhysDeform_BuildTyreWallSoftBody (0x14444a0cf-0x14444a23e, base rsp+0x240 = rbx at 0x144449f58,
// call 0x14444a425), and in code at the breakable sites (chain 0x14458c2d5, base rsp+0x80; rope 0x14458e3ae,
// base rsp+0xc0). Template offsets are those of Game_JointBreakProps_Parse 0x14444d640.
struct PhysJointDesc {
    /* 0x00 */ void *body_a;           // L2 decomp:re/decomp/1440cd9b0.c;xref:0x14458c29b,0x14458e35a first body
    /* 0x08 */ void *body_b;           // L2 decomp:re/decomp/1440cd9b0.c;xref:0x14458c2b5,0x14458e371 second body (the chain joins two pieces)
    /* 0x10 */ uint32_t link_kind;     // L2 decomp:re/decomp/1440cd9b0.c;xref:0x14458c2bd,0x14458e366 0 at the chain site, 1 at the rope sites
    /* 0x20 */ float linear_limit_min[4]; // L2 decomp:re/decomp/144449680.c;decomp:re/decomp/1440cd9b0.c;xref:0x14444a0d4,0x14458bfe8,0x14458e385 template linearLimitAABBMin (+0x30)
    /* 0x30 */ float linear_limit_max[4]; // L2 decomp:re/decomp/144449680.c;decomp:re/decomp/1440cd9b0.c;xref:0x14444a0e2,0x14458bff9,0x14458e38e template linearLimitAABBMax (+0x40)
    /* 0x40 */ float linear_spring_min[4]; // L2 decomp:re/decomp/144449680.c;decomp:re/decomp/1440cd9b0.c;xref:0x14444a0f0 template linearSpringAABBMin (+0x50)
    /* 0x50 */ float linear_spring_max[4]; // L2 decomp:re/decomp/144449680.c;decomp:re/decomp/1440cd9b0.c;xref:0x14444a0fe template linearSpringAABBMax (+0x60)
    /* 0x60 */ float linear_spring_k[3]; // L2 decomp:re/decomp/144449680.c;decomp:re/decomp/1440cd9b0.c;xref:0x14444a10c template linearSpringK (+0x70..+0x78)
    /* 0x6c */ float linear_spring_s[3]; // L2 decomp:re/decomp/144449680.c;decomp:re/decomp/1440cd9b0.c;xref:0x14444a11a template linearSpringS (+0x7c..+0x84)
    /* 0x140 */ int32_t rotation_type; // L2 decomp:re/decomp/144449680.c;decomp:re/decomp/1440cd9b0.c;xref:0x14444a189,0x14458c00c template rotationType (+0x88): free 0, plane 1, cone 2
    /* 0x144 */ float rotation_limit_angle; // L2 decomp:re/decomp/144449680.c;decomp:re/decomp/1440cd9b0.c;xref:0x14444a198 template rotationLimitAngle (+0x8c)
    /* 0x148 */ float rotation_spring_angle; // L2 decomp:re/decomp/144449680.c;decomp:re/decomp/1440cd9b0.c;xref:0x14444a1a9 template rotationSpringAngle (+0x90)
    /* 0x14c */ float rotation_spring_k; // L2 decomp:re/decomp/144449680.c;decomp:re/decomp/1440cd9b0.c;xref:0x14444a1ba,0x14458c01e template rotationSpringK (+0x94)
    /* 0x150 */ float rotation_spring_s; // L2 decomp:re/decomp/144449680.c;decomp:re/decomp/1440cd9b0.c;xref:0x14444a1cb template rotationSpringS (+0x98)
    /* 0x158 */ float rotation_tan_spring_s; // L2 decomp:re/decomp/144449680.c;decomp:re/decomp/1440cd9b0.c;xref:0x14444a1dc template rotationTanSpringS (+0x9c)
    /* 0x15c */ int32_t twist_type;    // L2 decomp:re/decomp/144449680.c;decomp:re/decomp/1440cd9b0.c;xref:0x14444a1eb,0x14458c026 template twistType (+0xa0): circle 1, else 0
    /* 0x160 */ float twist_limit_angle; // L2 decomp:re/decomp/144449680.c;decomp:re/decomp/1440cd9b0.c;xref:0x14444a1fa,0x14458c039 template twistLimitAngle (+0xa4)
    /* 0x164 */ float twist_spring_angle; // L2 decomp:re/decomp/144449680.c;decomp:re/decomp/1440cd9b0.c;xref:0x14444a20b template twistSpringAngle (+0xa8)
    /* 0x168 */ float twist_spring_k;  // L2 decomp:re/decomp/144449680.c;decomp:re/decomp/1440cd9b0.c;xref:0x14444a21c template twistSpringK (+0xac)
    /* 0x16c */ float twist_spring_s;  // L2 decomp:re/decomp/144449680.c;decomp:re/decomp/1440cd9b0.c;xref:0x14444a22d template twistSpringS (+0xb0)
    /* 0x174 */ float break_linear_impulse; // L2 decomp:re/decomp/144449680.c;decomp:re/decomp/1440cd9b0.c;xref:0x14444a169,0x14458e379 template breakLinearImpulse (+0xb4); the rope sites write 0
    /* 0x178 */ float break_angular_impulse; // L2 decomp:re/decomp/144449680.c;decomp:re/decomp/1440cd9b0.c;xref:0x14444a17a,0x14458e379 template breakAngularImpulse (+0xb8); the rope sites write 0
    /* 0x17c */ float hard_rotational_friction; // L2 decomp:re/decomp/144449680.c;decomp:re/decomp/1440cd9b0.c;xref:0x14444a23e template hardRotationalFriction (+0xc0)
    /* 0x184 */ float tolerance;       // L2 decomp:re/decomp/1440cd9b0.c;xref:0x14458bf9f,0x14458e2ad always 1e-4 (0x38d1b717)
    /* 0x188 */ float rest_length;     // L2 decomp:re/decomp/1440cd9b0.c;decomp:re/decomp/14458c420.c;xref:0x14458e39f rope rest length (xmm6: 0.3 tecpro, 1.0 physical_tyres); 0 elsewhere
    /* 0x1a0 */ uint8_t rope;          // L2 decomp:re/decomp/1440cd9b0.c;decomp:re/decomp/14458c420.c;xref:0x14458e397 1 at the rope sites (makes +0x188 a rope length)
    /* 0x1a1 */ uint8_t enabled;       // L2 decomp:re/decomp/1440cd9b0.c;xref:0x14458bfba,0x14458e2c1 1 at every site seen
};
