// El español escrito en el código es la clave. Se enseña en el idioma del navegador; sin traducción sale el español.

const TEXTOS = {
  "Descargar con Undaload": ["Download with Undaload", "用 Undaload 下载"],
  "Descargar el vídeo de esta página con Undaload": ["Download this page’s video with Undaload", "用 Undaload 下载此网页的视频"],
  "Ese enlace no se puede descargar con Undaload.": ["That link can’t be downloaded with Undaload.", "无法用 Undaload 下载该链接。"],
  "Undaload no está conectada a este navegador. En la app, abre Ajustes › En el Mac › Desde el navegador y pulsa «Conectar».": [
    "Undaload isn’t connected to this browser. In the app, open Settings › On the Mac › From the browser and press “Connect”.",
    "Undaload 尚未连接到此浏览器。请在 App 中打开“设置”›“在 Mac 上”›“从浏览器”，然后点按“连接”。",
  ],
  "Mandándolo a Undaload…": ["Sending it to Undaload…", "正在发送到 Undaload…"],
  "En esta página el navegador no deja mirar.": ["The browser won’t let extensions look at this page.", "浏览器不允许查看此网页。"],
  "Hay un vídeo sin dirección propia. Prueba con «Descargar el vídeo de esta página».": [
    "There’s a video without its own address. Try “Download this page’s video”.",
    "有一个没有独立地址的视频。请试试“下载此网页的视频”。",
  ],
  "Aquí no hay magnets, torrents ni vídeos.": ["There are no magnets, torrents or videos here.", "这里没有 magnet、种子或视频。"],
  "1 para descargar": ["1 to download", "1 个可下载"],
  "{n} para descargar": ["{n} to download", "{n} 个可下载"],
  "Descargar": ["Download", "下载"],
  "Descargar {n}": ["Download {n}", "下载 {n}"],
  "Ahí no hay ningún enlace que se pueda descargar.": ["There’s no link there that can be downloaded.", "其中没有可下载的链接。"],
  "Soltar enlaces": ["Drop links", "拖放链接"],
  "Suelta aquí un enlace": ["Drop a link here", "将链接拖放到这里"],
  "También uno copiado: pégalo con ⌘V": ["A copied one works too: paste it with ⌘V", "也可以用 ⌘V 粘贴已拷贝的链接"],
  "Buscar en esta página": ["Search this page", "在此网页中查找"],
  "Descargar el vídeo de esta página": ["Download this page’s video", "下载此网页的视频"],
  "Abrir el panel para soltar enlaces": ["Open the panel to drop links", "打开面板以拖放链接"],
  "Lo que hay en esta página": ["What’s on this page", "此网页的内容"],
  "Descargar todo": ["Download all", "全部下载"],
  "Ofrecer a Undaload lo que se descargue aquí": ["Offer Undaload what’s downloaded here", "将此处的下载交给 Undaload"],
  "Tú decides cada vez, en Undaload. Mientras tanto lo sigue descargando el navegador, y solo lo deja si dices que sí. No se le dan tus sesiones ni tus cookies: lo que solo se da habiendo entrado, lo descarga el navegador.": [
    "You decide each time, in Undaload. Meanwhile the browser keeps downloading, and it only stops if you say yes. Your sessions and cookies aren’t shared: anything that needs you to be signed in is downloaded by the browser.",
    "每次都由你在 Undaload 中决定。在此期间浏览器会继续下载，只有你同意后才会停止。不会提供你的登录会话或 Cookie：需要登录才能获取的内容仍由浏览器下载。",
  ],
  "Cuáles": ["Which ones", "哪些下载"],
  "Desde": ["From", "最小"],
  "Programas, discos y comprimidos": ["Apps, disk images and archives", "程序、磁盘映像和压缩包"],
  "Vídeo y sonido": ["Video and audio", "视频和音频"],
  "Todo lo demás": ["Everything else", "其他所有内容"],
  "Los archivos .torrent, siempre.": [".torrent files, always.", ".torrent 文件始终包含在内。"],
  "Sin permiso para ver las descargas no se puede ofrecer nada.": ["Without permission to see downloads, nothing can be offered.", "没有查看下载的权限，就无法转交任何内容。"],
  "Que Undine use este navegador": ["Let Undine use this browser", "允许 Undine 使用此浏览器"],
  "Cuando se lo pidas en Undaload, lee una página, escribe y pulsa en ella, en una pestaña aparte y con tus sesiones abiertas. No ve tus contraseñas, y pregunta antes de pagar o enviar algo.": [
    "When you ask in Undaload, it reads a page, types and clicks in it, in a separate tab and with you signed in. It can't see your passwords, and it asks before paying or sending anything.",
    "当你在 Undaload 中提出要求时，它会在单独的标签页中阅读网页、输入和点按，并使用你已登录的会话。它看不到你的密码，付款或发送之前会先询问你。",
  ],
  "Sin permiso para ver las páginas, Undine no puede usar este navegador.": ["Without permission to see pages, Undine can't use this browser.", "没有查看网页的权限，Undine 就无法使用此浏览器。"],
  "Safari no deja que una extensión sepa qué se está descargando. En los enlaces y vídeos sigue estando «Descargar con Undaload», con el botón derecho.": [
    "Safari doesn’t let extensions know what’s being downloaded. “Download with Undaload” is still there when you right-click links and videos.",
    "Safari 不允许扩展获知正在下载的内容。你仍可右键点按链接和视频，使用“用 Undaload 下载”。",
  ],
};

const suyo = String((globalThis.browser ?? globalThis.chrome)?.i18n?.getUILanguage?.() ?? "es").toLowerCase();

/** El idioma en el que se enseña: el del navegador, o inglés si no es ninguno de los tres. */
export const IDIOMA = suyo.startsWith("es") ? "es" : suyo.startsWith("zh") ? "zh-Hans" : "en";

/** `n` va en el hueco `{n}`. */
export function dicho(frase, n = "") {
  const suya = IDIOMA === "es" ? frase : (TEXTOS[frase]?.[IDIOMA === "en" ? 0 : 1] ?? frase);
  return suya.replace("{n}", () => n);
}
