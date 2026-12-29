//! Las palabras que pone el propio Rune (menús, botones de sistema y nombres para lectores de
//! pantalla), en el idioma de la app. Los términos de menú son los de macOS.

use rune::Label;
use undaload_idioma::{Idioma, actual, con};

/// Pasa Rune al idioma de la app: antes de crearla y cada vez que cambia.
pub fn poner() {
    let idioma = actual();
    rune::labels::set_locale(match idioma {
        Idioma::Espanol | Idioma::Marcas => "es-ES",
        otro => otro.id(),
    });
    // Elige las letras y los cortes de línea del chino simplificado. En los demás no hace falta, y ponerlo
    // cambiaría el dibujo de siempre.
    rune::text::set_language((idioma == Idioma::Chino).then(|| idioma.id()));
    rune::set_labels(palabra);
}

fn palabra(etiqueta: Label<'_>) -> Option<String> {
    let fija = match etiqueta {
        Label::Cut => t!("Cortar"),
        Label::Copy => t!("Copiar"),
        Label::Paste => t!("Pegar"),
        Label::SelectAll => t!("Seleccionar todo"),
        Label::Undo => t!("Deshacer"),
        Label::Redo => t!("Rehacer"),
        Label::LearnSpelling => t!("Aprender ortografía"),
        Label::NoGuesses => t!("No hay sugerencias"),
        Label::Spellcheck => t!("Revisar ortografía"),
        Label::SpellcheckLanguages => t!("Idiomas de la revisión"),
        Label::Menu("Edit") => t!("Edición"),
        Label::Menu("Window") => t!("Ventana"),
        Label::Menu("File") => t!("Archivo"),
        Label::Menu("View") => t!("Visualización"),
        Label::Menu("Help") => t!("Ayuda"),
        // Los propios se nombran como se escriben aquí.
        Label::Menu("Reproducción") => t!("Reproducción"),
        Label::Menu("Descargas") => t!("Descargas"),
        Label::Minimize => t!("Minimizar"),
        Label::Maximize => t!("Maximizar"),
        Label::Restore => t!("Restaurar"),
        Label::Zoom => t!("Zoom"),
        Label::Close => t!("Cerrar"),
        Label::BringAllToFront => t!("Traer todo al frente"),
        Label::StartDictation => t!("Iniciar dictado…"),
        Label::EmojiAndSymbols => t!("Emojis y símbolos"),
        Label::SpellingAndGrammar => t!("Ortografía y gramática"),
        Label::CheckSpellingWhileTyping => t!("Comprobar ortografía mientras escribo"),
        Label::Substitutions => t!("Sustituciones"),
        Label::SmartQuotes => t!("Comillas tipográficas"),
        Label::SmartDashes => t!("Guiones inteligentes"),
        Label::TextReplacement => t!("Reemplazo de texto"),
        Label::Services => t!("Servicios"),
        Label::HideOthers => t!("Ocultar otros"),
        Label::ShowAll => t!("Mostrar todo"),
        Label::OpenLink => t!("Abrir enlace"),
        Label::CopyLink => t!("Copiar enlace"),
        Label::SaveImageAs => t!("Guardar imagen como…"),
        Label::CopyImage => t!("Copiar imagen"),
        Label::CopyImageAddress => t!("Copiar dirección de la imagen"),
        Label::Clear => t!("Borrar"; "un campo"),
        Label::CloseTab => t!("Cerrar pestaña"),
        Label::Working => t!("En marcha"),
        Label::NeedsAttention => t!("Necesita atención"),
        Label::Unread => t!("Sin leer"),
        Label::Failed => t!("Ha fallado"),
        Label::Saved => t!("Guardado"),
        Label::Loading => t!("Cargando"),
        Label::ZoomIn => t!("Acercar"),
        Label::ZoomOut => t!("Alejar"),
        Label::ZoomToFit => t!("Ajustar"),
        Label::ContextMenu => t!("Menú contextual"),
        Label::MoveUp => t!("Subir"; "mover en una lista"),
        Label::MoveDown => t!("Bajar"; "mover en una lista"),
        Label::PreviousMatch => t!("Coincidencia anterior"),
        Label::NextMatch => t!("Coincidencia siguiente"),
        Label::NoMatches => t!("Sin coincidencias"),
        Label::TextInput => t!("Campo de texto"),
        Label::PasswordInput => t!("Campo de contraseña"),
        Label::ResizeColumnHint => {
            t!("Arrastra o usa las flechas izquierda y derecha; Intro ajusta o restablece")
        }
        Label::Cancel => t!("Cancelar"),
        // El proceso se llama en minúsculas; la app, no.
        Label::About(_) => t!("Acerca de Undaload"),
        Label::Hide(_) => t!("Ocultar Undaload"),
        Label::Quit(_) => t!("Salir de Undaload"),
        Label::Search(Some(que)) if !que.is_empty() => return Some(tf!("Buscar {que}")),
        Label::Search(_) => t!("Buscar"),
        Label::ResizeColumn(columna) => {
            return Some(tf!("Cambiar el ancho de {columna}"));
        }
        Label::MatchCount(actual, total) => return Some(tf!("{actual} de {total}")),
        _ => return None,
    };
    Some(fija.to_owned())
}

/// `true` si la app está oculta en macOS (`⌘H` o `open -j`). Solo desde el hilo principal.
pub fn app_oculta() -> bool {
    use rune_objc::app_kit::NSApplication;

    // SAFETY: solo se llama desde `poll`, que corre en el hilo principal, lo único que pide AppKit.
    unsafe { NSApplication::shared_application() }.is_hidden()
}

/// Una palabra en el idioma que haya cuando se pide.
type Palabra = fn() -> &'static str;

/// Traduce las entradas del menú de la app que el sistema de ventanas crea por su cuenta y a las que
/// [`rune::set_labels`] no llega.
///
/// Dice si las ha encontrado: el menú se crea un poco después que la ventana.
pub fn menu_de_la_app() -> bool {
    use rune_objc::app_kit::NSApplication;
    use rune_objc::foundation::NSString;

    // SAFETY: solo se llama desde `poll`, que corre en el hilo principal, lo único que pide AppKit.
    let app = unsafe { NSApplication::shared_application() };
    let Some(menu) = app
        .main_menu()
        .and_then(|barra| barra.item_at_index(0))
        .and_then(|primero| primero.submenu())
    else {
        return false;
    };
    // Con el menú de Ayuda declarado, macOS le pone su buscador.
    if let Some(ayuda) = app
        .main_menu()
        .and_then(|barra| {
            (0..barra.number_of_items())
                .filter_map(|i| barra.item_at_index(i))
                .find(|i| dice(&i.title().to_string(), || t!("Ayuda")))
        })
        .and_then(|i| i.submenu())
    {
        app.set_help_menu(Some(&ayuda));
    }
    let mut hechas = 0;
    for entrada in (0..menu.number_of_items()).filter_map(|i| menu.item_at_index(i)) {
        let titulo = entrada.title().to_string();
        let suyas: [(&str, Palabra); 3] = [
            ("Services", || t!("Servicios")),
            ("Hide Others", || t!("Ocultar otros")),
            ("Show All", || t!("Mostrar todo")),
        ];
        let Some((_, nuestra)) = suyas
            .into_iter()
            .find(|(de_rune, nuestra)| titulo == *de_rune || dice(&titulo, nuestra))
        else {
            continue;
        };
        entrada.set_title(&NSString::from_str(nuestra()));
        hechas += 1;
    }
    if hechas > 0 {
        iconos::siempre();
    }
    hechas > 0
}

/// Desde macOS 27, los menús esconden los iconos que el propio sistema pone a Copiar, Ocultar, Salir… salvo que se
/// pida verlos. En los anteriores se ven sin más.
pub(crate) mod iconos {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::sync::Once;

    use rune_objc::app_kit::{NSApplication, NSImage, NSMenu};
    use rune_objc::foundation::{NSData, NSString};
    use rune_objc::runtime::CGSize;
    use rune_objc::{AnyObject, BOOL, RcBlock, Retained, class, from_objc_bool, msg_send, sel};

    use crate::menus::tabla;

    /// `NSMenuItemImageVisibilityVisible`.
    const A_LA_VISTA: isize = 1;

    /// Lo que mide cada uno, como los de macOS.
    const LADO: f64 = 16.0;

    thread_local! {
        /// El dibujo de cada línea nuestra, por lo que dice. Solo en el hilo de la interfaz.
        static SUYOS: RefCell<HashMap<String, Retained<NSImage>>> = RefCell::default();
    }

    /// Los de las líneas nuestras: lo que dice cada una y su dibujo en SVG. Se ponen al abrir cada menú.
    pub(crate) fn son(nuestras: Vec<(String, String)>) {
        // Las de escribir son de macOS, pero en los demás menús ya llevan el nuestro.
        let de_escribir = [
            ("undo", t!("Deshacer")),
            ("redo", t!("Rehacer")),
            ("cut", t!("Cortar")),
            ("copy", t!("Copiar")),
            ("paste", t!("Pegar")),
            ("select-all", t!("Seleccionar todo")),
        ];
        let de_escribir = de_escribir
            .into_iter()
            .filter_map(|(id, dice)| Some((dice.to_owned(), tabla::icono_de(id)?.body.to_owned())));
        let todas = de_escribir.chain(nuestras);
        let leidas = todas.filter_map(|(dice, trazo)| Some((dice, leer(&trazo)?)));
        SUYOS.with(|s| *s.borrow_mut() = leidas.collect());
    }

    /// Un dibujo nuestro como imagen de macOS. El que no trae color toma el del texto, también al elegir la línea.
    pub(crate) fn leer(trazo: &str) -> Option<Retained<NSImage>> {
        let imagen = NSImage::with_data(&NSData::with_bytes(trazo.as_bytes()))?;
        let lado = CGSize {
            width: LADO,
            height: LADO,
        };
        // SAFETY: es una imagen recién leída, que aún no tiene nadie más.
        let () = unsafe { msg_send![imagen.as_objc_ptr(), setSize: lado] };
        imagen.set_template(trazo.contains("currentColor"));
        Some(imagen)
    }

    /// Los enseña ya, y otra vez cada vez que se abre un menú: macOS añade entradas suyas a Edición y a Ventana cuando
    /// le parece. Solo desde el hilo principal.
    pub(super) fn siempre() {
        static UNA_VEZ: Once = Once::new();

        // SAFETY: lo llama `menu_de_la_app`, que corre en el hilo principal.
        let app = unsafe { NSApplication::shared_application() };
        if let Some(barra) = app.main_menu() {
            ensenar(&barra, true);
        }
        UNA_VEZ.call_once(|| {
            let bloque = RcBlock::new(|aviso: *mut AnyObject| {
                // SAFETY: AppKit manda este aviso en el hilo principal, con el menú que se abre como objeto, y los dos
                // viven mientras dura. Se comprueba que lo sea.
                unsafe {
                    let menu: *mut AnyObject = msg_send![aviso, object];
                    let lo_es: BOOL = msg_send![menu, isKindOfClass: class!(NSMenu)];
                    if from_objc_bool(lo_es)
                        && let Some(menu) = menu.cast::<NSMenu>().as_ref()
                    {
                        let barra = NSApplication::shared_application().main_menu();
                        let es_la_barra =
                            barra.is_some_and(|b| b.as_objc_ptr() == menu.as_objc_ptr());
                        ensenar(menu, es_la_barra);
                    }
                }
            });
            let nombre = NSString::from_str("NSMenuDidBeginTrackingNotification");
            // SAFETY: el centro de avisos copia el bloque y lo guarda hasta que se cierra la app.
            unsafe {
                let centro: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
                let _: *mut AnyObject = msg_send![
                    centro,
                    addObserverForName: nombre.as_objc_ptr(),
                    object: std::ptr::null_mut::<AnyObject>(),
                    queue: std::ptr::null_mut::<AnyObject>(),
                    usingBlock: &*bloque
                ];
            }
        });
    }

    /// La barra misma va solo con palabras: los dibujos son de lo que hay dentro.
    fn ensenar(menu: &NSMenu, es_la_barra: bool) {
        for entrada in (0..menu.number_of_items()).filter_map(|i| menu.item_at_index(i)) {
            let suyo = SUYOS.with(|s| s.borrow().get(&entrada.title().to_string()).cloned());
            if let Some(suyo) = suyo.filter(|_| !es_la_barra) {
                entrada.set_image(Some(&suyo));
            }
            // SAFETY: es una entrada viva y solo se le pide si este macOS sabe hacerlo.
            unsafe {
                let sabe: BOOL = msg_send![
                    entrada.as_objc_ptr(),
                    respondsToSelector: sel!(setPreferredImageVisibility:)
                ];
                if from_objc_bool(sabe) {
                    let _: () =
                        msg_send![entrada.as_objc_ptr(), setPreferredImageVisibility: A_LA_VISTA];
                }
            }
            if let Some(suyo) = entrada.submenu() {
                ensenar(&suyo, false);
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use rune_objc::app_kit::NSMenuItem;

        use super::*;

        fn imagen_de(entrada: &NSMenuItem) -> *mut AnyObject {
            // SAFETY: es una entrada viva.
            unsafe { msg_send![entrada.as_objc_ptr(), image] }
        }

        /// Con macOS 27 desaparecieron sin que nada lo dijera.
        #[test]
        fn los_iconos_que_pone_macos_se_ven_tambien_en_los_submenus() {
            // SAFETY: son menús sueltos, que no se enseñan.
            unsafe {
                let nada = NSString::from_str("");
                let nueva = |titulo: &str, hace| {
                    let titulo = NSString::from_str(titulo);
                    NSMenuItem::with_title_action_key_equivalent(&titulo, hace, &nada)
                };
                let (barra, suyo) = (NSMenu::new(), NSMenu::new());
                let (raiz, copiar) = (nueva("Edición", None), nueva("Copiar", Some(sel!(copy:))));
                suyo.add_item(&copiar);
                raiz.set_submenu(Some(&suyo));
                barra.add_item(&raiz);
                let gota = crate::icons::GOTA.body.to_owned();
                son(vec![("Edición".to_owned(), gota)]);
                ensenar(&barra, true);
                assert!(imagen_de(&raiz).is_null(), "la barra va con palabras");
                assert!(!imagen_de(&copiar).is_null(), "la nuestra");
                let sabe: BOOL = msg_send![
                    copiar.as_objc_ptr(),
                    respondsToSelector: sel!(preferredImageVisibility)
                ];
                // Antes de macOS 27 se ven siempre.
                if from_objc_bool(sabe) {
                    let como: isize = msg_send![copiar.as_objc_ptr(), preferredImageVisibility];
                    assert_eq!(como, A_LA_VISTA);
                }
            }
        }
    }
}

/// ¿Es ese título el de esta palabra, en cualquiera de los idiomas? El menú sigue con el de antes al cambiarlo.
fn dice(titulo: &str, palabra: impl Fn() -> &'static str) -> bool {
    Idioma::TODOS
        .into_iter()
        .any(|idioma| con(idioma, &palabra) == titulo)
}
