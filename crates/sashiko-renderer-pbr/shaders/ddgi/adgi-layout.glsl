// Words following variability's header and three observation words per probe.
// Pilot observations: eight (visibility, direct luminance, dV, dL) records.
// Then three filter/guide planes, static guide, proxy weights, mask, activity,
// directional irradiance, visibility, and a frozen eight-direction feedback mip.
// Each directional texel starts with its observation count, then FP32 channels.
const uint smoothX = 32u, smoothY = 40u, dynamicGuide = 48u, staticGuide = 56u;
const uint proxyWeight = 64u, proxyMask = 72u, activeWord = 73u;
const uint lightCache = DDGI_LIGHT_CACHE_BASE;
const uint lightStride = DDGI_LIGHT_STRIDE, depthStride = DDGI_DEPTH_STRIDE;
const uint depthCache = lightCache + 64u * lightStride;
const uint feedbackMip = depthCache + 256u * depthStride;
const uint adgiWords = feedbackMip + 8u;
uint lightAddress(uint base, uint bin) { return base + lightCache + bin * lightStride; }
uint depthAddress(uint base, uint bin) { return base + depthCache + bin * depthStride; }
const uint chainWords = DDGI_CHAIN_WORDS; // last position and direction for the two chains
uint paperBase(uint slots, uint p) { return headerWords + DDGI_OBSERVATION_WORDS * slots + adgiWords * p; }
uint paperChain(uint slots, uint lane) { return paperBase(slots, slots) + chainWords * lane; }
