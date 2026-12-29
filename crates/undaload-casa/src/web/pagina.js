"use strict";
// La página del móvil. Sin nada de fuera, y todo lo que viene del Mac se escribe como texto, nunca como HTML.

const $ = (id) => document.getElementById(id);
const SECCIONES = ["descargas", "buscar", "undine", "biblioteca", "mandar"];

let yo = null;
let sello = "";
let vista = null;
let clase = null;
let fichas = [];
const abiertas = new Set();
let perdido = false;

// ---------------------------------------------------------------- hacer piezas

function crear(que, datos = {}, ...hijos) {
  const el = document.createElement(que);
  for (const [clave, valor] of Object.entries(datos)) {
    if (valor === undefined || valor === null || valor === false) continue;
    if (clave === "al") el.addEventListener("click", valor);
    else if (clave === "clase") el.className = valor;
    else el.setAttribute(clave, valor === true ? "" : valor);
  }
  el.append(...hijos.filter((h) => h !== null && h !== undefined));
  return el;
}

function icono(nombre) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("aria-hidden", "true");
  const use = document.createElementNS("http://www.w3.org/2000/svg", "use");
  use.setAttribute("href", `#i-${nombre}`);
  svg.append(use);
  return svg;
}

// La miniatura de puntos de la app. `llena` va de 0 a 1: lo que falta por bajar apenas se adivina.
function lamina(de, id, titulo, dibujo, llena = 1) {
  const caja = crear("span", { clase: "lamina", "aria-hidden": "true" });
  const camino = (tema) => `/puntos/${de}/${tema}?id=${encodeURIComponent(id)}&t=${encodeURIComponent(titulo)}`;
  const capa = () => crear("picture", {},
    crear("source", { media: "(prefers-color-scheme: dark)", srcset: camino("oscuro") }),
    crear("img", { src: camino("claro"), alt: "", width: 64, height: 46, loading: "lazy" }));
  caja.append(capa());
  if (llena < 1) caja.append(capa());
  caja.style.setProperty("--va", llena);
  // Sin ella queda un dibujo de lo que es.
  caja.querySelector("img").addEventListener("error", () => caja.replaceChildren(icono(dibujo)));
  return caja;
}

// La página llega en el idioma de la app, y sus cifras también.
const LENGUA = document.documentElement.lang;

const dibujoDe = (forma) => ({ audio: "musica", video: "pelicula", grupo: "biblioteca" })[forma] || "documento";

function tamano(n) {
  const unidades = ["bytes", "KB", "MB", "GB", "TB"];
  let i = 0;
  while (n >= 1000 && i < unidades.length - 1) { n /= 1000; i++; }
  return `${n.toLocaleString(LENGUA, { maximumFractionDigits: i > 1 && n < 100 ? 1 : 0 })} ${unidades[i]}`;
}

function reloj(s) {
  s = Math.max(0, Math.floor(s || 0));
  const dos = (n) => String(n).padStart(2, "0");
  const h = Math.floor(s / 3600);
  return h ? `${h}:${dos(Math.floor(s / 60) % 60)}:${dos(s % 60)}` : `${Math.floor(s / 60)}:${dos(s % 60)}`;
}

let quitaAviso = 0;
function avisar(texto, luego) {
  const a = $("aviso");
  a.hidden = true;
  a.replaceChildren(texto);
  if (luego) a.append(crear("button", { type: "button", al: () => { a.hidden = true; luego.hacer(); } }, luego.rotulo));
  a.hidden = false;
  clearTimeout(quitaAviso);
  quitaAviso = setTimeout(() => { a.hidden = true; }, luego ? 9000 : 5000);
}

// ---------------------------------------------------------------- hablar con el Mac

class No extends Error {}

async function llamar(camino, que, senal) {
  const como = { credentials: "same-origin", cache: "no-store", redirect: "error", signal: senal };
  if (que !== undefined) {
    como.method = "POST";
    como.headers = { "Content-Type": "application/json" };
    como.body = JSON.stringify(que);
  }
  let r;
  try {
    r = await fetch(camino, como);
  } catch (e) {
    if (e.name === "AbortError") throw e;
    cortado(true);
    throw new No("No se llega al Mac");
  }
  cortado(false);
  if (r.status === 204) return null;
  const dicho = await r.json().catch(() => ({}));
  if (r.status === 401) {
    if (yo) fuera(dicho.message);
    throw new No(dicho.message || "Este móvil no está emparejado");
  }
  if (!r.ok) throw new No(dicho.message || "El Mac no ha podido hacerlo");
  return dicho;
}

const pedir = (que, datos) => llamar("/api/pedir", { que, ...datos });

function cortado(si) {
  if (si === perdido) return;
  perdido = si;
  $("corte").hidden = !si;
}

const dormir = (ms) => new Promise((listo) => setTimeout(listo, ms));

async function escuchar() {
  while (yo && !yo.invitado) {
    // Con el móvil en el bolsillo no se pregunta nada.
    if (document.hidden) {
      await new Promise((listo) => document.addEventListener("visibilitychange", listo, { once: true }));
      continue;
    }
    try {
      // La conversación solo se pide mientras se tiene delante.
      const lee = ahora() === "undine" ? `&charla=${selloCharla}` : "";
      cambiaDeSitio = new AbortController();
      const dicho = await llamar(`/api/cambios?tengo=${sello}&viendo=${selloViendo}${lee}`, undefined, cambiaDeSitio.signal);
      if (!dicho) continue;
      if (dicho.vista) {
        sello = dicho.sello;
        contarLlegadas(vista, dicho.vista);
        vista = dicho.vista;
        pintarDescargas();
        gesto();
      }
      if (dicho.sello_viendo !== undefined) {
        selloViendo = dicho.sello_viendo;
        ponerViendo(dicho.viendo);
      }
      if (dicho.charla) {
        selloCharla = dicho.sello_charla;
        ponerCharla(dicho.charla);
      }
    } catch (e) {
      // Se ha cambiado de sección: se vuelve a preguntar ya, por lo que toca ahora.
      if (e.name === "AbortError") continue;
      await dormir(perdido ? 3000 : 1500);
    }
  }
}

let cambiaDeSitio = null;

// «Ya ha llegado», también lo que acabó con el móvil en el bolsillo. Si el navegador ha tirado la página entre tanto, queda
// apuntado qué bajaba, por su número y sin su nombre.
const BAJABA = "bajaba";
const entrando = (d) => d.id.startsWith("alta:");
const terminada = (d) => d.avance === null && !entrando(d) && d.tono !== "mal";
// Al entrar en la lista lo recién pedido cambia de número, y el de antes puede llevar su nombre: de eso solo se cuenta cuántas.
const loQueHay = (lista) => ({
  bajan: lista.filter((d) => d.avance !== null).map((d) => d.id),
  hechas: lista.filter(terminada).map((d) => d.id),
  entran: lista.filter((d) => entrando(d) && d.tono !== "mal").length,
});
function contarLlegadas(antes, ahora) {
  let habia = null;
  if (antes) habia = loQueHay(antes.descargas);
  else try { habia = JSON.parse(sessionStorage.getItem(BAJABA)); } catch { /* como si fuera la primera vez */ }
  const hay = loQueHay(ahora.descargas);
  try { sessionStorage.setItem(BAJABA, JSON.stringify(hay)); } catch { /* sin sitio donde apuntarlo solo se pierde este aviso */ }
  if (!habia || !habia.bajan) return;
  // Las que ya no entran: han pasado a bajar, o han acabado sin que se las viera bajar.
  const nuevas = hay.bajan.filter((id) => !habia.bajan.includes(id) && !habia.hechas.includes(id)).length;
  let deGolpe = habia.entran - hay.entran - nuevas;
  const llegan = ahora.descargas.filter((d) => terminada(d)
    && (habia.bajan.includes(d.id) || (!habia.hechas.includes(d.id) && deGolpe-- > 0)));
  if (!llegan.length) return;
  const [d] = llegan;
  if (llegan.length > 1) return avisar(`Ya han llegado ${llegan.length}: «${d.titulo}» y ${llegan.length - 1 === 1 ? "otra" : `${llegan.length - 1} más`}`);
  avisar(`Ya ha llegado «${d.titulo}»`, d.ver ? { rotulo: d.forma === "audio" ? "Oírlo" : "Verlo", hacer: () => abrir({ id: d.ver, titulo: d.titulo, forma: d.forma }) } : null);
}

// ---------------------------------------------------------------- entrar

async function empezar() {
  const [, clave, codigo] = /^#([ciml])=([\w-]{43})$/.exec(location.hash) || [];
  if (codigo) {
    // El código no se queda ni en la barra ni en el historial. El enlace propio sí: es el que se guarda en marcadores.
    if (clave !== "l") history.replaceState(null, "", "/");
    try {
      await llamar("/api/entrar", { codigo });
    } catch (e) {
      if (clave === "i") return sinEntrada("Ese enlace ya no vale. Pide otro a quien te lo dio.");
      $("no-entra").textContent = e.message;
    }
  }
  let dicho;
  try {
    dicho = await llamar("/api/yo");
  } catch {
    if (perdido) { await dormir(2500); return empezar(); }
    if (!$("aceptar").hidden) $("no-entra").textContent = "No se ha aceptado en el Mac. Pide otro código.";
    return pedirCodigo();
  }
  if (dicho.espera) {
    $("esperando").hidden = $("entrar").hidden = true;
    $("aceptar").hidden = false;
    if ($("cifras-de-aqui").textContent !== dicho.espera) $("cifras-de-aqui").textContent = dicho.espera;
    await dormir(1500);
    return empezar();
  }
  yo = dicho;
  $("mac").textContent = yo.mac;
  $("esperando").hidden = $("entrar").hidden = $("aceptar").hidden = true;
  $("abajo").hidden = false;
  if (yo.invitado) return deInvitado();
  $("secciones").hidden = false;
  ofrecerNombre();
  ofrecerEnlace(clave === "l");
  ir();
  escuchar();
}

// Quien se emparejó por la dirección pierde la página si el Mac cambia de una a otra. Por el nombre, no.
const AHORA_NO = "sin-nombre";
function ofrecerNombre() {
  let dicho = null;
  try { dicho = localStorage.getItem(AHORA_NO); } catch { /* se ofrece otra vez */ }
  $("por-nombre").hidden = !yo.por_nombre || yo.por_nombre === location.origin || Boolean(dicho);
}
$("no-mudarse").addEventListener("click", () => {
  $("por-nombre").hidden = true;
  try { localStorage.setItem(AHORA_NO, "si"); } catch { /* volverá a salir */ }
});
$("mudarse").addEventListener("click", async () => {
  try {
    const { url, huella } = await llamar("/api/mudanza", {});
    $("mudanza").textContent = `El navegador avisará otra vez. La huella del certificado tiene que empezar por ${huella}. Si es otra, no sigas. Si no se abre, vuelve atrás: aquí todo sigue igual.`;
    $("mudado").href = url;
    $("mudado").hidden = false;
    $("mudarse").hidden = true;
  } catch (fallo) {
    avisar(fallo.message);
  }
});

// Los navegadores de Tor no recuerdan nada al cerrarse, salvo los marcadores.
function ofrecerEnlace(conEl) {
  $("mi-enlace").hidden = !yo.lejos;
  if (!yo.lejos) return;
  $("corte").textContent = "No se llega al Mac. Mira que esté encendido y con conexión: por Tor puede tardar, y seguiré probando.";
  if (!conEl) return;
  $("que-enlace").textContent = "Guarda ahora esta página en marcadores y ábrela desde ahí. No se la des a nadie: quien la tenga entra como tú.";
  $("ver-mi-enlace").hidden = true;
}
$("ver-mi-enlace").addEventListener("click", async () => {
  try {
    const { url } = await llamar("/api/mi-enlace", {});
    location.href = url;
  } catch (fallo) {
    avisar(fallo.message);
  }
});

function pedirCodigo() {
  $("esperando").hidden = $("abajo").hidden = $("aceptar").hidden = true;
  for (const s of [...SECCIONES, "llevar"]) $(s).hidden = true;
  $("entrar").hidden = false;
  Agua.poner(0.35, false);
}

function sinEntrada(texto) {
  $("esperando").querySelector("p").textContent = texto;
  Agua.poner(0.35, false);
}

function fuera(motivo) {
  yo = null;
  sello = selloCharla = selloViendo = "";
  ponerViendo(null);
  dejarDeOir();
  if ($("visor").open) $("visor").close();
  pedirCodigo();
  $("no-entra").textContent = motivo || "";
}

$("f-codigo").addEventListener("submit", async (e) => {
  e.preventDefault();
  $("no-entra").textContent = "";
  try {
    await llamar("/api/entrar", { codigo: $("cifras").value.trim() });
    $("cifras").value = "";
    await empezar();
  } catch (fallo) {
    $("no-entra").textContent = fallo.message;
    $("cifras").select();
  }
});

// ---------------------------------------------------------------- secciones

function ahora() {
  const pide = location.hash.slice(1);
  return SECCIONES.includes(pide) ? pide : "descargas";
}

function ir() {
  if (!yo || yo.invitado) return;
  const cual = ahora();
  for (const s of SECCIONES) $(s).hidden = s !== cual;
  $("f-enlace").hidden = cual !== "descargas";
  $("f-buscar").hidden = cual !== "buscar";
  $("f-undine").hidden = cual !== "undine";
  $("f-biblioteca").hidden = cual !== "biblioteca";
  $("f-mandar").hidden = cual !== "mandar";
  for (const a of $("secciones").children) {
    if (a.hash === `#${cual}`) a.setAttribute("aria-current", "page");
    else a.removeAttribute("aria-current");
  }
  scrollTo(0, 0);
  if (cual === "biblioteca" && !fichas.length) verBiblioteca(0);
  if (cambiaDeSitio) cambiaDeSitio.abort();
  if (cual === "undine") { gesto(); bajar(); }
  mover();
}
addEventListener("hashchange", () => {
  // Otro enlace o código abierto en esta misma pestaña: el navegador no vuelve a cargar la página por eso.
  if (/^#[ciml]=/.test(location.hash)) return location.reload();
  ir();
  $("dentro").focus({ preventScroll: true });
});

function mover() {
  const bajan = vista ? vista.descargas.filter((d) => d.accion === "pausar") : [];
  const media = bajan.length ? bajan.reduce((s, d) => s + (d.avance || 0), 0) / bajan.length : 0.3;
  Agua.poner(media, Boolean(vista && vista.baja > 0));
}

new ResizeObserver(() => {
  document.documentElement.style.setProperty("--abajo", `${$("abajo").offsetHeight}px`);
}).observe($("abajo"));

// ---------------------------------------------------------------- descargas

const filas = new Map();

function pintarDescargas() {
  $("libre").textContent = vista.libre;
  $("pregunta").hidden = !vista.pregunta;
  const lista = $("lista-descargas");
  const siguen = new Set(vista.descargas.map((d) => d.id));
  for (const [id, fila] of filas) {
    if (!siguen.has(id)) { fila.el.remove(); filas.delete(id); }
  }
  vista.descargas.forEach((d, i) => {
    let fila = filas.get(d.id);
    if (!fila) { fila = hacerFila(d.id); filas.set(d.id, fila); }
    ponerFila(fila, d);
    if (lista.children[i] !== fila.el) lista.insertBefore(fila.el, lista.children[i] || null);
  });
  $("sin-descargas").hidden = vista.descargas.length > 0;
  const todas = $("todas");
  todas.hidden = !(vista.alguna_en_marcha || vista.alguna_parada);
  todas.textContent = vista.alguna_en_marcha ? "Pausar todas" : "Seguir con todas";
  mover();
}

// La fila se queda y cambia lo que dice: así no se pierde el dedo ni lo que se estaba oyendo.
function hacerFila(id) {
  const titulo = crear("h3");
  const detalle = crear("p", { clase: "dato" });
  const barra = crear("div", { clase: "avance", role: "progressbar", "aria-valuemin": 0, "aria-valuemax": 100 });
  const boton = crear("button", { clase: "redondo", type: "button" });
  boton.addEventListener("click", async () => {
    const d = vista.descargas.find((x) => x.id === id);
    if (!d) return;
    if (d.ver) return abrir({ id: d.ver, titulo: d.titulo, forma: d.forma });
    boton.disabled = true;
    try { await pedir(d.accion, { id }); } catch (e) { avisar(e.message); }
    boton.disabled = false;
  });
  const hueco = crear("span", { clase: "lamina" });
  const el = crear("li", { clase: "fila" }, hueco, crear("div", { clase: "crece" }, titulo, detalle, barra), boton);
  return { el, titulo, detalle, barra, boton, lamina: hueco, dibujo: "" };
}

function ponerFila(f, d) {
  const llena = d.avance ?? (d.id.startsWith("alta:") ? 0 : 1);
  // Al saberse cómo se llama, o al acabar, cambia el dibujo; mientras baja solo sube.
  const cual = `${d.titulo} ${llena < 1}`;
  if (f.cual !== cual) {
    const nueva = lamina("descarga", d.id, d.titulo, dibujoDe(d.forma), llena);
    f.lamina.replaceWith(nueva);
    f.lamina = nueva;
    f.cual = cual;
  }
  f.lamina.style.setProperty("--va", llena);
  if (f.titulo.textContent !== d.titulo) f.titulo.textContent = d.titulo;
  f.detalle.textContent = d.detalle;
  f.detalle.className = `dato ${d.tono || ""}`;
  f.barra.hidden = d.avance === null;
  f.barra.classList.toggle("quieta", d.accion !== "pausar");
  if (d.avance !== null) {
    f.barra.style.setProperty("--va", d.avance.toFixed(4));
    f.barra.setAttribute("aria-valuenow", Math.round(d.avance * 100));
    f.barra.setAttribute("aria-label", d.titulo);
  }
  const [dibujo, nombre] = d.ver ? ["seguir", "Ver"] : d.accion === "pausar" ? ["pausar", "Pausar"] : ["seguir", "Seguir"];
  f.boton.hidden = !(d.ver || d.accion);
  if (f.dibujo !== dibujo) { f.boton.replaceChildren(icono(dibujo)); f.dibujo = dibujo; }
  f.boton.setAttribute("aria-label", `${nombre} ${d.titulo}`);
}

$("todas").addEventListener("click", async () => {
  try { await pedir("todas", { pausar: vista.alguna_en_marcha }); } catch (e) { avisar(e.message); }
});

$("f-enlace").addEventListener("submit", async (e) => {
  e.preventDefault();
  const texto = $("enlace").value.trim();
  if (!texto) return $("enlace").focus();
  const boton = e.submitter;
  if (boton) boton.disabled = true;
  try {
    const dicho = await pedir("enlace", { texto });
    $("enlace").value = "";
    $("enlace").blur();
    avisar(dicho.dicho);
  } catch (fallo) {
    avisar(fallo.message);
  }
  if (boton) boton.disabled = false;
});

// ---------------------------------------------------------------- buscar

let busqueda = 0;
$("f-buscar").addEventListener("submit", async (e) => {
  e.preventDefault();
  const texto = $("que").value.trim();
  if (!texto) return $("que").focus();
  $("que").blur();
  const esta = ++busqueda;
  $("sin-buscar").hidden = true;
  $("lista-buscar").replaceChildren();
  $("dicho-buscar").textContent = `Buscando «${texto}»…`;
  Agua.poner(0.5, true);
  try {
    const { resultados, dicho } = await pedir("buscar", { texto });
    if (esta !== busqueda) return;
    $("dicho-buscar").textContent = dicho;
    $("lista-buscar").replaceChildren(...resultados.map(filaDeResultado));
  } catch (fallo) {
    if (esta === busqueda) $("dicho-buscar").textContent = fallo.message;
  }
  mover();
});

function filaDeResultado(r) {
  const boton = crear("button", { clase: "redondo", type: "button", "aria-label": `Descargar ${r.titulo}` }, icono("descarga"));
  boton.addEventListener("click", async () => {
    boton.disabled = true;
    try {
      const { dicho } = await pedir("bajar", { id: r.id });
      boton.replaceChildren(icono("hecho"));
      avisar(dicho);
    } catch (fallo) {
      boton.disabled = false;
      avisar(fallo.message);
    }
  });
  return crear("li", { clase: "fila" },
    crear("div", { clase: "crece" }, crear("h3", {}, r.titulo), crear("p", { clase: "dato" }, r.pie)), boton);
}

// ---------------------------------------------------------------- biblioteca

let vuelta = 0;
async function verBiblioteca(desde) {
  const esta = ++vuelta;
  let dicho;
  try {
    dicho = await pedir("biblioteca", { clase, texto: $("cual").value.trim(), desde });
  } catch (e) {
    return avisar(e.message);
  }
  if (esta !== vuelta) return;
  fichas = desde ? fichas.concat(dicho.fichas) : dicho.fichas;
  $("clases").replaceChildren(...[{ id: null, nombre: "Todo" }, ...dicho.clases].map((c) => crear("button", {
    type: "button",
    "aria-pressed": String(c.id === clase),
    al: () => { clase = c.id; verBiblioteca(0); },
  }, c.nombre)));
  $("clases").hidden = dicho.clases.length < 2;
  $("lista-biblioteca").replaceChildren(...fichas.map((f) => filaDeFicha(f)));
  $("mas-biblioteca").hidden = fichas.length >= dicho.total;
  const nada = $("sin-biblioteca");
  nada.hidden = fichas.length > 0;
  const buscaba = $("cual").value.trim();
  nada.children[0].textContent = buscaba ? `Nada que se llame «${buscaba}»` : "Aquí aún no hay nada";
  nada.children[1].textContent = buscaba ? "Prueba con menos letras." : "Lo que descargues en el Mac saldrá aquí cuando esté analizado.";
}

// Cada archivo de los que se ven, también los que van dentro de una tarjeta.
const sueltas = () => fichas.flatMap((f) => f.dentro || [f]);

// Lo que en el Mac es una tarjeta aquí es otra, y se despliega.
function filaDeGrupo(f) {
  const todo = crear("details", { open: abiertas.has(f.id) },
    crear("summary", { clase: "fila pulsa" },
      lamina(f.miniatura, f.id, f.titulo, dibujoDe(f.forma)), dentroDe(f), icono("desplegar")),
    crear("ul", { clase: "dentro" }, ...f.dentro.map((d) => filaDeFicha(d, true))));
  if (f.faltan) todo.lastChild.append(crear("li", { clase: "fila dato" }, `Y ${f.faltan.toLocaleString(LENGUA)} más, en el Mac.`));
  todo.addEventListener("toggle", () => { if (todo.open) abiertas.add(f.id); else abiertas.delete(f.id); });
  return crear("li", {}, todo);
}

function dentroDe(f) {
  const dentro = crear("div", { clase: "crece" }, crear("h3", {}, f.titulo), crear("p", { clase: "dato" }, f.pie));
  if (f.avance) {
    const barra = crear("div", { clase: "avance" });
    barra.style.setProperty("--va", f.avance);
    dentro.append(barra);
  }
  return dentro;
}

function filaDeFicha(f, deGrupo = false) {
  if (f.dentro) return filaDeGrupo(f);
  // Dentro de una tarjeta todas llevarían el mismo dibujo.
  const suya = deGrupo ? null : lamina(f.miniatura, f.id, f.titulo, dibujoDe(f.forma));
  const dentro = dentroDe(f);
  if (f.forma === "otro") {
    return crear("li", {}, crear("a", { clase: "fila pulsa", href: `/bajar/${f.id}`, download: true, "aria-label": `Guardar en este móvil ${f.titulo}` }, ...[suya, dentro].filter(Boolean), icono("descarga")));
  }
  return crear("li", {}, crear("button", { clase: "fila pulsa", type: "button", al: () => abrir(f) }, ...[suya, dentro].filter(Boolean)));
}

let espera = 0;
$("cual").addEventListener("input", () => {
  clearTimeout(espera);
  espera = setTimeout(() => verBiblioteca(0), 250);
});
$("f-biblioteca").addEventListener("submit", (e) => { e.preventDefault(); $("cual").blur(); });
$("mas-biblioteca").addEventListener("click", () => verBiblioteca(fichas.length));

// ---------------------------------------------------------------- ver y escuchar

const video = $("v-video");
const audio = new Audio();
let suena = null;

function abrir(f) {
  if (f.forma === "audio") return oir(f);
  dejarDeOir();
  $("v-titulo").textContent = f.titulo;
  $("v-dicho").textContent = "";
  $("v-bajar").href = `/bajar/${f.id}`;
  video.dataset.empieza = 0;
  delete video.dataset.preparado;
  $("v-salto").hidden = true;
  $("visor").showModal();
  if (f.directo === false) return preparar(f, f.segundo || 0);
  poner(video, f);
}

// Lo que el navegador no abre se le va dando convertido, desde donde se iba.
async function preparar(f, desde, elegido = false) {
  $("v-dicho").textContent = "Preparándolo para este móvil…";
  video.dataset.id = f.id;
  video.dataset.preparado = "si";
  try {
    const p = await llamar("/api/preparar", { id: f.id, desde: desde > 5 ? desde : 0 });
    if (!$("visor").open || Number(video.dataset.id) !== f.id) return;
    video.dataset.visto = 0;
    video.dataset.empieza = p.empieza;
    video.dataset.dura = p.dura || 0;
    video.src = p.url;
    // El navegador solo salta dentro de lo que ya le ha llegado: para lo demás se vuelve a pedir desde ahí.
    $("v-donde").max = p.dura || 0;
    $("v-salto").hidden = !(p.dura > 60);
    decirDonde(p.empieza);
    $("v-dicho").textContent = p.empieza > 5 && !elegido ? `Sigue desde ${reloj(p.empieza)}` : "";
    video.play().catch(() => { /* Safari espera a que se toque: están los mandos. */ });
  } catch (e) {
    $("v-dicho").textContent = `${e.message}. Guárdalo y ábrelo con otra app, o velo en el Mac.`;
  }
}

function decirDonde(segundo) {
  const dicho = `${reloj(segundo)} de ${reloj(Number(video.dataset.dura))}`;
  $("v-donde").value = segundo;
  $("v-donde").setAttribute("aria-valuetext", dicho);
  $("v-reloj").textContent = dicho;
}
let eligiendo = false;
$("v-donde").addEventListener("input", () => { eligiendo = true; decirDonde(Number($("v-donde").value)); });
$("v-donde").addEventListener("change", () => {
  eligiendo = false;
  const id = Number(video.dataset.id);
  preparar(sueltas().find((x) => x.id === id) || { id }, Number($("v-donde").value), true);
});
video.addEventListener("timeupdate", () => {
  if (video.dataset.preparado && !eligiendo) decirDonde(video.currentTime + Number(video.dataset.empieza || 0));
});

function poner(medio, f) {
  medio.dataset.id = f.id;
  medio.dataset.visto = f.segundo || 0;
  medio.src = `/ver/${f.id}`;
  medio.play().catch(() => { /* Safari espera a que se toque: están los mandos. */ });
}

const apuntarYa = new Map();
for (const medio of [video, audio]) {
  medio.preload = "metadata";
  // Sigue por donde se iba, también si se dejó en el Mac.
  medio.addEventListener("loadedmetadata", () => {
    const va = Number(medio.dataset.visto);
    if (va > 5 && va < medio.duration - 15) medio.currentTime = va;
  });
  let apuntado = 0;
  const apuntar = (ya) => {
    // Lo que se convierte sobre la marcha no sabe cuánto dura: lo sabe el Mac.
    const dura = medio.dataset.preparado ? Number(medio.dataset.dura) : medio.duration;
    if (!medio.dataset.id || medio.currentTime < 1 || !(dura > 0 && Number.isFinite(dura))) return;
    if (!ya && Math.abs(medio.currentTime - apuntado) < 10) return;
    apuntado = medio.currentTime;
    const segundo = medio.currentTime + Number(medio.dataset.empieza || 0);
    const datos = { que: "visto", id: Number(medio.dataset.id), segundo, dura };
    // Con `keepalive` llega aunque se esté cerrando la página.
    fetch("/api/pedir", { method: "POST", keepalive: true, headers: { "Content-Type": "application/json" }, body: JSON.stringify(datos) }).catch(() => {});
    const f = sueltas().find((x) => x.id === datos.id);
    if (f) { f.segundo = datos.segundo; f.avance = Math.min(1, segundo / dura); }
  };
  apuntarYa.set(medio, () => apuntar(true));
  medio.addEventListener("timeupdate", () => apuntar(false));
  medio.addEventListener("pause", () => apuntar(true));
  document.addEventListener("visibilitychange", () => { if (document.hidden && !medio.paused) apuntar(true); });
}

video.addEventListener("error", () => {
  if (!video.getAttribute("src")) return;
  const f = sueltas().find((x) => x.id === Number(video.dataset.id)) || { id: Number(video.dataset.id) };
  const seguia = video.currentTime > 0;
  // No lo abre tal cual, o se dejó de convertir mientras estaba en pausa.
  if (!perdido && (!video.dataset.preparado || seguia)) {
    return preparar(f, video.currentTime + Number(video.dataset.empieza || 0) || f.segundo || 0);
  }
  $("v-dicho").textContent = video.error && video.error.code === 2
    ? "Se ha cortado. Mira que el Mac siga encendido y vuelve a abrirlo."
    : "Este navegador no puede con este formato. Guárdalo y ábrelo con otra app, o velo en el Mac.";
});
$("v-cerrar").addEventListener("click", () => $("visor").close());
$("v-mac").addEventListener("click", async () => {
  const id = Number(video.dataset.id);
  // Lo apunta antes: el Mac sigue por donde va este móvil.
  video.pause();
  $("v-mac").disabled = true;
  try {
    const { dicho } = await pedir("abrir", { id });
    $("visor").close();
    avisar(dicho);
  } catch (fallo) {
    $("v-dicho").textContent = fallo.message;
  }
  $("v-mac").disabled = false;
});
$("visor").addEventListener("close", () => {
  // Al quitarle el vídeo no llega a avisar de que se ha parado.
  apuntarYa.get(video)();
  delete video.dataset.id;
  video.pause();
  video.removeAttribute("src");
  video.load();
  if (ahora() === "biblioteca" && yo) $("lista-biblioteca").replaceChildren(...fichas.map((f) => filaDeFicha(f)));
});

function oir(f) {
  if (suena) apuntarYa.get(audio)();
  suena = f;
  $("son-titulo").textContent = f.titulo;
  $("sonando").hidden = false;
  poner(audio, f);
  if ("mediaSession" in navigator) {
    navigator.mediaSession.metadata = new MediaMetadata({ title: f.titulo, artist: f.pie, artwork: f.caratula ? [{ src: `/caratula/${f.id}` }] : [] });
    navigator.mediaSession.setActionHandler("nexttrack", () => siguiente());
  }
}

function siguiente() {
  const todas = sueltas();
  const i = todas.findIndex((f) => suena && f.id === suena.id);
  const otra = todas.slice(i + 1).find((f) => f.forma === "audio");
  if (i >= 0 && otra) oir({ ...otra, segundo: 0 });
  else dejarDeOir();
}

function dejarDeOir() {
  if (!suena) return;
  apuntarYa.get(audio)();
  delete audio.dataset.id;
  suena = null;
  audio.pause();
  audio.removeAttribute("src");
  $("sonando").hidden = true;
}

const parado = () => {
  $("son-parar").replaceChildren(icono(audio.paused ? "seguir" : "pausar"));
  $("son-parar").setAttribute("aria-label", audio.paused ? "Seguir" : "Pausar");
};
audio.addEventListener("play", parado);
audio.addEventListener("pause", parado);
audio.addEventListener("ended", siguiente);
audio.addEventListener("error", () => {
  if (!suena) return;
  avisar(`Este navegador no puede con «${suena.titulo}»`);
  dejarDeOir();
});
audio.addEventListener("timeupdate", () => {
  $("son-tiempo").textContent = reloj(audio.currentTime);
  if (audio.duration > 0 && document.activeElement !== $("son-donde")) $("son-donde").value = (audio.currentTime / audio.duration) * 1000;
  $("son-donde").setAttribute("aria-valuetext", reloj(audio.currentTime));
});
$("son-donde").addEventListener("input", () => { if (audio.duration > 0) audio.currentTime = ($("son-donde").value / 1000) * audio.duration; });
$("son-donde").addEventListener("change", () => $("son-donde").blur());
$("son-parar").addEventListener("click", () => (audio.paused ? audio.play() : audio.pause()));
$("son-quitar").addEventListener("click", dejarDeOir);

// ---------------------------------------------------------------- mandar

$("archivos").addEventListener("change", async () => {
  const elegidos = [...$("archivos").files];
  $("archivos").value = "";
  // Quien elige un .torrent quiere lo que trae. De un invitado es un archivo más.
  const torrents = yo.invitado ? [] : elegidos.filter((a) => /\.torrent$/i.test(a.name));
  const resto = elegidos.filter((a) => !torrents.includes(a));
  for (const a of torrents) await anadirTorrent(a);
  if (resto.length) await mandar(resto);
});

async function anadirTorrent(a) {
  const detalle = crear("p", { clase: "dato", role: "status" }, "Añadiéndolo a las descargas…");
  $("lista-mandar").prepend(crear("li", { clase: "fila" }, crear("div", { clase: "crece" }, crear("h3", {}, a.name), detalle)));
  const dice = (texto, bien) => { detalle.textContent = texto; detalle.className = `dato ${bien ? "bien" : "mal"}`; };
  let r;
  try {
    r = await fetch("/api/torrent", { method: "POST", credentials: "same-origin", cache: "no-store", redirect: "error", headers: { "Content-Type": "application/x-bittorrent" }, body: a });
  } catch {
    cortado(true);
    return dice("No se llega al Mac", false);
  }
  cortado(false);
  const { dicho, message } = await r.json().catch(() => ({}));
  if (r.status === 401) return fuera(message);
  dice(r.ok ? dicho : message || "El Mac no ha podido hacerlo", r.ok);
}

async function mandar(archivos) {
  const boton = $("f-mandar").querySelector("label");
  const suyas = archivos.map((a) => {
    const detalle = crear("p", { clase: "dato" }, tamano(a.size));
    const barra = crear("div", { clase: "avance", role: "progressbar", "aria-label": a.name, "aria-valuemin": 0, "aria-valuemax": 100 });
    const el = crear("li", { clase: "fila" }, crear("div", { clase: "crece" }, crear("h3", {}, a.name), detalle, barra));
    return { el, detalle, barra };
  });
  $("lista-mandar").prepend(...suyas.map((f) => f.el));
  boton.hidden = true;
  if (yo && yo.invitado) for (const f of suyas) f.detalle.textContent = `Falta que lo acepten en ${yo.mac}`;
  Agua.poner(0.2, true);
  let acuerdo;
  try {
    acuerdo = await llamar("/api/subir", archivos.map((a) => ({ nombre: a.name, mide: a.size })));
  } catch (e) {
    for (const f of suyas) { f.detalle.textContent = e.message; f.detalle.className = "dato mal"; }
    boton.hidden = false;
    return;
  }
  const total = archivos.reduce((s, a) => s + a.size, 0) || 1;
  let hechos = 0;
  for (const [i, a] of archivos.entries()) {
    const f = suyas[i];
    const camino = `/subir?sessionId=${encodeURIComponent(acuerdo.sessionId)}&fileId=${i}&token=${encodeURIComponent(acuerdo.files[i])}`;
    const fallo = await subir(camino, a, (va) => {
      f.barra.style.setProperty("--va", va / (a.size || 1));
      f.barra.setAttribute("aria-valuenow", Math.round((va / (a.size || 1)) * 100));
      f.detalle.textContent = `${tamano(va)} de ${tamano(a.size)}`;
      Agua.poner((hechos + va) / total, true);
    });
    f.barra.hidden = true;
    const donde = yo ? yo.mac : "el Mac";
    f.detalle.textContent = fallo || `Ya está en ${donde}`;
    f.detalle.className = `dato ${fallo ? "mal" : "bien"}`;
    hechos += a.size;
  }
  boton.hidden = false;
  mover();
}

// `fetch` aún no dice por dónde va lo que se sube.
function subir(camino, archivo, cuenta) {
  return new Promise((listo) => {
    const x = new XMLHttpRequest();
    x.open("POST", camino);
    x.upload.addEventListener("progress", (e) => cuenta(e.loaded));
    x.addEventListener("load", () => {
      if (x.status === 200) return listo(null);
      let dicho = "No se ha podido mandar";
      try { dicho = JSON.parse(x.responseText).message || dicho; } catch { /* se queda lo de siempre */ }
      listo(dicho);
    });
    x.addEventListener("error", () => listo("Se cortó a medias: vuelve a mandarlo"));
    x.send(archivo);
  });
}

// ---------------------------------------------------------------- bajar

// Safari guarda como si fuera el archivo hasta la respuesta que dice que no está. Por eso, antes de bajar nada, se pide
// un byte: si el Mac no lo da, se cuenta y no se baja.
let mirado = null;
document.addEventListener("click", async (e) => {
  const a = e.target.closest("a[download]");
  if (!a || a === mirado) return;
  e.preventDefault();
  $("cortado").hidden = true;
  let r;
  try {
    r = await fetch(a.href, { credentials: "same-origin", cache: "no-store", headers: { Range: "bytes=0-0" } });
  } catch {
    return cortado(true);
  }
  cortado(false);
  // De un archivo vacío no hay ni un byte que dar, y se puede bajar.
  if (r.ok || r.status === 416) {
    mirado = a;
    a.click();
    mirado = null;
    return;
  }
  const { message } = await r.json().catch(() => ({}));
  if (yo?.invitado) {
    // Si falta un archivo, cuál es lo dice `vigilar`.
    if (r.status === 410) haCaducado();
    else if (r.status === 401) yaNoVale();
  } else if (r.status === 401) fuera(message);
  else if ($("visor").open) $("v-dicho").textContent = message;
  else avisar(message);
});

// ---------------------------------------------------------------- invitados

// Las bajadas las lleva el navegador, y si una falla no dice por qué: se le pregunta al Mac. También nada más abrir,
// porque el iPhone puede cargar otra vez la página en mitad de una.
async function vigilar() {
  for (;;) {
    let r;
    try {
      r = await fetch(yo.caducado ? "/api/llevar?caducado=1" : "/api/llevar", { credentials: "same-origin", cache: "no-store" });
    } catch {
      // Al empezar una bajada, Safari corta lo que la página tuviera pedido: no es que falte el Mac.
      await dormir(2500);
      continue;
    }
    cortado(false);
    if (!r.ok) return yaNoVale();
    const { archivo, caducado } = await r.json().catch(() => ({}));
    if (caducado && !yo.caducado) haCaducado();
    if (!archivo) continue;
    $("cortado").textContent = `«${archivo}» ha cambiado o ya no está en ese Mac, y no se ha podido descargar. Vuelve a probar o pide otro enlace.`;
    $("cortado").hidden = false;
  }
}

// Sin nada que se pueda empezar a bajar.
function sinLista(titulo, dicho) {
  $("t-llevar").textContent = titulo;
  $("que-llevar").textContent = dicho;
  $("lista-llevar").replaceChildren();
  $("f-llevar").hidden = $("abajo").hidden = true;
  $("llevar").hidden = false;
  Agua.poner(0.4, false);
}

function haCaducado() {
  yo.caducado = true;
  sinLista("El enlace ha caducado", "Lo que ya se está descargando termina igual. Si se corta, puedes reanudarlo desde las descargas del navegador en las dos horas siguientes. Para descargar algo más, pide otro enlace.");
}

function yaNoVale() {
  $("cortado").hidden = true;
  sinLista("Este enlace ya no vale", "Si te falta algo, pide otro a quien te lo dio.");
}

function deInvitado() {
  $("secciones").hidden = true;
  $("f-enlace").hidden = true;
  if (yo.caducado) {
    haCaducado();
    return vigilar();
  }
  if (yo.deja) {
    $("t-mandar").textContent = `Mandar a ${yo.mac}`;
    $("que-mandar").textContent = "Elige fotos, vídeos o lo que sea. Va directo a ese Mac, sin pasar por Internet.";
    $("mandar").hidden = $("f-mandar").hidden = false;
    return Agua.poner(0.4, false);
  }
  const [cuantos, bytes] = yo.total;
  $("t-llevar").textContent = `${yo.mac} te pasa ${cuantos === 1 ? "un archivo" : `${cuantos.toLocaleString(LENGUA)} archivos`}`;
  $("que-llevar").textContent = `${tamano(bytes)}. Va directo de ese Mac a este aparato, sin pasar por Internet.`;
  $("lista-llevar").replaceChildren(...yo.archivos.map((a, i) => crear("li", {},
    crear("a", { clase: "fila pulsa", href: `/llevar/${i}`, download: true },
      crear("div", { clase: "crece" }, crear("h3", {}, a.nombre.split("/").pop()), crear("p", { clase: "dato" }, tamano(a.mide))),
      icono("descarga")))));
  if (cuantos > yo.archivos.length) {
    $("lista-llevar").append(crear("li", { clase: "fila dato" }, `Y ${(cuantos - yo.archivos.length).toLocaleString(LENGUA)} más: van en el ZIP.`));
  }
  vigilar();
  $("llevar").hidden = false;
  $("f-llevar").hidden = cuantos < 2;
  $("abajo").hidden = cuantos < 2;
  Agua.poner(0.4, false);
}

// La barra del sistema, del color de la página: también en la pantalla de inicio.
const colorArriba = () => { $("color-arriba").content = getComputedStyle(document.documentElement).getPropertyValue("--pagina").trim(); };
matchMedia("(prefers-color-scheme: dark)").addEventListener("change", colorArriba);
addEventListener("load", colorArriba);

// Con la conversación y el mando ya listos.
document.addEventListener("DOMContentLoaded", empezar);
