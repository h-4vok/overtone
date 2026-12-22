use std::{env, io, path::PathBuf};

pub fn data_dir() -> io::Result<PathBuf> {
    let base = env::var_os("LOCALAPPDATA").ok_or(io::Error::new(
        io::ErrorKind::NotFound,
        "LOCALAPPDATA missing",
    ))?;
    Ok(PathBuf::from(base).join("Overtone"))
}
