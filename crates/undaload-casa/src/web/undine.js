"use strict";
// Undine, con sus puntos de siempre. Los dibuja el Mac y aquí se pintan con las reglas de `undine.wgsl`: la tarjeta gráfica
// decide de cada uno si se enciende, cuánto mide y de qué color. Quieta, si la persona ha pedido menos movimiento; y si no
// se ve, ni eso.

const Ella = (() => {
  const PINTA = `
    precision highp float;
    uniform sampler2D puntos;
    uniform vec2 rejilla;
    uniform float eje;
    uniform float pixel;
    uniform vec3 tintas[4];
    varying vec2 v;
    float par(float n) { return mod(floor(n), 2.0); }
    // La matriz de Bayer de ocho por ocho, sacando los bits a mano: WebGL 1 no los tiene.
    float bayer(vec2 p) {
      float v = 0.0;
      float peso = 32.0;
      for (int i = 0; i < 3; i++) {
        float x = par(p.x);
        float y = par(p.y);
        v += abs(x - y) * peso + y * peso * 0.5;
        peso *= 0.25;
        p = floor(p * 0.5);
      }
      return (v + 0.5) / 64.0;
    }
    vec3 amanecer(float t) {
      float x = clamp(t, 0.0, 1.0) * 3.0;
      vec3 c = mix(tintas[0], tintas[1], smoothstep(0.0, 1.0, x));
      c = mix(c, tintas[2], smoothstep(0.0, 1.0, x - 1.0));
      return mix(c, tintas[3], smoothstep(0.0, 1.0, x - 2.0));
    }
    void main() {
      vec2 p = v * rejilla;
      vec2 celda = floor(p);
      vec4 lleva = texture2D(puntos, (celda + 0.5) / rejilla);
      float fuerza = smoothstep(-0.07, 0.13, lleva.r * 1.4 - bayer(celda));
      if (fuerza <= 0.002) discard;
      float espuma = lleva.a;
      float radio = mix(0.27, 0.42, espuma) * (0.45 + 0.55 * fuerza);
      float d = length(fract(p) - 0.5);
      float alfa = mix(0.58, 1.0, espuma) * fuerza * (1.0 - smoothstep(radio - pixel, radio + pixel, d));
      float tono = 0.5 + (celda.x + 0.5 - eje) * 1.16 / rejilla.x;
      gl_FragColor = vec4(amanecer(tono) * alfa, alfa);
    }`;
  const COLOCA = "attribute vec2 a; varying vec2 v; void main() { v = vec2(a.x, 1.0 - a.y); gl_Position = vec4(a * 2.0 - 1.0, 0.0, 1.0); }";
  const GUARDADAS = 8;
  const lienzo = document.getElementById("ella");
  const calma = matchMedia("(prefers-reduced-motion: reduce)");
  const tiras = new Map();
  let gl = null;
  let sitios = null;
  let rejilla = null;
  let quiere = "";
  let tira = null;
  let ahora = null;
  let antes = null;
  let funde = 1;
  let cuadro = 0;
  let ultimo = 0;
  let pedido = 0;
  let asoma = false;

  function preparar() {
    gl = lienzo.getContext("webgl", { alpha: true, antialias: false, depth: false, powerPreference: "low-power" });
    if (!gl) return;
    const parte = (clase, texto) => {
      const s = gl.createShader(clase);
      gl.shaderSource(s, texto);
      gl.compileShader(s);
      return s;
    };
    const programa = gl.createProgram();
    gl.attachShader(programa, parte(gl.VERTEX_SHADER, COLOCA));
    gl.attachShader(programa, parte(gl.FRAGMENT_SHADER, PINTA));
    gl.linkProgram(programa);
    if (!gl.getProgramParameter(programa, gl.LINK_STATUS)) { gl = null; return; }
    gl.useProgram(programa);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0, 0, 1, 0, 0, 1, 1, 1]), gl.STATIC_DRAW);
    const a = gl.getAttribLocation(programa, "a");
    gl.enableVertexAttribArray(a);
    gl.vertexAttribPointer(a, 2, gl.FLOAT, false, 0, 0);
    gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
    for (const que of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, que, gl.NEAREST);
    for (const que of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) gl.texParameteri(gl.TEXTURE_2D, que, gl.CLAMP_TO_EDGE);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    sitios = Object.fromEntries(["rejilla", "eje", "pixel", "tintas"].map((n) => [n, gl.getUniformLocation(programa, n)]));
    colores();
  }

  const tintas = () => {
    const estilo = getComputedStyle(document.documentElement);
    return [1, 2, 3, 4].map((n) => {
      const hex = /^#(..)(..)(..)/.exec(estilo.getPropertyValue(`--agua-${n}`).trim());
      return hex ? hex.slice(1, 4).map((c) => parseInt(c, 16) / 255) : [0.5, 0.5, 0.5];
    });
  };

  function colores() {
    if (gl) gl.uniform3fv(sitios.tintas, tintas().flat());
    pintar();
  }

  // Lo que manda el Mac: columnas, filas, cuadros, ritmo y su eje, y luego lo que cambia cada punto de un cuadro a otro.
  function abrir(datos) {
    const [columnas, filas, cuantos, ritmo, eje] = datos;
    const mide = columnas * filas;
    if (!mide || datos.length !== 5 + mide * cuantos) return null;
    const cuadros = [];
    let va = new Uint8Array(mide);
    for (let i = 0; i < cuantos; i++) {
      const suyo = datos.subarray(5 + i * mide, 5 + (i + 1) * mide);
      va = va.map((n, j) => n + suyo[j]);
      cuadros.push(va);
    }
    return { columnas, filas, ritmo, eje: eje / 2, cuadros };
  }

  async function traer(gesto) {
    if (tiras.has(gesto)) return tiras.get(gesto);
    const r = await fetch(`/undine/${gesto}`, { credentials: "same-origin" });
    if (!r.ok) return null;
    const suya = abrir(new Uint8Array(await r.arrayBuffer()));
    if (suya) tiras.set(gesto, suya);
    if (tiras.size > GUARDADAS) tiras.delete(tiras.keys().next().value);
    return suya;
  }

  // Entre dos cuadros van los puntos a medio camino: con doce por segundo se ve seguido.
  function mezclar() {
    const { cuadros } = tira;
    const mide = cuadros[0].length;
    const i = Math.floor(cuadro) % cuadros.length;
    const a = cuadros[i];
    const b = cuadros[(i + 1) % cuadros.length];
    const k = cuadro % 1;
    if (!ahora || ahora.length !== mide * 2) { ahora = new Uint8Array(mide * 2); antes = null; }
    const queda = antes && funde < 1 ? 1 - funde : 0;
    for (let n = 0; n < mide; n++) {
      let densidad = ((a[n] >> 3) * (1 - k) + (b[n] >> 3) * k) * 8.226;
      let espuma = ((a[n] & 7) * (1 - k) + (b[n] & 7) * k) * 36.43;
      if (queda) {
        densidad += (antes[n * 2] - densidad) * queda;
        espuma += (antes[n * 2 + 1] - espuma) * queda;
      }
      ahora[n * 2] = densidad;
      ahora[n * 2 + 1] = espuma;
    }
  }

  function pintar() {
    if (!tira || !lienzo.clientWidth) return;
    const densidad = Math.min(devicePixelRatio || 1, 3);
    const ancho = Math.round(lienzo.clientWidth * densidad);
    const alto = Math.round(lienzo.clientHeight * densidad);
    if (lienzo.width !== ancho || lienzo.height !== alto) { lienzo.width = ancho; lienzo.height = alto; }
    mezclar();
    if (!gl) return sinTarjeta(ancho);
    gl.viewport(0, 0, ancho, alto);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.uniform2f(sitios.rejilla, tira.columnas, tira.filas);
    gl.uniform1f(sitios.eje, tira.eje);
    gl.uniform1f(sitios.pixel, (0.5 * tira.columnas) / ancho);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.LUMINANCE_ALPHA, tira.columnas, tira.filas, 0, gl.LUMINANCE_ALPHA, gl.UNSIGNED_BYTE, ahora);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
  }

  // Sin tarjeta que lo haga se dibuja una vez, a mano, y se queda quieta.
  function sinTarjeta(ancho) {
    const pincel = lienzo.getContext("2d");
    if (!pincel) return;
    const lado = ancho / tira.columnas;
    const suyas = tintas();
    const suave = (a, b, x) => { const t = Math.min(1, Math.max(0, (x - a) / (b - a))); return t * t * (3 - 2 * t); };
    const bayer = (x, y) => {
      let v = 0;
      for (let i = 0; i < 3; i++) v += ((((x ^ y) >> i) & 1) * 32 + ((y >> i) & 1) * 16) / 4 ** i;
      return (v + 0.5) / 64;
    };
    pincel.clearRect(0, 0, ancho, lienzo.height);
    for (let i = 0; i < ahora.length / 2; i++) {
      const x = i % tira.columnas;
      const y = Math.floor(i / tira.columnas);
      const fuerza = suave(-0.07, 0.13, (ahora[i * 2] / 255) * 1.4 - bayer(x, y));
      if (fuerza < 0.02) continue;
      const espuma = ahora[i * 2 + 1] / 255;
      const tono = Math.min(1, Math.max(0, 0.5 + ((x + 0.5 - tira.eje) * 1.16) / tira.columnas)) * 3;
      const n = Math.min(2, Math.floor(tono));
      const k = suave(0, 1, tono - n);
      const color = suyas[n].map((c, j) => Math.round((c + (suyas[n + 1][j] - c) * k) * 255));
      pincel.fillStyle = `rgb(${color.join(" ")} / ${(0.58 + 0.42 * espuma) * fuerza})`;
      pincel.beginPath();
      pincel.arc((x + 0.5) * lado, (y + 0.5) * lado, lado * (0.27 + 0.15 * espuma) * (0.45 + 0.55 * fuerza), 0, 6.2832);
      pincel.fill();
    }
  }

  function paso(t) {
    pedido = 0;
    const va = Math.min(0.1, (t - ultimo) / 1000 || 0);
    // Treinta por segundo bastan, y la batería es del móvil de alguien.
    if (va >= 0.03) {
      ultimo = t;
      cuadro = (cuadro + va * tira.ritmo) % tira.cuadros.length;
      funde = Math.min(1, funde + va * 4);
      pintar();
    }
    seguir();
  }

  function seguir() {
    if (pedido || !tira || !gl || !asoma || document.hidden || calma.matches) return;
    pedido = requestAnimationFrame(paso);
  }

  lienzo.addEventListener("webglcontextlost", (e) => { e.preventDefault(); gl = null; });
  lienzo.addEventListener("webglcontextrestored", () => { preparar(); pintar(); seguir(); });
  new IntersectionObserver(([v]) => { asoma = v.isIntersecting; if (asoma) pintar(); seguir(); }).observe(lienzo);
  new ResizeObserver(pintar).observe(lienzo);
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", colores);
  document.addEventListener("visibilitychange", seguir);
  calma.addEventListener("change", seguir);

  return {
    /** Lo que hace ahora. Sin nada, no está: la persona la ha quitado en el Mac. */
    async poner(gesto) {
      lienzo.hidden = !gesto;
      if (!gesto || gesto === quiere) return;
      quiere = gesto;
      const suya = await traer(gesto).catch(() => null);
      // Mientras llegaba ha podido pasar a otra cosa. Si no llega, sigue con lo que estaba.
      if (gesto !== quiere) return;
      if (!suya) { quiere = ""; return; }
      if (!gl && !tira) preparar();
      antes = ahora && ahora.slice();
      funde = calma.matches ? 1 : 0;
      tira = suya;
      cuadro = 0;
      pintar();
      seguir();
    },
  };
})();
