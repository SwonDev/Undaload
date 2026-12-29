// La extensión de verdad en un Chromium sin ventana y con un perfil de usar y tirar: del enlace al recadero, y de él a
// un canal de mentira que apunta lo que llega.
//
//   PLAYWRIGHT=…/node_modules/playwright RECADERO=…/undaload-navegador node macos/navegador/navegador.prueba.mjs [CAPTURAS]
import assert from "node:assert/strict";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { createServer as web } from "node:http";
import { createServer as cifrada } from "node:https";
import { createRequire } from "node:module";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT);
const aqui = dirname(fileURLToPath(import.meta.url));
const obra = mkdtempSync(join(tmpdir(), "undaload-navegador-"));
const [extension, perfil, casa] = ["extension", "perfil", "casa"].map((c) => join(obra, c));
const MAGNET = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Sintel";

// La extensión, como la deja la app.
mkdirSync(extension);
for (const f of ["coger.js", "enlaces.js", "fondo.js", "manejar.js", "undine.js", "mirar.js", "opciones.js", "opciones.html", "panel.js", "panel.html", "panel.css", "textos.js", "iconos", "_locales"]) cpSync(join(aqui, f), join(extension, f), { recursive: true });
// El permiso de ver las descargas se pide al encenderlo, y aquí no hay quien pulse el aviso del navegador: va ya dado.
const manifiesto = JSON.parse(readFileSync(join(aqui, "manifest.chromium.json"), "utf8"));
assert.deepEqual(manifiesto.optional_permissions, ["downloads", "tabs"]);
const suyos = [...manifiesto.permissions];
manifiesto.permissions.push("downloads");
writeFileSync(join(extension, "manifest.json"), JSON.stringify(manifiesto));

const llegado = [];
let clave = "buena";
// Lo que contesta la app a lo que se le ofrece, y cuándo.
let cogida = false;
const canal = createServer((c) => {
  let todo = "";
  c.on("data", (d) => {
    todo += d;
    if (!todo.endsWith("\n")) return;
    const p = JSON.parse(todo);
    llegado.push(p);
    const suya = p.orden.hacer === "ofrecer" ? { bien: cogida, dice: "", cogida } : { bien: true, dice: "Te espera en Undaload" };
    c.end(JSON.stringify(suya) + "\n");
  });
});
await new Promise((r) => canal.listen(0, "127.0.0.1", r));
const fuera = join(casa, "Library/Application Support/Undaload/fuera");
mkdirSync(fuera, { recursive: true });
writeFileSync(join(fuera, "canal.json"), JSON.stringify({ puerto: canal.address().port, clave }));
mkdirSync(join(perfil, "NativeMessagingHosts"), { recursive: true });
const origen = /CHROMIUM: &str = "(.*)"/.exec(readFileSync(join(aqui, "../../crates/undaload-navegador/src/main.rs"), "utf8"))[1];
const ficha = join(perfil, "NativeMessagingHosts/es.undaload.navegador.json");
writeFileSync(ficha, JSON.stringify({ name: "es.undaload.navegador", description: "Undaload", path: process.env.RECADERO, type: "stdio", allowed_origins: [origen] }));

const pagina = web((p, r) => {
  if (/m3u8|v\.mp4/.test(p.url)) return r.end("#EXTM3U");
  r.setHeader("content-type", "text/html; charset=utf-8");
  r.end(`<a href="${MAGNET}">Sintel en 4K</a><a href="/x.torrent?a=1">Un torrent</a><a href="/otra">Otra cosa</a><a href="javascript:0">Nada</a>
    <video title="Tráiler" src="/v.mp4"></video><video id="b"></video><title>Mi vídeo</title><script>fetch("/hls/master.m3u8?t=1");b.src=URL.createObjectURL(new Blob([]))</script>`);
});
await new Promise((r) => pagina.listen(0, "127.0.0.1", r));
const direccion = `http://127.0.0.1:${pagina.address().port}/`;

// Un archivo que llega poco a poco, por HTTPS y con un certificado de usar y tirar.
const [llave, certificado] = ["llave.pem", "certificado.pem"].map((f) => join(obra, f));
execFileSync("openssl", ["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1", "-subj", "/CN=127.0.0.1", "-keyout", llave, "-out", certificado], { stdio: "ignore" });
const MIDE = 12_000_000;
const almacen = cifrada({ key: readFileSync(llave), cert: readFileSync(certificado) }, (p, r) => {
  const mide = p.url.includes("chico") ? 1000 : MIDE;
  r.writeHead(200, { "content-type": "application/octet-stream", "content-length": mide, "content-disposition": "attachment" });
  let va = 0;
  const cada = setInterval(() => {
    const trozo = Math.min(1_000_000, mide - va);
    va += trozo;
    r.write(Buffer.alloc(trozo));
    if (va >= mide) r.end(clearInterval(cada));
  }, 150);
  r.on("close", () => clearInterval(cada));
});
await new Promise((r) => almacen.listen(0, "127.0.0.1", r));
const de = (nombre) => `https://127.0.0.1:${almacen.address().port}/${nombre}`;

const navegador = await chromium.launchPersistentContext(perfil, {
  channel: "chromium",
  headless: true,
  colorScheme: "dark",
  reducedMotion: "reduce",
  locale: process.env.IDIOMA ?? "es-ES",
  env: { ...process.env, HOME: casa },
  args: ["--ignore-certificate-errors", `--lang=${process.env.IDIOMA ?? "es-ES"}`, `--disable-extensions-except=${extension}`, `--load-extension=${extension}`],
});
try {
  const fondo = navegador.serviceWorkers()[0] ?? (await navegador.waitForEvent("serviceworker"));
  const id = new URL(fondo.url()).host;
  assert.equal(`chrome-extension://${id}/`, origen, "el identificador es el que espera el recadero");
  const quietos = async (n) => {
    for (let i = 0; i < 100 && llegado.length < n; i++) await new Promise((r) => setTimeout(r, 50));
    assert.equal(llegado.length, n);
    return llegado.at(-1);
  };
  assert.deepEqual(await fondo.evaluate(() => chrome.permissions.getAll().then((p) => [p.origins, p.permissions.sort()])), [
    [],
    [...suyos, "downloads"].sort(),
  ]);

  // Lo que hace el menú al pulsarlo.
  const pulsar = (que) => fondo.evaluate((q) => chrome.contextMenus.onClicked.dispatch(q, {}), que);
  await pulsar({ menuItemId: "enlace", linkUrl: MAGNET, pageUrl: direccion });
  assert.deepEqual(await quietos(1), { clave, orden: { hacer: "proponer", enlaces: [MAGNET] } });
  await pulsar({ menuItemId: "medio", srcUrl: "blob:http://a/1", pageUrl: direccion });
  assert.deepEqual((await quietos(2)).orden.enlaces, [direccion]);
  await pulsar({ menuItemId: "enlace", linkUrl: "https://yo:clave@a.example/x" });
  await fondo.evaluate(() => new Promise((r) => setTimeout(r, 300)));
  assert.equal(llegado.length, 2, "una contraseña no sale del navegador");
  assert.equal(await fondo.evaluate(() => chrome.action.getBadgeText({})), "!");

  // Soltar en el panel lateral.
  const panel = await navegador.newPage();
  await panel.setViewportSize({ width: 360, height: 420 });
  await panel.goto(`chrome-extension://${id}/panel.html?lateral`);
  await panel.locator("#dice.mal").waitFor();
  await panel.evaluate((m) => {
    const datos = new DataTransfer();
    datos.setData("text/uri-list", m);
    document.dispatchEvent(new DragEvent("drop", { dataTransfer: datos, cancelable: true }));
  }, MAGNET);
  await quietos(3);
  await panel.getByText("Te espera en Undaload").waitFor();
  const fotos = process.argv[2];
  if (fotos) await panel.screenshot({ path: join(fotos, "panel-lateral.png") });

  // Lo que mira en la página cuando se le pide.
  const web1 = await navegador.newPage();
  await web1.goto(direccion, { waitUntil: "networkidle" });
  const hay = await web1.evaluate(readFileSync(join(aqui, "mirar.js"), "utf8"));
  assert.deepEqual(hay, {
    enlaces: [[MAGNET, "Sintel en 4K"], [`${direccion}x.torrent?a=1`, "Un torrent"], [`${direccion}hls/master.m3u8?t=1#undaload=${encodeURIComponent(JSON.stringify({ pagina: direccion, titulo: "Mi vídeo" }))}`, "Mi vídeo · master.m3u8"], [`${direccion}v.mp4`, "Tráiler"]],
    sinDireccion: true,
  });
  assert.equal(await web1.evaluate(() => typeof chrome?.runtime?.sendMessage), "undefined", "una web no puede hablar con la extensión");
  if (fotos) {
    await panel.goto(`chrome-extension://${id}/panel.html`);
    await panel.setViewportSize({ width: 320, height: 340 });
    // La ventanita mira la pestaña de detrás; aquí se le da lo que acaba de encontrar.
    await panel.evaluate((e) => {
      chrome.tabs.query = async () => [{ id: 1, url: "http://a.example/" }];
      chrome.scripting.executeScript = async () => [{ result: e }];
    }, hay);
    await panel.locator("#mirar").click();
    await panel.locator("#lista li").first().waitFor();
    await panel.screenshot({ path: join(fotos, "ventanita.png") });
    await panel.emulateMedia({ colorScheme: "light" });
    await panel.screenshot({ path: join(fotos, "ventanita-clara.png") });
  }

  // Lo que se baja en el navegador. De fábrica no se ofrece.
  const sitio = await navegador.newPage();
  await sitio.goto(direccion);
  // Como lo haría la persona: pulsando un enlace en una página.
  const bajar = async (nombre) => {
    await sitio.evaluate((url) => Object.assign(document.createElement("a"), { href: url }).click(), de(nombre));
    for (let i = 0; i < 100; i++) {
      const suya = await fondo.evaluate((url) => chrome.downloads.search({ url }).then(([d]) => d?.id), de(nombre));
      if (suya !== undefined) return suya;
      await new Promise((r) => setTimeout(r, 20));
    }
    assert.fail(`no ha empezado ${nombre}`);
  };
  const como = (id) => fondo.evaluate((id) => chrome.downloads.search({ id }).then(([d]) => d?.state ?? "quitada"), id);
  const hasta = async (id, estado) => {
    for (let i = 0; i < 100 && (await como(id)) !== estado; i++) await new Promise((r) => setTimeout(r, 100));
    assert.equal(await como(id), estado);
  };
  const antes = llegado.length;
  let suya = await bajar("apagado.iso");
  await hasta(suya, "complete");
  assert.equal(llegado.length, antes, "de fábrica no se ofrece nada");

  const opciones = await navegador.newPage();
  await opciones.setViewportSize({ width: 600, height: 420 });
  await opciones.goto(`chrome-extension://${id}/opciones.html`);
  assert.equal(await opciones.locator("#si").isChecked(), false);
  assert.equal(await opciones.locator("#minimo").isDisabled(), true);
  if (fotos) await opciones.screenshot({ path: join(fotos, "opciones-apagado.png") });
  await opciones.locator("#si").click();
  await opciones.locator("#minimo:enabled").waitFor();
  if (fotos) {
    await opciones.screenshot({ path: join(fotos, "opciones.png") });
    await opciones.emulateMedia({ colorScheme: "light" });
    await opciones.screenshot({ path: join(fotos, "opciones-clara.png") });
    await opciones.setViewportSize({ width: 390, height: 520 });
    await opciones.screenshot({ path: join(fotos, "opciones-estrecha.png") });
  }

  // La app se la queda: el navegador la deja y no queda rastro. Se le dice qué es y lo que mide, y nada más.
  cogida = true;
  suya = await bajar("suya.iso");
  assert.deepEqual((await quietos(antes + 1)).orden, { hacer: "ofrecer", enlace: de("suya.iso"), tamano: MIDE });
  await hasta(suya, "quitada");
  // Si no la quiere, sigue hasta el final.
  cogida = false;
  suya = await bajar("no.iso");
  await quietos(antes + 2);
  await hasta(suya, "complete");
  // Una pequeña ni se ofrece.
  suya = await bajar("chico.iso");
  await hasta(suya, "complete");
  assert.equal(llegado.length, antes + 2);
  // Con la app cerrada, tampoco se pierde.
  rmSync(join(fuera, "canal.json"));
  suya = await bajar("cerrada.iso");
  await hasta(suya, "complete");
  assert.equal(llegado.length, antes + 2);
  // Al apagarlo, se acabó.
  await opciones.locator("#si").click();
  assert.equal(await fondo.evaluate(() => chrome.storage.local.get("coger").then((g) => g.coger.si)), false);

  // Sin la ficha, el navegador no encuentra la app y se dice qué hacer.
  rmSync(ficha);
  await panel.goto(`chrome-extension://${id}/panel.html?lateral`);
  await panel.evaluate((m) => chrome.runtime.sendMessage({ que: "mandar", enlaces: [m] }), MAGNET).then((v) => assert.match(v.dice, /«Conectar»|“Connect”|“连接”/));
  console.log("bien: la extensión, el recadero y el canal se entienden");
} finally {
  await navegador.close();
  canal.close();
  pagina.close();
  almacen.close();
  rmSync(obra, { recursive: true, force: true });
}
