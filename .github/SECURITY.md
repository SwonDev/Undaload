# Seguridad

## Avisar de un fallo

**En privado**: [ábrelo aquí](https://github.com/SwonDev/Undaload/security/advisories/new), o en la pestaña **Security** › **Report a vulnerability**. Solo lo ve quien mantiene el proyecto. No abras una incidencia pública ni lo cuentes en otro sitio hasta que haya arreglo.

Cuenta qué se consigue, los pasos y en qué versión. Si hace falta un archivo o un torrent para verlo, explica cómo se hace en lugar de adjuntar algo peligroso.

Qué puedes esperar: que alguien lo lea y te conteste. Esto lo mantiene una persona en su tiempo libre, así que no hay plazo; si en dos semanas no sabes nada, insiste. Tu nombre sale en las notas de la versión solo si quieres.

**¿Ya lo has contado en público?** Mándanos los pasos por aquí y quítalos de la incidencia. Editarla no basta, porque GitHub guarda lo de antes: abre «edited», elige la versión que los lleva y bórrala. Si no puedes, dilo y se borra desde aquí. Quien ya los haya leído, los tiene. Se te reconoce igual.

**Un listado de una herramienta no basta.** Hace falta haberlo comprobado: qué se consigue y cómo se repite en la última versión. Sin eso se cierra.

[In English, below](#in-english).

## Pedir que se retire algo

Si algo del repositorio es tuyo y no debería estar, dínoslo y lo quitamos. Si no quieres que Undaload busque en tu web, escríbenos: lo miramos y te contestamos. Usa el [formulario de retirada](https://github.com/SwonDev/Undaload/issues/new?template=4-retirada.yml) o escríbelo [en privado](https://github.com/SwonDev/Undaload/security/advisories/new). [Más, en Preguntas](../docs/preguntas.md#derechos).

## Qué versiones se arreglan

La última publicada. Quien tiene la app la recibe sola.

## Qué nos interesa más

- Que un torrent, un vídeo, un enlace o una web consigan ejecutar algo, salir de la caja de arena o leer archivos de la persona.
- Que se escriba o se borre fuera de las carpetas de descarga.
- Que se llegue a equipos de la red de casa desde una dirección de fuera.
- Que algo salga por fuera de la VPN elegida, o de la búsqueda privada sin haberlo avisado antes.
- Que el asistente haga sin el sí de la persona algo que tenía que preguntar, o que un texto ajeno le dé órdenes.
- Que se dé por limpio algo que no se ha analizado.
- Que una versión que no haya firmado este proyecto llegue a instalarse sola.
- Que se cuele algo por el filtro de contenido sexual con menores. Cuenta la forma general, sin pegar títulos ni enlaces.

## Qué no es un fallo

- Que en BitTorrent y eD2k se vea la dirección IP de quien comparte. Esas redes funcionan así.
- Que macOS avise al abrir la app. No tiene la revisión de Apple y [aquí se explica](../docs/instalar.md).
- Que un antivirus no detecte una muestra nueva.

## Hasta dónde llega la actualización

Ninguna versión de Undaload entra por Internet sin nuestra firma: el paquete va firmado con nuestra clave y la app, con nuestro certificado, y se comprueban los dos. Los programas de otros que baja la app no los firmamos nosotros: [esto es lo que se comprueba en cada uno](../docs/privacidad.md#lo-que-se-descarga).

Si en tu Mac ya hay un programa malo funcionando con tu cuenta, puede intentar cambiar él mismo cualquier app de Aplicaciones, también esta. Contra eso Undaload no puede defenderse del todo. Lo que sí hace es no ponérselo fácil ni prestarle los permisos que le has dado. Un programa así todavía podría:

- **Colar su copia en el momento justo.** Tendría que cambiar la versión nueva mientras se está poniendo y, además, cerrar Undaload a la fuerza antes de que compruebe lo que ha quedado puesto.
- **Hacer que vuelva la versión anterior**, si falsifica lo que Undaload apunta. Es una versión nuestra, pero más vieja.

Cuéntanoslo si consigues cualquiera de estas cosas sin tener ya un programa funcionando en el Mac, o si consigues que Undaload haga por ti algo que tu programa no podría hacer solo.

## Hasta dónde llegan las cajas de arena

Los programas que abren archivos de Internet (vídeos, imágenes, PDF, comprimidos, el antivirus) van encerrados, cada uno en su caja. Si un archivo preparado consigue romper uno, desde ahí no puede leer tus otros archivos ni el Llavero, usar el micrófono o la cámara, ver las ventanas de otras apps ni manejarlas. Tampoco si a Undaload sí le has dado permiso para hacerlo.

Esto es lo que queda fuera:

- **Tor y los torrents no van en una caja.** Funcionan dentro de Undaload, en el mismo proceso, igual que todo lo que la app lee ella misma de Internet: un fallo en ese código afectaría a la app entera. Está decidido así para esta versión. Están escritos en Rust, un lenguaje que evita la mayoría de los fallos con los que se suele entrar en un programa, pero no todos.
- **Un juego de Windows necesita su ventana.** Puede saber cuántas ventanas tienes abiertas y dónde están, pero no qué hay en ellas ni cómo se llaman.
- **El programa con el que Undine maneja otras apps** usa el permiso de Accesibilidad que le des a Undaload, porque es su trabajo. No se instala hasta que lo enciendes.

## Claves públicas

La app comprueba sola cada versión nueva con estas claves, que lleva dentro. Sirven para que lo compruebes tú también.

| Para | Principal | De reserva |
|---|---|---|
| El certificado que firma la app, por su huella SHA-1 | `B879202363C45D5EEAA3819CAE16107608460073` | `08F21394E857146D6D0F0F05FD211149B69DF3A5` |
| Las versiones de la app (Ed25519) | `af2448e5b1e675991e2102b8119ec47fa018f11602090eb3159310538c250731` | `5a9dfa4a412f968177020b23eb4210401b361d4221fd5af3b6ba7ab1e3402314` |
| La lista de programas que usa (Ed25519) | `68b84b2ddf252dd72f398beff89aced8ca880d93697019344f50cb0a8f014b87` | `87255e9d9370cfb4979e805e12e4c910cc49b38112bec1fa875a7a66fa7e87f2` |

Con la app en Aplicaciones, esto mira que la haya firmado uno de los dos certificados y que nadie la haya tocado después:

```sh
codesign --verify --strict --deep -R='certificate leaf = H"B879202363C45D5EEAA3819CAE16107608460073" or certificate leaf = H"08F21394E857146D6D0F0F05FD211149B69DF3A5"' /Applications/Undaload.app && echo Bien
```

Tiene que decir `Bien`. El certificado lo hemos hecho nosotros y no lo avala Apple: prueba que dos versiones vienen de las mismas manos, no de quién son. Y si alguien entrara en esta cuenta de GitHub, podría cambiar también esta página; compara las claves con las de una copia antigua, o con las que hay en el código de una versión que ya tuvieras.

## Con qué se defiende

Está contado en [docs/privacidad.md](../docs/privacidad.md) y, con detalle, en [docs/arquitectura.md](../docs/arquitectura.md): direcciones comprobadas antes de conectar, cajas de arena para lo que abre archivos de Internet, análisis antes de abrir, claves en el Llavero y un asistente que solo tiene las herramientas que le da la app, que es quien decide qué se pregunta antes.

# In English

## Report a problem

**In private**: [open it here](https://github.com/SwonDev/Undaload/security/advisories/new), or in the **Security** tab › **Report a vulnerability**. Only the maintainer sees it. Don't open a public issue or talk about it elsewhere until there's a fix.

Tell us what an attacker gets, the steps and which version. If a file or a torrent is needed to see it, explain how to make it instead of attaching something dangerous.

What to expect: someone will read it and answer you. One person maintains this in their free time, so there is no deadline; if you've heard nothing in two weeks, ask again. Your name goes in the release notes only if you want it to.

**Already told people in public?** Send us the steps here and take them out of the issue. Editing isn't enough, because GitHub keeps the earlier text: open “edited”, pick the revision that has them and delete it. If you can't, tell us and we'll delete it from here. Anyone who has already read them has them. You're credited just the same.

**Tool output alone is not enough.** You need to have checked it: what you get and how to repeat it on the latest version. Otherwise it's closed.

### Ask for something to be taken down

If something in the repository is yours and shouldn't be there, tell us and we'll remove it. If you don't want Undaload to search your website, write to us: we'll look into it and answer you. Use the [takedown form](https://github.com/SwonDev/Undaload/issues/new?template=4-retirada.yml) or write [in private](https://github.com/SwonDev/Undaload/security/advisories/new). [More in Questions](../docs/preguntas.en.md#rights).

### Which versions get fixed

The latest one published. Whoever has the app gets it automatically.

### What interests us most

- A torrent, a video, a link or a website getting to run something, escape the sandbox or read the person's files.
- Anything being written or deleted outside the download folders.
- Reaching devices on the home network from an outside address.
- Anything going out without using the chosen VPN, or outside private search without warning first.
- The assistant doing something it should have asked about without the person's OK, or someone else's text giving it orders.
- Something being called clean when it wasn't scanned.
- A version this project didn't sign getting installed by itself.
- Something getting past the filter for sexual content involving minors. Describe it in general, without pasting titles or links.

### What isn't a bug

- The IP address of whoever shares being visible on BitTorrent and eD2k. That's how those networks work.
- macOS warning you when you open the app. Apple hasn't checked it, and [here's why](../docs/instalar.en.md).
- An antivirus not catching a new sample.

### How far updates go

No version of Undaload gets in from the Internet without our signature: the package is signed with our key and the app with our certificate, and both are checked. We don't sign the other people's programs the app downloads: [this is what's checked for each one](../docs/privacidad.en.md#what-gets-downloaded).

If your Mac already has a malicious program running under your account, that program can try to replace any app in Applications by itself, this one included. Undaload can't fully defend against that. What it does is avoid making it easier and never lend it the permissions you gave Undaload. Such a program could still:

- **Slip its own copy in at the right moment.** It would have to swap the new version while it's being put in place and also force Undaload to quit before it checks what ended up there.
- **Bring back the previous version**, by forging what Undaload writes down. It's one of ours, just older.

Tell us if you manage any of this without already having a program running on the Mac, or if you get Undaload to do something for you that your program couldn't do on its own.

### How far the sandboxes go

The programs that open files from the Internet (videos, images, PDFs, archives, the antivirus) are locked up, each in its own sandbox. If a crafted file manages to break one, from there it can't read your other files or the Keychain, use the microphone or the camera, see other apps' windows or control them. Not even if you've allowed Undaload to do so.

This is what's left outside:

- **Tor and torrents don't run in a sandbox.** They run inside Undaload, in the same process, like everything else the app reads from the Internet by itself: a bug in that code would affect the whole app. That's a decision for this version. They're written in Rust, a language that prevents most of the bugs people use to break into a program, but not all of them.
- **A Windows game needs its window.** It can tell how many windows you have open and where they are, but not what's in them or what they're called.
- **The program Undine uses to control other apps** relies on the Accessibility permission you give Undaload, because that's its job. It isn't installed until you turn it on.

### Public keys

The app checks every new version by itself with these keys, which it carries inside. They are here so you can check too.

| For | Main | Spare |
|---|---|---|
| The certificate that signs the app, by its SHA-1 fingerprint | `B879202363C45D5EEAA3819CAE16107608460073` | `08F21394E857146D6D0F0F05FD211149B69DF3A5` |
| Versions of the app (Ed25519) | `af2448e5b1e675991e2102b8119ec47fa018f11602090eb3159310538c250731` | `5a9dfa4a412f968177020b23eb4210401b361d4221fd5af3b6ba7ab1e3402314` |
| The list of programs it uses (Ed25519) | `68b84b2ddf252dd72f398beff89aced8ca880d93697019344f50cb0a8f014b87` | `87255e9d9370cfb4979e805e12e4c910cc49b38112bec1fa875a7a66fa7e87f2` |

With the app in Applications, this checks that one of the two certificates signed it and that nobody has touched it since:

```sh
codesign --verify --strict --deep -R='certificate leaf = H"B879202363C45D5EEAA3819CAE16107608460073" or certificate leaf = H"08F21394E857146D6D0F0F05FD211149B69DF3A5"' /Applications/Undaload.app && echo Good
```

It should say `Good`. We made the certificate ourselves and Apple doesn’t vouch for it: it proves that two versions come from the same hands, not whose hands they are. And if someone broke into this GitHub account, they could change this page too; compare the keys with an old copy, or with the ones in the code of a version you already had.

### How it defends itself

It's in [docs/privacidad.en.md](../docs/privacidad.en.md) and, in detail, in [docs/arquitectura.md](../docs/arquitectura.md) (in Spanish): addresses checked before connecting, sandboxes for whatever opens files from the Internet, scanning before opening, keys in the Keychain, and an assistant that only has the tools the app gives it, with the app deciding what needs a yes first.
