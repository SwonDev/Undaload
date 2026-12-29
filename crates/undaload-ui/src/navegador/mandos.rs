//! Las órdenes del navegador: una sola tabla de la que salen la barra de menús y el menú «⋯». Los atajos son
//! los de cualquier navegador.

use rune::{Key, KeyEvent, MenuItem, PopupItem, PopupMenu, Share, Tx};

use super::estado::{Nav, Panel, Tono};
use super::libro::Hacia;
use super::vista;

/// Menú en el que va una orden.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Archivo,
    Edicion,
    Visualizacion,
    Historial,
    Marcadores,
}

impl Menu {
    /// Como lo conoce Rune; los que no conoce, por su nombre.
    fn interno(self) -> &'static str {
        match self {
            Self::Archivo => "File",
            Self::Edicion => "Edit",
            Self::Visualizacion => "View",
            Self::Historial => "Historial",
            Self::Marcadores => "Marcadores",
        }
    }
}

/// Una orden.
pub struct Orden {
    pub id: &'static str,
    pub menu: Menu,
    pub nombre: &'static str,
    pub atajo: Option<&'static str>,
    pub hacer: fn(&mut Nav, &mut Tx),
    /// También en el menú «⋯»: lo que no tiene un botón a la vista.
    pub en_mas: bool,
    /// Va separada de la anterior.
    pub separada: bool,
}

const fn orden(
    id: &'static str,
    menu: Menu,
    nombre: &'static str,
    atajo: &'static str,
    hacer: fn(&mut Nav, &mut Tx),
) -> Orden {
    Orden {
        id,
        menu,
        nombre,
        atajo: if atajo.is_empty() { None } else { Some(atajo) },
        hacer,
        en_mas: false,
        separada: false,
    }
}

impl Orden {
    const fn en_mas(mut self) -> Self {
        self.en_mas = true;
        self
    }

    const fn separada(mut self) -> Self {
        self.separada = true;
        self
    }
}

/// Quien llama, para no perderlo al cambiar el estado.
fn clave(tx: &Tx) -> Option<String> {
    tx.window_key().map(str::to_owned)
}

fn panel(n: &mut Nav, tx: &Tx, cual: Panel) {
    if let Some(v) = n.de_mut(tx.window_key()) {
        v.alternar(cual);
    }
}

/// La hoja de compartir de macOS con la dirección de la página, que sale del botón «Más opciones».
fn compartir(n: &mut Nav, tx: &mut Tx) {
    let suya = clave(tx);
    let url = n.de(suya.as_deref()).and_then(|v| v.actual());
    let url = url.map(|p| p.url().to_owned()).unwrap_or_default();
    if !url.starts_with("https://") && !url.starts_with("http://") {
        if let Some(v) = n.de_mut(suya.as_deref()) {
            v.avisar(Tono::Mal, t!("Aquí no hay ninguna página que compartir"));
        }
        return;
    }
    tx.share(
        Share::new().url(url),
        MAS_OPCIONES,
        move |n: &mut Nav, fin, _| {
            // Cerrar la hoja sin elegir no es un fallo.
            if let Err(e) = fin
                && let Some(v) = n.de_mut(suya.as_deref())
            {
                v.avisar(Tono::Mal, crate::entregar::sin_enviar(&e));
            }
        },
    );
}

/// Todas.
pub const ORDENES: &[Orden] = &[
    orden(
        "nueva-pestana",
        Menu::Archivo,
        "Nueva pestaña",
        "cmd+t",
        |n, tx| {
            n.otra_pestana(clave(tx).as_deref(), None);
        },
    )
    .en_mas(),
    orden(
        "nueva-ventana",
        Menu::Archivo,
        "Nueva ventana",
        "cmd+n",
        |n, _| n.otra_ventana(false, None),
    )
    .en_mas(),
    orden(
        "ventana-privada",
        Menu::Archivo,
        "Nueva ventana privada",
        "cmd+shift+n",
        |n, _| {
            n.otra_ventana(true, None);
        },
    )
    .en_mas(),
    orden(
        "volver-a-abrir",
        Menu::Archivo,
        "Volver a abrir la pestaña cerrada",
        "cmd+shift+t",
        |n, tx| {
            n.volver_a_abrir(clave(tx).as_deref());
        },
    ),
    orden(
        "ir",
        Menu::Archivo,
        "Ir a una dirección",
        "cmd+l",
        |n, tx| {
            n.a_la_barra(clave(tx).as_deref());
        },
    )
    .separada(),
    orden(
        "cerrar-pestana",
        Menu::Archivo,
        "Cerrar pestaña",
        "cmd+w",
        |n, tx| {
            let clave = clave(tx);
            if let Some(id) = n
                .de(clave.as_deref())
                .and_then(|v| v.actual())
                .map(|p| p.id)
            {
                n.cerrar(clave.as_deref(), id, tx);
            }
        },
    )
    .separada(),
    orden(
        "cerrar-ventana",
        Menu::Archivo,
        "Cerrar ventana",
        "cmd+shift+w",
        |_, tx| tx.close_window(),
    ),
    orden(
        "bajar",
        Menu::Archivo,
        "Lo que se puede descargar de la página",
        "alt+cmd+l",
        |n, tx| {
            panel(n, tx, Panel::Bajar);
        },
    )
    .separada(),
    orden(
        "compartir",
        Menu::Archivo,
        "Compartir la página…",
        "",
        compartir,
    )
    .en_mas()
    .separada(),
    orden(
        "imprimir",
        Menu::Archivo,
        "Imprimir o guardar en PDF…",
        "cmd+p",
        |n, tx| {
            n.con_la_pagina(clave(tx).as_deref(), |p| p.imprimir());
        },
    )
    .en_mas(),
    orden(
        "buscar",
        Menu::Edicion,
        "Buscar en la página",
        "cmd+f",
        |n, tx| {
            n.abrir_busca(clave(tx).as_deref());
        },
    )
    .en_mas()
    .separada(),
    orden(
        "buscar-siguiente",
        Menu::Edicion,
        "Buscar el siguiente",
        "cmd+g",
        |n, tx| {
            n.buscar(clave(tx).as_deref(), false);
        },
    ),
    orden(
        "buscar-anterior",
        Menu::Edicion,
        "Buscar el anterior",
        "cmd+shift+g",
        |n, tx| {
            n.buscar(clave(tx).as_deref(), true);
        },
    ),
    orden(
        "recargar",
        Menu::Visualizacion,
        "Volver a cargar",
        "cmd+r",
        |n, tx| {
            n.recargar(clave(tx).as_deref());
        },
    ),
    orden(
        "ampliar",
        Menu::Visualizacion,
        "Ampliar",
        "cmd+plus",
        |n, tx| {
            n.ampliar(clave(tx).as_deref(), Hacia::Mas);
        },
    )
    .separada(),
    orden(
        "reducir",
        Menu::Visualizacion,
        "Reducir",
        "cmd+minus",
        |n, tx| {
            n.ampliar(clave(tx).as_deref(), Hacia::Menos);
        },
    ),
    orden(
        "tamano-real",
        Menu::Visualizacion,
        "Tamaño real",
        "cmd+0",
        |n, tx| {
            n.ampliar(clave(tx).as_deref(), Hacia::ElSuyo);
        },
    ),
    orden(
        "leer",
        Menu::Visualizacion,
        "Leer sin distracciones",
        "cmd+shift+r",
        |n, tx| {
            let estilo = vista::estilo_de_lectura(n);
            n.leer(clave(tx).as_deref(), &estilo);
        },
    )
    .separada(),
    orden(
        "flotar",
        Menu::Visualizacion,
        "Vídeo en una ventanita",
        "alt+cmd+f",
        |n, tx| {
            n.flotar(clave(tx).as_deref());
        },
    )
    .en_mas(),
    orden("atras", Menu::Historial, "Atrás", "cmd+[", |n, tx| {
        n.con_la_pagina(clave(tx).as_deref(), |p| p.atras());
    }),
    orden("adelante", Menu::Historial, "Adelante", "cmd+]", |n, tx| {
        n.con_la_pagina(clave(tx).as_deref(), |p| p.adelante());
    }),
    orden(
        "historial",
        Menu::Historial,
        "Historial",
        "cmd+y",
        |n, tx| panel(n, tx, Panel::Historial),
    )
    .en_mas()
    .separada(),
    orden(
        "borrar",
        Menu::Historial,
        "Borrar datos de navegación…",
        "",
        |n, tx| {
            panel(n, tx, Panel::Ajustes);
        },
    ),
    orden(
        "marcar",
        Menu::Marcadores,
        "Marcar esta página",
        "cmd+d",
        |n, tx| {
            n.marcar(clave(tx).as_deref());
        },
    ),
    orden(
        "marcadores",
        Menu::Marcadores,
        "Marcadores",
        "alt+cmd+b",
        |n, tx| {
            panel(n, tx, Panel::Marcadores);
        },
    )
    .en_mas(),
];

/// Lo del menú «⋯» que no es de la barra de menús.
const AJUSTES: &str = "ajustes-del-navegador";
/// La clave del botón «⋯», de donde salen su menú y la hoja de compartir.
pub(super) const MAS_OPCIONES: &str = "mas-opciones";

/// Las de la barra de menús. Copiar, pegar y lo demás de siempre lo pone Rune.
pub fn menus() -> Vec<MenuItem<Nav>> {
    let mut salen = Vec::new();
    for o in ORDENES {
        if o.separada {
            salen.push(MenuItem::separator().menu(o.menu.interno()));
        }
        let hacer = o.hacer;
        let mut uno = MenuItem::with_action(
            undaload_idioma::texto(o.nombre),
            move |n: &mut Nav, tx: &mut Tx| hacer(n, tx),
        )
        .id(o.id)
        .menu(o.menu.interno());
        if let Some(atajo) = o.atajo {
            uno = uno.key_equivalent(atajo.parse().expect("atajo escrito a mano"));
        }
        salen.push(uno);
    }
    salen
}

/// El menú «⋯». Lo pinta macOS: cae encima de la página, que la pone WebKit y taparía lo que dibuja la app.
pub fn abrir_mas(tx: &mut Tx) {
    let mut menu = PopupMenu::new();
    for o in ORDENES.iter().filter(|o| o.en_mas) {
        if o.separada {
            menu = menu.separator();
        }
        let mut item = PopupItem::new(o.id, undaload_idioma::texto(o.nombre));
        if let Some(tecla) = o.atajo.and_then(|a| a.parse().ok()) {
            item = item.key_equivalent(tecla);
        }
        menu = menu.item(item);
    }
    menu = menu
        .separator()
        .item(PopupItem::new(AJUSTES, t!("Ajustes del navegador")));
    tx.popup_menu(menu, MAS_OPCIONES, |n: &mut Nav, elegido, tx| {
        if elegido == Some(AJUSTES) {
            return panel(n, tx, Panel::Ajustes);
        }
        if let Some(o) = ORDENES.iter().find(|o| Some(o.id) == elegido) {
            (o.hacer)(n, tx);
        }
    });
}

/// Las teclas que no caben en un menú: ir de pestaña en pestaña y Escape.
pub fn tecla(n: &mut Nav, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let clave = clave(tx);
    let clave = clave.as_deref();
    if ev.key == Key::Tab && ev.mods.ctrl && !ev.mods.cmd {
        n.correr(clave, if ev.mods.shift { -1 } else { 1 });
        return true;
    }
    if ev.mods.cmd
        && !ev.mods.shift
        && !ev.mods.alt
        && !ev.mods.ctrl
        && let Key::Text(t) = &ev.key
        && let Some(cual @ 1..=9) = t.parse::<usize>().ok()
    {
        let Some(v) = n.de(clave) else { return false };
        // ⌘9 es la última, tenga las que tenga.
        let i = if cual == 9 {
            v.pestanas.len() - 1
        } else {
            cual - 1
        };
        if let Some(id) = v.pestanas.get(i).map(|p| p.id) {
            n.elegir(clave, id);
        }
        return true;
    }
    if ev.key != Key::Escape {
        return false;
    }
    let Some(v) = n.de_mut(clave) else {
        return false;
    };
    if v.actual().is_some_and(|p| p.asistida) {
        n.parar_al_asistente();
        return true;
    }
    if v.escribiendo {
        n.dejar_de_escribir(clave);
        return true;
    }
    if v.busca.is_some() {
        n.cerrar_busca(clave);
        return true;
    }
    v.panel.take().is_some()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn cada_orden_tiene_su_id_y_su_atajo() {
        let (mut ids, mut atajos) = (HashSet::new(), HashSet::new());
        for o in ORDENES {
            assert!(ids.insert(o.id), "id repetido: {}", o.id);
            if let Some(atajo) = o.atajo {
                assert!(atajo.parse::<rune::Shortcut>().is_ok(), "{atajo}");
                assert!(atajos.insert(atajo), "atajo repetido: {atajo}");
            }
        }
        assert!(menus().len() > ORDENES.len());
    }
}
