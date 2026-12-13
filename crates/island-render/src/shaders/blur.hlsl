Texture2D t_src : register(t0);
SamplerState s_linear : register(s0);

cbuffer BlurParams : register(b0) {
    float4 texel_dir; // (1/w * dir_x, 1/h * dir_y, radius_scale, 0)
};

float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target {
    // 9-tap separable Gaussian weights (sigma ~ 2.2)
    static const float weights[5] = { 0.2270270270, 0.1945945946, 0.1216216216, 0.0540540541, 0.0162162162 };
    float2 step_uv = texel_dir.xy * texel_dir.z;

    float4 acc = t_src.Sample(s_linear, uv) * weights[0];
    [unroll]
    for (int i = 1; i < 5; ++i) {
        float2 off = step_uv * (float)i;
        acc += t_src.Sample(s_linear, uv + off) * weights[i];
        acc += t_src.Sample(s_linear, uv - off) * weights[i];
    }
    return float4(acc.rgb, 1.0);
}
