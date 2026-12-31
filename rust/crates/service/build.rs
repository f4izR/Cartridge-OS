fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let mut resource = winresource::WindowsResource::new();
    resource.set("ProductName", "Cartridge OS").set("FileDescription", "Cartridge OS Service");
    resource.compile().expect("embedding the version info");
}
