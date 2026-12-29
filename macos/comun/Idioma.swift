// El español escrito en el código es la clave; las traducciones están en `macos/textos/<idioma>.lproj`. Lo que macOS
// enseña por su cuenta (la galería de widgets, Atajos) va en el idioma del Mac; lo que se pinta aquí, en el de la app.

import Foundation

enum Idioma {
    private struct Dejado: Decodable { var idioma: String? }

    /// El que la app dejó escrito con su estado; si aún no lo ha hecho, el del Mac.
    static var actual: String {
        let escrito = (try? Data(contentsOf: Canal.carpeta.appending(path: "estado.json")))
            .flatMap { try? JSONDecoder().decode(Dejado.self, from: $0) }?.idioma
        return escrito ?? Bundle.main.preferredLocalizations.first ?? "es"
    }

    static var region: Locale { Locale(identifier: actual) }
}

/// Una frase en el idioma de la app. Sin traducción sale el español.
func dicho(_ frase: String, _ valores: any CVarArg...) -> String {
    let suyo = Bundle.main.path(forResource: Idioma.actual, ofType: "lproj").flatMap(Bundle.init(path:))
    let molde = suyo?.localizedString(forKey: frase, value: frase, table: nil) ?? frase
    return valores.isEmpty ? molde : String(format: molde, locale: Idioma.region, arguments: valores)
}
