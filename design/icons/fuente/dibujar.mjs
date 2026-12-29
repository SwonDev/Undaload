// Dibuja el set: de `iconos.mjs` salen los SVG de `design/icons` y su copia en `assets/icons`, menos los de
// `sin-sitio.json`, que aún no tienen dónde ir en la app.
//
//     pnpm install && node dibujar.mjs            # en esta carpeta
//     node dibujar.mjs --solo CARPETA             # los deja en otra, para mirarlos
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { GRANDES } from "./grandes.mjs";
import { ICONOS } from "./iconos.mjs";
import { circulo, contorno, crecer, datos, forma, marea } from "./trazos.mjs";

const AQUI = dirname(fileURLToPath(import.meta.url));
const GRUESO = 1.75;
const GRUESO_GRANDE = 2.25;
// El trazo se tiene que separar del agua más que el agua del fondo: lo mide `theme.rs`
// (`el_agua_de_un_icono_no_ensucia_su_silueta`) en todos los temas y con cualquier escritorio detrás.
const TONO = 0.3;
// Lo que se abre en un macizo se come un poco a la vista: se corta algo más ancho.
const CORTE = 1.9;

const linea = (d) => `<path d="${d}" fill="none"/>`;
const cuerpo = (d) => `<path d="${d}"/>`;
const macizo = (d, tono) => `<path d="${d}" fill="currentColor" stroke="none"${tono ? ` opacity="${tono}"` : ""}/>`;
const punto = ([x, y, r]) => `<circle cx="${x}" cy="${y}" r="${r}" fill="currentColor" stroke="none"/>`;
// Raya y hueco repartidos para que cuadren al cerrar la vuelta.
const discontinuo = (d) => {
  const largo = forma(d).length;
  const paso = largo / Math.round(largo / 5.2);
  const [raya, hueco] = [paso * 0.42, paso * 0.58].map((x) => +x.toFixed(3));
  return `<path d="${d}" fill="none" stroke-dasharray="${raya} ${hueco}"/>`;
};
// Las puntas de una pieza maciza, tan romas como las del trazo.
const romo = (d) => datos(crecer(datos(crecer(d, -0.35)), 0.35));
const hoja = (piezas, lado = 24, grueso = GRUESO) =>
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${lado} ${lado}" fill="none" stroke="currentColor" stroke-width="${grueso}" stroke-linecap="round" stroke-linejoin="round">\n  ${piezas.join("\n  ")}\n</svg>\n`;

const mar = (y, llano) => (llano ? `M-9 ${y.toFixed(2)}H33V48H-9Z` : marea(y));

// El agua en reposo llega a la mitad de cada cuerpo, sea cual sea el icono.
const mitad = (f) => f.bounds.top + f.bounds.height / 2;

function aguas(i) {
  if (i.arena) {
    // Un reloj de arena son dos vasos, cada uno a su mitad.
    const vaso = forma(i.cuerpo[0]);
    return ["M-1 -1H25V12H-1Z", "M-1 12H25V25H-1Z"].map((parte, k) => {
      const bulbo = vaso.intersect(forma(parte));
      return bulbo.intersect(forma(mar(mitad(bulbo), k === 0)));
    });
  }
  if (!i.agua) return [];
  return i.cuerpo
    .filter((_, k) => i.agua === true || i.agua.includes(k))
    .map((c) => forma(c).intersect(forma(mar(mitad(forma(c)), i.llano))));
}

// La cubeta de descargas no se cierra por arriba: el agua es lo que llena.
const CUBETA = "M4 13.6V17.5A2.5 2.5 0 0 0 6.5 20H17.5A2.5 2.5 0 0 0 20 17.5V13.6";
const FLECHA = "M12 3.5V14.6M7.4 10L12 14.6L16.6 10";

function cubeta(lleno) {
  const dentro = forma(`${CUBETA}Z`);
  if (!lleno) {
    const agua = dentro.intersect(forma(mar(mitad(dentro), true))).subtract(contorno(FLECHA, GRUESO + 2.6));
    return [macizo(datos(agua), TONO), linea(CUBETA), linea(FLECHA)];
  }
  const agua = crecer(`${CUBETA}Z`, GRUESO / 2)
    .intersect(forma("M-1 13.6H25V25H-1Z"))
    .subtract(contorno(FLECHA, GRUESO + 3));
  return [macizo(datos(agua)), linea(FLECHA)];
}

export function normal(i) {
  if (i.cubeta) return cubeta(false);
  if (i.rayas) return [discontinuo(i.rayas)];
  return [
    ...(i.cuerpo ?? []).map(cuerpo),
    ...aguas(i).map((a) => macizo(datos(a), TONO)),
    ...(i.fuera ?? []).map(linea),
    ...(i.dentro ?? []).map(linea),
    ...(i.macizo ?? []).map((d) => macizo(romo(d))),
    ...(i.puntos ?? []).map(punto),
  ];
}

const vacio = (i) => (i.cubeta ? [linea(CUBETA), linea(FLECHA)] : normal({ ...i, agua: false }));

export function lleno(i) {
  if (i.cubeta) return cubeta(true);
  let todo = i.cuerpo.map((c) => crecer(c, GRUESO / 2)).reduce((a, b) => a.unite(b));
  for (const j of i.juntas ?? []) todo = todo.subtract(contorno(j, 1.5));
  for (const d of [...(i.dentro ?? []), ...(i.brillo ? [i.brillo] : [])]) todo = todo.subtract(contorno(d, i.brillo === d ? 1.6 : CORTE));
  for (const [x, y, r] of i.puntos ?? []) {
    const p = r + 0.2;
    todo = todo.subtract(forma(circulo(x, y, p)));
  }
  return [macizo(datos(todo)), ...(i.fuera ?? []).map(linea), ...(i.macizo ?? []).map((d) => macizo(romo(d)))];
}

export function grande(i) {
  const ojo = ([x, y]) => `<path d="M${x} ${y - 2}V${y + 2}" fill="none"/>`;
  return [
    ...(i.cuerpo ?? []).map(cuerpo),
    ...[...(i.fuera ?? []), ...(i.dentro ?? []), ...(i.flecha ? [i.flecha] : [])].map(linea),
    ...(i.ojos ?? []).map(ojo),
    ...(i.puntos ?? []).map(punto),
  ];
}

// La bandeja de compartir está abierta por arriba, por donde sale la flecha.
const BANDEJA = "M6.4 11H17.6A2.4 2.4 0 0 1 20 13.4V18.1A2.4 2.4 0 0 1 17.6 20.5H6.4A2.4 2.4 0 0 1 4 18.1V13.4A2.4 2.4 0 0 1 6.4 11Z";
const SALE = "M12 14.5V3.4M8 7.4L12 3.4L16 7.4";
const bandeja = () => [macizo(datos(crecer(BANDEJA, GRUESO / 2).subtract(contorno(SALE, GRUESO + 3)))), linea(SALE)];

// Las piezas de `descarga` por separado: en la app, la flecha cae y la cubeta se queda.
const PARTES = {
  "descarga-flecha": () => [linea(FLECHA)],
  "descarga-cubeta": () => cubeta(false).slice(0, 2),
  "descarga-cubeta-lleno": () => cubeta(true).slice(0, 1),
  "compartir-lleno": bandeja,
};

// Dónde puede haber agua: el interior, separado del trazo y de lo que hay dibujado dentro.
export function hueco(i) {
  const cuerpos = i.agua ? [i.agua] : i.varias ? i.cuerpo : [i.cuerpo[0]];
  let zona = cuerpos.map((c) => crecer(c, -GRUESO_GRANDE / 2 - 1)).reduce((a, b) => a.unite(b));
  const dentro = [...(i.dentro ?? []), ...(i.flecha ? [i.flecha] : []), ...(i.ojos ?? []).map(([x, y]) => `M${x} ${y - 2}V${y + 2}`)];
  for (const d of dentro) zona = zona.subtract(contorno(d, GRUESO_GRANDE + 2));
  for (const [x, y, r] of i.puntos ?? []) zona = zona.subtract(forma(circulo(x, y, r + 1.1)));
  return datos(zona);
}

// Los huecos de todos los grandes en una lámina de cinco columnas, en el orden de `GRANDES`:
// `scripts/icono.py` la pasa al mapa que lee el sombreador.
export function lamina() {
  const columnas = 5;
  const casillas = Object.entries(GRANDES).map(
    ([nombre, i], k) => `<path id="${nombre}" transform="translate(${(k % columnas) * 48} ${Math.floor(k / columnas) * 48})" d="${hueco(i)}"/>`,
  );
  const filas = Math.ceil(casillas.length / columnas);
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${columnas * 48} ${filas * 48}" fill="#fff">\n  ${casillas.join("\n  ")}\n</svg>\n`;
}

export function dibujos() {
  const salen = new Map();
  for (const [nombre, i] of Object.entries(ICONOS)) {
    salen.set(nombre, hoja(normal(i)));
    if (i.vacio) salen.set(`${nombre}-vacio`, hoja(vacio(i)));
    if (i.lleno) salen.set(`${nombre}-lleno`, hoja(lleno(i)));
  }
  for (const [nombre, piezas] of Object.entries(PARTES)) salen.set(nombre, hoja(piezas()));
  for (const [nombre, i] of Object.entries(GRANDES)) salen.set(`${nombre}-grande`, hoja(grande(i), 48, GRUESO_GRANDE));
  return salen;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [, , modo, otra] = process.argv;
  const fuente = modo === "--solo" ? resolve(otra) : join(AQUI, "..");
  mkdirSync(fuente, { recursive: true });
  writeFileSync(join(modo === "--solo" ? fuente : AQUI, "agua.svg"), lamina());
  // Lo que `scripts/icono.py` no puede leer en los SVG.
  const ejes = Object.fromEntries(Object.entries(ICONOS).filter(([, i]) => i.eje).map(([nombre, i]) => [nombre, i.eje]));
  writeFileSync(join(modo === "--solo" ? fuente : AQUI, "ejes.json"), `${JSON.stringify(ejes, null, 1)}\n`);
  const sinSitio = JSON.parse(readFileSync(join(AQUI, "sin-sitio.json"), "utf8"));
  for (const [nombre, svg] of dibujos()) {
    writeFileSync(join(fuente, `${nombre}.svg`), svg);
    if (modo !== "--solo" && !sinSitio.includes(nombre)) copyFileSync(join(fuente, `${nombre}.svg`), join(AQUI, "../../../assets/icons", `${nombre}.svg`));
  }
}
