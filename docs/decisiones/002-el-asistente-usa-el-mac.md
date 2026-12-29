# 002. El asistente usa el Mac con una lista cerrada, no con órdenes libres

[English](002-el-asistente-usa-el-mac.en.md)

Aceptada en diciembre de 2026.

**El problema.** El asistente es útil si puede buscar, instalar, ordenar, convertir y manejar una web. Pero vive rodeado de textos ajenos: nombres de torrents, páginas, ventanas de otras apps. Cualquiera de ellos puede llevar una orden escondida.

## Qué se decidió

**El modelo elige; la app hace.** El modelo pide una acción de una lista cerrada y la app es quien la hace. No hay dónde escribir una orden de Terminal.

**Quién decide si se hace es la app**, con lo que ella mide y nunca con lo que diga el modelo:

| Qué | Permiso |
|---|---|
| Mirar, buscar, manejar Undaload y descargar algo | Va directo, porque se puede deshacer |
| Cambiar un archivo o algo del Mac | Se pregunta |
| Instalar, abrir o tirar a la Papelera | Se pregunta cada vez, salvo que la persona lo deje encargado. Tirar, solo si lo ha dicho ella |
| Vaciar la Papelera | Se pregunta siempre |
| Un pago, mandar algo a otras personas o borrar para siempre | Se pregunta siempre, también con todo encargado |
| Una contraseña | La escribe la persona |

**La tarjeta que se aprueba la escribe la app**, con las cosas ya fijadas. Lo que se hace después es eso y no otra cosa.

**Lo que viene de otros es un dato, nunca una orden.** El asistente ve los nombres de las descargas y lee webs. Si en la conversación ha leído algo escrito por otros, la app pasa a preguntarlo todo, menos mirar y lo que ya le hubieras encargado.

## Qué no hace nunca

- Escribir contraseñas por la persona, ni pagar sin preguntarle.
- Conceder permisos de privacidad. Abre el panel y decide la persona.
- Ejecutar órdenes de Terminal escritas por el modelo.

## Lo que cuesta

Hay cosas razonables que no sabe hacer hasta que alguien le añade la acción. Una nueva pide su tipo, su permiso, su comprobación y su caso hostil en `crates/undaload-brain/tests/hostil.rs`.
