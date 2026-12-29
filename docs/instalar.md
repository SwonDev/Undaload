# Instalar Undaload

[English](instalar.en.md)

Hace falta un Mac con Apple Silicon (M1 o posterior) y macOS 13 o posterior. Algunas cosas piden más: [qué necesita cada una](#qué-necesita-cada-cosa).

1. **Descarga** `Undaload.dmg` de la [última versión](https://github.com/SwonDev/Undaload/releases/latest), ábrelo y arrastra Undaload a Aplicaciones.
2. **Ábrela.** macOS dirá que Apple no puede comprobar si contiene software malicioso. Pulsa **Aceptar**. El botón azul no: es «Trasladar a la Papelera».
3. **Permítela.** En **Ajustes del Sistema › Privacidad y seguridad**, baja hasta «Seguridad» y pulsa **Abrir igualmente**. El botón está ahí más o menos una hora desde que has intentado abrirla. macOS vuelve a preguntar: pulsa otra vez **Abrir igualmente**, no el botón azul ni «Aceptar», que la dejan sin abrir. Después pide la contraseña del Mac.

<picture><source media="(prefers-color-scheme: dark)" srcset="media/instalar-aceptar-oscuro.webp"><img alt="Paso 2. El aviso de macOS dice que no se ha abierto Undaload. De los dos botones, Trasladar a la Papelera no: el bueno es Aceptar" src="media/instalar-aceptar-claro.webp" width="418" align="top"></picture><picture><source media="(prefers-color-scheme: dark)" srcset="media/instalar-abrir-oscuro.webp"><img alt="Paso 3. En Privacidad y seguridad, debajo de Seguridad, pone que se ha bloqueado Undaload. El botón es Abrir igualmente" src="media/instalar-abrir-claro.webp" width="418" align="top"></picture>

Los dibujos son de macOS 27, y el segundo cuadro no sale en ellos; en macOS 15 y 26 los pasos son los mismos. En macOS 13 y 14, pulsa la app con la tecla Control, elige **Abrir** y vuelve a pulsar **Abrir**.

Lo que descargas se guarda en `Descargas/Undaload`. Con tu primer torrent, macOS pedirá permiso para la red local, y Undaload te dice justo antes para qué es. Preguntará además por los avisos y, si usas eD2k, por **«amuled»**: es el programa que usa Undaload para eD2k, y sin ese permiso va más lento.

Solo hay que hacerlo una vez. Las versiones siguientes [las instala la propia app](actualizar-y-quitar.md).

## Por qué avisa macOS

Apple comprueba las apps de quien paga su programa de desarrolladores, y este proyecto no lo paga. El aviso quiere decir que **Apple no la ha mirado**. No quiere decir que haya encontrado algo malo, ni tampoco que la dé por buena: la decisión es tuya, y por eso el código está aquí entero.

No hace falta desactivar ninguna protección del Mac ni pegar órdenes en Terminal. Si una guía te lo pide, no es la nuestra. El único sitio de descarga es este repositorio.

Apple lo explica en [su página](https://support.apple.com/es-es/102445). En un Mac del trabajo o de un centro, quien lo administra puede haber quitado el botón.

## Comprobar lo que has bajado

Cada versión lleva la huella de sus archivos en `SHA256SUMS`. Con los dos archivos en Descargas:

```sh
cd ~/Downloads && shasum -a 256 -c SHA256SUMS --ignore-missing
```

Tiene que decir `Undaload.dmg: OK`. Eso prueba que la descarga no se ha estropeado ni la ha cambiado alguien por el camino. No prueba más: la huella está en la misma página que el archivo. Para saber que la app la hemos firmado nosotros, [comprueba su firma](../.github/SECURITY.md#claves-públicas).

## Si algo no va

| Lo que ves | Qué hacer |
|---|---|
| «Está dañada y no se puede abrir» | La descarga llegó mal. Bórrala, bájala otra vez de aquí y comprueba la huella |
| No sale «Abrir igualmente» | Intenta abrir Undaload y vuelve a mirar enseguida: el botón aparece después del intento |
| «Para ponerse al día tiene que estar en Aplicaciones» | La has abierto desde el `.dmg`. Arrástrala a Aplicaciones y ábrela desde allí |

## Qué necesita cada cosa

| Para | Chip | macOS | Si no lo tienes |
|---|---|---|---|
| Buscar, descargar, compartir y leer | M1 o posterior | 13 | No se abre |
| Ver vídeos dentro de la app | M1 o posterior | 14 | Se abren con otra app |
| El antivirus | M1 o posterior | 14.8 | [Qué pasa sin él](privacidad.md#sin-antivirus) |
| Hablar con Undine | M1 o posterior | 13.3 | Lo demás funciona igual |

<h2 id="undine">Qué modelo lleva Undine en tu Mac</h2>

| Tu Mac | Undine lleva | Se descargan |
|---|---|---|
| 8 GB de memoria | El modelo pequeño | 2,6 GB |
| 16 GB, con M1 o M2 | El pequeño o, si la app mide que tu Mac puede con él, el grande en su versión ligera | 2,6 o 25 GB |
| 16 o 18 GB, con M3 o posterior y macOS 26.4 | El grande, en su versión ligera | Unos 26 GB |
| 24 GB o más | El grande | Entre 25 y 29 GB |

La app mira tu Mac, elige uno y lo baja sola al cerrar la bienvenida. Con «Dejarlo para luego» no sigue. Al terminar lo prueba, y si va lento o no cabe, se queda con uno más ligero. Con 16 o 18 GB y un macOS anterior al 26.4 llevas el pequeño, y basta con actualizar para tener el grande.

El pequeño entiende menos y se equivoca más. Lo hemos medido en un Mac de 24 GB dejándole la memoria de uno de 8, no en uno de 8 de verdad. Si en casa tienes otro ordenador con más memoria, en Ajustes puedes poner su modelo. [Cuáles son](preguntas.md#asistente).

## Compatibilidad

- **macOS 13 vale, pero Apple ya no lo arregla.** Su último parche de seguridad es de agosto de 2025. Te recomendamos uno que los siga recibiendo: hoy, macOS 14.8 o posterior, que además es el que pide el antivirus.
- **En macOS 27.3 cambia de nombre un permiso**, el que hace falta para que el asistente maneje otras apps. Undaload está preparada para el cambio y te dice cómo se llama en tu Mac, pero **no la hemos probado en 27.3**: lo último probado es la 27.2.1. Lo demás no usa ese permiso. Si algo no va, [cuéntalo](preguntas.md#contar-un-fallo).

## Cuánto ocupa

- **La primera vez** baja unos 750 MB de programas que usa por dentro, que ocupan 950 MB: eD2k, el antivirus, el reproductor de vídeo y lo que ordena por significado. La bienvenida lo dice antes de empezar.
- **El modelo de Undine va aparte**: de 25 a 29 GB, o 2,6 en los Mac con menos memoria, y pide además 10 GB libres. Se baja solo después de lo anterior; si no lo quieres, pulsa «Dejarlo para luego». [Cuál le toca al tuyo](#undine).
- **Alguna cosa más, solo si la usas**, como lo que hace falta para bajar vídeos de webs. [La lista entera, con sus direcciones](privacidad.md#lo-que-se-descarga).
