//! Gives the program its icon and details on Windows. macOS and Linux keep them in other files.

fn main() {
    println!("cargo:rerun-if-changed=assets/windows/icon.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("assets/windows/icon.ico")
        .set("ProductName", "Orbit Music")
        .set("FileDescription", "Orbit Music")
        .compile()
        .expect("the Windows resources compile");
}
