"use strict";
// Lo que se está viendo en el Mac o en la tele, y sus mandos. El tiempo lo cuenta este móvil: el Mac solo avisa cuando
// cambia algo que no se puede calcular.

let viendo = null;
let selloViendo = "";
let medido = 0;
let tocando = false;
let volumenEnMarcha = 0;
const hoja = $("hoja");

function ponerViendo(que) {
  const otra = !viendo || !que || viendo.n !== que.n;
  viendo = que;
  medido = performance.now();
  $("viendo").hidden = !que;
  if (!que) { if (hoja.open) hoja.close(); return; }
  if (otra) tocando = false;
  pintarMando();
}

function segundoAhora() {
  const pasa = viendo.va ? ((performance.now() - medido) / 1000 + (viendo.hace || 0)) * viendo.velocidad : 0;
  const va = viendo.segundo + pasa;
  return viendo.dura ? Math.min(va, viendo.dura) : va;
}

const decirEn = (id, texto) => { if ($(id).textContent !== texto) $(id).textContent = texto; };

function dibujo(boton, cual, nombre) {
  if (boton.dataset.dibujo === cual) return;
  boton.dataset.dibujo = cual;
  boton.replaceChildren(icono(cual));
  boton.setAttribute("aria-label", nombre);
}

function pintarMando() {
  const v = viendo;
  decirEn("vd-titulo", v.titulo);
  decirEn("vd-donde", v.dicho || v.donde);
  decirEn("h-titulo", v.titulo);
  decirEn("h-donde", v.donde);
  decirEn("h-dicho", v.dicho);
  for (const b of [$("vd-parar"), $("h-parar")]) dibujo(b, v.va ? "pausar" : "seguir", v.va ? "Pausar" : "Seguir");
  $("h-tiempo").hidden = !v.dura;
  $("h-anterior").hidden = !v.anterior;
  $("h-siguiente").hidden = !v.siguiente;
  $("h-sonido").hidden = v.volumen === null;
  if (v.volumen !== null) {
    dibujo($("h-callar"), v.callado ? "silencio" : "volumen", v.callado ? "Devolver el sonido" : "Quitar el sonido");
    if (document.activeElement !== $("h-volumen")) $("h-volumen").value = v.volumen;
    llenarVolumen();
    $("h-volumen").setAttribute("aria-valuetext", v.callado ? "Sin sonido" : `${v.volumen} %`);
  }
  $("h-subtitulos").hidden = !v.subtitulos.length;
  const ninguno = { id: null, nombre: "Ninguno", puesta: !v.subtitulos.some((s) => s.puesta) };
  elegibles("h-cuales", v.subtitulos.length ? [ninguno, ...v.subtitulos] : [], (s) => mandarle("subtitulos", { id: s.id }));
  $("h-tele").hidden = !(v.a_la_tele || v.en_tele || v.teles.length);
  $("h-a-la-tele").hidden = v.en_tele || v.buscando;
  $("h-aqui").hidden = !(v.en_tele || v.buscando);
  decirEn("h-aqui", v.en_tele ? "Traerlo al Mac" : "Dejar de buscar");
  decirEn("h-que-teles", v.buscando && !v.teles.length ? "Mirando qué teles hay en casa…" : "");
  elegibles("h-teles", v.teles, (t) => mandarle("tele", { id: t.id }));
  correr();
}

// Se rehacen solo si cambian: así no se escapa el dedo.
function elegibles(id, todas, elegir) {
  const dice = JSON.stringify(todas);
  if ($(id).dataset.dice === dice) return;
  $(id).dataset.dice = dice;
  $(id).replaceChildren(...todas.map((o) => crear("button", { type: "button", "aria-pressed": String(o.puesta), al: () => elegir(o) }, o.nombre)));
}

const llenarVolumen = () => $("h-volumen").style.setProperty("--va", $("h-volumen").value / 100);

function correr() {
  if (!viendo || !hoja.open || tocando || !viendo.dura) return;
  decirMomento(segundoAhora());
}

function decirMomento(segundo) {
  $("h-donde-va").max = Math.floor(viendo.dura);
  $("h-donde-va").value = segundo;
  $("h-donde-va").style.setProperty("--va", segundo / viendo.dura);
  $("h-donde-va").setAttribute("aria-valuetext", `${reloj(segundo)} de ${reloj(viendo.dura)}`);
  decirEn("h-va", reloj(segundo));
  decirEn("h-queda", `−${reloj(viendo.dura - segundo)}`);
}
setInterval(() => { if (!document.hidden) correr(); }, 500);

async function mandarle(hace, datos = {}) {
  if (!viendo) return;
  try {
    await pedir("viendo", { n: viendo.n, orden: { hace, ...datos } });
  } catch (fallo) {
    avisar(fallo.message);
  }
}

const alternar = () => mandarle(viendo.va ? "pausar" : "seguir");
$("vd-parar").addEventListener("click", alternar);
$("h-parar").addEventListener("click", alternar);
$("h-atras").addEventListener("click", () => mandarle("saltar", { segundos: -10 }));
$("h-adelante").addEventListener("click", () => mandarle("saltar", { segundos: 30 }));
$("h-anterior").addEventListener("click", () => mandarle("anterior"));
$("h-siguiente").addEventListener("click", () => mandarle("siguiente"));
$("h-callar").addEventListener("click", () => mandarle("callar"));
$("h-a-la-tele").addEventListener("click", () => mandarle("buscar_teles"));
$("h-aqui").addEventListener("click", () => mandarle("aqui"));

$("h-donde-va").addEventListener("input", () => { tocando = true; decirMomento(Number($("h-donde-va").value)); });
$("h-donde-va").addEventListener("change", async () => {
  await mandarle("ir", { segundo: Number($("h-donde-va").value) });
  tocando = false;
});
// Al arrastrar se oye cómo cambia, sin mandar una orden por cada punto.
$("h-volumen").addEventListener("input", () => {
  llenarVolumen();
  if (volumenEnMarcha) return;
  volumenEnMarcha = setTimeout(() => {
    volumenEnMarcha = 0;
    mandarle("volumen", { a: Number($("h-volumen").value) });
  }, 150);
});
$("h-volumen").addEventListener("change", () => $("h-volumen").blur());

$("vd-abrir").addEventListener("click", () => { hoja.showModal(); pintarMando(); });
$("h-cerrar").addEventListener("click", () => hoja.close());
// Safari aún no cierra solo al tocar fuera.
if (!("closedBy" in HTMLDialogElement.prototype)) {
  hoja.addEventListener("click", (e) => {
    if (e.target === hoja && e.clientY < hoja.getBoundingClientRect().top) hoja.close();
  });
}
