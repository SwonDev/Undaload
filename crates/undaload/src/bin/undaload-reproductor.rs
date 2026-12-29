//! El programa que carga la libmpv: el que reproduce los vídeos y el que pide a macOS que la revise.
//!
//! Va dentro del paquete, al lado de la app y con otro identificador. La libmpv se firma en el Mac de cada persona, así que
//! quien la carga tiene que admitir bibliotecas que no firma nadie conocido. Si lo hiciera la app, cualquier programa del Mac
//! podría lanzarla con una suya y usar lo que la persona le ha permitido a Undaload. A este no se le ha permitido nada, y
//! además solo atiende a la app que tiene al lado y responde de sí mismo: tampoco usa los de ella por ser su hijo.
//!
//! También da el paso a los programas que van por su cuenta (`ajeno::por_su_cuenta`): deja de ser él antes de cargar nada.

#![forbid(unsafe_code)]

fn main() {
    if let Some(codigo) = undaload_sistema::ajeno::dar_el_paso() {
        std::process::exit(codigo);
    }
    std::process::exit(undaload_reproductor::atender_a_la_app());
}
