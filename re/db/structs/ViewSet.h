// struct: ViewSet
// subsystem: render
// size: ?
// notes: The object Render_ViewSet_PrepareViewParams (0x140157d90) runs on, in rsi at site_Render_MainViewParamsCall with the view index (0 or 1) in r15. 0x140153d60 fills the 28 slots of views and names each object: slots 0 and 1 camera%u, 2 and 3 camera%u_nj, 6 and 7 camera%u_pr. What the _nj and _pr suffixes stand for is not known, and neither is what the other slots are used for here.
struct ViewSet {
    /* 0x168 */ SceneViewParams *views[28];   // L2 decomp:re/decomp/140153d60.c;decomp:re/decomp/140157d90.c;xref:0x1401543a3,0x140153e5a,0x140153e80,0x140158154,0x14015815c,0x140158182
};
