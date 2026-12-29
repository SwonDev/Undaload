//! Cómo se dibuja lo que escribe el modelo. El texto se guarda como lo ha escrito.

use rune::Span;

/// Lo que ha escrito, para dibujarlo: sin las marcas de `*cursiva*` y `**negrita**`, y dónde van. Todo lo demás, letra por letra.
/// «M*A*S*H» y «2 * 3» no llevan ninguna.
#[must_use]
pub fn dibujado(texto: &str) -> (String, Vec<Span>) {
    let (mut limpio, mut tramos, mut resto) =
        (String::with_capacity(texto.len()), Vec::new(), texto);
    while let Some(aqui) = resto.find('*') {
        let marca = if resto[aqui..].starts_with("**") {
            "**"
        } else {
            "*"
        };
        limpio.push_str(&resto[..aqui]);
        let detras = &resto[aqui + marca.len()..];
        let empieza = !limpio.ends_with(char::is_alphanumeric)
            && detras.starts_with(|c: char| !c.is_whitespace() && c != '*');
        let acaba = detras.match_indices(marca).map(|(n, _)| n).find(|n| {
            !detras[..*n].ends_with(char::is_whitespace)
                && !detras[n + marca.len()..].starts_with(char::is_alphanumeric)
        });
        match acaba.filter(|n| empieza && *n > 0 && !detras[..*n].contains('\n')) {
            Some(n) => {
                let desde = limpio.len();
                limpio.push_str(&detras[..n]);
                let mut tramo = Span::new(desde, limpio.len());
                if marca == "**" {
                    tramo.weight = Some(680.0);
                } else {
                    tramo.italic = true;
                }
                tramos.push(tramo);
                resto = &detras[n + marca.len()..];
            }
            None => {
                limpio.push_str(marca);
                resto = detras;
            }
        }
    }
    limpio.push_str(resto);
    (limpio, tramos)
}
