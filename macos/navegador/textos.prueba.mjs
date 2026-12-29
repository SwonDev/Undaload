// node --test macos/navegador/textos.prueba.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const leer = (f) => readFileSync(new URL(f, import.meta.url), "utf8");

/** El módulo, como si el navegador hablara `idioma`. */
async function en(idioma) {
  globalThis.chrome = { i18n: { getUILanguage: () => idioma } };
  return import(`./textos.js?${idioma}`);
}

test("todo lo que se dice está en los otros dos idiomas, con los mismos huecos", async () => {
  const codigo = leer("fondo.js") + leer("panel.js") + leer("opciones.js");
  const pagina = leer("panel.html") + leer("opciones.html");
  const frases = [
    ...[...codigo.matchAll(/dicho\("([^"]+)"/g)].map((m) => m[1]),
    ...[...pagina.matchAll(/aria-label="([^"]+)"|<(?:p|small|button|span|legend)[^>]*>([^<]+)</g)].map((m) => m[1] ?? m[2]),
  ];
  assert.ok(frases.length > 20, String(frases.length));
  for (const idioma of ["en-US", "zh-CN"]) {
    const { dicho } = await en(idioma);
    for (const f of frases) {
      const suya = dicho(f, "7");
      assert.notEqual(suya, f.replace("{n}", "7"), `${idioma}: ${f}`);
      assert.equal(suya.includes("7"), f.includes("{n}"), `${idioma}: ${f}`);
    }
  }
});

test("en español no cambia nada, y a quien habla otra lengua se le habla en inglés", async () => {
  assert.equal((await en("es-MX")).dicho("Descargar {n}", "Sintel"), "Descargar Sintel");
  assert.equal((await en("fr")).dicho("Descargar"), "Download");
});
