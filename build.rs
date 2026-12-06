//! Mette l'icona (`icona/aimpro.ico`, risorsa numero 1) dentro l'.exe: la usano Esplora risorse, la barra delle
//! applicazioni e la finestra (`app.rs`, `Icon::from_resource(1)`).

fn main() {
    println!("cargo:rerun-if-changed=icona/aimpro.rc");
    println!("cargo:rerun-if-changed=icona/aimpro.ico");
    embed_resource::compile("icona/aimpro.rc", embed_resource::NONE).manifest_required().unwrap();
}
