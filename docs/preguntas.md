# Preguntas

[English](preguntas.en.md)

- [macOS dice que no puede comprobarla, o que está dañada. ¿Es un virus?](#macos-avisa)
- [¿De dónde sale lo que encuentra? ¿Tengo que configurar algo?](#fuentes)
- [¿Qué son los torrents y eD2k? ¿Qué supone que vean mi IP?](#torrents)
- [¿Qué sale de mi Mac? ¿Y lo que le digo al asistente?](#que-sale)
- [¿Va en mi Mac? ¿Y en Windows, Linux o el móvil?](#en-que-va)
- [¿Cuánto ocupa y cuánta memoria gasta sin el asistente?](#cuanto-gasta)
- [¿Quién es Undine? ¿Qué modelo usa y qué necesita?](#asistente)
- [¿Abre los juegos? ¿Y si algo no se ha podido analizar?](#abrir)
- [¿Cómo de seguro es mandar algo a alguien o usar la página del móvil?](#compartir)
- [No descarga, o no conecta con una VPN o en el trabajo](#no-descarga)
- [Tras actualizar se ha cerrado, o no veo mis ajustes](#tras-actualizar)
- [¿Cómo cuento un fallo sin enseñar lo mío?](#contar-un-fallo)
- [He pegado algo privado en una incidencia](#privado)
- [¿Por qué se ha cerrado mi incidencia? ¿Cuándo se arregla?](#cerrada)
- [¿Podéis añadir este sitio?](#anadir-un-sitio)
- [¿Puedo traducirla o ayudar?](#ayudar)
- [Tengo derechos sobre algo que se ve aquí, o quiero que se retire algo](#derechos)

<h2 id="macos-avisa">macOS dice que no puede comprobarla, o que está dañada. ¿Es un virus?</h2>

El aviso de que no puede comprobarla quiere decir que Apple no la ha mirado, porque eso se paga y este proyecto no lo paga. No quiere decir que haya encontrado algo malo, ni tampoco que la dé por buena. [Cómo permitirla, solo a ella, y cómo comprobar lo que has bajado](instalar.md).

Si dice que está **dañada**, la descarga llegó mal: bórrala y bájala otra vez de este repositorio. No desactives ninguna protección del Mac.

<h2 id="fuentes">¿De dónde sale lo que encuentra? ¿Tengo que configurar algo?</h2>

No hace falta configurar nada: trae decenas de fuentes listas, como Internet Archive, Project Gutenberg, Wikimedia Commons, LibriVox, Hugging Face o Homebrew, y en **Fuentes** ves cuáles son y qué ha contestado cada una. Sin instalarla, [están en el código](../crates/undaload-sources/src/adaptadores), una por archivo. Puedes añadir otras: una web, un canal RSS o un indexador como Jackett o Prowlarr. Undaload no tiene catálogo propio ni aloja nada: pregunta en sitios de otros.

<h2 id="torrents">¿Qué son los torrents y eD2k? ¿Qué supone que vean mi IP?</h2>

Son redes en las que la gente se pasa los archivos de unos a otros, sin una web en medio. Mientras bajas algo, también das trozos a los demás, y todos los que están en ello ven tu dirección IP, que dice cuál es tu operador y más o menos dónde vives.

Los torrents y eD2k se apagan por separado en Ajustes, y lo que se baja de una web no pasa por ellos.

<h2 id="que-sale">¿Qué sale de mi Mac? ¿Y lo que le digo al asistente?</h2>

Lo que hablas con Undine no sale, salvo que tú elijas un modelo de fuera: el de serie corre en tu Mac y no hay ningún servicio detrás. Lo que recuerda de ti tampoco. Lo que se busca, tú o ella, llega a las fuentes, a unas fichas públicas, como Wikidata, y a los buscadores que use. En torrents y eD2k se ve tu dirección IP. [La lista entera, con quién y para qué](privacidad.md).

<h2 id="en-que-va">¿Va en mi Mac? ¿Y en Windows, Linux o el móvil?</h2>

Solo en Mac con Apple Silicon (M1 o posterior) y macOS 13 o posterior, y algunas cosas piden más: [mira la tabla](instalar.md#qué-necesita-cada-cosa). No va en Mac con Intel. No hay versión para Windows, Linux, iPhone ni Android, ni fecha para ellas; [esto es lo que falta](otros-sistemas.md).

Desde el móvil, en la wifi de casa, puedes abrir la página que da la propia app: en **Compartir › Desde el móvil** sale un código para escanear. Ahí mismo se enciende «También fuera de casa», que va por Tor y pide un navegador de Tor en el móvil. Para mandarle enlaces hay una extensión para Safari, Firefox, Chrome y parecidos, en Ajustes.

<h2 id="cuanto-gasta">¿Cuánto ocupa y cuánta memoria gasta sin el asistente?</h2>

En el disco, 325 MB de la app y 950 MB de los programas que baja la primera vez.

De memoria, en reposo, la app gasta unos 170 MB recién instalada en un Mac de 8 GB, y unos 400 en uno de 24 GB con meses de uso. Trabajando sube: ahí la hemos visto cerca de 600. Lo demás son programas aparte, y solo suman mientras trabajan:

- **El antivirus**, entre 1,3 y 1,7 GB mientras mira un archivo. Si al Mac le queda poca memoria, se cierra en cuanto acaba.
- **Lo que ordena los resultados**, unos 230 MB. Se cierra a los cinco minutos sin usarlo.
- **eD2k**, unos 50 MB en reposo. Se apaga en Ajustes.

<h2 id="asistente">¿Quién es Undine? ¿Qué modelo usa y qué necesita?</h2>

Undine es la asistente: hablas con ella como te salga, y busca, descarga y maneja Undaload por ti. También sabe buscar en Internet y, si la dejas, usar otras apps de tu Mac. Es opcional.

**La app elige el modelo que mejor va en tu Mac.** [Cuál te toca y cuánto ocupa](instalar.md#undine). Los dos funcionan en tu Mac, y se comprueba su huella al bajarlos:

- **El grande es Qwen4 35B A3B**, en una versión sin censura de [Abiray en Hugging Face](https://huggingface.co/Abiray/Qwen4-35B-A3B-GSQ-RCO-Uncensored-abliterated-GGUF), con licencia Apache 2.0.
- **El pequeño, para los Mac con menos memoria, es Nanbeige4.3 3B**, en una versión sin censura de [barozp en Hugging Face](https://huggingface.co/barozp/Nanbeige4.3-3B-Uncensored-GGUF), con licencia Apache 2.0. Si ahí falta, el mismo archivo se baja de [OSMIA](https://huggingface.co/OSMIA/OSM-IA-Nanbeige4.3-3B-Uncensored-GGUF). Entiende menos y se equivoca más.

Si otro programa de tu Mac ya tiene en marcha un modelo igual de bueno, la app usa ese y no baja el suyo.

**«Sin censura»** quiere decir que no se niega a hablar de un tema. También puede equivocarse, inventarse cosas o decir algo ofensivo. **Los límites no los pone el modelo, los pone la app**: es ella la que hace las cosas, la que pide permiso y la que lleva el filtro de contenido sexual con menores.

**Descargar, parar y seguir lo hace sin preguntar**, y se puede deshacer. Pagar, instalar, mandar algo a otros o borrar para siempre espera tu sí. Con «Encárgate de todo» instala y cambia cosas sin preguntar cada vez, pero pagar, mandar algo a otros, borrar para siempre y dar permisos lo sigue preguntando. Vaciar la Papelera lo pregunta siempre.

**Se acuerda de ti, solo en tu Mac**: tus gustos, tu idioma o lo que ya has visto. En **Ajustes › Privacidad** lo ves, lo corriges, lo borras o lo apagas.

**Habla y hace sonidos.** Se bajan o se apagan en Ajustes, y se calla sola cuando algo suena o estás en una llamada. Su voz y los sonidos llevan [su propia licencia](../crates/undaload-voz/audios/LICENSE).

**Un modelo de fuera** es el de otro ordenador o el de una empresa de Internet. Undaload no trae ninguno: si pones uno en Ajustes, [recibe lo que escribes y lo que Undine lea para contestarte](privacidad.md#lo-que-no-sale).

<h2 id="abrir">¿Abre los juegos? ¿Y si algo no se ha podido analizar?</h2>

Los ordena, y los abre si tú pulsas. Los de ScummVM y los de Windows necesitan un programa aparte: el primero se baja al abrir uno, y para el segundo te pregunta antes. Un juego es un programa más: al abrirlo puede hacer lo mismo que cualquier otro.

Si el antivirus no ha podido con algo, la app lo dice y pregunta antes de abrirlo. Pasa con macOS anterior a 14.8, con archivos de más de 2 GB y con comprimidos con contraseña. De un vídeo grande mira solo que no sea un programa disfrazado. [Qué se mira en cada caso](privacidad.md#sin-antivirus).

<h2 id="compartir">¿Cómo de seguro es mandar algo a alguien o usar la página del móvil?</h2>

**Una invitación** va cifrada de tu Mac al suyo por la red Tor, sin pasar por un servidor nuestro, y ninguno ve la dirección IP del otro. Quien tenga la invitación a una carpeta entra en ella, sea quien sea. La de un solo uso es del primero que empieza a bajar. Compartir una carpeta «con cualquiera» es otra cosa: va por torrent, y la app te lo avisa antes.

**Un enlace**, para quien no tiene Undaload, se abre en cualquier navegador. El archivo va cifrado de tu Mac al suyo, sin pasar por ningún servidor, pero **los dos os veis la dirección IP**. Vale para una persona y un día, y tu Mac tiene que estar encendido. En algunas redes de empresa no conecta, y lo dice antes de empezar. [Quién ayuda a que os encontréis, y qué ve](privacidad.md#enlace).

**La página del móvil** se abre desde la red de tu casa y va cifrada. Si enciendes «También fuera de casa», se entra también por Tor, sin abrir ningún puerto. Un móvil nuevo no ve nada hasta que le dices que sí en el Mac, comprobando que los dos enseñan las mismas cifras.

<h2 id="no-descarga">No descarga, o no conecta con una VPN o en el trabajo</h2>

1. Lee la fila: casi siempre es que nadie lo comparte ahora mismo, y lo dice.
2. Si pasa con todo, abre **Conexión**, abajo a la izquierda. Dice la causa.
3. **Con una VPN elegida en Ajustes**, todo se para si se cae y no sale por otro sitio, salvo lo de la red de tu casa. eD2k se apaga, y los vídeos y las galerías de webs no se bajan. La VPN es la que tú tengas: [Undaload no trae ninguna](privacidad.md#vpn-tor-y-proxy).
4. **En la red de una empresa o un centro** pueden tener cerradas estas redes o cambiar los certificados. Si en casa funciona, es eso, y la app no lo esquiva.

Si sigues igual, [cuéntalo](#contar-un-fallo). No pegues contraseñas, tampoco las de tu VPN o tu proxy, que es el servidor por el que algunas redes obligan a salir.

<h2 id="tras-actualizar">Tras actualizar se ha cerrado, o no veo mis ajustes</h2>

Si una versión nueva no llega a abrirse, vuelve la de antes con tus datos. Si se abre y falla después, no vuelve sola: [baja la anterior](actualizar-y-quitar.md). **No borres** `~/Library/Application Support/Undaload`: ahí están. Sal de la app, ábrela otra vez y, si sigue mal, cuéntalo con la versión de antes y la de ahora.

<h2 id="contar-un-fallo">¿Cómo cuento un fallo sin enseñar lo mío?</h2>

Con el [formulario](https://github.com/SwonDev/Undaload/issues/new?template=1-fallo.yml). Hacen falta la versión, macOS, el chip y los pasos. La app no manda ningún informe sola.

Si te piden el diario, está en `~/Library/Application Support/Undaload/diario.txt`. La app lo escribe tapando direcciones, rutas y lo que va entre comillas. **Aun así, ábrelo con TextEdit, léelo entero y copia solo las líneas de cuando falló.** Antes de enviar algo, mira que no lleve:

- tu nombre, el de tu Mac o el de tus carpetas;
- lo que buscabas o descargabas;
- direcciones IP, contraseñas, *tokens* ni *cookies*.

Los informes que hace macOS (`.ips`) llevan el nombre de tu usuario y más cosas: pega solo el principio y la parte que nombra a Undaload. No mandes nunca un archivo `.db` ni la carpeta entera.

<h2 id="privado">He pegado algo privado en una incidencia</h2>

1. **Si era una contraseña, un *token* o una *cookie*, cámbialo ya**: da por hecho que alguien lo ha leído.
2. Borra el comentario o quita el adjunto. Editar no basta: GitHub guarda lo de antes, y en «edited» se puede borrar esa versión.
3. Si no puedes borrarlo, avisa y se borra desde aquí. Ocultarlo en GitHub solo lo pliega, y cualquiera puede desplegarlo.

<h2 id="cerrada">¿Por qué se ha cerrado mi incidencia? ¿Cuándo se arregla?</h2>

**Por repetida**: se cierra con un enlace a la otra, y ahí se sigue. Si crees que no es la misma, dilo y se abre. **Por falta de datos**: se cierra si nadie contesta a lo que se preguntó, y se abre en cuanto estén. Ninguna se cierra sola por antigüedad.

Esto lo lleva una persona en su tiempo libre. No hay plazos, y por eso no se prometen. Un 👍 en la incidencia ayuda más que otro comentario.

<h2 id="anadir-un-sitio">¿Podéis añadir este sitio?</h2>

Propónlo con el [formulario](https://github.com/SwonDev/Undaload/issues/new?template=3-fuente.yml). **No** se añaden sitios con DRM, de pago o que pidan suscripción, aunque la tengas: habría que saltarse su protección, y eso no lo hace Undaload. Lo demás [está en cómo participar](../.github/CONTRIBUTING.md#lo-que-no-va-a-entrar).

<h2 id="ayudar">¿Puedo traducirla o ayudar?</h2>

Sí. Los textos están en `crates/undaload-idioma/textos`, un `.po` por idioma. Abre antes una incidencia para no hacerlo dos veces, y que la revise alguien que hable el idioma. [Qué cambios se aceptan](../.github/CONTRIBUTING.md#que-se-acepta-de-fuera).

<h2 id="derechos">Tengo derechos sobre algo que se ve aquí, o quiero que se retire algo</h2>

Usa el [formulario de retirada](https://github.com/SwonDev/Undaload/issues/new?template=4-retirada.yml). Si prefieres que no se vea, [escríbelo en privado](https://github.com/SwonDev/Undaload/security/advisories/new). Di qué es, dónde está y qué relación tienes con ello.

- **Una imagen, un texto o código.** Si algo del repositorio es tuyo y no debería estar, dínoslo y lo quitamos. Lo que se ve en las imágenes es de dominio público o tiene licencia abierta, y [está acreditado](media/creditos.md).
- **Tu web.** Si no quieres que Undaload busque en ella, escríbenos: lo miramos y te contestamos.
- **Una obra que está en otra web.** Undaload no guarda ni sirve obras de nadie, así que aquí no hay nada que borrar: hay que pedírselo a la web que la tiene.

También puedes usar el [formulario de GitHub](https://github.com/contact/dmca).
