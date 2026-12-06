// Words following variability's header and three observation words per probe.
// Pilot observations: eight (visibility, direct luminance, dV, dL) records.
// Then three filter/guide planes, static guide, proxy weights, mask, activity,
// directional irradiance, visibility, and a frozen eight-direction feedback mip.
const uint adgiWords = 402u;
const uint smoothX = 32u, smoothY = 40u, dynamicGuide = 48u, staticGuide = 56u;
const uint proxyWeight = 64u, proxyMask = 72u, activeWord = 73u;
const uint lightCache = 74u, depthCache = 138u, feedbackMip = 394u;
const uint chainWords = 4u; // last position and direction for the two chains
uint paperBase(uint slots, uint p) { return headerWords + 3u * slots + adgiWords * p; }
uint paperChain(uint slots, uint lane) { return paperBase(slots, slots) + chainWords * lane; }
