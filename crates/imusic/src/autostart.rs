//! The per-user Run command is the only persisted startup preference.
use std::{io, path::Path};
use windows_registry::CURRENT_USER;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "CielMusic";
/// The name of the entry up to 0.1.1.
const OLD_NAME: &str = "I'Music";
const NORMAL: &str = "--autostart";
const MINIMIZED: &str = "--autostart-minimized";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Off,
    Normal,
    Minimized,
}

impl Mode {
    pub fn from_arg(arg: Option<&str>) -> Self {
        match arg {
            Some(NORMAL) => Self::Normal,
            Some(MINIMIZED) => Self::Minimized,
            _ => Self::Off,
        }
    }

    pub fn current() -> io::Result<Self> {
        read(RUN, &std::env::current_exe()?)
    }

    pub fn apply(self) -> io::Result<()> {
        write(RUN, &std::env::current_exe()?, self)
    }
}

fn parse(value: &str) -> Option<(&str, &str)> {
    value.strip_prefix('"')?.split_once("\" ")
}

fn command(path: &Path, mode: Mode) -> io::Result<Option<String>> {
    let arg = match mode {
        Mode::Off => return Ok(None),
        Mode::Normal => NORMAL,
        Mode::Minimized => MINIMIZED,
    };
    let path = path.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    let command = format!("\"{path}\" {arg}");
    if command.encode_utf16().count() > 260 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(Some(command))
}

fn read(key: &str, exe: &Path) -> io::Result<Mode> {
    let value = match CURRENT_USER.open(key).and_then(|k| k.get_string(NAME)) {
        Ok(value) => value,
        Err(error) => {
            let error = io::Error::from(error);
            return if error.kind() == io::ErrorKind::NotFound {
                Ok(Mode::Off)
            } else {
                Err(error)
            };
        }
    };
    let Some((path, arg)) = parse(&value) else {
        return Ok(Mode::Off);
    };
    if crate::setup::same_target(Path::new(path), exe) {
        Ok(Mode::from_arg(Some(arg)))
    } else {
        Ok(Mode::Off)
    }
}

fn write(key: &str, exe: &Path, mode: Mode) -> io::Result<()> {
    if let Some(command) = command(exe, mode)? {
        CURRENT_USER.create(key)?.set_string(NAME, command)?;
        return Ok(());
    }
    // An installed copy and a portable copy may coexist.
    if read(key, exe)? != Mode::Off {
        CURRENT_USER
            .options()
            .write()
            .open(key)?
            .remove_value(NAME)?;
    }
    Ok(())
}

/// Takes over the entry of I'Music when its program was next to this one or is gone. That of a copy
/// which is still elsewhere stays.
pub fn adopt(exe: &Path) -> io::Result<()> {
    adopt_in(RUN, exe)
}

fn adopt_in(key: &str, exe: &Path) -> io::Result<()> {
    let Ok(run) = CURRENT_USER.options().read().write().open(key) else { return Ok(()) };
    let Ok(value) = run.get_string(OLD_NAME) else { return Ok(()) };
    let Some((path, arg)) = parse(&value) else { return Ok(()) };
    let old = Path::new(path);
    if old.exists() && !crate::setup::same_target(&old.with_file_name("CielMusic.exe"), exe) {
        return Ok(());
    }
    if run.get_string(NAME).is_err() {
        write(key, exe, Mode::from_arg(Some(arg)))?;
    }
    Ok(run.remove_value(OLD_NAME)?)
}

pub fn clear_for(exe: &Path) -> io::Result<()> {
    write(RUN, exe, Mode::Off)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_and_update_launches_are_not_autostart() {
        for arg in [
            None,
            Some("--replace-instance"),
            Some("--install"),
            Some("--uninstall"),
        ] {
            assert_eq!(Mode::from_arg(arg), Mode::Off);
        }
    }

    #[test]
    fn parses_and_formats_the_run_command() {
        let value = r#""D:\Музыка и видео\CielMusic portable.exe" --autostart-minimized"#;
        let (path, arg) = parse(value).unwrap();
        assert_eq!(
            Path::new(path),
            Path::new(r"D:\Музыка и видео\CielMusic portable.exe")
        );
        assert_eq!(Mode::from_arg(Some(arg)), Mode::Minimized);
        assert_eq!(parse(r"C:\CielMusic.exe --autostart"), None);
        assert_eq!(parse(r#""C:\CielMusic.exe""#), None);
        assert_eq!(
            command(Path::new(r"C:\CielMusic.exe"), Mode::Off).unwrap(),
            None
        );
        assert_eq!(
            command(Path::new(r"C:\CielMusic\CielMusic.exe"), Mode::Normal)
                .unwrap()
                .as_deref(),
            Some(r#""C:\CielMusic\CielMusic.exe" --autostart"#)
        );
        let long = format!(r"C:\{}\CielMusic.exe", "a".repeat(260));
        assert!(command(Path::new(&long), Mode::Normal).is_err());
    }

    #[test]
    fn startup_round_trip() -> io::Result<()> {
        let key = format!(r"Software\CielMusicTest-{}", uuid::Uuid::new_v4());
        let installed = Path::new(r"C:\Program Files\CielMusic\CielMusic.exe");
        let portable = Path::new(r"D:\Музыка и видео\CielMusic portable.exe");
        assert_eq!(read(&key, installed)?, Mode::Off);
        write(&key, installed, Mode::Normal)?;
        assert_eq!(read(&key, installed)?, Mode::Normal);
        write(&key, portable, Mode::Minimized)?;
        write(&key, installed, Mode::Off)?;
        assert_eq!(read(&key, installed)?, Mode::Off);
        assert_eq!(read(&key, portable)?, Mode::Minimized);
        assert_eq!(
            CURRENT_USER.open(&key)?.get_string(NAME)?,
            r#""D:\Музыка и видео\CielMusic portable.exe" --autostart-minimized"#
        );
        write(&key, portable, Mode::Off)?;
        write(&key, portable, Mode::Off)?;
        assert_eq!(read(&key, portable)?, Mode::Off);
        assert!(CURRENT_USER.open(&key)?.get_string(NAME).is_err());
        CURRENT_USER.remove_tree(key)?;
        Ok(())
    }

    #[test]
    fn the_entry_of_the_old_name_moves_to_this_program() {
        let key = format!(r"Software\CielMusicTest-{}", uuid::Uuid::new_v4());
        let dir = std::env::temp_dir().join(format!("cielmusic-autostart-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("other")).unwrap();
        let (exe, old, other) = (dir.join("CielMusic.exe"), dir.join("IMusic.exe"), dir.join("other").join("IMusic.exe"));
        for file in [&exe, &old, &other] {
            std::fs::write(file, "").unwrap();
        }
        let run = CURRENT_USER.create(&key).unwrap();
        let set = |path: &Path| run.set_string(OLD_NAME, format!("\"{}\" {MINIMIZED}", path.display())).unwrap();
        // Another copy that is still there keeps its entry.
        set(&other);
        adopt_in(&key, &exe).unwrap();
        assert!(run.get_string(OLD_NAME).is_ok() && read(&key, &exe).unwrap() == Mode::Off);
        for path in [&old, &dir.join("gone").join("IMusic.exe")] {
            set(path);
            adopt_in(&key, &exe).unwrap();
            assert!(run.get_string(OLD_NAME).is_err());
            assert_eq!(read(&key, &exe).unwrap(), Mode::Minimized);
            write(&key, &exe, Mode::Off).unwrap();
        }
        // What was chosen since then counts.
        write(&key, &exe, Mode::Normal).unwrap();
        set(&old);
        adopt_in(&key, &exe).unwrap();
        assert!(run.get_string(OLD_NAME).is_err());
        assert_eq!(read(&key, &exe).unwrap(), Mode::Normal);
        CURRENT_USER.remove_tree(&key).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
