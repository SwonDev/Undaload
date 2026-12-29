// node --test macos/navegador/coger.prueba.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { DE_FABRICA, leidos, seOfrece, tipoDe } from "./coger.js";

const SI = { ...DE_FABRICA, si: true };
const iso = { state: "in_progress", url: "https://a.example/linux.iso?x=1", totalBytes: 2e9, incognito: false, mime: "" };

test("de fábrica no se ofrece nada", () => {
  assert.equal(DE_FABRICA.si, false);
  assert.ok(!seOfrece(iso, DE_FABRICA));
  assert.ok(!seOfrece(iso, leidos(undefined)));
  assert.ok(seOfrece(iso, SI));
});

test("solo lo que se puede volver a pedir sin saber nada de la persona", () => {
  for (const no of [
    { url: "http://a.example/linux.iso" },
    { url: "https://yo:clave@a.example/linux.iso" },
    { url: "blob:https://a.example/1" },
    { url: "data:application/zip,AA" },
    { url: "nada" },
    { incognito: true },
    { byExtensionId: "otra" },
    { state: "complete" },
    { totalBytes: -1 },
    { totalBytes: 0 },
  ])
    assert.ok(!seOfrece({ ...iso, ...no }, SI), JSON.stringify(no));
});

test("el tamaño y los tipos que se han elegido, y los torrents siempre", () => {
  assert.ok(!seOfrece({ ...iso, totalBytes: 9e6 }, SI));
  assert.ok(seOfrece({ ...iso, totalBytes: 9e6 }, { ...SI, minimo: 1 }));
  assert.ok(!seOfrece(iso, { ...SI, tipos: ["medios"] }));
  assert.ok(seOfrece({ ...iso, url: "https://a.example/v?id=1", mime: "video/mp4" }, { ...SI, tipos: ["medios"] }));
  assert.ok(seOfrece({ ...iso, url: "https://a.example/x.torrent", totalBytes: 4000 }, { ...SI, tipos: [] }));
  assert.equal(tipoDe({ url: "https://a.example/baja", finalUrl: "https://b.example/App.dmg" }), "programas");
  assert.equal(tipoDe({ url: "https://a.example/baja", filename: "/yo/Descargas/tema.flac" }), "medios");
  assert.equal(tipoDe({ url: "https://a.example/informe.pdf" }), "otros");
});

test("lo guardado raro no rompe nada", () => {
  assert.deepEqual(leidos({ si: "true", minimo: 3, tipos: "todos" }), DE_FABRICA);
  assert.deepEqual(leidos({ si: true, minimo: 50, tipos: ["medios", "otra"] }), { si: true, minimo: 50, tipos: ["medios"] });
});
