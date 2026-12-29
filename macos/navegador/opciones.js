// Las opciones de la extensión: si ofrece a Undaload lo que se descargue aquí, y qué, y si Undine puede usar este navegador.

import { leidos, MINIMOS } from "./coger.js";
import { dicho, IDIOMA } from "./textos.js";
import { PERMISO as DE_UNDINE } from "./undine.js";

const api = globalThis.browser ?? globalThis.chrome;
const ver = (id) => document.getElementById(id);
const PERMISO = { permissions: ["downloads"] };
const tipos = [...document.querySelectorAll("[name=tipo]")];

document.documentElement.lang = IDIOMA;
document.querySelectorAll("main p, main span, legend").forEach((e) => (e.textContent = dicho(e.textContent.trim())));
ver("minimo").append(...MINIMOS.map((m) => new Option(`${m} MB`, String(m))));

// Safari no tiene con qué: se dice, en vez de enseñar un interruptor que no haría nada.
const puede = api.runtime.getManifest().optional_permissions?.includes("downloads") === true;
ver("safari").hidden = puede;
ver("coger").hidden = !puede;
ver("undine").hidden = !puede;

function pintar(a) {
  ver("si").checked = a.si;
  ver("minimo").value = String(a.minimo);
  for (const t of tipos) t.checked = a.tipos.includes(t.value);
  ver("cuales").disabled = !a.si;
}

async function guardar() {
  const a = { si: ver("si").checked, minimo: Number(ver("minimo").value), tipos: tipos.filter((t) => t.checked).map((t) => t.value) };
  await api.storage.local.set({ coger: a });
  pintar(a);
}

ver("si").addEventListener("change", async () => {
  ver("dice").hidden = true;
  if (ver("si").checked) {
    // Sin esperar a nada antes: el navegador solo lo pregunta como respuesta directa a la pulsación.
    const dado = await api.permissions.request(PERMISO).catch(() => false);
    if (!dado) {
      ver("si").checked = false;
      ver("dice").textContent = dicho("Sin permiso para ver las descargas no se puede ofrecer nada.");
      ver("dice").hidden = false;
    }
  }
  await guardar();
  // Apagado, tampoco se queda con el permiso.
  if (!ver("si").checked) await api.permissions.remove(PERMISO).catch(() => false);
});
ver("cuales").addEventListener("change", guardar);

ver("deja").addEventListener("change", async () => {
  ver("dice").hidden = true;
  if (ver("deja").checked && !(await api.permissions.request(DE_UNDINE).catch(() => false))) {
    ver("deja").checked = false;
    ver("dice").textContent = dicho("Sin permiso para ver las páginas, Undine no puede usar este navegador.");
    ver("dice").hidden = false;
  }
  await api.storage.local.set({ undine: ver("deja").checked });
  if (!ver("deja").checked) await api.permissions.remove(DE_UNDINE).catch(() => false);
});

if (puede) {
  const { coger } = await api.storage.local.get("coger");
  // Se le puede haber quitado el permiso desde el navegador.
  const dado = await api.permissions.contains(PERMISO);
  pintar({ ...leidos(coger), si: leidos(coger).si && dado });
  const { undine } = await api.storage.local.get("undine");
  ver("deja").checked = undine === true && (await api.permissions.contains(DE_UNDINE));
}
