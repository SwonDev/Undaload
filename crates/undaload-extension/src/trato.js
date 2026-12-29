const require = undefined;
const __dia = (t) => Date.UTC(+t.slice(0, 4), +t.slice(5, 7) - 1, +t.slice(8, 10)) / 86400000;
const hace_dias = (t) => (t ? __dia(e.hoy) - __dia(t) : null);
const mas_segundos = (t, s) =>
  t && s != null
    ? new Date(__dia(t) * 86400000 + (+t.slice(11, 13) * 3600 + +t.slice(14, 16) * 60 + s) * 1000).toISOString().slice(0, 16)
    : null;
const tamano = (b) => {
  if (b == null) return "?";
  const u = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  while (b >= 1000 && i < 4) { b /= 1000; i++; }
  return (i > 2 ? b.toFixed(1) : String(Math.round(b))).replace(".", ",") + " " + u[i];
};
const url = encodeURIComponent;
