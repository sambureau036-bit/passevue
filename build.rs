fn main() {
    // les bibliothèques de Windows viennent de System32, jamais du dossier où se trouve l'exe (Téléchargements, souvent)
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    tauri_build::build()
}
