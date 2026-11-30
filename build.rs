// Embarque l'icone PhoneLink dans l'executable Windows (barre des taches, Alt-Tab, Explorateur).
fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/PhoneLink.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/PhoneLink.ico");
        if let Err(e) = res.compile() {
            println!("cargo:warning=icone non embarquee dans l'exe : {e}");
        }
    }
}
