// Shared with the Rust upload and buffer layout via build.rs.
// Values are unsigned 32-bit literals. Observation offsets count words
// from the tail after the slot and lane maps, not from the frame header.
#ifndef SASHIKO_DDGI_LAYOUT_GLSL
#define SASHIKO_DDGI_LAYOUT_GLSL
#define DDGI_MAX_PANELS 8u
#define DDGI_RAYS_PER_PROBE 256u
#define DDGI_SDF_REGIONAL_RAYS 160u
#define DDGI_PROBE_TEXELS 321u
#define DDGI_REGIONAL_GUIDE_VECTORS 16u
#define DDGI_REGIONAL_HISTORY_VECTORS 216u
#define DDGI_LIGHT_CACHE_BASE 74u
#define DDGI_LIGHT_STRIDE 4u
#define DDGI_DEPTH_STRIDE 3u
#define DDGI_CONTROL_WORDS 192u
#define DDGI_OBSERVATION_WORDS 3u
#define DDGI_CHAIN_WORDS 4u
#define DDGI_VIEW 143u
#define DDGI_NEAR_BUDGET 160u
#define DDGI_UPDATE_COUNT 161u
#define DDGI_ADAPTIVE 162u
#define DDGI_DELTA_SECONDS 163u
#define DDGI_CHAIN_SAMPLES 164u
#define DDGI_KEY_WORDS 176u
#define DDGI_TAIL_WORDS 177u
#endif
