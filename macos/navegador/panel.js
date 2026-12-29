// La ventanita del botón y el panel lateral: son la misma página, y cada una enseña lo suyo.

import { comoSeLlama, deLoSoltado, vale } from "./enlaces.js";
import { dicho, IDIOMA } from "./textos.js";

const api = globalThis.browser ?? globalThis.chrome;
const ver = (id) => document.getElementById(id);
// Lo que ya viene escrito en la página.
document.documentElement.lang = IDIOMA;
document.querySelectorAll("[aria-label]").forEach((e) => e.setAttribute("aria-label", dicho(e.getAttribute("aria-label"))));
document.querySelectorAll("#soltar p, #soltar small, button").forEach((e) => (e.textContent = dicho(e.textContent)));
const lateral = new URLSearchParams(location.search).has("lateral");
document.body.className = lateral ? "lateral" : "menudo";
ver("abrir").hidden = lateral || !(api.sidePanel?.open || api.sidebarAction?.open);

function decir(vuelta) {
  ver("dice").hidden = !vuelta?.dice;
  ver("dice").textContent = vuelta?.dice ?? "";
  ver("dice").classList.toggle("mal", vuelta?.bien === false);
}

async function mandar(enlaces) {
  decir({ bien: true, dice: dicho("Mandándolo a Undaload…") });
  decir(await api.runtime.sendMessage({ que: "mandar", enlaces }));
}

async function pestana() {
  const [suya] = await api.tabs.query({ active: true, currentWindow: true });
  return suya;
}

ver("pagina").addEventListener("click", async () => {
  const suya = await pestana();
  await mandar([suya?.url].filter(vale));
});

ver("mirar").addEventListener("click", async () => {
  const suya = await pestana();
  let hay;
  try {
    // En los marcos de otros sitios el navegador no deja mirar: su permiso es el de esta página.
    const marcos = await api.scripting.executeScript({ target: { tabId: suya.id, allFrames: true }, files: ["mirar.js"] });
    const suyos = marcos.map((m) => m.result).filter(Boolean);
    hay = {
      enlaces: [...new Map(suyos.flatMap((m) => m.enlaces))],
      sinDireccion: suyos.some((m) => m.sinDireccion),
    };
  } catch {
    decir({ bien: false, dice: dicho("En esta página el navegador no deja mirar.") });
    return;
  }
  const enlaces = hay.enlaces.filter(([direccion]) => vale(direccion));
  if (!enlaces.length) {
    ver("hallado").hidden = true;
    decir(
      hay.sinDireccion
        ? { bien: true, dice: dicho("Hay un vídeo sin dirección propia. Prueba con «Descargar el vídeo de esta página».") }
        : { bien: true, dice: dicho("Aquí no hay magnets, torrents ni vídeos.") },
    );
    return;
  }
  decir(null);
  ver("cuantos").textContent = enlaces.length === 1 ? dicho("1 para descargar") : dicho("{n} para descargar", enlaces.length);
  ver("todos").hidden = enlaces.length === 1;
  ver("todos").onclick = () => mandar(enlaces.map(([direccion]) => direccion));
  ver("lista").replaceChildren(
    ...enlaces.map(([direccion, dice]) => {
      // Lo escribe la página: siempre como texto.
      const [li, nombre, boton] = ["li", "span", "button"].map((e) => document.createElement(e));
      nombre.textContent = dice || comoSeLlama(direccion);
      nombre.title = direccion.replace(/#undaload=.*$/, "");
      boton.textContent = dicho("Descargar");
      boton.setAttribute("aria-label", dicho("Descargar {n}", nombre.textContent));
      boton.addEventListener("click", () => mandar([direccion]));
      li.append(nombre, boton);
      return li;
    }),
  );
  ver("hallado").hidden = false;
});

let ventana = null;
api.windows?.getCurrent?.().then((v) => (ventana = v.id));
ver("abrir").addEventListener("click", () => {
  // Sin esperar a nada antes: el navegador solo lo permite como respuesta directa a la pulsación.
  const abierto = api.sidePanel?.open ? api.sidePanel.open({ windowId: ventana }) : api.sidebarAction.open();
  abierto.then(() => window.close());
});

if (lateral) {
  const zona = ver("soltar");
  const encima = (si) => zona.classList.toggle("encima", si);
  document.addEventListener("dragover", (e) => {
    e.preventDefault();
    e.dataTransfer.dropEffect = "copy";
    encima(true);
  });
  document.addEventListener("dragleave", (e) => e.relatedTarget || encima(false));
  document.addEventListener("drop", (e) => {
    e.preventDefault();
    encima(false);
    soltado(e.dataTransfer);
  });
  document.addEventListener("paste", (e) => soltado(e.clipboardData));
}

function soltado(datos) {
  const enlaces = deLoSoltado(datos.getData("text/uri-list"), datos.getData("text/plain"));
  if (enlaces.length) mandar(enlaces);
  else decir({ bien: false, dice: dicho("Ahí no hay ningún enlace que se pueda descargar.") });
}

api.runtime.sendMessage({ que: "ultimo" }).then((u) => u && decir(u));
