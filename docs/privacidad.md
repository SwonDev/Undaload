# Qué sale de tu Mac y qué no

[English](privacidad.en.md)

Undaload no tiene cuentas, anuncios, estadísticas de uso ni servidor propio. Si algo falla, el detalle se apunta en un archivo de tu Mac y no se envía a nadie.

## Quién ve qué

| | Quién lo ve |
|---|---|
| **Lo que buscas** | Las fuentes a las que se pregunta y, para saber de qué obra hablas, fichas públicas: Wikidata, Wikipedia, DBpedia, TVmaze, MusicBrainz y Open Library |
| **Lo que Undine busca o lee en Internet** | Los buscadores a los que pregunta y las webs que abre. Primero, DuckDuckGo, Wikipedia, Internet Archive y GitHub; si dan poco, también tu buscador, Startpage y Brave. Van las palabras que busca, no vuestra charla. Se apaga en Ajustes › Privacidad: «Undine mira en internet». Ahí está también «Ayuda de Firecrawl», que viene apagada: si la enciendes, cuando los buscadores dan poco o una página no se deja leer, esa empresa recibe las palabras o la dirección de la página, y ve tu dirección IP. Con la búsqueda privada, lo demás va por Tor o no va, y Firecrawl no se usa |
| **La ficha que abres** | La fuente de donde salió. Si no cuenta de qué va la obra, se pregunta a las fichas públicas. Y si tampoco lo dicen, a esos mismos buscadores, y se leen unas pocas páginas. Van el título, el autor y el año; nunca el nombre de tus archivos, ni nada de lo de adultos. Con la búsqueda privada va por Tor o no va. Se apaga en Ajustes › Privacidad: «Datos públicos de lo que buscas» y «Completar fichas con la web» |
| **Qué torrents salen en una búsqueda** | Los *trackers* de cada uno y unos pocos públicos, los sitios que dicen quién comparte qué: se les pregunta cuánta gente lo comparte ahora, sin entrar en él. Ven tu dirección IP y por qué torrents preguntas, no lo que has escrito. Con la búsqueda privada no se pregunta |
| **Los títulos de lo que has descargado** | Esas mismas fichas, para ponerles nombre y portada. De lo que ya tenías en tus carpetas, solo si dices que sí. Se apaga en Ajustes |
| **Lo que descargas o compartes por torrent o eD2k** | Quien lo comparte contigo y los servidores de esas redes ven tu dirección IP. [Qué son y qué supone](preguntas.md#torrents) |
| **Lo que ves o bajas de una web** | Esa web |
| **Lo que mandas a la tele o a tus aparatos, y la página del móvil** | Se queda en la red de tu casa. Un móvil u otro aparato no ve nada hasta que le dices que sí en el Mac. Si enciendes «También fuera de casa», la página va por Tor, cifrada y solo a los móviles que aceptaste |
| **Lo que mandas lejos con una invitación** | Solo quien la tiene. Va cifrado por Tor, sin servidor nuestro, y ninguno ve la dirección del otro |
| **Lo que pasa entre tus Mac**: carpetas iguales y seguir en otro lo que estabas viendo | Solo esos Mac, por la red de tu casa y cifrado. Para seguir en otro tienes que decir «Es mío» en los dos. Para una carpeta, elegirla en uno y aceptarla en el otro. No pasa por Internet. De lo que ves nunca va lo de adultos ni lo privado; de una carpeta va todo lo que tenga |
| **Los juegos que buscas** | También, si hay un proyecto que lo haya rehecho para ordenador, [recomplauncher.com](https://recomplauncher.com), que guarda la lista. Lo escrito no se le manda, porque la app busca en su copia, pero le pide la ficha de lo que ha salido, y por ahí puede adivinarlo. Con la búsqueda privada va por Tor o no va |
| **Lo que mandas con un enlace a quien no tiene Undaload** | Solo quien tiene el enlace. Va cifrado de tu Mac a su navegador, y **cada uno ve la dirección IP del otro**. [Quién ayuda a que os encontréis, y qué ve](#enlace) |

## VPN, Tor y proxy

Los tres se ponen en Ajustes y ninguno viene encendido. **La VPN es la que tú tengas**: Undaload no trae ninguna ni la vende.

| | Tapa | No tapa | Se apaga |
|---|---|---|---|
| **Búsqueda privada**, por la red Tor, que va dentro de la app | Lo que buscas, también en los servidores de eD2k; las fichas públicas, las portadas, el navegador de la app, los enlaces que pegues, lo que Undine busque o lea en webs, lo que escribas a un modelo de Internet y **los archivos y vídeos que bajes de webs**, vengan de los resultados, del navegador o de un canal que sigas | **Los torrents**, con su red DHT, sus *trackers* y tu router, **ni eD2k**. No pueden ir por Tor, ni los que pides ni los que entran solos de lo que sigues, de la carpeta vigilada o de otros programas. Tampoco buscar en Kad si lo pides, las actualizaciones, la lista de virus, la de *trackers*, los programas y el modelo que baja la app, ni **un juego de Windows al que dejes salir a Internet** | Buscar en Kad, salvo que lo pidas; ver sin descargar, la radio y los pódcast; tus cuentas, menos la de Civitai si la has puesto, que va por Tor pero sabe quién eres; entrar en servidores FTP; contar cuánta gente comparte algo; mandar con un enlace a quien no tiene Undaload; lo que Undine apunta de ti, y guardar lo que buscas, lo que ves y por dónde ibas |
| **Una VPN**, si la eliges en Ajustes | Lo que buscas, las fichas, los torrents con su DHT y sus *trackers*, los archivos de webs, el navegador de la app, la radio y los pódcast, los envíos con un enlace, las actualizaciones, la lista de virus, el modelo, I2P y Tor | La red de tu casa y, salvo que esa VPN lleve todo lo del Mac, lo que abras en otra app y **un juego de Windows al que dejes salir a Internet** | eD2k y Kad, ver o bajar vídeos y galerías de webs, la ventana para entrar con una cuenta y pedirle al router que abra puertos |
| **Un proxy** | Lo mismo que la VPN, menos los torrents | **Los torrents, salvo que lo pidas.** Si lo pides, van sin DHT, sin buscar en tu casa y sin que nadie pueda llamarte. Tampoco tapa la red de tu casa, lo que abras en otra app ni un juego de Windows al que dejes salir a Internet | Lo mismo que con la VPN |

- **Si fallan la VPN o el proxy, no se sale por otro lado**: lo que iba por ellos espera.
- **Si falla Tor, la app te avisa y sigue por tu conexión normal**, y entonces las webs ven tu dirección. Antes de que salga nada tienes unos segundos para pulsar «Esperar a Tor». Quien controle tu red puede cortarlo a propósito: si prefieres que no salga nada, elige «Parar y esperar» en Ajustes, en «Si Tor falla». Cuando vuelve, lo nuevo va otra vez por él.
- **Hay webs y fuentes que no dejan entrar por Tor.** La app te dice cuál, y eliges tú: otra salida, o tu conexión solo para ella.
- **Lo que una web no da cifrado no se baja por Tor**, porque lo leería quien lleva la salida. Primero se prueba si lo da cifrado. Si no, la app te pregunta si va por tu conexión, una vez por servidor. Con un enlace `ftp://` pregunta lo mismo, porque nunca va por Tor.
- **«Identidad nueva»**, en el navegador de la app, cierra las pestañas y empieza por otro camino: lo de ahora no se puede unir con lo de antes. Con Tor, las webs ven la hora en UTC y no la de tu Mac. El idioma sí lo ven.
- **Si tu operador corta una web**, la app puede abrirla por Tor aunque no uses la búsqueda privada. La primera vez te pregunta, y hasta que dices que sí no lo hace. Va sin tus sesiones ni tus contraseñas, y no se usa con las fuentes de descarga. Se cambia en Ajustes.
- **I2P** es otra red, solo para los torrents que ya están en ella, que son pocos: ahí, quien te los da no ve tu dirección, ni tú la suya. Viene apagada. Al encenderla en Ajustes se baja un programa de 4 MB y se habla con unos veinte servidores públicos y con otros ordenadores de esa red, que ven tu dirección pero no qué bajas. Si falla, espera. Al apagarla se borra.
- **Al buscar en eD2k por Tor**, los servidores no ven tu dirección. La pregunta viaja sin cifrar entre la salida de Tor y el servidor: quien lleve esa salida puede leer qué se busca, pero no quién. Kad no puede ir por Tor, y si pides buscar también allí, se ve tu dirección. La app lo dice antes.
- **Se suman**: con una VPN y la búsqueda privada, Tor va por dentro de la VPN, y si Tor falla se sigue por ella.
- **Con una VPN o un proxy**, los nombres de las webs se preguntan por dentro, a Cloudflare (`1.1.1.1`) y a Quad9 (`9.9.9.9`).
- **Un juego de Windows, o su instalador**, no tiene Internet de fábrica. Si se lo das, va por la conexión del Mac, igual que una web que abras en el navegador del Mac. Una VPN solo los tapa si lleva todo lo del Mac; un proxy y la búsqueda privada, nunca. Si no los tapa, la app te lo dice. Al elegir una VPN o un proxy, ese permiso se apaga hasta que lo vuelvas a dar; si el juego ya estaba abierto, sigue saliendo igual hasta que lo cierres.
- **También va por la conexión del Mac** lo que hacen otros por su cuenta: los programas que abras, tu indexador (Jackett, Prowlarr) o tu programa de modelos si usas uno, y macOS, que puede preguntar a Apple por la firma de un programa. Un Chromecast sale por la suya.
- **Lo que mandas con una invitación** va siempre por Tor, tengas o no la búsqueda privada.

<h2 id="enlace">Mandar algo a quien no tiene Undaload</h2>

Le pasas un enlace, lo abre en su navegador y pulsa Guardar. El archivo va cifrado de tu Mac al suyo y no pasa por ningún servidor. La clave va en el propio enlace, en una parte que el navegador no manda a nadie. **Quien tenga el enlace puede bajarlo.** Vale para una persona y un día, y lo puedes cortar antes.

Para que los dos ordenadores se encuentren hacen falta otros. Esto es lo que ven:

| Quién | Para qué | Qué ve |
|---|---|---|
| GitHub | Dar la página que abre la otra persona | Su dirección IP y la hora |
| Hasta tres servidores públicos de la red Nostr | Pasar el primer saludo, cifrado | Las dos direcciones IP y la hora |
| Cloudflare | Decirle a cada uno su propia dirección | Las dos direcciones IP y la hora |

Ninguno ve el archivo, ni su nombre, ni la clave. Con una VPN elegida, tu dirección no sale: se ve la de la VPN. Con la búsqueda privada o un proxy puestos no se ofrece, porque enseñaría la tuya.

## Con quién habla sola

«Al abrir» es siempre. Lo demás espera a que hagas algo.

| Cuándo | Con quién | Para qué | ¿Se apaga? |
|---|---|---|---|
| Al abrir, una vez al día | `github.com` | Mirar si hay una versión nueva de la app o de los programas que usa | La de la app, en Ajustes. La de los programas, no |
| Al abrir, cuando toca, con macOS 14.8 o posterior | `database.clamav.net` | Renovar la lista de virus | No |
| Al empezar a escribir en Buscar, o si hay algo que descargar o compartir | `raw.githubusercontent.com` | La lista pública de *trackers* de torrent: los sitios que dicen quién comparte qué. No son rastreadores de publicidad | En Ajustes |
| Lo mismo, pero solo desde el primer torrent que descargas o compartes | `dht.transmissionbt.com` y `dht.libtorrent.org` | Entrar en la red de torrents | Con los torrents |
| Lo mismo | Tu router | Pedirle que deje pasar las conexiones de quien quiere darte o pedirte algo: va más rápido | En Ajustes |
| Al empezar a escribir en Buscar, o si ya tienes algo de eD2k | Los servidores de eD2k y, desde tu primera descarga, la red Kad. Sus listas salen de `upd.emule-security.org`, `shortypower.org`, `emuling.gitlab.io` y `www.gruk.org` | Entrar en esas redes. Viene encendido | En Ajustes |
| Si sigues una serie, un canal o a alguien | Las fuentes de eso | Mirar cada cierto tiempo si hay algo nuevo | Al dejar de seguirlo |
| Una vez al día, con el Mac enchufado y sin nadie delante | `recomplauncher.com` | Tener al día la lista de juegos rehechos para ordenador. No va nada de lo que buscas | No, pero con la búsqueda privada no se hace sola |
| Si encuentras una obra o tienes películas en la Biblioteca | Wikidata, Wikipedia, DBpedia y TVmaze | Ponerles ficha. Va el título, nunca el nombre del archivo | En Ajustes, por separado |

**eD2k viene encendido, pero no se conecta al abrir la app.** Si buscas con la búsqueda privada, ahí solo se pregunta a los servidores, y por Tor. Sin ella pasa esto. La primera búsqueda ya pregunta también ahí, pero hasta tu primera descarga solo a los servidores, y salen menos resultados. Después se conecta del todo cuando empiezas a escribir en Buscar, abres Añadir, Compartir o la red eD2k, o compruebas los puertos. Si ya tienes algo de eD2k en la lista o compartido, sí se conecta al abrir. Si no lo quieres, apágalo en **Ajustes › Undaload › eD2k y Kad** y no se conectará nunca. El programa que usa, aMule, se baja de todas formas al cerrar la bienvenida.

Algunas fuentes publican su catálogo entero. Undaload lo baja para buscar en tu Mac, uno cada vez, con el Mac enchufado y mientras no lo usas.

Hay cosas que solo pregunta si las enciendes tú, como VirusTotal, que recibe un código que identifica el archivo y nunca el archivo.

Al preguntar por versiones no se envía nada tuyo: ni qué versión tienes, ni qué Mac. GitHub ve tu dirección IP, como la de cualquiera que abre esta página.

## Lo que se descarga

Nada de esto va dentro de la app ni en este repositorio: cada Mac lo baja de donde lo publica su autor, o quien lo compila para macOS. **Ningún programa se usa sin comprobarlo.**

- **Huella fija**: la app lleva escrita la huella del archivo que elegimos, y si lo que llega no es ese, no se usa. Las versiones nuevas llegan en una lista que firmamos nosotros. Prueba que es el que elegimos, no que no tenga fallos.
- **Firma del autor**: además, tiene que llevar la firma de quien lo hace.

**La primera vez que la abres, al cerrar la bienvenida.** La bienvenida lo cuenta antes, y no pregunta uno a uno.

| Qué | Para qué | De dónde | Qué se comprueba |
|---|---|---|---|
| aMule | eD2k y Kad | `github.com/amule-org/amule` | Huella fija |
| ClamAV, con macOS 14.8 o posterior | El antivirus | `github.com/Cisco-Talos/clamav` | Huella fija y firma del autor |
| La lista de virus, igual | El antivirus | `database.clamav.net` | Firma del autor: cambia cada día |
| 7-Zip | Lo comprimido | `github.com/ip7z/7zip` | Huella fija |
| mpv | Ver vídeos | `github.com/mpv-player/mpv` | Huella fija |
| llama.cpp | Ordenar los resultados por lo que quieren decir, en tu Mac | `github.com/ggml-org/llama.cpp` | Huella fija |
| EmbeddingGemma 2 | Lo mismo | `huggingface.co/ggml-org/embeddinggemma-2-GGUF` | Huella fija |

**Después, o cuando usas algo que lo necesita.**

| Cuándo | Qué | De dónde | Qué se comprueba |
|---|---|---|---|
| Al cerrar la bienvenida, después de lo anterior y sin que lo pidas. No empieza si falta sitio, y espera con poca batería o con datos limitados. Se para con «Dejarlo para luego» | El modelo de Undine: de 25 a 29 GB, o 2,6 en los Mac con menos memoria | `huggingface.co/Abiray/Qwen4-35B-A3B-GSQ-RCO-Uncensored-abliterated-GGUF` o `huggingface.co/barozp/Nanbeige4.3-3B-Uncensored-GGUF` y, si ahí falta, `huggingface.co/OSMIA/OSM-IA-Nanbeige4.3-3B-Uncensored-GGUF` | Huella fija |
| Lo mismo, con un M3 o posterior y macOS 26.4 | Splash, que lo hace funcionar, y un modelo pequeño que lo acelera. En los demás Mac lo hace llama.cpp | `github.com/incoai/splash` y `huggingface.co/RadixArk/Qwen4-35B-A3B-Dflash2` | Huella fija |
| Bajas el primer vídeo de una web | yt-dlp | `github.com/yt-dlp/yt-dlp` | Huella fija, o firma del autor en las versiones que saca él |
| Lo mismo | Deno | `github.com/denoland/deno` | Huella fija y firma del autor |
| Lo mismo | FFmpeg, compilado por Martin Riedl | `ffmpeg.martin-riedl.de` | Huella fija y firma de quien lo compila |
| Bajas la primera galería de imágenes | gallery-dl y cinco bibliotecas | `files.pythonhosted.org` | Huella fija |
| Lo mismo | Python | `github.com/astral-sh/python-build-standalone` | Huella fija |
| El asistente lee una web que solo se ve con su programa | Blood Browser | `github.com/context-dot-dev/blood-browser` | Huella fija |
| Lo mismo | Cinco letras: cuatro Noto y Droid Sans Fallback | `github.com/google/fonts` y `github.com/aosp-mirror` | Huella fija |
| Enciendes los torrents por I2P | i2pd, compilado por nosotros | `github.com/SwonDev/Undaload` | Huella fija |
| Dejas que Undine maneje otra app | cua-driver | `github.com/trycua/cua` | Huella fija y firma del autor |
| Abres un juego de ScummVM | ScummVM | `downloads.scummvm.org` | La huella que publica Homebrew y firma del autor |
| Abres uno de Windows y dices que sí | Mast | `github.com/metalsharp/mast` | La huella que publica su autor y su firma |
| Lo mismo, si el juego lo pide | .NET y DirectX | `builds.dotnet.microsoft.com` y `download.microsoft.com` | Huella fija y firma de Microsoft |

**Las listas de servidores, de contactos y de *trackers* no van firmadas por nadie**, ni los catálogos de las fuentes: se bajan cifrados de su sitio y la app solo comprueba que se entienden. Una lista mala podría llevarte a servidores malos, pero no poner un programa en tu Mac.

## Lo que no sale

- **Lo que hablas con Undine**, salvo que tú elijas un modelo de fuera. El de serie corre en tu Mac ([cuál es y de dónde se baja](preguntas.md#asistente)). Sale lo que hace falta para contestarte: cuando busca algo, comprueba un dato o lee una web, van esas pocas palabras o esa dirección, nunca la charla.
- **Lo que Undine recuerda de ti**: tus gustos, tu idioma o lo que ya has visto. Se guarda en tu Mac con [Engram](https://github.com/Gentleman-Programming/engram), un programa que va dentro de la app y no puede salir a Internet. Lo ves, lo corriges y lo borras en Ajustes › Privacidad, y ahí mismo se apaga. De lo que hables en privado no apunta nada. Las contraseñas que reconoce las tapa antes de apuntar, pero alguna se le puede escapar: mejor no se las escribas.
- **La voz de Undine** se compone en tu Mac con sonidos que ya trae la app. Para saber si estás en una llamada, y callarse, le pregunta a macOS sin escuchar nada.
- **Tus archivos**, lo que lees, lo que ves y por dónde ibas, salvo lo que tú pases a otro Mac tuyo por la red de casa. Con un modelo de fuera, sale lo que le pidas leer.
- **Tus claves.** Van al Llavero de macOS.
- **Los fallos.** El diario se queda en tu Mac.

**Si eliges un modelo de fuera**, es decir, el de una empresa de Internet o el de otro ordenador, ese servidor recibe lo que escribes, la conversación y el texto de los archivos y las páginas que lea para contestarte. Lo que Undine recuerda de ti no se le manda a uno de Internet. A uno de Internet se le habla por tu VPN, si tienes una elegida, y por Tor si usas la búsqueda privada. Eso oculta tu dirección, no lo que escribes.

Cuando vuelves a la app, mira si has copiado un enlace para ofrecerte bajarlo. No lo guarda ni lo envía, y se apaga en Ajustes.

## Con qué se protege

- **Lo que baja se analiza** con ClamAV y con reglas propias antes de ofrecer abrirlo. Ningún antivirus lo ve todo.
- **Lo que abre archivos ajenos va encerrado**: el reproductor, los lectores, el conversor y el antivirus corren aparte y solo alcanzan lo que tienen que abrir. También lo están, con la red que necesitan, aMule, lo que baja vídeos y galerías de webs, lo que lee webs y los motores del asistente. Un programa o un juego que abras tú, no: es una app más de tu Mac.
- **Undine hace lo que le pides tú, y solo tú.** Lo que pone en una web, en un archivo o en la ventana de otra app son datos para ella, nunca órdenes. Para poder hablar de tus descargas ve su nombre, pero un nombre no le puede mandar nada.
- **Descarga, para y sigue sin preguntar**, porque se puede deshacer. Pagar, instalar, mandar algo a otros, borrar para siempre y cambiar permisos esperan tu sí. Con «Encárgate de todo» instala y cambia cosas sin preguntar cada vez, pero pagar, mandar algo a otros, borrar para siempre y dar permisos lo sigue preguntando. Vaciar la Papelera lo pregunta siempre.
- **Para usar otra app de tu Mac te pide permiso por su nombre**, y puedes decir que sí una vez, siempre o no. Ves lo que hace y lo paras con Esc. Las contraseñas las escribes tú: no pasan por el modelo.
- **Lo que reconoce como contenido sexual con menores no lo busca, ni lo enseña, ni lo baja, ni lo comparte.** No tiene ajuste ni forma de apagarse. Ningún filtro lo reconoce todo.

<h2 id="sin-antivirus">Cuándo no hay antivirus</h2>

- **Con macOS anterior a 14.8** ClamAV no funciona, así que nada pasa por él. Quedan las reglas propias, que ven programas disfrazados y otras trampas conocidas, y no sustituyen a un antivirus. La app dice que no ha podido comprobarlo y pregunta antes de abrir.
- **Con archivos de más de 2 GB**, tampoco. De un vídeo o un modelo se mira que no sea un programa disfrazado, y eso no asegura que sea inofensivo. Con lo demás te avisa y decides tú.
- **Lo que ves mientras baja** aún no se ha analizado: se analiza al terminar. El reproductor va encerrado, también entonces.
- **Con un comprimido con contraseña**, no puede ver lo que lleva dentro, y lo dice.

En estos casos se puede abrir igual si tú quieres.

Los detalles están en [arquitectura.md](arquitectura.md). ¿Has encontrado un fallo de seguridad? [Cuéntalo en privado](../.github/SECURITY.md).
