fn main() {
    println!("cargo:rerun-if-changed=assets/ArloTV.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/ArloTV.ico");
    res.set("ProductName", "ArloTV");
    res.set("FileDescription", "ArloTV");
    res.compile().expect("ressources Windows");
}
