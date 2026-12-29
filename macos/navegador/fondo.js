// El menú del botón derecho, el recado a la app y, si se enciende en las opciones, ofrecerle lo que se descargue aquí. No mira
// ninguna página, salvo que se encienda «Que Undine use este navegador» (undine.js), y no lee cookies.

import { leidos, seOfrece } from "./coger.js";
import { delMenu, vale, MAXIMO } from "./enlaces.js";
import { dicho } from "./textos.js";
import { alDia } from "./undine.js";

const api = globalThis.browser ?? globalThis.chrome;
const APP = "es.undaload.navegador";
let ultimo = null;

const MENU = [
  { id: "enlace", title: dicho("Descargar con Undaload"), contexts: ["link"] },
  { id: "medio", title: dicho("Descargar con Undaload"), contexts: ["video", "audio"] },
  { id: "pagina", title: dicho("Descargar el vídeo de esta página con Undaload"), contexts: ["page"], documentUrlPatterns: ["http://*/*", "https://*/*"] },
];

api.runtime.onInstalled.addListener(() => {
  api.contextMenus.removeAll(() => MENU.forEach((m) => api.contextMenus.create(m)));
});

api.contextMenus.onClicked.addListener((pulsado) => mandar(delMenu(pulsado)));

// Solo contesta a las páginas de la propia extensión, y no a lo que se ejecute dentro de una web.
api.runtime.onMessage.addListener((mensaje, quien, contestar) => {
  if (quien.id !== api.runtime.id || !quien.url?.startsWith(api.runtime.getURL(""))) return false;
  if (mensaje?.que === "mandar") {
    mandar(mensaje.enlaces).then(contestar);
    return true;
  }
  if (mensaje?.que === "ultimo") {
    contestar(ultimo);
    ultimo = null;
    api.action.setBadgeText({ text: "" });
  }
  return false;
});

// Las descargas solo se ven con el permiso que se da al encenderlo. Con él ya dado, hay que escuchar desde el principio:
// es lo que despierta a este fondo cuando empieza una.
let escuchando = false;
function escuchar() {
  if (escuchando || !api.downloads?.onCreated) return;
  escuchando = true;
  api.downloads.onCreated.addListener(coger);
}
escuchar();
// Undine, si la persona lo ha encendido. Quitar el permiso en el navegador también lo apaga.
alDia();
api.permissions?.onAdded?.addListener(alDia);
api.permissions?.onRemoved?.addListener(alDia);
api.storage?.onChanged?.addListener((cambia) => "undine" in cambia && alDia());
api.permissions?.onAdded?.addListener(escuchar);

/** Le ofrece a la app lo que empieza a bajarse. El navegador no se para: solo lo deja si allí ya está llegando. */
async function coger(empieza) {
  const ajustes = leidos((await api.storage.local.get("coger")).coger);
  if (!ajustes.si) return;
  const bajada = await conSuTamano(empieza);
  if (!bajada || !seOfrece(bajada, ajustes)) return;
  const vuelta = await ofrecer({ enlace: bajada.url, tamano: bajada.totalBytes });
  if (vuelta?.cogida !== true) return;
  const [ahora] = await api.downloads.search({ id: bajada.id });
  // Si mientras se decidía ha acabado, su archivo se queda donde está.
  if (ahora?.state !== "in_progress") return;
  await api.downloads.cancel(bajada.id);
  await api.downloads.erase({ id: bajada.id });
}

/** Al empezar puede no saberse aún lo que mide. */
async function conSuTamano(bajada) {
  let suya = bajada;
  for (let i = 0; i < 10 && suya?.state === "in_progress" && !(suya.totalBytes > 0); i++) {
    await new Promise((r) => setTimeout(r, 300));
    [suya] = await api.downloads.search({ id: bajada.id });
  }
  return suya;
}

/** Con un puerto abierto el navegador no duerme este fondo mientras la persona decide. */
function ofrecer(ofrece) {
  return new Promise((listo) => {
    try {
      const puerto = api.runtime.connectNative(APP);
      puerto.onMessage.addListener((vuelta) => {
        listo(vuelta);
        puerto.disconnect();
      });
      puerto.onDisconnect.addListener(() => {
        // Leerlo es lo que evita que quede como un error de la extensión.
        void api.runtime.lastError;
        listo(null);
      });
      puerto.postMessage({ ofrece });
    } catch {
      listo(null);
    }
  });
}

async function mandar(enlaces) {
  const suyos = (Array.isArray(enlaces) ? enlaces : []).filter(vale).slice(0, MAXIMO);
  const vuelta = suyos.length
    ? await recado(suyos)
    : { bien: false, dice: dicho("Ese enlace no se puede descargar con Undaload.") };
  // Desde el menú no hay dónde decirlo: queda una marca en el botón y se lee al abrirlo.
  ultimo = vuelta.bien ? null : vuelta;
  await api.action.setBadgeText({ text: vuelta.bien ? "" : "!" });
  return vuelta;
}

async function recado(enlaces) {
  try {
    const vuelta = await api.runtime.sendNativeMessage(APP, { enlaces });
    return { bien: vuelta?.bien === true, dice: String(vuelta?.dice ?? "") };
  } catch {
    return {
      bien: false,
      dice: dicho("Undaload no está conectada a este navegador. En la app, abre Ajustes › En el Mac › Desde el navegador y pulsa «Conectar»."),
    };
  }
}
