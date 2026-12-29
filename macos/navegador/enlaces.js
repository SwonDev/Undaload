// Qué se puede mandar a Undaload. Sin navegador ni página: se prueba solo.

export const MAXIMO = 100;

/** ¿Es una dirección que Undaload sabe bajar? Las que llevan dentro usuario y contraseña no salen de aquí. */
export function vale(direccion) {
  if (typeof direccion !== "string" || direccion.length > 32_768) return false;
  if (/^magnet:\?/i.test(direccion) || /^ed2k:\/\/\|file\|/i.test(direccion)) return true;
  try {
    const u = new URL(direccion);
    return (u.protocol === "http:" || u.protocol === "https:") && !u.username && !u.password;
  } catch {
    return false;
  }
}

/** Los enlaces de lo que se ha soltado: la lista de direcciones o, si no la trae, el texto. */
export function deLoSoltado(lista, texto) {
  const lineas = (lista || "").split(/\r?\n/).filter((l) => l && !l.startsWith("#"));
  const trozos = lineas.length ? lineas : (texto || "").split(/\s+/);
  return [...new Set(trozos.filter(vale))].slice(0, MAXIMO);
}

/** Lo que manda el menú: el enlace o el vídeo pulsado y, si el vídeo no tiene dirección propia, su página. */
export function delMenu(pulsado) {
  if (pulsado.menuItemId === "enlace") return vale(pulsado.linkUrl) ? [pulsado.linkUrl] : [];
  const candidatas =
    pulsado.menuItemId === "medio"
      ? [pulsado.srcUrl, pulsado.frameUrl, pulsado.pageUrl]
      : [pulsado.pageUrl];
  return candidatas.filter(vale).slice(0, 1);
}

/** Una dirección, corta y legible. */
export function comoSeLlama(direccion) {
  const nombre = /[?&]dn=([^&]+)/i.exec(direccion);
  if (/^magnet:/i.test(direccion)) return nombre ? limpio(nombre[1].replaceAll("+", " ")) : "Magnet sin nombre";
  if (/^ed2k:/i.test(direccion)) return limpio(direccion.split("|")[2] || "Enlace de eD2k");
  const u = new URL(direccion);
  const fin = u.pathname.split("/").filter(Boolean).pop();
  return fin ? limpio(fin) : u.hostname;
}

function limpio(texto) {
  try {
    return decodeURIComponent(texto);
  } catch {
    return texto;
  }
}
