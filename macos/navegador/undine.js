// Undine en este navegador, solo si la persona lo ha encendido en las opciones: espera lo que pida Undaload y se lo hace a una
// pestaña. Con esto apagado no hay ningún permiso sobre las páginas ni nada esperando.

import { manejar } from "./manejar.js";

const api = globalThis.browser ?? globalThis.chrome;
const APP = "es.undaload.navegador";
export const PERMISO = { permissions: ["tabs"], origins: ["http://*/*", "https://*/*"] };

let puerto = null;
/** La que ha abierto Undine. Si no ha abierto ninguna, la que tiene la persona delante. */
let suya = null;

/** Lo enciende o lo apaga, según lo que haya elegido y lo que deje el navegador. */
export async function alDia() {
  const { undine } = await api.storage.local.get("undine");
  const dado = undine === true && (await api.permissions.contains(PERMISO).catch(() => false));
  if (dado && !puerto) conectar();
  if (!dado && puerto) {
    puerto.disconnect();
    puerto = null;
  }
}

function conectar() {
  try {
    puerto = api.runtime.connectNative(APP);
  } catch {
    return;
  }
  const este = puerto;
  este.onMessage.addListener(async (pide) => {
    const vuelta = await hacer(pide).catch(() => ({ bien: false }));
    este.postMessage({ undine: true, trae: { ...vuelta, recado: pide?.recado } });
  });
  este.onDisconnect.addListener(() => {
    void api.runtime.lastError;
    if (puerto !== este) return;
    puerto = null;
    // Undaload se ha puesto al día, o su programa se ha cerrado. Más tarde se prueba otra vez.
    setTimeout(alDia, 30_000);
  });
  este.postMessage({ undine: true });
}

async function pestana() {
  const abierta = suya === null ? null : await api.tabs.get(suya).catch(() => null);
  if (abierta) return abierta;
  suya = null;
  const [delante] = await api.tabs.query({ active: true, lastFocusedWindow: true });
  return delante ?? null;
}

/** Hasta que acabe de cargar, con un tope: hay páginas que no acaban nunca. */
async function cargada(id) {
  for (let i = 0; i < 60; i++) {
    const t = await api.tabs.get(id).catch(() => null);
    if (!t || t.status === "complete") return t;
    await new Promise((r) => setTimeout(r, 150));
  }
  return api.tabs.get(id).catch(() => null);
}

async function hacer(pide) {
  if (pide?.que === "abrir") {
    if (!/^https?:\/\//i.test(pide.direccion ?? "")) return { bien: false };
    const t = await api.tabs.create({ url: pide.direccion, active: false });
    suya = t.id;
    await new Promise((r) => setTimeout(r, 300));
    return { bien: (await cargada(t.id)) !== null };
  }
  const t = await pestana();
  if (!t || !/^https?:/i.test(t.url ?? "")) return { bien: false };
  await cargada(t.id);
  const [marco] = await api.scripting.executeScript({ target: { tabId: t.id }, func: manejar, args: [pide] });
  // Lo que se pulsa puede llevar a otra página: se le da un momento para que empiece a irse.
  if (pide.que === "tocar") {
    await new Promise((r) => setTimeout(r, 350));
    await cargada(t.id);
  }
  return { ...(marco?.result ?? { bien: false }), pestana: t.id };
}
