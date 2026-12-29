# Actualizar y quitar

[English](actualizar-y-quitar.en.md)

## Se actualiza sola

Una vez al día mira en GitHub si hay otra versión. Si la hay, la baja, comprueba la firma del paquete y la de la app, que tienen que ser las de este proyecto (no son de Apple), la prueba con una copia de tus datos y la instala cuando cierras la app. No pregunta ni interrumpe.

- **Si la nueva no llega a abrirse, se cuelga o se cierra nada más empezar**, vuelve la de antes con tus datos como estaban, y te lo dice.
- **Si falla más tarde, o ya no queda copia de la de antes, no vuelve sola.** [Baja la anterior de Versiones](#volver-a-una-versión-anterior): tus datos no se tocan.
- **Si la firma no cuadra, la descarga se corta, no cabe en el disco o no hay red**, no se toca nada. En Ajustes pone qué ha pasado.
- **Nunca pone una versión más vieja** que la que tienes, salvo la de antes si la nueva no arranca. [Hasta dónde llega esto](../.github/SECURITY.md#hasta-dónde-llega-la-actualización).

En **Ajustes** puedes mirar ahora, estrenar la que esté lista o apagarlo. Eso apaga lo de la app: los programas que usa, como el antivirus, se siguen poniendo al día solos. Apagado, las versiones nuevas se bajan a mano de [aquí](https://github.com/SwonDev/Undaload/releases/latest): arrastra la nueva a Aplicaciones y sustituye la otra. Tus datos no se tocan.

Si la abres desde el `.dmg` no puede actualizarse: hay que llevarla a Aplicaciones.

## Volver a una versión anterior

Todas siguen en [Versiones](https://github.com/SwonDev/Undaload/releases). Antes, haz una copia en **Ajustes › Copia para otro Mac**: una versión vieja puede no entender los datos de una nueva, y en ese caso no los abre. Apaga las actualizaciones o volverá a la última.

## Quitarla

En **Ajustes › Desinstalar Undaload**. Manda a la Papelera la app, sus datos, los programas que bajó y el modelo del asistente, y al vaciarla recuperas ese espacio. Las claves del Llavero se borran, y esas no vuelven. **Lo que has descargado se queda** en `~/Downloads/Undaload`.

Si ya la has tirado a la Papelera a mano, queda esto:

| Qué | Dónde |
|---|---|
| Datos, programas que usa y modelo del asistente | `~/Library/Application Support/Undaload` |
| Claves, si guardaste alguna | Acceso a Llaveros, busca `es.undaload.app` |
| Lo que has descargado | `~/Downloads/Undaload` |
