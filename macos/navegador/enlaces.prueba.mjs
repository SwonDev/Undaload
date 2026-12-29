// node --test macos/navegador/enlaces.prueba.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { comoSeLlama, delMenu, deLoSoltado, vale } from "./enlaces.js";

const MAGNET = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Sintel+4K";

test("solo sale lo que se puede descargar, y nunca una contraseña", () => {
  for (const si of [MAGNET, "ed2k://|file|a.avi|1|31d6cfe0d16ae931b73c59d7e0c089c0|/", "https://a.example/x.torrent"]) assert.ok(vale(si), si);
  for (const no of ["https://yo:secreta@a.example/x", "file:///etc/passwd", "javascript:alert(1)", "chrome://settings", "blob:https://a.example/1", "", null, 3])
    assert.ok(!vale(no), String(no));
});

test("de un vídeo sin dirección propia se manda su página", () => {
  assert.deepEqual(delMenu({ menuItemId: "medio", srcUrl: "blob:https://a.example/1", pageUrl: "https://a.example/v" }), ["https://a.example/v"]);
  assert.deepEqual(delMenu({ menuItemId: "medio", srcUrl: "https://a.example/v.mp4", pageUrl: "https://a.example/v" }), ["https://a.example/v.mp4"]);
  assert.deepEqual(delMenu({ menuItemId: "enlace", linkUrl: "javascript:void 0", pageUrl: "https://a.example" }), []);
});

test("lo soltado se lee de la lista y, si no la hay, del texto", () => {
  assert.deepEqual(deLoSoltado(`# algo\r\n${MAGNET}\r\n${MAGNET}`, "otra cosa"), [MAGNET]);
  assert.deepEqual(deLoSoltado("", `mira ${MAGNET} y https://a.example/v`), [MAGNET, "https://a.example/v"]);
  assert.deepEqual(deLoSoltado("", "nada de nada"), []);
});

test("los nombres se leen", () => {
  assert.equal(comoSeLlama(MAGNET), "Sintel 4K");
  assert.equal(comoSeLlama("https://a.example/ver/Mi%20v%C3%ADdeo.mp4?x=1"), "Mi vídeo.mp4");
  assert.equal(comoSeLlama("https://a.example/%E0%A4%A"), "%E0%A4%A");
});
