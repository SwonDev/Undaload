//!HOOK SCALED
//!BIND HOOKED
//!DESC Nitidez que se adapta a lo que hay alrededor
//!WHEN OUTPUT.w NATIVE_CROPPED.w 1.05 * >
// Realza cada punto respecto a sus vecinos, y menos donde ya hay contraste: los bordes ganan sin halo y el grano de
// lo plano no crece. La idea es la del afilado adaptativo de AMD (CAS); el código es propio. Los vecinos están más
// lejos cuanto más se ha agrandado la imagen: al triplicarla, el de al lado es casi el mismo punto.
#define FUERZA 1.6
#define GRANO 0.006

vec4 hook() {
    float lejos = clamp(0.6 * target_size.x / input_size.x, 1.0, 3.0);
    vec4 centro = HOOKED_texOff(vec2(0.0));
    vec3 a = HOOKED_texOff(vec2(0.0, -lejos)).rgb;
    vec3 b = HOOKED_texOff(vec2(-lejos, 0.0)).rgb;
    vec3 c = HOOKED_texOff(vec2(lejos, 0.0)).rgb;
    vec3 d = HOOKED_texOff(vec2(0.0, lejos)).rgb;
    vec3 menor = min(centro.rgb, min(min(a, b), min(c, d)));
    vec3 mayor = max(centro.rgb, max(max(a, b), max(c, d)));
    vec3 cambia = mayor - menor;
    // Cuánto se puede realzar sin pasarse de negro ni de blanco.
    vec3 sitio = sqrt(clamp(min(menor, 1.0 - mayor) / max(mayor, vec3(1e-4)), 0.0, 1.0));
    // Donde apenas cambia nada, es grano o los cuadros de la compresión; donde cambia mucho, ya es un borde.
    vec3 cuanto = smoothstep(vec3(GRANO), vec3(GRANO * 5.0), cambia) * mix(vec3(1.0), sitio, 0.5);
    vec3 realzado = centro.rgb + (centro.rgb - (a + b + c + d) * 0.25) * FUERZA * cuanto;
    // Nunca más allá de lo que hay alrededor, con un poco de margen: así no salen halos.
    vec3 margen = cambia * 0.12;
    centro.rgb = clamp(realzado, menor - margen, mayor + margen);
    return centro;
}
