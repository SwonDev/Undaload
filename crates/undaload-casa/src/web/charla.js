"use strict";
// La conversación con el asistente del Mac. Es la misma que allí: aquí se pinta lo que manda y se le devuelve lo que se
// escribe o se pulsa. Los botones llevan la clave que les ha puesto el Mac, y él decide si siguen valiendo.

let charla = null;
let selloCharla = "";
const dichos = new Map();
let mandando = false;

const abajoDelTodo = () => document.documentElement.scrollHeight - innerHeight - scrollY < 80;
const bajar = () => scrollTo({ top: document.documentElement.scrollHeight, behavior: "instant" });

function ponerCharla(que) {
  const estaba = abajoDelTodo();
  const habia = charla ? charla.mensajes.length : 0;
  charla = que;
  const lista = $("dichos");
  const siguen = new Set(que.mensajes.map((m) => m.n));
  for (const [n, m] of dichos) {
    if (!siguen.has(n)) { m.el.remove(); dichos.delete(n); }
  }
  que.mensajes.forEach((m, i) => {
    const dice = JSON.stringify(m);
    let suyo = dichos.get(m.n);
    // El que no cambia se queda como está: con el dedo encima, o con algo elegido para copiar.
    if (!suyo || suyo.dice !== dice) {
      const el = pintarMensaje(m);
      if (suyo) suyo.el.replaceWith(el);
      suyo = { el, dice };
      dichos.set(m.n, suyo);
    }
    if (lista.children[i] !== suyo.el) lista.insertBefore(suyo.el, lista.children[i] || null);
  });
  const nada = !que.mensajes.length;
  $("charla-antes").hidden = !que.antes;
  $("sin-charla").hidden = !nada || Boolean(que.privada);
  $("charla-privada").hidden = !que.privada;
  $("charla-privada").textContent = que.privada || "";
  $("f-undine").classList.toggle("callada", Boolean(que.privada));
  if (nada && !$("ejemplos").children.length) {
    $("ejemplos").replaceChildren(...(que.ejemplos || []).map((e) => crear("button", { clase: "suave", type: "button", al: () => empezarCon(e) }, e)));
  }
  $("hueco-ella").classList.toggle("grande", nada);
  const partes = [];
  if (que.espera) partes.push(pintarParte(que.espera));
  if (que.apagada) partes.push(pintarParte({ es: "tarjeta", titulo: que.apagada.titulo, lineas: [que.apagada.texto], mac: "Se arregla en el Mac" }));
  if (que.en_el_mac) partes.push(pintarParte({ es: "tarjeta", lineas: [que.en_el_mac], mac: "Te espera el Mac" }));
  $("charla-ahora").replaceChildren(...partes);
  if ($("piensa").textContent !== (que.piensa || "")) $("piensa").textContent = que.piensa || "";
  ponerParar();
  contarLoNuevo(que);
  // Si se está leyendo algo de arriba no se mueve: lo nuevo espera abajo.
  if (ahora() === "undine" && (estaba || !habia)) bajar();
}

// Lo último que ha dicho ella, para quien lo oye en vez de verlo. Solo cuando es nuevo.
let contado = null;
function contarLoNuevo(que) {
  const ultimo = que.mensajes.at(-1);
  const texto = ultimo && ultimo.de !== "yo" ? ultimo.texto || "" : "";
  if (contado !== null && texto && texto !== contado) $("ella-dice").textContent = texto;
  contado = texto;
}

function pintarMensaje(m) {
  const el = crear("li", { clase: `dicho ${m.de}` });
  if (m.tapado) {
    el.append(crear("p", { clase: "dato" }, m.tapado));
    return el;
  }
  if (m.texto) el.append(crear("p", { clase: "bocadillo" }, m.texto));
  el.append(...(m.partes || []).map(pintarParte));
  return el;
}

function pintarParte(p) {
  if (p.es === "opciones") return crear("div", { clase: "opciones", role: "group", "aria-label": "Respuestas" }, ...p.botones.map(boton));
  if (p.es === "estado") return crear("p", { clase: `dato ${p.va ? "va" : ""}` }, p.texto);
  if (p.es === "cita") return crear("blockquote", { clase: "cita" }, crear("p", { clase: "dato" }, `Según «${p.de}»`), crear("p", {}, p.texto));
  if (p.es === "resultados") return crear("ul", { clase: "lista" }, ...p.filas.map(pintarFila));
  return pintarTarjeta(p);
}

function pintarFila(f) {
  const dentro = crear("div", { clase: "crece" },
    crear("h3", {}, f.titulo),
    f.pie ? crear("p", { clase: "dato" }, f.pie) : null,
    f.porque ? crear("p", { clase: "porque" }, f.porque) : null,
    f.estado ? crear("p", { clase: `dato ${f.tono || ""}` }, f.estado) : null);
  const suyo = f.boton ? boton({ ...f.boton, nombre: `${f.boton.rotulo} ${f.titulo}` }) : null;
  return crear("li", { clase: "fila" }, dentro, suyo);
}

const COMO = { hecho: ["hecho", "hecho"], mal: ["alerta", "no se pudo"], no: ["menos", "no se hará"], toca: ["alerta", "te toca a ti"], duda: ["alerta", "sin comprobar"], pregunta: ["alerta", "espera respuesta"] };

function pintarPaso(p) {
  const [dibujo, dicho] = COMO[p.como] || [null, p.como === "va" ? "en marcha" : "pendiente"];
  const senal = crear("span", { clase: "senal" }, dibujo ? icono(dibujo) : null, crear("span", { clase: "oculto" }, `${dicho}: `));
  const barra = typeof p.avance === "number" ? crear("div", { clase: "avance", role: "progressbar", "aria-label": p.que, "aria-valuemin": 0, "aria-valuemax": 100, "aria-valuenow": Math.round(p.avance * 100) }) : null;
  if (barra) barra.style.setProperty("--va", p.avance.toFixed(4));
  return crear("li", { clase: `paso ${p.como}` }, senal,
    crear("div", { clase: "crece" }, crear("p", {}, p.que), p.nota ? crear("p", { clase: "dato" }, p.nota) : null, barra));
}

// La conversación se vuelve a pintar a menudo: la que está abierta sigue abierta.
const listasAbiertas = new Set();
function pintarTarjeta(t) {
  const lineas = (t.lineas || []).filter(Boolean).map((l) => crear("p", { clase: "linea" }, l));
  const pasos = (t.pasos || []).length ? crear("ol", { clase: "pasos" }, ...t.pasos.map(pintarPaso)) : null;
  const botones = t.botones || [];
  const lista = (t.lista || []).length ? crear("details", { clase: "lista-entera", open: listasAbiertas.has(t.titulo) },
    crear("summary", {}, icono("desplegar"), t.ver_lista), crear("p", { clase: "linea" }, t.lista.join("\n"))) : null;
  lista?.addEventListener("toggle", () => listasAbiertas[lista.open ? "add" : "delete"](t.titulo));
  return crear("div", { clase: "tarjeta" },
    t.titulo ? crear("h3", {}, t.titulo) : null,
    ...lineas, lista, pasos,
    t.aviso ? crear("p", { clase: "dato atencion" }, t.aviso) : null,
    t.estado ? crear("p", { clase: `dato ${t.tono || ""}` }, t.estado) : null,
    t.mac ? crear("p", { clase: "en-el-mac" }, icono("portatil"), t.mac) : null,
    botones.length ? crear("div", { clase: "opciones" }, ...botones.map(boton)) : null);
}

function boton(b) {
  const el = crear("button", { type: "button", clase: b.principal ? "lleno" : "suave", "aria-label": b.nombre }, b.rotulo);
  el.addEventListener("click", async () => {
    if (b.ir) return irA(b.ir, b.texto);
    el.disabled = true;
    try {
      const { dicho } = await pedir("pulsar", { clave: b.clave });
      if (dicho) avisar(dicho);
    } catch (fallo) {
      avisar(fallo.message);
    }
    // Si ha servido, el Mac manda la conversación nueva y este botón ya no está.
    el.disabled = false;
  });
  return el;
}

function irA(seccion, texto) {
  location.hash = `#${seccion}`;
  if (seccion !== "buscar" || !texto) return;
  $("que").value = texto;
  $("f-buscar").requestSubmit();
}

// ---------------------------------------------------------------- escribirle

const dictado = $("dile");

function ponerParar() {
  const escribe = dictado.value.trim() !== "";
  const para = !escribe && Boolean(charla && charla.parar);
  $("mandar-dicho").hidden = para;
  $("parar-dicho").hidden = !para;
}

function crecer() {
  // Los navegadores que ya lo hacen solos no necesitan medir.
  if (!CSS.supports("field-sizing", "content")) {
    dictado.style.height = "auto";
    dictado.style.height = `${dictado.scrollHeight + 2}px`;
  }
  ponerParar();
  gesto();
}

function empezarCon(texto) {
  dictado.value = texto;
  crecer();
  dictado.focus();
}

dictado.addEventListener("input", crecer);
dictado.addEventListener("focus", () => { if (abajoDelTodo()) setTimeout(bajar, 250); });
dictado.addEventListener("keydown", (e) => {
  if (e.key !== "Enter" || e.shiftKey) return;
  // A mitad de una palabra compuesta, o de un dictado, el Intro la confirma: no manda.
  if (e.isComposing || e.keyCode === 229) return;
  e.preventDefault();
  $("f-undine").requestSubmit();
});

$("f-undine").addEventListener("submit", async (e) => {
  e.preventDefault();
  const texto = dictado.value.trim();
  if (!texto) return dictado.focus();
  if (mandando) return;
  mandando = true;
  $("mandar-dicho").disabled = true;
  try {
    const { dicho } = await pedir("decir", { texto });
    // Lo que se haya seguido escribiendo mientras tanto se queda.
    if (dictado.value.trim() === texto) dictado.value = "";
    crecer();
    bajar();
    if (dicho) avisar(dicho);
  } catch (fallo) {
    avisar(fallo.message);
  }
  mandando = false;
  $("mandar-dicho").disabled = false;
});

$("parar-dicho").addEventListener("click", async () => {
  if (!charla || !charla.parar) return;
  try { await pedir("pulsar", { clave: charla.parar.clave }); } catch (fallo) { avisar(fallo.message); }
});

// ---------------------------------------------------------------- ella

function gesto() {
  const suyo = vista && vista.undine;
  $("n-undine").textContent = $("t-undine").textContent = !vista || suyo ? "Undine" : "Asistente";
  if (ahora() !== "undine") return;
  // Mientras se le escribe, escucha: eso solo lo sabe este móvil.
  Ella.poner(suyo === "quieta" && dictado.value ? "escucha" : suyo);
}
