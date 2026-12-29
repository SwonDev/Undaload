# 001. aMule va como programa aparte, no reescrito

[English](001-amule-aparte.en.md)

Aceptada en diciembre de 2026.

**El problema.** Se quiere eD2k y Kad dentro de Undaload, sin que nadie tenga que abrir otro programa. No hay en Rust una biblioteca mantenida que comparta, busque y puntúe como aMule.

**Qué se decidió.** Undaload instala, comprueba, configura, arranca, vigila y apaga `amuled` y `amuleapi`. Todo lo que se ve es de Undaload. No se abre ninguna ventana de aMule ni se tocan los datos del que ya tenga la persona; solo se leen sus dos puertos para no chocar con él.

**Por qué no reescribirlo.** Serían varios protocolos con años de casos raros, con más riesgo de seguridad y de bloqueos en la red, para que se viera lo mismo.

**Lo que cuesta.** 60 MB de descarga la primera vez y unos 50 MB de memoria en reposo. macOS pide permiso de red para `amuled` por separado, y la app lo detecta y lo explica.

Si aparece una biblioteca madura con licencia compatible, se vuelve a mirar.
