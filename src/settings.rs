use super::*;
use crate::layout::{Preferences, LAYOUTS, SIZES};
use windows_sys::Win32::System::Registry::*;
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "WindowLoop";
fn command() -> String {
    format!("\"{}\"", std::env::current_exe().unwrap().display())
}
unsafe fn startup(root: HKEY, key: &str) -> Result<Option<String>, u32> {
    let mut data = [0u16; 4096];
    let mut bytes = (2 * data.len()) as u32;
    let code = RegGetValueW(
        root,
        w(key).as_ptr(),
        w(NAME).as_ptr(),
        RRF_RT_REG_SZ,
        null_mut(),
        data.as_mut_ptr().cast(),
        &mut bytes,
    );
    match code {
        ERROR_FILE_NOT_FOUND => Ok(None),
        ERROR_SUCCESS => Ok(Some(String::from_utf16_lossy(
            &data[..(bytes as usize / 2).saturating_sub(1)],
        ))),
        n => Err(n),
    }
}
unsafe fn write_startup(root: HKEY, key: &str, enable: bool) -> Result<(), u32> {
    let data = w(&command());
    let code = if enable {
        if data.len() > 260 {
            return Err(ERROR_FILENAME_EXCED_RANGE);
        }
        RegSetKeyValueW(
            root,
            w(key).as_ptr(),
            w(NAME).as_ptr(),
            REG_SZ,
            data.as_ptr().cast(),
            (2 * data.len()) as u32,
        )
    } else {
        RegDeleteKeyValueW(root, w(key).as_ptr(), w(NAME).as_ptr())
    };
    if code != ERROR_SUCCESS {
        return Err(code);
    }
    if startup(root, key)? != enable.then(command) {
        return Err(ERROR_INVALID_DATA);
    }
    Ok(())
}
pub unsafe fn toggle_startup() {
    let result = startup(HKEY_CURRENT_USER, RUN).and_then(|entry| {
        if let Some(path) = entry {
            if path == command() {
                return write_startup(HKEY_CURRENT_USER, RUN, false);
            }
            if MessageBoxW(
                null_mut(),
                w("登录启动项指向另一个版本。要改为当前的定序程序吗？").as_ptr(),
                w("定序 · 开机自动启动").as_ptr(),
                MB_YESNO | MB_DEFBUTTON2,
            ) != IDYES
            {
                return Ok(());
            }
        }
        write_startup(HKEY_CURRENT_USER, RUN, true)
    });
    if let Err(code) = result {
        notify(&format!(
            "无法更改启动项，请检查当前用户的启动权限或程序路径。\nWindows 错误码 {code}"
        ))
    }
}
unsafe fn submenu(parent: HMENU, title: &str, base: usize, sel: usize, items: &[String]) {
    let child = CreatePopupMenu();
    for (i, item) in items.iter().enumerate() {
        AppendMenuW(
            child,
            MF_STRING | if i == sel { MF_CHECKED } else { 0 },
            base + i,
            w(item).as_ptr(),
        );
    }
    AppendMenuW(
        parent,
        MF_POPUP,
        child as usize,
        w(&format!("{}    {}", title, items[sel])).as_ptr(),
    );
}
pub unsafe fn append(menu: HMENU, p: Preferences, enabled: bool) {
    AppendMenuW(
        menu,
        MF_STRING | if enabled { MF_CHECKED } else { 0 },
        5,
        w("开机自动启动").as_ptr(),
    );
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    let sizes: Vec<_> = SIZES
        .iter()
        .map(|&v| {
            if v == 100 {
                "100%（默认）".to_owned()
            } else {
                format!("{v}%")
            }
        })
        .collect();
    submenu(menu, "窗口大小", 100, p.size, &sizes);
    submenu(
        menu,
        "排列方式",
        200,
        p.layout,
        &LAYOUTS.iter().map(|a| a.1.to_string()).collect::<Vec<_>>(),
    );
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
}
pub unsafe fn add_menu(menu: HMENU, p: Preferences) {
    append(
        menu,
        p,
        startup(HKEY_CURRENT_USER, RUN) == Ok(Some(command())),
    )
}
pub unsafe fn apply(s: &mut State, id: usize) {
    let mut p = s.prefs;
    match id {
        100..=199 if id - 100 < SIZES.len() => p.size = id - 100,
        200..=299 if id - 200 < LAYOUTS.len() => p.layout = id - 200,
        _ => return,
    }
    if p == s.prefs {
        return;
    }
    if p.save(&s.path.with_extension("ini")).is_err() {
        notify("窗口设置无法写入，请确认程序所在文件夹可写。");
        return;
    }
    s.prefs = p;
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switch_in_temporary_key() {
        unsafe {
            let sub = format!("Software\\WindowLoopTest_{}", std::process::id());
            let mut key = null_mut();
            let code = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                w(&sub).as_ptr(),
                0,
                null(),
                REG_OPTION_VOLATILE,
                KEY_ALL_ACCESS,
                null(),
                &mut key,
                null_mut(),
            );
            assert_eq!(code, ERROR_SUCCESS);
            RegCloseKey(key);
            let empty = startup(HKEY_CURRENT_USER, &sub);
            let a = write_startup(HKEY_CURRENT_USER, &sub, true);
            let on = startup(HKEY_CURRENT_USER, &sub);
            let b = write_startup(HKEY_CURRENT_USER, &sub, false);
            let off = startup(HKEY_CURRENT_USER, &sub);
            assert_eq!(
                RegDeleteKeyW(HKEY_CURRENT_USER, w(&sub).as_ptr()),
                ERROR_SUCCESS
            );
            assert_eq!(empty, Ok(None));
            assert!(a.is_ok() && b.is_ok());
            assert_eq!(on, Ok(Some(command())));
            assert_eq!(off, Ok(None));
        }
    }
    #[test]
    fn menu_checks() {
        unsafe {
            let m = CreatePopupMenu();
            append(m, Preferences { size: 3, layout: 4 }, true);
            assert_ne!(GetMenuState(m, 5, MF_BYCOMMAND) & MF_CHECKED, 0);
            let sizes = GetSubMenu(m, 2);
            let grids = GetSubMenu(m, 3);
            assert_eq!(GetMenuItemCount(sizes), SIZES.len() as i32);
            assert_eq!(GetMenuItemCount(grids), LAYOUTS.len() as i32);
            assert_ne!(GetMenuState(sizes, 103, MF_BYCOMMAND) & MF_CHECKED, 0);
            assert_eq!(GetMenuState(sizes, 102, MF_BYCOMMAND) & MF_CHECKED, 0);
            assert_ne!(GetMenuState(grids, 204, MF_BYCOMMAND) & MF_CHECKED, 0);
            DestroyMenu(m);
        }
    }
}
