# Windows, Linux y Mac con Intel

[English](otros-sistemas.en.md)

Undaload solo sale para Mac con Apple Silicon. La interfaz ya podría pintarse en otros sistemas, porque Rune funciona en ellos; lo que falta es lo de alrededor.

| Pieza | Hoy, en macOS | Qué haría falta |
|---|---|---|
| Encerrar lo peligroso | `sandbox-exec` | AppContainer en Windows; bubblewrap o Landlock en Linux |
| Ver vídeos | libmpv sobre `IOSurface` | Compartir la imagen con Direct3D o DMA-BUF |
| Tele | AirPlay y la reproducción nativa de macOS | Otro protocolo que compruebe con quién habla |
| Instalar los programas que bajas | `.dmg`, `.pkg` y lo que macOS dice de quien los firma | Otra forma de saber de quién es cada uno |
| Claves | Llavero | Credenciales de Windows; Secret Service en Linux |
| Marca de «viene de Internet» | Cuarentena de macOS | Zone.Identifier en Windows; en Linux no existe |
| Asistente | Metal | Vulkan o CUDA con llama.cpp |
| Antivirus, aMule, yt-dlp y FFmpeg | Lo que publica cada proyecto para macOS | Elegir y fijar los de cada sistema |

**Sin caja de arena no se publica.** Es la condición para que salga en otro sitio.

**Mac con Intel.** El código distingue la arquitectura y tiene fijados los paquetes, pero el asistente no funciona en ellos y no se ha probado en ninguno.

¿Quieres empezar por una pieza? Cuéntalo en una incidencia.
