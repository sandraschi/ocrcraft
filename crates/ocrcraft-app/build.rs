//! Puts the icon and the version into the Windows program.

fn main() -> std::io::Result<()> {
    let icon = "../../assets/icon.ico";
    println!("cargo:rerun-if-changed={icon}");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        winresource::WindowsResource::new()
            .set_icon(icon)
            .set("ProductName", "OCRCraft")
            .set("FileDescription", "OCRCraft")
            .compile()?;
    }
    Ok(())
}
