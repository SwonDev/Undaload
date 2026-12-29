// Pinta un fotograma HDR en la capa del vídeo, recogido en el margen que da la pantalla. La cuenta es la de
// `curva.rs`, y una prueba comprueba que dan lo mismo.
#include <metal_stdlib>
using namespace metal;

struct Luz { float pico; float margen; };

constant float M1 = 0.1593017578125;
constant float M2 = 78.84375;
constant float C1 = 0.8359375;
constant float C2 = 18.8515625;
constant float C3 = 18.6875;
constant float BLANCO = 203.0 / 10000.0;

float a_pq(float luz) {
    float y = pow(clamp(luz * BLANCO, 0.0, 1.0), M1);
    return pow((C1 + C2 * y) / (1.0 + C3 * y), M2);
}

float de_pq(float senal) {
    float p = pow(clamp(senal, 0.0, 1.0), 1.0 / M2);
    return pow(max(p - C1, 0.0) / (C2 - C3 * p), 1.0 / M1) / BLANCO;
}

float recoger(float luz, constant Luz& u) {
    if (u.pico <= u.margen) { return min(luz, u.margen); }
    float origen = a_pq(u.pico);
    float tope = a_pq(u.margen) / origen;
    float e = min(a_pq(luz) / origen, 1.0);
    float codo = max(1.5 * tope - 0.5, 0.0);
    if (e > codo) {
        float t = (e - codo) / (1.0 - codo);
        float t2 = t * t;
        float t3 = t2 * t;
        e = (2.0 * t3 - 3.0 * t2 + 1.0) * codo
            + (t3 - 2.0 * t2 + t) * (1.0 - codo)
            + (3.0 * t2 - 2.0 * t3) * tope;
    }
    return min(de_pq(e * origen), u.margen);
}

vertex float4 entera(uint i [[vertex_id]]) {
    float2 c = float2((i << 1) & 2, i & 2);
    return float4(c * 2.0 - 1.0, 0.0, 1.0);
}

fragment float4 revelar(float4 donde [[position]],
                        texture2d<float> cuadro [[texture(0)]],
                        constant Luz& u [[buffer(0)]]) {
    float3 c = max(cuadro.read(uint2(donde.xy)).rgb, 0.0);
    // Se mide el canal mayor y se bajan los tres a la vez: el color no vira.
    float mayor = max(c.r, max(c.g, c.b));
    if (mayor > 0.0) { c *= recoger(mayor, u) / mayor; }
    // BT.2020 a sRGB extendido.
    return float4(
        dot(c, float3(1.660491, -0.5876411, -0.07284986)),
        dot(c, float3(-0.12455048, 1.1328999, -0.008349422)),
        dot(c, float3(-0.018150764, -0.1005789, 1.1187297)),
        1.0);
}
