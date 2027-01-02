// struct: CameraDescription
// subsystem: render
// size: 0x150  L2 decomp:own capstone disasm 0x143be0360-0x143be17e6 and 0x1437fcc90;xref:0x1437fcd4a (index * 0x150 over four descriptions)
// notes: The camera description Render_SceneView_BuildViewParams takes in rdx. Each scene view params object keeps a copy at +0x10 (struct SceneViewParams). Matrices are 4x4, row major, row vectors. Only the fields below are proven; the rest is not described. Read and written by the core exports SwoftyCoreCameraRead and SwoftyCoreCameraWrite (native/src/core/frontend/view_cameras_logic.hpp).
struct CameraDescription {
    /* 0x02c */ float near_plane;             // L2 decomp:re/decomp/143be0360.c;xref:0x143be0485,0x143be0492 passed as near to 0x1439eb550
    /* 0x030 */ float far_plane;              // L2 decomp:re/decomp/143be0360.c;xref:0x143be048a,0x143be0492 passed as far to 0x1439eb550
    /* 0x070 */ float projection[16];         // L2 decomp:re/decomp/143be0360.c;xref:0x143be07f8,0x143be082d,0x143d53077 copied to the params object +0x80; the callee rebuilds that copy from +0x24..+0x60 (0x143be0907..0x143be0a0f) only on the branch at 0x143be043f, taken when the bytes 0x1464d284c, 0x1464d284e and 0x1464d2854 are all set, which Ne_RenderViewParams_InitDefaults leaves clear
    /* 0x0b0 */ float world_to_view[16];      // L2 decomp:re/decomp/143be0360.c;decomp:re/decomp/143d52980.c;xref:0x143be0835,0x143be086d,0x143d52e71 the inverse of the camera's basis and position
    /* 0x0f0 */ float camera_to_world[16];    // L2 decomp:re/decomp/143be0360.c;decomp:re/decomp/143d52980.c;xref:0x143be0875,0x143be08ad,0x143d53053 the inverse of world_to_view; the fourth row (+0x120) is the camera position
};
