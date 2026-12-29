//! `tf!`, que `macro_rules!` no puede escribir: hay que mirar dentro del texto para saber qué huecos tiene.

use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as Tokens};
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{Expr, Ident, LitStr, Token};

/// Lo que va tras el texto: `{x}` con su nombre, o por orden.
struct Valor {
    nombre: Option<Ident>,
    que: Expr,
}

impl Parse for Valor {
    fn parse(entrada: ParseStream<'_>) -> syn::Result<Self> {
        let nombre =
            if entrada.peek(Ident) && entrada.peek2(Token![=]) && !entrada.peek2(Token![==]) {
                let nombre = entrada.parse()?;
                entrada.parse::<Token![=]>()?;
                Some(nombre)
            } else {
                None
            };
        Ok(Self {
            nombre,
            que: entrada.parse()?,
        })
    }
}

struct Pedido {
    texto: LitStr,
    valores: Vec<Valor>,
}

impl Parse for Pedido {
    fn parse(entrada: ParseStream<'_>) -> syn::Result<Self> {
        let texto = entrada.parse()?;
        if !entrada.is_empty() {
            entrada.parse::<Token![,]>()?;
        }
        let valores = Punctuated::<Valor, Token![,]>::parse_terminated(entrada)?;
        Ok(Self {
            texto,
            valores: valores.into_iter().collect(),
        })
    }
}

/// Un hueco: cómo se llama y con qué formato (`:.1`, `:02`).
#[derive(Debug, PartialEq, Eq)]
struct Hueco {
    nombre: String,
    formato: String,
}

/// Los huecos de un texto, en orden. `{{` y `}}` son llaves escritas.
fn huecos(texto: &str) -> Result<Vec<Hueco>, String> {
    let mut todos = Vec::new();
    let mut por_orden = 0;
    let mut resto = texto;
    while let Some(i) = resto.find('{') {
        resto = &resto[i + 1..];
        if let Some(tras) = resto.strip_prefix('{') {
            resto = tras;
            continue;
        }
        let fin = resto.find('}').ok_or("falta cerrar una llave")?;
        let (nombre, formato) = match resto[..fin].split_once(':') {
            Some((nombre, formato)) => (nombre.trim(), formato),
            None => (resto[..fin].trim(), ""),
        };
        if formato.contains('$') || formato.contains('*') {
            return Err("el ancho o los decimales van escritos, no en otro valor".to_owned());
        }
        let nombre = if nombre.is_empty() {
            por_orden += 1;
            (por_orden - 1).to_string()
        } else {
            nombre.to_owned()
        };
        todos.push(Hueco {
            nombre,
            formato: formato.to_owned(),
        });
        resto = &resto[fin + 1..];
    }
    Ok(todos)
}

/// Como `format!`, en el idioma de la app: `tf!("Has entrado como {quien}")`.
///
/// En español se expande a ese mismo `format!`. En otro idioma rellena su traducción, que puede llevar los
/// huecos en otro orden: `{quien}` por su nombre y `{0}`, `{1}` los que van por orden.
#[proc_macro]
pub fn tf(entrada: TokenStream) -> TokenStream {
    let pedido = syn::parse_macro_input!(entrada as Pedido);
    expandir(&pedido)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

fn expandir(pedido: &Pedido) -> syn::Result<Tokens> {
    let texto = &pedido.texto;
    let mal = |dicho: &str| syn::Error::new(texto.span(), dicho);
    let huecos = huecos(&texto.value()).map_err(|e| mal(&e))?;
    if huecos.is_empty() {
        return Err(mal("no tiene huecos: usa `t!`"));
    }
    let mut dichos = Vec::new();
    for hueco in &huecos {
        let valor = if let Ok(i) = hueco.nombre.parse::<usize>() {
            let valor = pedido.valores.get(i).ok_or_else(|| mal("falta un valor"))?;
            let que = &valor.que;
            quote!(#que)
        } else if let Some(valor) = pedido
            .valores
            .iter()
            .find(|v| v.nombre.as_ref().is_some_and(|n| *n == hueco.nombre))
        {
            let que = &valor.que;
            quote!(#que)
        } else {
            let suya: Ident = syn::parse_str(&hueco.nombre)
                .map_err(|_| mal("un hueco lleva el nombre de una variable"))?;
            let suya = Ident::new(&suya.to_string(), texto.span());
            quote!(#suya)
        };
        let forma = if hueco.formato.is_empty() {
            "{}".to_owned()
        } else {
            format!("{{:{}}}", hueco.formato)
        };
        let forma = LitStr::new(&forma, Span::call_site());
        let nombre = &hueco.nombre;
        dichos.push(quote!((#nombre, ::std::format!(#forma, #valor))));
    }
    let valores = pedido.valores.iter().map(|v| {
        let que = &v.que;
        match &v.nombre {
            Some(nombre) => quote!(#nombre = #que),
            None => quote!(#que),
        }
    });
    Ok(quote! {
        if ::undaload_idioma::en_espanol() {
            ::std::format!(#texto, #(#valores),*)
        } else {
            ::undaload_idioma::rellenar(#texto, &[#(#dichos),*])
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn de(texto: &str) -> Vec<(String, String)> {
        huecos(texto)
            .expect("bien escrito")
            .into_iter()
            .map(|h| (h.nombre, h.formato))
            .collect()
    }

    #[test]
    fn encuentra_los_huecos_con_su_nombre_y_su_formato() {
        let par = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(
            de("Faltan {n:.1} de {total}"),
            [par("n", ".1"), par("total", "")]
        );
        assert_eq!(de("{} de {}"), [par("0", ""), par("1", "")]);
        assert_eq!(de("{{fijo}} y {uno}"), [par("uno", "")]);
        assert!(huecos("{abierta").is_err());
        assert!(huecos("{n:>ancho$}").is_err());
    }
}
