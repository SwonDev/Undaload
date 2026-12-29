# Procedencia

Copia de `crates/rune-text-fonts` de [Rune](https://github.com/anomalyco/rune), revisión `68b2e59de73913f1327ccfebf375791edd8eaef1`, la misma que usa el resto de la app. Licencia MIT (`LICENSE`); las letras de `assets/`, OFL-1.1 (`assets/*-LICENSE.txt`).

Sus dependencias de Rune se toman por git de esa misma revisión, sin cambios: en la app sigue habiendo una sola Rune.

## Por qué hay una copia

Rune deja en el disco las letras del sistema y macOS trae a memoria solo los trozos que hacen falta. En macOS 27 la china, `PingFangUI.ttc`, está en una carpeta que Rune no tiene en su lista, y la leía entera: 61 MB desde el primer «中文», y Ajustes lo lleva en el selector de idioma.

## Cambios

| Archivo | Cambio |
|---|---|
| `src/fonts/system_fonts/mmap.rs` | `is_immutable_apple_font_path` admite también `/System/Library/PrivateFrameworks/FontServices.framework`. Está en el mismo volumen sellado y de solo lectura que `/System/Library/Fonts` |
| `Cargo.toml` | Lo que heredaba del proyecto de Rune, escrito aquí |
| `assets/web`, `*.mjs` | Quitados: solo los usan la versión web y las pruebas de Rune, que aquí no se compilan. Ya buscaban archivos de fuera de esta carpeta |

## Cuándo se quita

En cuanto la revisión de Rune que use la app deje esa letra en el disco. Hasta el 27-12-2026, `4f840430`, no lo hace.

Al subir Rune, mira `is_immutable_apple_font_path`. Si ya la admite, borra esta carpeta y su línea en `[patch]` del `Cargo.toml` de la app. Si no, se vuelve a copiar de la revisión nueva: con dos distintas, `[patch]` metería la vieja. La prueba `la_letra_china_del_sistema_se_queda_en_el_disco` dice si sigue bien.
