// El set de Undaload, icono a icono. Las reglas, en `../ICONS.md`.
//
// cuerpo   contornos cerrados: el primero es el que se llena; con `agua`, la llevan todos
// agua     lleva agua: hasta la mitad justa de cada cuerpo, siempre la misma
// dentro   trazos sobre el cuerpo: en el gemelo lleno se abren
// fuera    trazos aparte del cuerpo: en el gemelo siguen siendo trazos
// puntos   [x, y, radio] macizos; en el gemelo se abren si caen dentro
// macizo   figuras macizas de siempre
// juntas   donde se tocan dos cuerpos: el gemelo se abre por ahí
// rayas    contorno discontinuo
// llano    cuerpos tan pequeños que el agua va sin ola
// lleno    lleva gemelo relleno
// vacio    lleva gemelo sin agua: hay un control suyo que se apaga
// eje      "v" u "h": simétrico respecto al centro, y se comprueba
// futuro   de una sección que aún no existe
import { caja, circulo } from "./trazos.mjs";

const CARPETA =
  "M3.4 17V6.5A2.5 2.5 0 0 1 5.9 4H9.3A2.5 2.5 0 0 1 11.12 4.79L12.6 6.4H18.1A2.5 2.5 0 0 1 20.6 8.9V17A2.5 2.5 0 0 1 18.1 19.5H5.9A2.5 2.5 0 0 1 3.4 17Z";
const ESCUDO =
  "M12 3.4C10.25 4.5 8 5.2 5.25 5.2C4.95 5.2 4.7 5.4 4.7 5.7C4.7 12.4 7.2 17.8 12 20.6C16.8 17.8 19.3 12.4 19.3 5.7C19.3 5.4 19.05 5.2 18.75 5.2C16 5.2 13.75 4.5 12 3.4Z";
const BURBUJA =
  "M8 3.5H16A4.5 4.5 0 0 1 20.5 8V12.5A4.5 4.5 0 0 1 16 17H12.6L8.5 20.4V17H8A4.5 4.5 0 0 1 3.5 12.5V8A4.5 4.5 0 0 1 8 3.5Z";
const LENTE = circulo(10.25, 10.25, 6.75);
const MANGO = "M15.02 15.02L20.5 20.5";
const PAGINA =
  "M7.5 3.4H13.4L18.9 8.9V18.1A2.5 2.5 0 0 1 16.4 20.6H7.5A2.5 2.5 0 0 1 5 18.1V5.9A2.5 2.5 0 0 1 7.5 3.4Z";
const DOBLEZ = "M13.4 3.6V7.4A1.5 1.5 0 0 0 14.9 8.9H18.7";
const ALTAVOZ =
  "M4.75 9.25H7.1L11.2 5.6A0.8 0.8 0 0 1 12.5 6.2V17.8A0.8 0.8 0 0 1 11.2 18.4L7.1 14.75H4.75A1.25 1.25 0 0 1 3.5 13.5V10.5A1.25 1.25 0 0 1 4.75 9.25Z";
const PANTALLA = "M9.25 17.25H5.9A2.5 2.5 0 0 1 3.4 14.75V7A2.5 2.5 0 0 1 5.9 4.5H18.1A2.5 2.5 0 0 1 20.6 7V9.75";
const VENTANA = caja(3.4, 4.4, 17.2, 15.2, 2.5);
const ESFERA = circulo(12, 12, 8.6);
const OLA = "M3.4 18.9C5.2 16.5 7.6 16.5 9.3 18.1C11 19.7 13 19.7 14.7 18.1C16.4 16.5 18.8 16.5 20.6 18.9";

// La vara de una claqueta: tres piezas inclinadas que siguen al filo de la pizarra.
const claqueta = (x, y, largo, alto, grados, piezas = 3, hueco = 1.5) => {
  const [c, z] = [Math.cos((grados * Math.PI) / 180), Math.sin((grados * Math.PI) / 180)];
  const en = (u, v) => `${(x + u * c - v * z).toFixed(2)} ${(y - u * z - v * c).toFixed(2)}`;
  const paso = (largo + hueco) / piezas;
  return Array.from({ length: piezas }, (_, i) => {
    const [a, b, sesgo] = [i * paso, i * paso + paso - hueco, alto * 0.42];
    return `M${en(a + (i ? sesgo : 0), alto)}L${en(a, 0)}L${en(b, 0)}L${en(b + (i < piezas - 1 ? sesgo : 0), alto)}Z`;
  });
};

export const ICONOS = {
  // Secciones
  lupa: { familia: "secciones", cuerpo: [LENTE], agua: true, fuera: [MANGO], brillo: "M6.7 10.25A3.55 3.55 0 0 1 10.25 6.7", lleno: true },
  asistente: { familia: "secciones", cuerpo: [BURBUJA], agua: true, puntos: [[8.5, 10.25, 1.05], [12, 10.25, 1.05], [15.5, 10.25, 1.05]], lleno: true },
  descarga: { familia: "secciones", cubeta: true, vacio: true, eje: "v" },
  fuente: {
    familia: "secciones", agua: true, lleno: true, eje: "v",
    cuerpo: ["M3.4 14.4H20.6C20.6 18.2 17.2 20.6 12 20.6C6.8 20.6 3.4 18.2 3.4 14.4Z"],
    fuera: ["M12 14.4V7.2", "M12 7.4C12 4.7 10.6 3.4 9 3.4C7.3 3.4 6.4 4.7 6.4 6.6V10.6", "M12 7.4C12 4.7 13.4 3.4 15 3.4C16.7 3.4 17.6 4.7 17.6 6.6V10.6"],
  },
  ajustes: {
    familia: "secciones", agua: true, llano: true, lleno: true,
    cuerpo: [circulo(15, 6, 2.6), circulo(9, 12, 2.6), circulo(15, 18, 2.6)],
    fuera: ["M3.5 6H12.4M17.6 6H20.5", "M3.5 12H6.4M11.6 12H20.5", "M3.5 18H12.4M17.6 18H20.5"],
  },
  biblioteca: {
    familia: "secciones", agua: true, lleno: true, futuro: true, juntas: ["M7.7 8V19.2"],
    cuerpo: [caja(3.4, 3.8, 4.3, 16.4, 1.25), caja(7.7, 7, 4.3, 13.2, 1.25), "M15 7.5L18 6.7L20.6 19L17.6 19.7Z"],
  },

  // Lo que hay: categorías de Buscar y secciones de la Biblioteca
  todo: {
    familia: "categorias", agua: true, llano: true, lleno: true,
    cuerpo: [circulo(7.2, 7.2, 3.6), caja(13.5, 3.7, 7, 7, 1.6), "M7.2 13.5L10.9 20.2H3.5Z", "M17 13.2L20.6 16.9L17 20.6L13.4 16.9Z"],
  },
  pelicula: { familia: "categorias", agua: true, lleno: true, cuerpo: [caja(3.4, 10.5, 17.2, 9.9, [0, 0, 2.5, 2.5])], macizo: claqueta(3, 9.1, 17.2, 2.9, 12) },
  serie: { familia: "categorias", agua: true, lleno: true, cuerpo: [caja(3.4, 7.6, 17.2, 12.6, 2.5)], fuera: ["M8.2 3.6L12 7.4L15.8 3.6"], eje: "v" },
  anime: {
    familia: "categorias", agua: true, lleno: true,
    cuerpo: ["M4.7 13L3.4 8.2L6.9 9.2L7.2 4.6L10.6 7L13 3.4L15.4 7L18.6 5L18.5 9.3L20.6 8.9L19.3 13.2C18.9 17.5 16 20.5 12 20.5C8 20.5 5.1 17.4 4.7 13Z"],
    dentro: ["M9.3 12.3V14.3", "M14.7 12.3V14.3"],
  },
  musica: {
    familia: "categorias", agua: true, llano: true, lleno: true,
    cuerpo: [circulo(6.4, 17.4, 2.9), circulo(17.2, 15.2, 2.9)], fuera: ["M9.3 17.4V6.6L20.1 4.2V15.2", "M9.3 10.6L20.1 8.2"],
  },
  juego: {
    familia: "categorias", agua: true, lleno: true,
    cuerpo: ["M8.6 6.2H15.4A4.9 4.9 0 0 1 20.2 10.4L20.6 14.9A2.5 2.5 0 0 1 16.2 16.7L14.8 15H9.2L7.8 16.7A2.5 2.5 0 0 1 3.4 14.9L3.8 10.4A4.9 4.9 0 0 1 8.6 6.2Z"],
    dentro: ["M8.5 8.9V12.1M6.9 10.5H10.1"], puntos: [[14.4, 11.7, 1.05], [16.9, 9.4, 1.05]],
  },
  libro: {
    familia: "categorias", agua: true, lleno: true,
    cuerpo: ["M7.6 3.4H17.6A1.6 1.6 0 0 1 19.2 5V15.6H7.4A2.5 2.5 0 0 0 4.9 18.1V6.1A2.7 2.7 0 0 1 7.6 3.4Z"],
    fuera: ["M4.9 18.1A2.5 2.5 0 0 0 7.4 20.6H19.2V15.6"], dentro: ["M9.3 7.4H14.8"],
  },
  comic: { familia: "categorias", agua: true, lleno: true, futuro: true, cuerpo: [caja(4.4, 3.4, 15.2, 17.2, 2)], dentro: ["M4.4 9.3H19.6", "M13.4 3.4L11.2 9.3"] },
  imagen: { familia: "categorias", agua: true, lleno: true, futuro: true, cuerpo: [VENTANA], puntos: [[15.6, 9, 1.6]], brillo: "M6.9 15.8L10.3 11.6L13.7 15.8" },
  programa: { familia: "categorias", agua: true, lleno: true, cuerpo: [VENTANA], dentro: ["M3.4 9.5H20.6"], puntos: [[6.6, 6.95, 0.95], [10, 6.95, 0.95]] },
  modelo: {
    familia: "categorias", agua: true, lleno: true, cuerpo: [caja(6.3, 6.3, 11.4, 11.4, 2.5)], eje: "v",
    fuera: ["M9.5 3.4V6.3M14.5 3.4V6.3", "M9.5 17.7V20.6M14.5 17.7V20.6", "M3.4 9.5H6.3M3.4 14.5H6.3", "M17.7 9.5H20.6M17.7 14.5H20.6"],
  },
  documento: { familia: "categorias", agua: true, lleno: true, cuerpo: [PAGINA], dentro: [DOBLEZ] },
  otros: {
    familia: "categorias", agua: [1], lleno: true, eje: "v",
    cuerpo: [caja(3.4, 4.2, 17.2, 4.8, 1.25), caja(4.6, 9, 14.8, 11.2, [0, 0, 2.5, 2.5])], dentro: ["M10 12.6H14", "M4.6 9H19.4"],
  },
  adultos: {
    familia: "categorias", agua: true, lleno: true, eje: "v",
    cuerpo: ["M3.4 8.1C6.2 6.7 9.2 6.9 12 8.3C14.8 6.9 17.8 6.7 20.6 8.1C21 13.3 19.2 17.3 15.9 17.3C13.7 17.3 13.2 15 12 15C10.8 15 10.3 17.3 8.1 17.3C4.8 17.3 3 13.3 3.4 8.1Z"],
    dentro: ["M6.9 11.7C7.8 10.8 9 10.9 9.7 12", "M17.1 11.7C16.2 10.8 15 10.9 14.3 12"],
  },
  recurso: { familia: "categorias", agua: true, lleno: true, eje: "v", cuerpo: ["M12 3.4L19.8 7.7V16.3L12 20.6L4.2 16.3V7.7Z"], dentro: ["M4.4 7.8L12 12L19.6 7.8", "M12 12V20.4"] },
  movil: { familia: "categorias", agua: true, lleno: true, eje: "v", cuerpo: [caja(6, 3.4, 12, 17.2, 2.5)], dentro: ["M10.4 17.4H13.6"] },
  favorito: { familia: "categorias", agua: true, lleno: true, eje: "v", cuerpo: ["M12 20.3C6.6 16.7 3.4 13.2 3.4 9.1A4.7 4.7 0 0 1 12 6.5A4.7 4.7 0 0 1 20.6 9.1C20.6 13.2 17.4 16.7 12 20.3Z"] },
  coleccion: { familia: "categorias", agua: true, lleno: true, futuro: true, eje: "v", cuerpo: [caja(3.4, 10, 17.2, 10.4, 2.5)], fuera: ["M5.6 6.7H18.4", "M8 3.4H16"] },
  papelera: {
    familia: "categorias", agua: true, lleno: true, eje: "v",
    cuerpo: ["M6 7.25L6.85 18.2A2.5 2.5 0 0 0 9.35 20.5H14.65A2.5 2.5 0 0 0 17.15 18.2L18 7.25Z"],
    fuera: ["M4 7.25H20", "M9 7.25V5.75A2.25 2.25 0 0 1 11.25 3.5H12.75A2.25 2.25 0 0 1 15 5.75V7.25"], dentro: ["M10.25 11.25V16.5", "M13.75 11.25V16.5"],
  },
  carpeta: { familia: "categorias", agua: true, cuerpo: [CARPETA] },
  "carpeta-mas": { familia: "acciones", cuerpo: [CARPETA], dentro: ["M12 9.9V16.1", "M8.9 13H15.1"], eje: "v" },

  // Cómo está
  salud: { familia: "estados", agua: true, cuerpo: [ESCUDO], dentro: ["M8.6 11.85L11.05 14.6L15.4 9.1"] },
  dudoso: { familia: "estados", agua: true, cuerpo: [ESCUDO], dentro: ["M12 8.2V12.2"], puntos: [[12, 15.5, 1.1]], eje: "v" },
  malware: { familia: "estados", agua: true, cuerpo: [ESCUDO], dentro: ["M9.4 9L14.6 14.2M14.6 9L9.4 14.2"], eje: "v" },
  pendiente: { familia: "estados", cuerpo: [ESCUDO], puntos: [[8.7, 11.4, 1.05], [12, 11.4, 1.05], [15.3, 11.4, 1.05]], eje: "v" },
  "en-cola": {
    familia: "estados", eje: "v", arena: true,
    cuerpo: ["M7 3.6H17V6.8C17 9 15.2 10.4 13.6 12C15.2 13.6 17 15 17 17.2V20.4H7V17.2C7 15 8.8 13.6 10.4 12C8.8 10.4 7 9 7 6.8Z"], fuera: ["M5.2 3.6H18.8", "M5.2 20.4H18.8"],
  },
  bajando: { familia: "estados", fuera: ["M12 3.4V13.4", "M7.6 9L12 13.4L16.4 9", OLA], eje: "v" },
  compartiendo: { familia: "estados", fuera: ["M12 13.8V3.4", "M7.6 7.8L12 3.4L16.4 7.8", OLA], eje: "v" },
  falta: { familia: "estados", rayas: PAGINA },
  parada: { familia: "estados", agua: true, eje: "v", cuerpo: ["M8.44 3.4H15.56L20.6 8.44V15.56L15.56 20.6H8.44L3.4 15.56V8.44Z"], dentro: ["M8.5 12H15.5"] },
  "disco-fuera": { familia: "estados", agua: true, cuerpo: [caja(3.4, 12.6, 17.2, 7.6, 2.5)], fuera: ["M9.6 4L14.4 8.8", "M14.4 4L9.6 8.8"], puntos: [[16.7, 16.4, 1.05]] },
  enchufe: { familia: "estados", agua: true, eje: "v", cuerpo: ["M6.2 8.4H17.8V10.6A5.8 5.8 0 0 1 6.2 10.6Z"], fuera: ["M9.3 8.4V3.4", "M14.7 8.4V3.4", "M12 16.4V20.6"] },
  alerta: {
    familia: "estados", agua: true, eje: "v", cuerpo: ["M10.03 4.72L3.62 16.56A2.25 2.25 0 0 0 5.6 19.9L18.4 19.9A2.25 2.25 0 0 0 20.38 16.56L13.97 4.72A2.25 2.25 0 0 0 10.03 4.72Z"],
    dentro: ["M12 9.2V12.9"], puntos: [[12, 16.3, 1.1]],
  },
  hecho: { familia: "estados", fuera: ["M4.5 12.75L9.5 17.75L19.5 6.75"] },
  reloj: { familia: "estados", vacio: true, agua: true, cuerpo: [ESFERA], dentro: ["M12 7.2V12L15.2 14"] },
  tranquilo: { familia: "estados", agua: true, lleno: true, cuerpo: ["M20.3 14.3A8.5 8.5 0 1 1 9.7 3.7A6.9 6.9 0 0 0 20.3 14.3Z"] },
  // La misma luna que «Modo tranquilo» y, en su hueco, ver: queda listo para la noche.
  noche: { familia: "estados", agua: true, cuerpo: ["M20.3 14.3A8.5 8.5 0 1 1 9.7 3.7A6.9 6.9 0 0 0 20.3 14.3Z"], macizo: ["M14.3 4.2L20.3 7.6L14.3 11Z"] },
  privada: { familia: "estados", agua: true, lleno: true, eje: "v", cuerpo: [caja(4.6, 10.6, 14.8, 10, 2.5)], fuera: ["M8 10.6V7.4A4 4 0 0 1 16 7.4V10.6"] },

  gota: { familia: "estados", agua: true, eje: "v", cuerpo: ["M12 3.4C14.8 6.9 18.4 10.5 18.4 14.2A6.4 6.4 0 0 1 5.6 14.2C5.6 10.5 9.2 6.9 12 3.4Z"] },
  lector: { familia: "categorias", agua: true, cuerpo: [caja(5, 3.4, 14, 17.2, 2.5)], dentro: ["M8.9 7.3H15.1", "M8.9 10.2H12.9"] },
  portatil: { familia: "estados", agua: true, eje: "v", cuerpo: [caja(5, 4.8, 14, 10.4, 2)], fuera: ["M3.4 19.2H20.6"] },

  // De dónde sale
  iman: { familia: "origenes", agua: true, eje: "v", cuerpo: ["M4.2 4H9V12.2A3 3 0 0 0 15 12.2V4H19.8V12.2A7.8 7.8 0 0 1 4.2 12.2Z"], dentro: ["M4.2 8.3H9M15 8.3H19.8"] },
  red: {
    familia: "origenes", agua: true, llano: true, eje: "v",
    cuerpo: [circulo(12, 6, 2.6), circulo(6.3, 18, 2.6), circulo(17.7, 18, 2.6)], fuera: ["M10.8 8.4L7.5 15.6", "M13.2 8.4L16.5 15.6", "M8.9 18H15.1"],
  },
  mundo: { familia: "origenes", agua: true, eje: "v", cuerpo: [ESFERA], dentro: ["M12 3.4C9.4 5.8 8.2 8.8 8.2 12C8.2 15.2 9.4 18.2 12 20.6C14.6 18.2 15.8 15.2 15.8 12C15.8 8.8 14.6 5.8 12 3.4Z", "M3.6 12H20.4"] },
  video: { familia: "origenes", agua: true, cuerpo: [caja(3.4, 5, 17.2, 14, 3)], macizo: ["M10.2 9.3V14.7L14.8 12Z"] },
  canal: { familia: "origenes", fuera: ["M4.4 11.2A8.4 8.4 0 0 1 12.8 19.6", "M4.4 4.6A15 15 0 0 1 19.4 19.6"], puntos: [[6, 18, 1.7]] },
  servidor: { familia: "origenes", agua: true, llano: true, cuerpo: [caja(3.4, 4, 17.2, 6.2, 2), caja(3.4, 13.8, 17.2, 6.2, 2)], puntos: [[7.2, 7.1, 1.05], [7.2, 16.9, 1.05]] },
  institucion: { familia: "origenes", agua: true, llano: true, eje: "v", cuerpo: ["M12 3.6L20.4 8.8H3.6Z"], fuera: ["M6.2 12.2V16.4", "M12 12.2V16.4", "M17.8 12.2V16.4", "M3.6 20.2H20.4"] },
  birrete: { familia: "origenes", agua: true, llano: true, cuerpo: ["M12 5L20.4 9.3L12 13.6L3.6 9.3Z"], fuera: ["M6.9 11.4V16.2C8.1 17.9 9.9 18.7 12 18.7C14.1 18.7 15.9 17.9 17.1 16.2V11.4", "M20.4 9.6V14.8"] },
  auriculares: { familia: "origenes", agua: true, llano: true, eje: "v", cuerpo: [caja(3.4, 13.2, 4.6, 7, 1.6), caja(16, 13.2, 4.6, 7, 1.6)], fuera: ["M3.4 14.8V12A8.6 8.6 0 0 1 20.6 12V14.8"] },
  bolsa: { familia: "origenes", agua: true, eje: "v", cuerpo: ["M5.6 8H18.4L19.6 18A2.2 2.2 0 0 1 17.4 20.4H6.6A2.2 2.2 0 0 1 4.4 18Z"], fuera: ["M8.6 8V7A3.4 3.4 0 0 1 15.4 7V8"] },
  disco: { familia: "origenes", agua: true, eje: "v", cuerpo: [ESFERA], dentro: [circulo(12, 12, 2.2)] },
  codigo: { familia: "origenes", fuera: ["M8.4 6.6L3.6 12L8.4 17.4", "M15.6 6.6L20.4 12L15.6 17.4"], eje: "v" },
  persona: { familia: "origenes", agua: true, llano: true, eje: "v", cuerpo: [circulo(12, 7.6, 4.1), "M4.2 20.4C4.2 16.7 7.4 14.7 12 14.7C16.6 14.7 19.8 16.7 19.8 20.4Z"] },
  campana: { familia: "origenes", agua: true, eje: "v", cuerpo: ["M12 3.4A5.9 5.9 0 0 1 17.9 9.3C17.9 13.4 19.8 14.4 19.8 16.4H4.2C4.2 14.4 6.1 13.4 6.1 9.3A5.9 5.9 0 0 1 12 3.4Z"], fuera: ["M9.6 20.2H14.4"], lleno: true },
  estrella: { familia: "origenes", agua: true, lleno: true, eje: "v", cuerpo: ["M12 3.5L14.6 8.8L20.5 9.7L16.25 13.8L17.25 19.7L12 16.9L6.75 19.7L7.75 13.8L3.5 9.7L9.4 8.8Z"] },

  // Lo que se hace: solo línea
  pausar: { familia: "acciones", fuera: ["M8.5 5V19", "M15.5 5V19"], eje: "v" },
  seguir: { familia: "acciones", cuerpo: ["M7.5 5.6V18.4A1.25 1.25 0 0 0 9.4 19.48L19.6 13.08A1.25 1.25 0 0 0 19.6 10.92L9.4 4.52A1.25 1.25 0 0 0 7.5 5.6Z"], eje: "h" },
  quitar: { familia: "acciones", fuera: ["M6.5 6.5L17.5 17.5", "M17.5 6.5L6.5 17.5"], eje: "v" },
  mas: { familia: "acciones", fuera: ["M12 5V19", "M5 12H19"], eje: "v" },
  menos: { familia: "acciones", fuera: ["M5 12H19"], eje: "v" },
  "mas-opciones": { familia: "acciones", puntos: [[5.5, 12, 1.4], [12, 12, 1.4], [18.5, 12, 1.4]], eje: "v" },
  copiar: { familia: "acciones", cuerpo: [caja(8.75, 8.75, 11.25, 11.25, 2.5)], fuera: ["M5.5 15.25A2.5 2.5 0 0 1 4 13V6.5A2.5 2.5 0 0 1 6.5 4H13A2.5 2.5 0 0 1 15.25 5.5"] },
  citar: { familia: "acciones", fuera: ["M10.25 12H5.75A1.75 1.75 0 0 1 4 10.25V8.25A1.75 1.75 0 0 1 5.75 6.5H8.5A1.75 1.75 0 0 1 10.25 8.25V12.5C10.25 15.2 8.9 16.9 6.25 17.5", "M20 12H15.5A1.75 1.75 0 0 1 13.75 10.25V8.25A1.75 1.75 0 0 1 15.5 6.5H18.25A1.75 1.75 0 0 1 20 8.25V12.5C20 15.2 18.65 16.9 16 17.5"] },
  enviar: { familia: "acciones", fuera: ["M12 19.5V4.5", "M5.75 10.75L12 4.5L18.25 10.75"], eje: "v" },
  volver: { familia: "acciones", fuera: ["M19.5 12H4.5", "M10.75 5.75L4.5 12L10.75 18.25"], eje: "h" },
  adelante: { familia: "acciones", fuera: ["M4.5 12H19.5", "M13.25 5.75L19.5 12L13.25 18.25"], eje: "h" },
  recargar: { familia: "acciones", fuera: ["M19.4 9.2A8 8 0 1 0 20 12.6", "M20 4.6V9.3H15.3"] },
  desplegar: { familia: "acciones", fuera: ["M9.25 5.75L15.5 12L9.25 18.25"], eje: "h" },
  anterior: { familia: "acciones", fuera: ["M14.75 5.75L8.5 12L14.75 18.25"], eje: "h" },
  "punta-arriba": { familia: "acciones", fuera: ["M5.75 15.1L12 8.85L18.25 15.1"], eje: "v" },
  "punta-abajo": { familia: "acciones", fuera: ["M5.75 8.9L12 15.15L18.25 8.9"], eje: "v" },
  compartir: { familia: "acciones", fuera: ["M12 14.5V3.4", "M8 7.4L12 3.4L16 7.4", "M7.5 11H6.4A2.4 2.4 0 0 0 4 13.4V18.1A2.4 2.4 0 0 0 6.4 20.5H17.6A2.4 2.4 0 0 0 20 18.1V13.4A2.4 2.4 0 0 0 17.6 11H16.5"], eje: "v" },
  primero: { familia: "acciones", fuera: ["M5.2 4H18.8", "M12 20.4V8.4", "M6.8 13.4L12 8.2L17.2 13.4"], eje: "v" },
  ultimo: { familia: "acciones", fuera: ["M5.2 20H18.8", "M12 3.6V15.6", "M6.8 10.6L12 15.8L17.2 10.6"], eje: "v" },
  ventana: { familia: "acciones", cuerpo: [caja(3.4, 8.2, 13, 11.6, 2.5)], dentro: ["M3.4 12.4H16.4"], fuera: ["M8.2 4.6H18.1A2.5 2.5 0 0 1 20.6 7.1V13.6A2.5 2.5 0 0 1 19.6 15.6"] },
  ojo: { familia: "acciones", cuerpo: ["M3.6 12C5.7 8.2 8.5 6.2 12 6.2C15.5 6.2 18.3 8.2 20.4 12C18.3 15.8 15.5 17.8 12 17.8C8.5 17.8 5.7 15.8 3.6 12Z"], puntos: [[12, 12, 2.4]], eje: "v" },
  abrir: { familia: "acciones", fuera: ["M10.5 5.5H6.5A2.5 2.5 0 0 0 4 8V17.5A2.5 2.5 0 0 0 6.5 20H16A2.5 2.5 0 0 0 18.5 17.5V13.5", "M14 4H20V10", "M20 4L11.5 12.5"] },
  siguiente: { familia: "acciones", cuerpo: ["M5.5 6.1V17.9A1.25 1.25 0 0 0 7.43 18.95L16.6 13.05A1.25 1.25 0 0 0 16.6 10.95L7.43 5.05A1.25 1.25 0 0 0 5.5 6.1Z"], fuera: ["M20 5.5V18.5"], eje: "h" },
  "pista-anterior": { familia: "acciones", cuerpo: ["M18.5 6.1V17.9A1.25 1.25 0 0 1 16.57 18.95L7.4 13.05A1.25 1.25 0 0 1 7.4 10.95L16.57 5.05A1.25 1.25 0 0 1 18.5 6.1Z"], fuera: ["M4 5.5V18.5"], eje: "h" },
  retroceder: { familia: "acciones", fuera: ["M4.9 4.75V9H9.15", "M4.9 9A7.87 7.87 0 1 1 4.13 12.4"] },
  adelantar: { familia: "acciones", fuera: ["M19.1 4.75V9H14.85", "M19.1 9A7.87 7.87 0 1 0 19.87 12.4"] },
  volumen: { familia: "acciones", cuerpo: [ALTAVOZ], fuera: ["M15.75 9.5A3.6 3.6 0 0 1 15.75 14.5", "M18.25 6.75A7.4 7.4 0 0 1 18.25 17.25"], eje: "h" },
  silencio: { familia: "acciones", cuerpo: [ALTAVOZ], fuera: ["M15.9 9.65L20.6 14.35", "M20.6 9.65L15.9 14.35"], eje: "h" },
  audiodescripcion: { familia: "acciones", cuerpo: ["M3.8 12C5.5 9 7.6 7.5 10.1 7.5C12.6 7.5 14.7 9 16.4 12C14.7 15 12.6 16.5 10.1 16.5C7.6 16.5 5.5 15 3.8 12Z"], fuera: ["M18.3 6.6A8.6 8.6 0 0 1 18.3 17.4"], puntos: [[10.1, 12, 1.9]], eje: "v" },
  subtitulos: { familia: "acciones", cuerpo: [caja(3.4, 5, 17.2, 14, 2.5)], dentro: ["M7.25 11.75H10.5", "M13.75 11.75H16.75", "M7.25 15.25H12.5", "M15.75 15.25H16.75"] },
  pistas: { familia: "acciones", fuera: ["M4.5 10V14", "M8.25 6.5V17.5", "M12 9V15", "M15.75 4.5V19.5", "M19.5 10V14"], eje: "h" },
  ampliar: { familia: "acciones", fuera: ["M9.25 4.25H5.5A1.25 1.25 0 0 0 4.25 5.5V9.25", "M14.75 4.25H18.5A1.25 1.25 0 0 1 19.75 5.5V9.25", "M19.75 14.75V18.5A1.25 1.25 0 0 1 18.5 19.75H14.75", "M9.25 19.75H5.5A1.25 1.25 0 0 1 4.25 18.5V14.75"], eje: "v" },
  reducir: { familia: "acciones", fuera: ["M4.25 9.25H8A1.25 1.25 0 0 0 9.25 8V4.25", "M19.75 9.25H16A1.25 1.25 0 0 1 14.75 8V4.25", "M14.75 19.75V16A1.25 1.25 0 0 1 16 14.75H19.75", "M9.25 19.75V16A1.25 1.25 0 0 0 8 14.75H4.25"], eje: "v" },
  tele: { familia: "acciones", cuerpo: [caja(3.4, 4.5, 17.2, 11.75, 2.5)], dentro: ["M9.6 10.3L12 7.9L14.4 10.3M12 8.1V12.7"], fuera: ["M8.5 19.75H15.5"], eje: "v" },
  flotante: { familia: "acciones", cuerpo: [caja(12.25, 13.25, 8.35, 6.25, 1.25)], fuera: [PANTALLA] },
  devolver: { familia: "acciones", fuera: [PANTALLA, "M12.25 15.75V11.5H16.5", "M12.5 11.75L20.25 19.5"] },

  // Los visores: mandos, en línea limpia
  pagina: { familia: "visores", cuerpo: [caja(5.4, 3.4, 13.2, 17.2, 2.5)], eje: "v" },
  vineta: { familia: "visores", cuerpo: [caja(3.4, 3.4, 17.2, 17.2, 2.5)], dentro: ["M3.4 10.2H20.6", "M11.4 10.2V20.6"], puntos: [[16, 15.4, 1.6]] },
  miniaturas: { familia: "visores", cuerpo: [caja(3.4, 4.2, 17.2, 10.4, 2.5)], fuera: ["M4.3 19.8H6.9", "M10.7 19.8H13.3", "M17.1 19.8H19.7"], eje: "v" },
  info: { familia: "visores", cuerpo: [ESFERA], dentro: ["M12 11.4V16.2"], puntos: [[12, 7.8, 1.1]], eje: "v" },
  luz: { familia: "visores", cuerpo: [circulo(12, 12, 3.9)], fuera: ["M12 3.4V4.7M12 19.3V20.6", "M3.4 12H4.7M19.3 12H20.6", "M5.92 5.92L6.84 6.84M17.16 17.16L18.08 18.08", "M5.92 18.08L6.84 17.16M17.16 6.84L18.08 5.92"], eje: "v" },
  espejo: { familia: "visores", cuerpo: ["M8.2 7V17H3.4Z", "M15.8 7V17H20.6Z"], fuera: ["M12 3.4V20.6"], eje: "v" },
  comparar: { familia: "visores", cuerpo: [caja(3.4, 6, 17.2, 12, 2.5)], dentro: ["M8.6 10.2L7 12L8.6 13.8", "M15.4 10.2L17 12L15.4 13.8"], fuera: ["M12 3.4V20.6"], eje: "v" },
  pase: { familia: "visores", cuerpo: [caja(3.4, 4, 17.2, 12.2, 2.5)], macizo: ["M10.3 7.4V12.8L14.9 10.1Z"], fuera: ["M8.5 20H15.5"] },

  // Lo que se hará
  duplicar: { familia: "por-venir", futuro: true, cuerpo: [caja(8.75, 8.75, 11.25, 11.25, 2.5)], dentro: ["M14.4 11.9V16.9M11.9 14.4H16.9"], fuera: ["M5.5 15.25A2.5 2.5 0 0 1 4 13V6.5A2.5 2.5 0 0 1 6.5 4H13A2.5 2.5 0 0 1 15.25 5.5"] },
  renombrar: { familia: "por-venir", futuro: true, fuera: ["M15 4.4V19.6", "M12.7 4.4H17.3", "M12.7 19.6H17.3", "M11.4 7.6H5.9A2.5 2.5 0 0 0 3.4 10.1V13.9A2.5 2.5 0 0 0 5.9 16.4H11.4", "M18.6 7.7A2.5 2.5 0 0 1 20.6 10.1V13.9A2.5 2.5 0 0 1 18.6 16.3"], eje: "h" },
  mover: { familia: "acciones", cuerpo: [CARPETA], dentro: ["M8.2 13H15.6M12.8 10.2L15.6 13L12.8 15.8"] },
  etiqueta: { familia: "acciones", agua: true, lleno: true, cuerpo: ["M4 5.6A1.6 1.6 0 0 1 5.6 4H11.4A2.5 2.5 0 0 1 13.2 4.7L19.7 11.2A2.5 2.5 0 0 1 19.7 14.8L14.8 19.7A2.5 2.5 0 0 1 11.2 19.7L4.7 13.2A2.5 2.5 0 0 1 4 11.4Z"], puntos: [[8.4, 8.4, 1.3]] },
  ordenar: { familia: "visores", fuera: ["M7.4 19.4V4.6", "M3.6 8.4L7.4 4.6L11.2 8.4", "M16.6 4.6V19.4", "M12.8 15.6L16.6 19.4L20.4 15.6"] },
  "orden-baja": { familia: "acciones", fuera: ["M12 5.2V18.8", "M6.8 13.6L12 18.8L17.2 13.6"], eje: "v" },
  "orden-sube": { familia: "acciones", fuera: ["M12 18.8V5.2", "M6.8 10.4L12 5.2L17.2 10.4"], eje: "v" },
  embudo: { familia: "acciones", fuera: ["M3.9 4.6H20.1L14 12.1V19.4H10V12.1Z"], eje: "v" },
  "ficha-al-lado": { familia: "visores", cuerpo: [caja(3.4, 4.4, 17.2, 15.2, 2.5)], dentro: ["M13.6 4.4V19.6", "M16.4 8.6H17.8M16.4 12H17.8"] },
  rejilla: { familia: "visores", cuerpo: [caja(4, 4, 6.4, 6.4, 1.6), caja(13.6, 4, 6.4, 6.4, 1.6), caja(4, 13.6, 6.4, 6.4, 1.6), caja(13.6, 13.6, 6.4, 6.4, 1.6)], eje: "v" },
  lista: { familia: "acciones", fuera: ["M9 5.8H20.2", "M9 12H20.2", "M9 18.2H20.2"], puntos: [[4.8, 5.8, 1.3], [4.8, 12, 1.3], [4.8, 18.2, 1.3]], eje: "h" },
  columnas: { familia: "por-venir", futuro: true, cuerpo: [VENTANA], dentro: ["M9.1 4.4V19.6", "M14.9 4.4V19.6"], eje: "v" },
  "doble-pagina": { familia: "visores", cuerpo: ["M12 6.6C10 5 7 4.6 3.4 4.8V18.2C7 18 10 18.4 12 20C14 18.4 17 18 20.6 18.2V4.8C17 4.6 14 5 12 6.6Z"], dentro: ["M12 6.6V20"], eje: "v" },
  "tira-vertical": { familia: "visores", cuerpo: [caja(3.4, 3.4, 9, 17.2, 2)], dentro: ["M3.4 9.1H12.4", "M3.4 14.9H12.4"], fuera: ["M17.8 4V20.2", "M15 17.4L17.8 20.2L20.6 17.4"] },
  "derecha-a-izquierda": { familia: "visores", cuerpo: [caja(3.4, 3.6, 6.8, 8.4, 1.6), caja(13.8, 3.6, 6.8, 8.4, 1.6)], fuera: ["M20 17.8H4.4", "M7.2 15L4.4 17.8L7.2 20.6"] },
  "recortar-margenes": { familia: "visores", fuera: ["M7 3.4V14.5A2.5 2.5 0 0 0 9.5 17H20.6", "M3.4 7H14.5A2.5 2.5 0 0 1 17 9.5V20.6"] },
  marcador: { familia: "visores", agua: true, lleno: true, eje: "v", cuerpo: ["M5.9 5.9A2.5 2.5 0 0 1 8.4 3.4H15.6A2.5 2.5 0 0 1 18.1 5.9V20.4L12 16.2L5.9 20.4Z"] },
  nota: { familia: "visores", cuerpo: ["M6.5 3.75H17.5A2.5 2.5 0 0 1 20 6.25V14L13.75 20.25H6.5A2.5 2.5 0 0 1 4 17.75V6.25A2.5 2.5 0 0 1 6.5 3.75Z"], dentro: ["M20 14H16.25A2.5 2.5 0 0 0 13.75 16.5V20.25", "M8 8.75H16", "M8 12.25H12"] },
  imprimir: { familia: "visores", cuerpo: ["M7 13.75H17V19.25A1.25 1.25 0 0 1 15.75 20.5H8.25A1.25 1.25 0 0 1 7 19.25Z"], fuera: ["M7 17H5.75A2.25 2.25 0 0 1 3.5 14.75V10.5A2.25 2.25 0 0 1 5.75 8.25H18.25A2.25 2.25 0 0 1 20.5 10.5V14.75A2.25 2.25 0 0 1 18.25 17H17", "M7 8.25V4.75A1.25 1.25 0 0 1 8.25 3.5H15.75A1.25 1.25 0 0 1 17 4.75V8.25"], eje: "v" },
  traducir: { familia: "visores", fuera: ["M4 6.25H12.5", "M8.25 4V6.25", "M10.75 6.25C10.1 9.6 7.9 12.3 4.25 13.75", "M6 9.25C7 11.3 8.7 12.9 11 13.75", "M12.25 20L16.25 10.5L20.25 20", "M13.75 16.75H18.75"] },
  diccionario: { familia: "visores", cuerpo: ["M5 18.25V5.75A2.25 2.25 0 0 1 7.25 3.5H17.75A1.25 1.25 0 0 1 19 4.75V20.5H7.25A2.25 2.25 0 0 1 5 18.25Z"], dentro: ["M5 18.25A2.25 2.25 0 0 1 7.25 16H19", "M9.25 12.25L12 6.5L14.75 12.25", "M10.2 10.25H13.8"] },
  partir: { familia: "visores", fuera: ["M3.75 6.5H20.25", "M3.75 12H17A3 3 0 0 1 17 18H12.5", "M15 15.25L12.25 18L15 20.75", "M3.75 18H7.75"] },
  subrayar: { familia: "visores", cuerpo: ["M7.2 11.7L15 3.9L19.1 8L11.3 15.8H7.2Z"], fuera: ["M3.9 20.2H20.1"] },
  indice: { familia: "visores", fuera: ["M3.8 5.8H15", "M7.4 12H15", "M7.4 18.2H15"], puntos: [[19.2, 5.8, 1.3], [19.2, 12, 1.3], [19.2, 18.2, 1.3]] },
  cola: { familia: "acciones", cuerpo: ["M14.6 11.4L20.6 15.2L14.6 19Z"], fuera: ["M3.8 5.8H20.2", "M3.8 12H10.8", "M3.8 18.2H10.8"] },
  letras: { familia: "acciones", cuerpo: [circulo(14.9, 17.7, 2.6)], fuera: ["M17.5 17.7V6.4C17.8 8.8 20.4 9 20.4 11.8", "M3.8 5.8H13.4", "M3.8 11.4H13.4", "M3.8 17H8.6"] },
  ecualizador: { familia: "acciones", cuerpo: [circulo(6, 14.8, 2.4), circulo(12, 8.4, 2.4), circulo(18, 13, 2.4)], fuera: ["M6 3.8V12.4M6 17.2V20.2", "M12 3.8V6M12 10.8V20.2", "M18 3.8V10.6M18 15.4V20.2"] },
  temporizador: { familia: "acciones", agua: true, eje: "v", cuerpo: [circulo(12, 13.2, 7.4)], dentro: ["M12 9.2V13.2"], fuera: ["M9.4 3.4H14.6"] },
  velocidad: { familia: "por-venir", futuro: true, fuera: ["M5.9 18.7A8.6 8.6 0 1 1 18.1 18.7", "M12 13.2L15.9 9.1"], puntos: [[12, 13.2, 1.6]] },
  aleatorio: { familia: "acciones", fuera: ["M3.6 7H6.4C9 7 10.4 9 12 12C13.6 15 15 17 17.6 17H20.2", "M17.2 14L20.2 17L17.2 20", "M3.6 17H6.4C8 17 9.1 16.2 10 15.1", "M14 8.9C14.9 7.8 16 7 17.6 7H20.2", "M17.2 4L20.2 7L17.2 10"] },
  repetir: { familia: "acciones", fuera: ["M4 11.8V10.6A3.8 3.8 0 0 1 7.8 6.8H19.8", "M16.8 3.8L19.8 6.8L16.8 9.8", "M20 12.2V13.4A3.8 3.8 0 0 1 16.2 17.2H4.2", "M7.2 14.2L4.2 17.2L7.2 20.2"] },
  "sin-fin": { familia: "acciones", fuera: ["M12 12C10.2 9.4 8.9 8.2 7.1 8.2A3.8 3.8 0 0 0 7.1 15.8C8.9 15.8 10.2 14.6 12 12C13.8 9.4 15.1 8.2 16.9 8.2A3.8 3.8 0 0 1 16.9 15.8C15.1 15.8 13.8 14.6 12 12"] },
  "repetir-una": { familia: "acciones", fuera: ["M4 11.8V10.6A3.8 3.8 0 0 1 7.8 6.8H19.8", "M16.8 3.8L19.8 6.8L16.8 9.8", "M20 12.2V13.4A3.8 3.8 0 0 1 16.2 17.2H4.2", "M7.2 14.2L4.2 17.2L7.2 20.2"], puntos: [[12, 12, 1.6]] },
  deshacer: { familia: "acciones", fuera: ["M8.2 4.2L3.9 8.5L8.2 12.8", "M4.3 8.5H14.6A5.5 5.5 0 0 1 14.6 19.5H9.4"] },
  asa: { familia: "acciones", puntos: [[9, 6.4, 1.4], [15, 6.4, 1.4], [9, 12, 1.4], [15, 12, 1.4], [9, 17.6, 1.4], [15, 17.6, 1.4]], eje: "v" },
  "zoom-mas": { familia: "visores", cuerpo: [LENTE], fuera: [MANGO], dentro: ["M10.25 7.4V13.1M7.4 10.25H13.1"] },
  "zoom-menos": { familia: "por-venir", futuro: true, cuerpo: [LENTE], fuera: [MANGO], dentro: ["M7.4 10.25H13.1"] },
  girar: { familia: "visores", cuerpo: [caja(3.6, 10.4, 10, 10, 2.5)], fuera: ["M9.4 4.6H13A4.8 4.8 0 0 1 17.8 9.4V14.6", "M15 11.8L17.8 14.6L20.6 11.8"] },
  ajustar: { familia: "visores", cuerpo: [VENTANA], dentro: ["M7 12H17M9.4 9.6L7 12L9.4 14.4M14.6 9.6L17 12L14.6 14.4"], eje: "v" },
  avion: { familia: "por-venir", futuro: true, cuerpo: ["M20.4 3.6L3.6 10.2L10.6 13.4L13.8 20.4Z"], dentro: ["M20.4 3.6L10.6 13.4"] },
  enlace: { familia: "por-venir", futuro: true, fuera: ["M9.9 14.1A4.1 4.1 0 0 0 15.7 14.1L19.2 10.6A4.1 4.1 0 0 0 13.4 4.8L11.9 6.3", "M14.1 9.9A4.1 4.1 0 0 0 8.3 9.9L4.8 13.4A4.1 4.1 0 0 0 10.6 19.2L12.1 17.7"] },
  qr: { familia: "por-venir", futuro: true, cuerpo: [caja(4, 4, 6, 6, 1.25), caja(14, 4, 6, 6, 1.25), caja(4, 14, 6, 6, 1.25)], puntos: [[14.6, 14.6, 1.2], [19.2, 14.6, 1.2], [16.9, 16.9, 1.2], [14.6, 19.2, 1.2], [19.2, 19.2, 1.2]] },
};
