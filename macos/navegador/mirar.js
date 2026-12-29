// Se ejecuta en la página solo cuando la persona pulsa «Buscar en esta página», y devuelve direcciones, no contenido.
(() => {
  const hay = new Map();
  const poner = (direccion, dice) => {
    if (direccion && !hay.has(direccion) && hay.size < 200) hay.set(direccion, (dice || "").trim().slice(0, 160));
  };
  for (const a of document.querySelectorAll("a[href]")) {
    if (/^(magnet:|ed2k:)/i.test(a.href) || /\.torrent$/i.test(a.pathname || "")) poner(a.href, a.textContent);
  }
  // Lo que suena por trozos no está en el vídeo, sino entre lo que la página ya ha pedido: su lista. Detrás va de qué
  // página es y cómo se titula, en un fragmento que lee la app y que no llega a ningún servidor.
  for (const { name } of performance.getEntriesByType("resource")) {
    if (!/^https?:/i.test(name)) continue;
    const u = new URL(name);
    if (!/\.(m3u8|mpd)$/i.test(u.pathname)) continue;
    u.hash = "";
    const de = { pagina: location.href, titulo: document.title.trim().slice(0, 160) };
    const archivo = u.pathname.split("/").pop();
    poner(`${u.href}#undaload=${encodeURIComponent(JSON.stringify(de))}`, [de.titulo, archivo].filter(Boolean).join(" · "));
  }
  let sinDireccion = false;
  for (const v of document.querySelectorAll("video, audio")) {
    const suyas = [v.currentSrc, v.src, ...[...v.querySelectorAll("source")].map((s) => s.src)].filter(Boolean);
    const propias = suyas.filter((d) => /^https?:/i.test(d));
    propias.forEach((d) => poner(d, v.title));
    // Montado por trozos o sin cargar: solo Undaload, desde su página, puede sacar algo.
    if (!propias.length) sinDireccion = true;
  }
  return { enlaces: [...hay], sinDireccion };
})();
