"use strict";
// El agua de la app, en pequeño: puntos que crecen con un tramado ordenado y tres ondas que no se repiten.
// Se mece siempre, y más deprisa mientras algo baja. No, si la persona ha pedido menos movimiento o no se ve.

const Agua = (() => {
  const CELDA = 5;
  const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5].map((n) => (n + 0.5) / 16);
  const lienzo = document.getElementById("mar");
  const pincel = lienzo.getContext("2d");
  const calma = matchMedia("(prefers-reduced-motion: reduce)");
  let tintas = [];
  let ancho = 0;
  let alto = 0;
  let nivel = 0.4;
  let quiere = 0.4;
  let viva = false;
  let pedido = 0;
  let ultimo = 0;
  let tiempo = 7;

  function colores() {
    const estilo = getComputedStyle(document.documentElement);
    tintas = [1, 2, 3, 4].map((n) => estilo.getPropertyValue(`--agua-${n}`).trim());
  }

  function medir() {
    const caja = lienzo.getBoundingClientRect();
    const densidad = Math.min(devicePixelRatio || 1, 2);
    ancho = caja.width;
    alto = caja.height;
    lienzo.width = Math.round(ancho * densidad);
    lienzo.height = Math.round(alto * densidad);
    pincel.setTransform(densidad, 0, 0, densidad, 0, 0);
    pintar();
    // Al vaciarse una lista vuelve a haber sitio para ella.
    seguir();
  }

  function pintar() {
    if (alto < 24 || !tintas.length) return;
    pincel.clearRect(0, 0, ancho, alto);
    const degradado = pincel.createLinearGradient(0, 0, ancho, 0);
    tintas.forEach((t, i) => degradado.addColorStop(i / 3, t || "gray"));
    pincel.fillStyle = degradado;
    pincel.beginPath();
    const mide = Math.min(alto, 320);
    const bravura = viva ? 1 : 0.7;
    for (let x = 0, c = 0; x < ancho; x += CELDA, c++) {
      const ola =
        Math.sin(x * 0.021 + tiempo * 0.9) * 9 +
        Math.sin(x * 0.047 - tiempo * 1.35) * 4 +
        Math.sin(x * 0.0093 + tiempo * 0.55) * 12;
      const orilla = alto - mide * nivel + ola * bravura;
      for (let y = Math.max(0, Math.floor(orilla / CELDA) - 1) * CELDA, f = y / CELDA; y < alto; y += CELDA, f++) {
        const hondo = y - orilla;
        if (hondo <= -CELDA) continue;
        // El de arriba nace pequeño: si saliera entero, la orilla iría a saltos.
        const nace = Math.min(1, hondo / CELDA + 1);
        const luz = Math.max(0.16, Math.exp(-Math.max(0, hondo) / 46)) + Math.sin(x * 0.03 + y * 0.05 + tiempo) * 0.06;
        const punto = Math.min(1, luz * 1.5 - BAYER[(f % 4) * 4 + (c % 4)] * 0.42);
        if (punto <= 0.05) continue;
        const r = punto * nace * CELDA * 0.42;
        pincel.moveTo(x + CELDA / 2 + r, y + CELDA / 2);
        pincel.arc(x + CELDA / 2, y + CELDA / 2, r, 0, 6.2832);
      }
    }
    pincel.fill();
  }

  function paso(ahora) {
    pedido = 0;
    const va = Math.min(0.1, (ahora - ultimo) / 1000 || 0);
    // Treinta por segundo bastan, y la batería es del móvil de alguien.
    if (va >= 0.03) {
      ultimo = ahora;
      tiempo += va * (viva ? 1 : 0.45);
      nivel += (quiere - nivel) * Math.min(1, va * 3);
      pintar();
    }
    seguir();
  }

  function seguir() {
    if (pedido || document.hidden || alto < 24 || calma.matches) return;
    pedido = requestAnimationFrame(paso);
  }

  new ResizeObserver(medir).observe(lienzo);
  const cambia = () => { colores(); pintar(); };
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", cambia);
  document.addEventListener("visibilitychange", seguir);
  calma.addEventListener("change", seguir);
  addEventListener("load", cambia);

  return {
    /** Cuánto sube, de 0 a 1, y si va deprisa. */
    poner(cuanto, moverse) {
      quiere = 0.22 + cuanto * 0.7;
      viva = moverse;
      if (calma.matches) { nivel = quiere; pintar(); }
      seguir();
    },
  };
})();
