// Both the split meadow pass and its forward fallback use this response.
// Preserve the original material channels in the editor's inspection modes.
void meadow_surface(inout Surface s, uint flags, float2 uv) {
    if (s.woodland != 0u) {
        // Ordinary tree instances carry two independent visibility losses.
        // The crown cavity already describes self-occlusion. A protruding
        // lobe still sees light across the top of a neighbouring tree.
        float2 cover=float2((flags>>11u)&127u,(flags>>18u)&127u)/127.;
        float interior = 1. - .62 * smoothstep(.61,1.,s.occlusion);
        s.overhead=cover.y * interior;
        s.occlusion*=1. - .59 * cover.x * interior;
        return;
    }
    // 10 in the upper pair is reserved for conifer shoots. Grass
    // always sets bit 30, ordinary instances set neither bit.
    if ((flags & 0xc0000000u)==0x80000000u) {
        bool twig=uv.y<0.;
        float wet=float((flags>>10u)&255u)/255.;
        float3 pigment=uv.y>.81 ? float3(152,107,54)
                         : float3(33,64,37)+float3(82,89,39)*uv.y;
        float3 rgb=twig?(uv.y< -1.5?float3(161,102,56):float3(109,72,41)):pigment*(.74+.61*uv.x);
        s.base_color=pow(saturate(rgb/255.),2.2)*(1.-.26*wet);
        s.normal=s.geometric_normal;
        s.grass_kind=GRASS_LEAF;
        s.roughness=lerp(.58,.31,wet);
        s.occlusion=lerp(.78,1.,uv.x);
        s.transmission=twig?0.:.34;
        s.overhead=.1*(1.-uv.x);
        return;
    }
    if (material.flags.w != LEAF_BLADE || (flags & (1u<<30u)) == 0u) return;
    bool plume = (flags & (1u<<31u)) != 0u;
    s.grass_kind = plume ? GRASS_PLUME : GRASS_LEAF;
    float2 shade = float2((flags >> 24u) & 7u, (flags >> 27u) & 7u) / 7.;
    // Follow the strand in material space. Neither the wind nor a cut
    // should make the self-occlusion slide over a blade.
    s.overhead = lerp(shade.x, shade.y, smoothstep(.05, .82, uv.y));
    float canopy = float((flags >> 18u) & 63u) / 60.;
    if (plume) {
        // A dense rachis carries loose lateral hairs. Use the original
        // atlas coordinate (16 strips, 4% gutters) to estimate how much
        // material the light crosses. Average this detail at distance.
        float radius = abs(frac(uv.x * 16.) - .5) / .46;
        float fringe = smoothstep(.08, .78, radius);
        float tips = smoothstep(.04, .96, uv.y);
        float openness = lerp(.48 * fringe + .52 * tips, .5, canopy);
        s.transmission *= lerp(.36, 1.70, openness);
        s.overhead += (1. - s.overhead) * (.38 * (1. - openness));
    }
    // As the normal converges to the top of a stand, light the exposed
    // layer too. Applying the full understorey loss to an unresolved
    // ribbon makes a single dark pixel stand in for several lit leaves.
    // The disappearing shadow geometry also removes occlusion from
    // the surrounding shoots. Keep the broad part of that loss.
    // A visible tip is exposed, but unresolved gaps include
    // shaded roots and the lower layer of the canopy.
    s.overhead = lerp(s.overhead, .285 + .475 * s.overhead, canopy);
    s.occlusion *= 1. - .29 * s.overhead;
    // Average the unresolved, two-sided foliage towards the upper
    // hemisphere. Keep the triangle normal for shadow bias and the actual
    // leaf colour, light sources and visibility for the lighting pass.
    if (canopy > 0.0) {
        float3 up = float3(0., 1., 0.);
        float3 hemisphere = float3(s.normal.x, abs(s.normal.y), s.normal.z);
        float3 mean = unit_or(lerp(hemisphere, up, .45), up);
        s.normal = unit_or(lerp(s.normal, mean, canopy), up);
    }
    float wet = float((flags >> 10) & 255u) / 255.0;
    s.base_color *= 1.0 - 0.19 * wet;
    s.roughness = lerp(s.roughness, 0.21, 0.78 * wet);
    // The unresolved bundle contains many normals. Broaden its specular
    // lobe instead of turning wet leaves and fine hairs into pin lights.
    s.roughness = max(s.roughness, plume ? .51 : lerp(.24, .49, canopy));
    s.diffuse_roughness = s.roughness;
    s.transmission = saturate(s.transmission * (1.0 + 0.09 * wet));
    s.emissive = material.emissive_normal_scale.rgb * s.base_color * s.occlusion;
}
