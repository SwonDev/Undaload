// Lo que ve y toca Undine en una página, en un navegador sin ventana.
//
//   PLAYWRIGHT=…/node_modules/playwright-core node macos/navegador/manejar.prueba.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";

const { firefox } = createRequire(import.meta.url)(process.env.PLAYWRIGHT);
const fuente = readFileSync(new URL("./manejar.js", import.meta.url), "utf8").replace("export function manejar", "function manejar");
const n = await firefox.launch({ headless: true });
const p = await n.newPage();
await p.setContent(`<title>Tienda</title><h1>Hola</h1><p style="display:none">OCULTO</p><p>Abierta de 9 a 14</p>
<form onsubmit="document.title='BUSCADO '+q.value;return false"><label for=q>Buscar</label><input id=q><button>Ir</button></form>
<label>Clave <input type=password value=secreto123></label><label>Tarjeta <input autocomplete="cc-number" value="4111"></label>
<label><input type=checkbox id=n> Noticias</label><select aria-label=Sala id=s><option>Infantil<option>Adultos</select>
<a href="#x">Horario</a><div role=button onclick="document.title='DIV'">Pieza</div><textarea aria-label=Nota>uno</textarea><button disabled>Nada</button>`);
const usa = (pide) => p.evaluate(`(${fuente})(${JSON.stringify(pide)})`);
let l = await usa({ que: "leer" });
const todo = JSON.stringify(l);
for (const no of ["OCULTO", "secreto123", "4111"])
  assert(!todo.includes(no), no);
const de = (papel, rotulo) => l.controles.findIndex((c) => c.papel === papel && c.rotulo === rotulo);
const tocar = (n, toque, texto) => usa({ que: "tocar", vez: l.vez, n, toque, texto });
assert((await tocar(de("texto", "Buscar"), "poner", "faro")).bien);
assert((await tocar(de("texto", "Buscar"), "intro")).bien);
assert.equal(await p.title(), "BUSCADO faro");
assert((await tocar(de("interruptor", "Noticias"), "pulsar")).bien);
assert.equal(await p.evaluate("n.checked"), true);
assert((await tocar(de("lista", "Sala"), "poner", "adultos")).bien);
assert.equal(await p.evaluate("s.value"), "Adultos");
assert((await tocar(de("parrafo", "Nota"), "escribir", " dos")).bien);
assert((await tocar(de("boton", "Pieza"), "pulsar")).bien);
assert.equal(await p.title(), "DIV");
const secreto = l.controles.findIndex((c) => c.papel === "secreto");
assert.equal((await tocar(secreto, "poner", "x")).bien, false);
const vieja = l.vez; l = await usa({ que: "leer" });
assert.equal(l.controles[de("parrafo", "Nota")].valor, "uno dos");
assert.equal((await usa({ que: "tocar", vez: vieja, n: 1, toque: "pulsar" })).bien, false);
assert.equal(l.controles[de("boton", "Nada")].activo, false);
await p.evaluate("document.body.style.minHeight = '5000px'");
assert((await usa({ que: "tocar", toque: "abajo" })).bien);
assert((await p.evaluate("scrollY")) > 0, "baja sin decir sobre qué");
await p.setContent(Array.from({ length: 500 }, () => `<p>${"灯塔".repeat(700)}</p>`).join(""));
const larga = await usa({ que: "leer" });
assert(larga.aMedias && Buffer.byteLength(JSON.stringify(larga)) < 230_000, "cabe en un recado");
await n.close();
console.log("bien");
