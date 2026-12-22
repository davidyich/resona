// The swap chain contains only GPUI content. Keep the desktop material in its
// separate composition target. Never blur the dock or the footer with the list.
// GPUI binds path curves and paints to t2 and t3 for the entire frame.
Texture2D<float4> horizontal_strip: register(t4);

// A Gaussian with sigma = 4 logical pixels, truncated at 3 sigma. Pair taps
// (1,2), (3,4), ... using the device's linear sampler.
float4 dock_gaussian(Texture2D<float4> source, float2 uv, float2 delta, float lod) {
    const float distances[6] = {1.47658,3.44553,5.41490,7.38491,9.35577,11.32767};
    const float weights[6] = {0.1850033,0.1360123,0.0781769,0.0351278,0.0123383,0.0033872};
    float4 color = source.SampleLevel(s_sprite,uv,lod) * 0.0999084;
    [unroll] for (int i=0; i<6; i++) {
        float2 offset = distances[i] * delta;
        color += weights[i] * (source.SampleLevel(s_sprite,uv+offset,lod) +
                               source.SampleLevel(s_sprite,uv-offset,lod));
    }
    return color;
}

// The vertical pass also upsamples. Fixed paired offsets assume that the
// output is centered on a source texel and produce bands between rows.
// Evaluate weights at the actual texel centers, pairing neighbors only
// after accounting for the subpixel phase. This still costs 13 samples.
float4 dock_backdrop(Texture2D<float4> source, float2 uv, float2 stepUV,
                      float phase, float sigma, float lod) {
    float k = -0.72134752 / (sigma * sigma);
    float4 color = float4(0, 0, 0, 0);
    float weight = 0.0;
    [unroll] for (int i = -12; i <= 12; i += 2) {
        float2 distance = float2(float(i), float(i + 1)) - phase;
        float2 taps = exp2(k * distance * distance);
        float pairWeight = taps.x + taps.y;
        float2 coord = uv + stepUV * (distance.x + taps.y / max(pairWeight, 1.e-20));
        color += pairWeight * source.SampleLevel(s_sprite, coord, lod);
        weight += pairWeight;
    }
    return color / weight;
}

QuadFragmentInput strip_vertex(uint id: SV_VertexID, uint instance: SV_InstanceID) {
    QuadFragmentInput output = quad_vertex(id, instance);
    output.position = float4(float(id & 1u) * 2.0 - 1.0, 1.0 - float(id & 2u), 0.0, 1.0);
    return output;
}
float4 strip_fragment(QuadFragmentInput input): SV_Target {
    float2 dimensions;
    t_sprite.GetDimensions(dimensions.x,dimensions.y);
    Quad quad = quads[input.quad_id];
    float code = quad.background.gradient_angle_or_pattern_height - 1024.0;
    float scale = code < 0.0 ? quad.bounds.size.y / 56.0 :
        code * quad.background.colors[1].percentage / 4.0;
    float level = code < 0.0 ? 0.0 : ceil(log2(max(1.0,scale)));
    float2 reduced = max(1.0,floor(dimensions/exp2(level)));
    if (code >= 0.0) {
        return dock_backdrop(t_sprite, input.position.xy / reduced, float2(1.0 / reduced.x, 0),
                             0.0, 4.0 * scale * reduced.x / dimensions.x, level);
    }
    return dock_gaussian(t_sprite, input.position.xy / reduced, float2(scale/dimensions.x,0), level);
}
QuadFragmentInput dock_vertex(uint id: SV_VertexID, uint instance: SV_InstanceID) {
    return quad_vertex(id,instance);
}
float4 dock_fragment(QuadFragmentInput input): SV_Target {
    Quad quad = quads[input.quad_id];
    float scale = quad.bounds.size.y / 56.0;
    float2 dimensions;
    t_sprite.GetDimensions(dimensions.x,dimensions.y);
    float2 pos = input.position.xy - quad.bounds.origin;
    float code = quad.background.gradient_angle_or_pattern_height - 1024.0;
    if (code > 200.0) {
        float2 coord = saturate(pos / quad.bounds.size);
        float y = code == 204.0 ? coord.x : code == 205.0 ? 1.0-coord.x :
            (code == 203.0 || code == 207.0 ? 1.0-coord.y : coord.y);
        float k = y;
        if (code == 206.0 || code == 207.0) {
            k = 0.05*saturate(y/0.14) + 0.17*saturate((y-0.14)/0.16)
                + 0.56*saturate((y-0.30)/0.40) + 0.17*saturate((y-0.70)/0.16)
                + 0.05*saturate((y-0.86)/0.14);
        } else if (code == 208.0) {
            k = 0.10*saturate(y/0.22) + 0.80*saturate((y-0.22)/0.56)
                + 0.10*saturate((y-0.78)/0.22);
        }
        int3 location = int3(input.position.xy-max(0.0,floor(quad.bounds.origin)),0);
        return lerp(horizontal_strip.Load(location), t_sprite.Load(location), k);
    }
    if (code == 28.0 || code == 14.0 || code == 8.0) {
        float radius = code * quad.background.colors[1].percentage;
        // Mirror Region::clipped, including mip alignment at the far edge.
        float2 origin = min(max(0.0,floor(quad.bounds.origin)-ceil(3.0*radius)),
                            global_viewport_size-dimensions);
        float2 location = (input.position.xy-origin)/dimensions;
        float2 halfExtent = quad.bounds.size*0.5;
        float2 local = pos-halfExtent;
        float corner = pick_corner_radius(local,quad.corner_radii);
        float2 q = abs(local)-halfExtent+corner;
        float dist = length(max(q,0.0))+min(max(q.x,q.y),0.0)-corner;
        clip(0.5-dist);
        float2 reduced;
        horizontal_strip.GetDimensions(reduced.x, reduced.y);
        float phase = frac(location.y * reduced.y - 0.5);
        float4 blurred = dock_backdrop(horizontal_strip, location, float2(0, 1.0 / reduced.y),
                                       phase, radius * reduced.y / dimensions.y, 0.0);
        if (code == 28.0) {
            float gray = dot(blurred.rgb,float3(0.2126,0.7152,0.0722));
            blurred.rgb = clamp(lerp(gray.xxx,blurred.rgb,1.25), 0.0, blurred.a);
        }
        float4 unfiltered = t_sprite.SampleLevel(s_sprite,location,0);
        float coverage = saturate(1.0 + quad.background.colors[0].percentage);
        return lerp(unfiltered,blurred,coverage * saturate(0.5-dist));
    }
    // Match the outward rounding of Region::clipped, even at fractional DPI.
    float2 copy_origin = max(0.0, floor(quad.bounds.origin)-float2(0,ceil(12.0*scale)));
    float2 uv = (input.position.xy - copy_origin) / dimensions;
    float4 src = t_sprite.SampleLevel(s_sprite,uv,0);
    float4 blurred = dock_gaussian(horizontal_strip,uv,float2(0,scale/dimensions.y),0.);
    // Four-pixel mask bands with a smooth transition at each boundary.
    float y = pos.y / scale;
    float band = floor(y/4.0);
    float mix = (band+smoothstep(-1.5,1.5,y-4*band)
                 +smoothstep(-1.5,1.5,y-4*(band+1))) / 14.0;
    // Opacity stops from ui/scroll-edges.css. Origin is six pixels below the dock.
    float opacity = 1.0 - 0.04*saturate(y/8) - 0.21*saturate((y-8)/11)
        - 0.40*saturate((y-19)/15) - 0.27*saturate((y-34)/14) - 0.08*saturate((y-48)/8);
    float4 tint = input.border_color;
    tint.rgb *= tint.a;
    return lerp(tint,lerp(src,blurred,saturate(mix)),opacity);
}
