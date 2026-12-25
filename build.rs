fn main() {
    println!("cargo:rerun-if-changed=icon/icon.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("icon/icon.ico");
    r.set("ProductName", "Raio-X do Disco");
    r.set("FileDescription", "Raio-X do Disco");
    r.compile().expect("icon and version of the program");
}
