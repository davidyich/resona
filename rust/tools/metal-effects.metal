// Appended to GPUI's shaders.metal before building its library. Interpolate
// premultiplied BGRA, including alpha. No texture contains the window material.
struct ResonaStripPosition {
    float4 position [[position]];
};

vertex ResonaStripPosition resona_strip_vertex(uint id [[vertex_id]]) {
    return ResonaStripPosition{float4(float(id & 1u) * 2.0 - 1.0, 1.0 - float(id & 2u), 0.0, 1.0)};
}

// Paired samples, truncated at three sigma. The full-resolution sigma is
// 4 CSS px on the library edge and 8/28 px on the two backdrop surfaces.
float4 resona_gaussian(texture2d<float> source, float2 uv, float2 delta, float lod) {
    constexpr sampler filter_taps(coord::normalized, address::clamp_to_edge,
                                  filter::linear, mip_filter::nearest);
    const float distance[6] = {1.47658,3.44553,5.41490,7.38491,9.35577,11.32767};
    const float weight[6] = {0.1850033,0.1360123,0.0781769,0.0351278,0.0123383,0.0033872};
    float4 color = source.sample(filter_taps, uv, level(lod)) * 0.0999084;
    for (uint i = 0; i < 6; ++i) {
        float2 offset = distance[i] * delta;
        color += weight[i] * (source.sample(filter_taps, uv + offset, level(lod)) +
                              source.sample(filter_taps, uv - offset, level(lod)));
    }
    return color;
}

// The vertical pass also upsamples. Fixed paired offsets assume that the
// output is centered on a source texel and produce bands between rows.
// Evaluate weights at the actual texel centers, pairing neighbors only
// after accounting for the subpixel phase. This still costs 13 samples.
float4 resona_backdrop(texture2d<float> source, float2 uv, float2 stepUV,
                      float phase, float sigma, float lod) {
    constexpr sampler filter_taps(coord::normalized, address::clamp_to_edge, filter::linear, mip_filter::nearest);
    float k = -0.72134752 / (sigma * sigma);
    float4 color = float4(0, 0, 0, 0);
    float weight = 0.0;
    for (int i = -12; i <= 12; i += 2) {
        float2 distance = float2(float(i), float(i + 1)) - phase;
        float2 taps = exp2(k * distance * distance);
        float pairWeight = taps.x + taps.y;
        float2 coord = uv + stepUV * (distance.x + taps.y / max(pairWeight, 1.e-20));
        color += pairWeight * source.sample(filter_taps, coord, level(lod));
        weight += pairWeight;
    }
    return color / weight;
}

fragment float4 resona_strip_fragment(ResonaStripPosition input [[stage_in]],
                                       texture2d<float> source [[texture(0)]],
                                       constant float4 &params [[buffer(6)]]) {
    uint lod = source.get_num_mip_levels() - 1u;
    float2 dimensions = float2(source.get_width(lod), source.get_height(lod));
    float step_x = (params.z == 180.0 ? 1.0 : params.z / 4.0) * params.w / float(source.get_width());
    if (params.z != 180.0) {
        return resona_backdrop(source, input.position.xy / dimensions, float2(1.0 / dimensions.x, 0),
                               0.0, 4.0 * step_x * dimensions.x, float(lod));
    }
    return resona_gaussian(source, input.position.xy / dimensions, float2(step_x, 0), float(lod));
}

float resona_mask(uint code, float2 coord) {
    float t = code == 204u ? coord.x : code == 205u ? 1.0 - coord.x :
        (code == 203u || code == 207u ? 1.0 - coord.y : coord.y);
    if (code == 206u || code == 207u) {
        return 0.05 * saturate(t / 0.14) + 0.17 * saturate((t - 0.14) / 0.16)
             + 0.56 * saturate((t - 0.30) / 0.40) + 0.17 * saturate((t - 0.70) / 0.16)
             + 0.05 * saturate((t - 0.86) / 0.14);
    }
    if (code == 208u) {
        return 0.10 * saturate(t / 0.22) + 0.80 * saturate((t - 0.22) / 0.56)
             + 0.10 * saturate((t - 0.78) / 0.22);
    }
    return t;
}

fragment float4 resona_effect_fragment(QuadFragmentInput input [[stage_in]],
                                       constant Quad *quads [[buffer(QuadInputIndex_Quads)]],
                                       texture2d<float> source [[texture(0)]],
                                       texture2d<float> second [[texture(1)]],
                                       constant float4 &params [[buffer(6)]]) {
    Quad quad = quads[input.quad_id & ~SIMPLE_PRIMITIVE_FLAG];
    uint code = uint(params.z);
    float2 pos = input.position.xy - float2(quad.bounds.origin.x, quad.bounds.origin.y);
    float2 pixel = input.position.xy - params.xy;
    float4 src = source.read(uint2(pixel));
    if (code >= 202u) {
        float2 size = float2(quad.bounds.size.width, quad.bounds.size.height);
        return mix(second.read(uint2(pixel)), src, resona_mask(code, saturate(pos / size)));
    }
    float2 dimensions = float2(source.get_width(), source.get_height());
    float step_y = (code == 180u ? 1.0 : params.z / 4.0) * params.w / dimensions.y;
    if (code == 28u || code == 14u || code == 8u) {
        float rows = float(second.get_height());
        float phase = fract(pixel.y * rows / dimensions.y - 0.5);
        float4 blurred = resona_backdrop(second, pixel / dimensions, float2(0, 1.0 / rows),
                                         phase, 4.0 * step_y * rows, 0.0);
        if (code == 28u) {
            float gray = dot(blurred.rgb, float3(0.2126, 0.7152, 0.0722));
            blurred.rgb = clamp(mix(float3(gray), blurred.rgb, 1.25), float3(0.0), float3(blurred.a));
        }
        float dist = quad_sdf(input.position.xy, quad.bounds, quad.corner_radii);
        float coverage = saturate(1.0 + quad.background.colors[0].percentage);
        return mix(src, blurred, coverage * saturate(0.5 - dist));
    }

    float4 blurred = resona_gaussian(second, pixel / dimensions, float2(0, step_y), 0.0);
    // The marker starts 6 CSS pixels below the measured top of the dock.
    float y = pos.y / params.w;
    float band = floor(y / 4.0);
    float amount = (band + smoothstep(-1.5, 1.5, y - 4.0 * band)
                     + smoothstep(-1.5, 1.5, y - 4.0 * (band + 1.0))) / 14.0;
    float opacity = 1.0 - 0.04 * saturate(y / 8.0) - 0.21 * saturate((y - 8.0) / 11.0)
         - 0.40 * saturate((y - 19.0) / 15.0) - 0.27 * saturate((y - 34.0) / 14.0)
         - 0.08 * saturate((y - 48.0) / 8.0);
    float4 tint = input.border_color;
    tint.rgb *= tint.a;
    return mix(tint, mix(src, blurred, saturate(amount)), opacity);
}
