fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // The assets are shared with the original C# project instead of being duplicated here.
    let icon = "../../../src/CartridgeOS.Launcher/Assets/app.ico";
    println!("cargo:rerun-if-changed={icon}");
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon(icon).set("ProductName", "Cartridge OS").set("FileDescription", "Cartridge OS");
    resource.compile().expect("embedding the icon and version info");
}
