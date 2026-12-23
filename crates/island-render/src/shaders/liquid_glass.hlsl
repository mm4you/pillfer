Texture2D t_backdrop_clear : register(t0);
Texture2D t_backdrop_frost : register(t1);
SamplerState s_linear : register(s0);

cbuffer GlassParams : register(b0) {
    float4 stage_info; // (stage_w, stage_h, overscan_px, dpi_scale)
    float4 pill_rect;  // (center_x, top_y, width, height)
    float4 pill_shape; // (corner_radius, ear_radius, notch_blend, bevel_px)
    float4 sub_pill;   // (sub_center_x, sub_center_y, sub_radius, metaball_k)
    float4 optics;     // (ior_strength, chroma_px, glass_thickness, dome_strength)
    float4 lighting;   // (cursor_x, cursor_y, cursor_intensity, material_blend)
    float4 accent;     // (accent_r, accent_g, accent_b, accent_strength)
    float4 tint;
    float4 drop_fx;    // ready, suction progress, satellite half-span, reserved
    float4 extra;      // (opacity, time_sec, yield_fade, ceiling_meniscus_k)
};

float sdRoundBox(float2 p, float2 h, float r) {
    float rr = max(0.0, min(r, min(h.x, h.y)));
    float2 q = abs(p) - h + rr;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - rr;
}

// Branchless C1-continuous MacBook-style notch WITHOUT top clip so gradient/rim vanish cleanly at y = top_y
float sdMacBookNotchUnclipped(float2 p, float cx, float top_y, float w, float h, float r_bot, float r_ear) {
    float hw = max(w * 0.5, 8.0);
    float rb = max(2.0, min(r_bot, min(hw - 1.0, h - 2.0)));
    float re = max(0.0, min(r_ear, h * 0.42));

    float body_hh = (h + rb) * 0.5;
    float body_cy = top_y + (h - rb) * 0.5;
    float d_body = sdRoundBox(p - float2(cx, body_cy), float2(hw, body_hh), rb);

    float d_unclipped = d_body;
    if (re > 0.5) {
        float dx = abs(p.x - cx);
        float dy = p.y - top_y;
        float ex = dx - (hw + re);
        float ey = dy - re;
        float d_ear = max(max(ex, ey), re - length(float2(ex, ey)));
        d_unclipped = min(d_unclipped, d_ear);
    }
    return d_unclipped;
}

float sminPoly(float a, float b, float k) {
    if (k <= 0.001) return min(a, b);
    float h = max(k - abs(a - b), 0.0) / k;
    return min(a, b) - h * h * k * 0.25;
}

float sdfIslandUnclipped(float2 p) {
    float cx = pill_rect.x;
    float top_y = pill_rect.y;
    float w = pill_rect.z;
    float h = pill_rect.w;
    float hw = max(w * 0.5, 4.0);
    float hh = max(h * 0.5, 4.0);
    float cy = top_y + hh;

    float d_pill = sdRoundBox(p - float2(cx, cy), float2(hw, hh), pill_shape.x);
    float nb = saturate(pill_shape.z);
    float d_main = d_pill;
    if (nb > 0.001) {
        float d_notch = sdMacBookNotchUnclipped(p, cx, top_y, w, h, pill_shape.x, pill_shape.y);
        d_main = lerp(d_pill, d_notch, nb);
    }

    if (sub_pill.z > 0.5) {
        float2 local = abs(p - sub_pill.xy);
        local.x = max(0., local.x - drop_fx.z);
        float d_sub = length(local) - sub_pill.z;
        d_main = sminPoly(d_main, d_sub, sub_pill.w);
    }
    if (extra.w > 0.1) {
        float d_ceil = max(p.y, -6.0);
        d_main = sminPoly(d_main, d_ceil, extra.w);
    }
    return d_main;
}

float clipTop(float d_unclipped, float2 p) {
    float d = d_unclipped;
    if (pill_shape.z > 0.01) {
        d = max(d, lerp(-1000.0, pill_rect.y - p.y, saturate(pill_shape.z * 2.0)));
    }
    if (extra.w > 0.1) {
        d = max(d, -p.y);
    }
    return d;
}

float2 backdropUV(float2 stage_px) {
    float overscan = stage_info.z;
    float2 full_size = stage_info.xy + overscan * 2.0;
    return clamp((stage_px + overscan) / full_size, float2(0.001, 0.001), float2(0.999, 0.999));
}

float4 main(float4 sv_pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target {
    float dpi = max(stage_info.w, 1.0);
    float2 p = sv_pos.xy / dpi;

    float d_unclipped = sdfIslandUnclipped(p);
    float d_clip = clipTop(d_unclipped, p);
    float cov = smoothstep(0.55, -0.55, d_clip) * extra.x * extra.z;
    float nb = saturate(pill_shape.z);

    if (cov <= 0.001) {
        return float4(0.0, 0.0, 0.0, 0.0);
    }

    // Outward 2D SDF gradient from UNCLIPPED SDF so y = 0 flat bezel produces zero specular rim
    float eps = 0.65;
    float2 grad2 = float2(
        sdfIslandUnclipped(p + float2(eps, 0.0)) - sdfIslandUnclipped(p - float2(eps, 0.0)),
        sdfIslandUnclipped(p + float2(0.0, eps)) - sdfIslandUnclipped(p - float2(0.0, eps))
    );
    float glen = length(grad2);
    grad2 = (glen > 1e-4) ? (grad2 / glen) : float2(0.0, 0.0);

    // Proportional machined glass bevel (~7.8px on 28px pill, ~10px on expanded card)
    float eff_bevel = min(max(pill_shape.w, 4.0), min(pill_rect.z, pill_rect.w) * 0.28);
    float t = saturate(-d_unclipped / eff_bevel);
    float one_minus_t = 1.0 - t;
    float meniscus_h = sqrt(max(0.0, 1.0 - one_minus_t * one_minus_t));
    float slope = (one_minus_t / max(meniscus_h, 0.20)) * 0.85 * (1.0 - smoothstep(0.55, 1.0, t));
    float2 pill_center = float2(pill_rect.x, pill_rect.y + pill_rect.w * 0.5);
    float2 rel_center = (p - pill_center) / max(float2(pill_rect.z * 0.5, pill_rect.w * 0.5), float2(8.0, 8.0));
    float3 N = normalize(float3(grad2 * slope + rel_center * optics.w * 0.04, 1.0));

    // Snell's Law RGB Chromatic Refraction concentrated in the curved optical lip
    float3 V = float3(0.0, 0.0, -1.0);
    float ior_str = optics.x * lerp(1.0, 0.45, nb);
    float eta_r = 1.0 / (1.0 + 0.44 * ior_str);
    float eta_g = 1.0 / (1.0 + 0.49 * ior_str);
    float eta_b = 1.0 / (1.0 + 0.54 * ior_str);

    float3 refr_r = refract(V, N, eta_r);
    float3 refr_g = refract(V, N, eta_g);
    float3 refr_b = refract(V, N, eta_b);

    float thick = optics.z * (0.25 + 0.75 * meniscus_h);
    float2 disp_r = (refr_r.xy / max(abs(refr_r.z), 0.36)) * thick;
    float2 disp_g = (refr_g.xy / max(abs(refr_g.z), 0.36)) * thick;
    float2 disp_b = (refr_b.xy / max(abs(refr_b.z), 0.36)) * thick;

    float edge_factor = pow(1.0 - t, 1.85);
    float2 chroma_dir = grad2 * optics.y * edge_factor * lerp(1.0, 0.35, nb);
    disp_r += chroma_dir;
    disp_b -= chroma_dir;

    float suction_ripple_t = drop_fx.y;
    float2 radial = (p - float2(pill_rect.x, pill_rect.y + pill_rect.w * 0.5))
                    / max(pill_rect.zw * 0.5, 1.0);
    float wave = (length(radial) - 1.35 * suction_ripple_t) * 8.0;
    float ripple = exp(-wave * wave) * (1.0 - suction_ripple_t);
    float2 offset = 12.0 * ripple * radial;
    disp_r += offset * 1.12;
    disp_g += offset;
    disp_b += offset * 0.88;
    float2 uv_r = backdropUV(p + disp_r);
    float2 uv_g = backdropUV(p + disp_g);
    float2 uv_b = backdropUV(p + disp_b);

    float3 clear_rgb = 0.0;
    float3 frost_rgb = 0.0;
    [branch]
    if (lighting.w < 1.0)
    {
        clear_rgb = float3(
            t_backdrop_clear.Sample(s_linear, uv_r).r,
            t_backdrop_clear.Sample(s_linear, uv_g).g,
            t_backdrop_clear.Sample(s_linear, uv_b).b
        );
        frost_rgb = float3(
            t_backdrop_frost.Sample(s_linear, uv_r).r,
            t_backdrop_frost.Sample(s_linear, uv_g).g,
            t_backdrop_frost.Sample(s_linear, uv_b).b
        );
    }

    float rim_clarity = pow(1.0 - t, 1.55);
    float3 glass_rgb = lerp(frost_rgb, clear_rgb, rim_clarity * 0.90);

    // Pure neutral optical crystal: zero muddy album-color wash
    float luma = dot(glass_rgb, float3(0.299, 0.587, 0.114));
    glass_rgb = lerp(float3(luma, luma, luma), glass_rgb, 1.10);

    // Deep glossy Apple obsidian-crystal base; outer bevel opens into crisp desktop refraction
    float3 pill_base = float3(0.024, 0.026, 0.032);
    float3 notch_base = float3(0.008, 0.009, 0.012);
    float3 dark_base = lerp(pill_base, notch_base, nb);
    float center_veil = lerp(0.80, 0.64, smoothstep(0.18, 0.80, luma));
    float lip_veil = lerp(0.30, 0.44, smoothstep(0.22, 0.85, luma));
    float notch_veil = lerp(0.86, 0.54, rim_clarity);
    float final_veil = lerp(lerp(center_veil, lip_veil, rim_clarity), notch_veil, nb);
    glass_rgb = lerp(glass_rgb, dark_base, final_veil);

    // Interactive cursor proximity highlight
    float2 cur_vec = (lighting.xy - p);
    float cur_dist = length(cur_vec);
    float cur_falloff = exp(-cur_dist / 72.0) * lighting.z;
    float3 L_cur = normalize(float3(cur_vec / max(cur_dist, 1.0), 0.55));
    float3 H_cur = normalize(L_cur + float3(0.0, 0.0, 1.0));
    float cur_spec = pow(saturate(dot(N, H_cur)), 26.0) * cur_falloff;

    // Razor-thin 0.75px Apple 10:30 & 4:30 diagonal specular hairline (suppressed on top notch bezel)
    float rim_line = saturate(1.0 - abs(d_unclipped + 0.55) / 0.75);
    float arc_top = pow(saturate(dot(grad2, normalize(float2(-0.55, -0.84)))), 2.8);
    float arc_bot = pow(saturate(dot(grad2, normalize(float2(0.55, 0.84)))), 3.6);
    float top_seam_fade = lerp(1.0, smoothstep(pill_rect.y + 1.0, pill_rect.y + 9.0, p.y), nb);
    float rim_atten = lerp(1.0, 0.38, nb) * top_seam_fade;
    float rim_spec = rim_line * (0.04 + 0.36 * arc_top + 0.14 * arc_bot + 0.28 * cur_falloff) * rim_atten;
    float lip_caustic = edge_factor * (0.08 * arc_top + 0.05 * arc_bot + 0.12 * cur_spec) * rim_atten;

    glass_rgb += float3(0.96, 0.98, 1.0) * (rim_spec + lip_caustic);

    // Obsidian Pitch-Black mode (iPhone 15/16 Pro)
    float3 obsidian_rgb = lerp(float3(0.016, 0.017, 0.021), notch_base, nb);
    float obs_edge = lerp(
        0.03 + 0.16 * arc_top + 0.07 * arc_bot + 0.20 * cur_falloff,
        0.04 + 0.14 * arc_top + 0.08 * arc_bot + 0.16 * cur_falloff,
        nb
    ) * top_seam_fade;
    obsidian_rgb += float3(0.90, 0.93, 0.98) * (rim_line * obs_edge);

    float3 final_rgb = lerp(glass_rgb, obsidian_rgb, saturate(lighting.w));

    final_rgb = lerp(final_rgb, tint.rgb, tint.a * (1.0 + 0.6 * rim_line));
    float halo = drop_fx.x * (0.73 + 0.13 * sin(extra.y * 5.0));
    final_rgb += accent.xyz * (halo * (rim_line + 0.42 * edge_factor) + 0.38 * ripple);
    return float4(final_rgb * cov, cov);
}
