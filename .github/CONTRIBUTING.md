# Cómo participar

[English](CONTRIBUTING.en.md)

Gracias por mirar. Aquí está lo justo para que tu cambio entre sin vueltas.

<h2 id="que-se-acepta-de-fuera">Qué se acepta de fuera</h2>

Esto lo mantiene una sola persona, que responde de cada línea que llega a tu Mac. Por eso:

| Qué | Cómo |
|---|---|
| Un fallo arreglado, con su prueba | Directamente |
| Una traducción, revisada por alguien que habla el idioma | Avisa antes en una incidencia |
| Una función, una pantalla o un cambio grande | **Se habla antes.** Sin eso se cierra sin revisar, aunque esté bien hecho |
| Dependencias nuevas o cambiadas | **Se habla antes**, con por qué hace falta y su licencia |
| Publicar, firmar, claves, actualización o el filtro de menores | No se aceptan cambios sin haberlos hablado antes con quien mantiene el proyecto |

No se dan permisos para fusionar ni para publicar. Un cambio que descargue o ejecute algo al compilar o al instalar se cierra. Si has usado un asistente para escribirlo, tienes que entenderlo entero y poder explicarlo.

## Antes de escribir código

- **Un fallo**: abre una incidencia con la plantilla. Con los pasos para repetirlo tienes la mitad hecha.
- **Una idea**: cuéntala antes de hacerla, sobre todo si añade una pantalla, una fuente o una dependencia.
- **Un fallo de seguridad**: nunca en una incidencia pública. Mira [SECURITY.md](SECURITY.md).

## Preparar el Mac

```sh
rustup toolchain install 1.101.0 --component clippy --component rustfmt
cargo run -p undaload
```

Al desarrollar, la app solo escucha en este Mac y usa una Papelera propia, para no molestar. La primera compilación tarda bastante y ocupa unos 20 GB.

## Qué se pide a un cambio

1. **`scripts/check.sh` en verde.** Mira formato, licencias, dibujos, avisos de clippy y pruebas. Hace falta `node` y, para los archivos RAR, el 7-Zip que se baja la app al abrirla una vez.
2. **Una prueba por cada cosa nueva.** Si arregla un fallo, una que fallara antes.
3. **Capturas miradas**, si toca la interfaz: en claro y en oscuro, a 1120 y a 390.
   ```sh
   scripts/capturas.sh /tmp/capturas resultados descargas
   ```
4. **Español correcto** en nombres, comentarios y textos. Los comentarios, solo para lo que no se ve en el código.
5. **Palabras de la calle** en la pantalla: «Lo comparten 412», no «412 seeders». Cada error dice qué pasa y qué hacer.

El diseño está en [docs/diseno.md](../docs/diseno.md) y cómo encajan las piezas en [docs/arquitectura.md](../docs/arquitectura.md).

<h2 id="lo-que-no-va-a-entrar">Lo que no va a entrar</h2>

- Desactivar comprobaciones de macOS o pedir a la gente que lo haga.
- Saltarse captchas, DRM, muros de pago, límites o inicios de sesión.
- Sitios dedicados a copias sin permiso.
- Estadísticas de uso, anuncios o cualquier envío de datos de quien la usa.
- Que el asistente ejecute órdenes libres o decida solo lo que hoy se pregunta.
- Nada que afloje el filtro de contenido sexual con menores.
- Dependencias con una licencia que no admita `licencias/about.toml`.

## Una fuente nueva

Cada fuente son tres funciones puras (a qué direcciones se pregunta, qué ruta y cómo se lee la respuesta) en `crates/undaload-sources/src/adaptadores/`. La red la pone la capa común. Hace falta una respuesta de ejemplo en `tests/fixtures` **sin nombres de personas, contenido para adultos ni datos tuyos**, y una prueba con la respuesta normal, la vacía y la rota.

## Commits y cambios

- Un cambio, una idea. Mejor tres pequeños que uno grande.
- El título dice qué cambia para quien la usa: «La fecha ya no pisa el número de versiones».
- Lo firma la persona que lo envía y responde de él.
- Antes de subir capturas o respuestas de red, mira que no lleven nada tuyo: nombres, carpetas, direcciones ni claves.

Al enviar un cambio aceptas que se publique con la [licencia del proyecto](../LICENSE).
