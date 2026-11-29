Texture2D photo : register(t0);
SamplerState linear_clamp : register(s0);

struct QuadVertex {
    float4 position : SV_POSITION;
    float2 uv : TEXCOORD0;
    float4 color : COLOR0;
};

QuadVertex vs_main(float2 position : POSITION, float2 uv : TEXCOORD0, float4 color : COLOR0) {
    QuadVertex vertex;
    vertex.position = float4(position, 0.0, 1.0);
    vertex.uv = uv;
    vertex.color = color;
    return vertex;
}

float4 ps_main(QuadVertex vertex) : SV_TARGET {
    return photo.Sample(linear_clamp, vertex.uv) * vertex.color;
}
