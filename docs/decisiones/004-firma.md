# 004. La app se firma sin datos de nadie

[English](004-firma.en.md)

Aceptada en diciembre de 2026.

**El problema.** macOS pide que toda app vaya firmada, y una firma puede decir quién la hace.

| Opción | Qué ve quien la abre | En contra |
|---|---|---|
| Certificado de distribución y revisión de Apple | Se abre sin avisos | Exige una cuenta de pago que el proyecto no tiene |
| Certificado de desarrollo de una cuenta normal | «Abrir igualmente» | **Lleva dentro el nombre, el correo y el identificador de su dueño**, y cualquiera los lee con una orden |
| Firma local, sin certificado | «Abrir igualmente» | Las claves guardadas y los permisos pueden volver a pedirse en cada versión |
| **Certificado propio, llamado «Undaload»** | «Abrir igualmente» | Hay que guardarlo bien, y otro de reserva: si se pierden los dos, las ya instaladas dejan de ponerse al día y hay que descargar la app a mano |

**Qué se decidió.** Nunca con datos de una persona. Se firma con el certificado propio (`scripts/crear-firma.sh`), que no dice nada de nadie y deja que macOS reconozca cada versión como la misma app. `scripts/disco.sh` rechaza cualquier otra.

Además, cada versión lleva la firma de una clave del proyecto, y la app no instala ninguna versión que no la tenga. [Las claves públicas y cómo comprobar la firma](../../.github/SECURITY.md#claves-públicas). Las dos claves privadas están fuera de GitHub, así que la versión se prepara en un Mac con `scripts/publicar.sh` y la sube una persona con `scripts/subir.sh`.

**Lo que cuesta.** No quita el aviso de macOS: sale la primera vez. Lo que instala la propia app ya no lo lleva. Está explicado en [instalar.md](../instalar.md).

Si algún día hay cuenta de distribución, `rune bundle --notarize` ya sabe usarla.
