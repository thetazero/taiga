//! A shortcut in the Start menu, to a copy in `application` in the store.

use crate::store::Store;
use std::path::PathBuf;
use std::{fs, io};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface, w};

const PROGRAM: &str = "application/taiga-launcher.exe";

/// The store is in the `taiga` folder, next to the one of Windows' own things.
fn shortcut(store: &Store) -> io::Result<PathBuf> {
    let folder = store.0.ancestors().nth(2).ok_or(io::ErrorKind::NotFound)?;
    Ok(folder.join("Microsoft/Windows/Start Menu/Programs/Taiga.lnk"))
}

pub fn is_there(store: &Store) -> bool {
    shortcut(store).is_ok_and(|shortcut| shortcut.exists()) && store.0.join(PROGRAM).exists()
}

/// The download is only a file, so nobody puts that in the Start menu.
pub fn is_there_by_hand(_: &Store) -> bool {
    false
}

pub fn add(store: &Store) -> io::Result<()> {
    let shortcut = shortcut(store)?;
    let program = store.0.join(PROGRAM);
    // Only what's in the file: copied whole, it would still be marked as a download, and Windows would warn of it again.
    let kept = fs::read(std::env::current_exe()?).and_then(|bytes| store.keep(PROGRAM, &bytes));
    // It can't be replaced while it runs, but the one that's there does as well.
    if !program.exists() {
        kept?;
    }
    fs::create_dir_all(shortcut.parent().expect("it's in a folder"))?;
    // SAFETY: these are only called on this thread, on which COM has been started. That fails if it was before, which is
    // fine, too.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(program.as_path()))?;
        link.SetDescription(w!("Survive a taiga winter"))?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(shortcut.as_path()), true)?;
    }
    Ok(())
}

pub fn remove(store: &Store) -> io::Result<()> {
    fs::remove_file(shortcut(store)?)?;
    // Nothing starts it any more, so it's no harm if it stays, as it does while it runs.
    let _ = fs::remove_file(store.0.join(PROGRAM));
    Ok(())
}
