use std::{io, path::Path, process::Command};

#[cfg(target_os = "macos")]
pub fn open(directory: &Path) -> io::Result<()> {
    let result = Command::new("/usr/bin/open")
        .args(["-b", "com.apple.Terminal"])
        .arg(directory)
        .output()?;
    if !result.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&result.stderr).trim().to_owned(),
        ));
    }
    Ok(())
}

#[cfg(windows)]
pub fn open(directory: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x00000010;
    let root =
        std::env::var_os("SystemRoot").ok_or_else(|| io::Error::other("Missing SystemRoot."))?;
    Command::new(Path::new(&root).join("System32").join("cmd.exe"))
        .current_dir(directory)
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()?;
    Ok(())
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn open(directory: &Path) -> io::Result<()> {
    for program in [
        "xdg-terminal-exec",
        "x-terminal-emulator",
        "gnome-terminal",
        "konsole",
        "xfce4-terminal",
        "kgx",
        "kitty",
        "alacritty",
        "xterm",
    ] {
        match Command::new(program).current_dir(directory).spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
                return Ok(());
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "No supported terminal emulator was found.",
    ))
}
