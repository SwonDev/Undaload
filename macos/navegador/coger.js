// Qué descargas del navegador se le ofrecen a Undaload. Sin navegador ni página: se prueba solo.

/** Como viene: apagado. El tamaño, en MB. */
export const DE_FABRICA = { si: false, minimo: 10, tipos: ["programas", "medios", "otros"] };
export const MINIMOS = [1, 10, 50, 100, 500];

const TIPOS = {
  programas: /\.(dmg|pkg|iso|img|zip|7z|rar|tar|t?gz|t?bz2|t?xz|zst|exe|msi|apk|ipa|deb|rpm|appimage)$/i,
  medios: /\.(mp4|m4v|mkv|mov|avi|webm|ts|mpe?g|wmv|mp3|m4a|m4b|flac|ogg|opus|wav|aiff?)$/i,
};

/** Lo guardado, sin lo que no se entienda. */
export function leidos(guardado) {
  const g = guardado && typeof guardado === "object" ? guardado : {};
  return {
    si: g.si === true,
    minimo: MINIMOS.includes(g.minimo) ? g.minimo : DE_FABRICA.minimo,
    tipos: Array.isArray(g.tipos) ? DE_FABRICA.tipos.filter((t) => g.tipos.includes(t)) : DE_FABRICA.tipos,
  };
}

function nombres(bajada) {
  const de = (u) => {
    try {
      return new URL(u).pathname;
    } catch {
      return "";
    }
  };
  return [bajada.filename, de(bajada.finalUrl), de(bajada.url)].filter(Boolean);
}

export function tipoDe(bajada) {
  const suyo = Object.keys(TIPOS).find((t) => nombres(bajada).some((n) => TIPOS[t].test(n)));
  if (suyo) return suyo;
  return /^(video|audio)\//i.test(bajada.mime ?? "") ? "medios" : "otros";
}

/**
 * ¿Se ofrece? Solo lo que se puede volver a pedir desde fuera sin saber nada de la persona: una dirección que cifra, que
 * no lleva dentro una contraseña y de la que se sabe lo que mide, para comprobar que da lo mismo. Ni lo de una ventana
 * privada ni lo que baja otra extensión.
 */
export function seOfrece(bajada, ajustes) {
  if (!ajustes.si || bajada.state !== "in_progress" || bajada.incognito || bajada.byExtensionId) return false;
  let u;
  try {
    u = new URL(bajada.url);
  } catch {
    return false;
  }
  if (u.protocol !== "https:" || u.username || u.password || !(bajada.totalBytes > 0)) return false;
  // Un torrent mide poco y no es lo que se quiere, sino lo que trae.
  if (nombres(bajada).some((n) => /\.torrent$/i.test(n)) || bajada.mime === "application/x-bittorrent") return true;
  return bajada.totalBytes >= ajustes.minimo * 1e6 && ajustes.tipos.includes(tipoDe(bajada));
}
