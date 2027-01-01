use super::*;
use windows_sys::Win32::System::Registry::*;
#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u8)]
pub enum Feature {
    Folders,
    Glass,
    PinMru,
    AutoUpdate,
}
const OPTIONS: &[(Feature, &str, &str, &str, bool)] = &[
    (Folders, "folders", "窗口文件夹", "Window Folders", true),
    (Glass, "glass", "毛玻璃背景", "Liquid Glass", true),
    (
        PinMru,
        "pin_mru",
        "按最近使用排序",
        "Sort by Recently Used",
        false,
    ),
    (
        AutoUpdate,
        "auto_update",
        "自动检查更新",
        "Auto-Update",
        true,
    ),
];
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Features(u32);
impl Features {
    fn default_on(f: Feature) -> bool {
        OPTIONS
            .iter()
            .find(|&&(feat, ..)| feat == f)
            .is_some_and(|&(.., def)| def)
    }
    pub fn on(self, f: Feature) -> bool {
        Self::default_on(f) ^ ((self.0 & (1 << f as u8)) != 0)
    }
    pub fn set(&mut self, f: Feature, enabled: bool) {
        if enabled == Self::default_on(f) {
            self.0 &= !(1 << f as u8);
        } else {
            self.0 |= 1 << f as u8;
        }
    }
    pub fn load(path: &std::path::Path) -> Self {
        let mut flags = Self::default();
        let text = std::fs::read_to_string(path).unwrap_or_default();
        for line in text.lines() {
            if let Some((key, val)) = line.trim().split_once('=') {
                if let Some(&(f, ..)) = OPTIONS.iter().find(|(_, name, ..)| *name == key) {
                    match val.trim() {
                        "0" => flags.set(f, false),
                        "1" => flags.set(f, true),
                        _ => {}
                    }
                }
            }
        }
        flags
    }
    pub fn save(self, path: &std::path::Path) -> std::io::Result<()> {
        let mut text = String::from("[features]\r\n");
        for &(f, key, ..) in OPTIONS {
            text.push_str(&format!("{key}={}\r\n", self.on(f) as u8));
        }
        let lang_line = i18n::ini_override_line();
        if !lang_line.is_empty() {
            text.push_str(lang_line);
        }
        let temp = path.with_extension("ini.tmp");
        std::fs::write(&temp, text)?;
        std::fs::rename(temp, path)
    }
    pub unsafe fn menu(self, parent: HMENU) {
        let m = CreatePopupMenu();
        for (i, &(f, _, zh, en, _)) in OPTIONS.iter().enumerate() {
            AppendMenuW(
                m,
                MF_STRING | if self.on(f) { MF_CHECKED } else { 0 },
                300 + i,
                w(i18n::tr(zh, en)).as_ptr(),
            );
        }
        AppendMenuW(
            parent,
            MF_POPUP,
            m as usize,
            w(i18n::tr("功能开关", "Features")).as_ptr(),
        );
    }
}
impl State {
    pub fn apply_features(&mut self) {
        let recent_all = self.features.on(PinMru);
        self.order.expand = !self.features.on(Folders);
        self.order.ignore_pins = recent_all;
        self.order.sort_recent = recent_all;
        self.order.normalize();
        if recent_all {
            self.sync_order_to_recent();
        }
        self.ids = self.order.active();
    }
    pub unsafe fn toggle_feature(&mut self, index: usize) {
        let Some(&(f, ..)) = OPTIONS.get(index) else {
            return;
        };
        let mut next = self.features;
        next.0 ^= 1 << f as u8;
        if next.save(&self.path.with_extension("ini")).is_err() {
            notify(i18n::tr(
                "无法保存功能开关，请检查定序目录的写入权限。",
                "Unable to save feature settings. Please check write permissions for the WindowLoop directory.",
            ));
            return;
        }
        self.features = next;
        self.apply_features();
        if f == AutoUpdate && self.h != 0 {
            if self.features.on(AutoUpdate) {
                SetTimer(hwnd(self.h), TIMER_UPDATE_CHECK, 5_000, None);
            } else {
                KillTimer(hwnd(self.h), TIMER_UPDATE_CHECK);
            }
        }
    }
}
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
unsafe fn startup_matches(root: HKEY, key: &str) -> bool {
    startup(root, key) == Ok(Some(command()))
}

pub unsafe fn startup_enabled() -> bool {
    startup_matches(HKEY_CURRENT_USER, RUN)
}

pub unsafe fn toggle_startup() {
    let result = startup(HKEY_CURRENT_USER, RUN).and_then(|entry| {
        if let Some(path) = entry {
            if path == command() {
                return write_startup(HKEY_CURRENT_USER, RUN, false);
            }
            if MessageBoxW(
                null_mut(),
                w(i18n::tr(
                    "登录启动项指向另一个版本。要改为当前的定序程序吗？",
                    "The startup entry points to another copy of WindowLoop. Update it to use this executable?",
                ))
                .as_ptr(),
                w(i18n::tr(
                    "定序 · 开机自动启动",
                    "WindowLoop · Launch at Startup",
                ))
                .as_ptr(),
                MB_YESNO | MB_DEFBUTTON2,
            ) != IDYES
            {
                return Ok(());
            }
        }
        write_startup(HKEY_CURRENT_USER, RUN, true)
    });
    if let Err(code) = result {
        let msg = if i18n::is_zh() {
            format!("无法更改启动项，请检查当前用户的启动权限或程序路径。\nWindows 错误码 {code}")
        } else {
            format!("Unable to update the startup entry. Please check user permissions and path.\nWindows error code {code}")
        };
        notify(&msg)
    }
}
pub unsafe fn append(menu: HMENU, enabled: bool) {
    AppendMenuW(
        menu,
        MF_STRING | if enabled { MF_CHECKED } else { 0 },
        5,
        w(i18n::tr("开机自动启动", "Launch at Startup")).as_ptr(),
    );
}
pub unsafe fn add_menu(menu: HMENU) {
    append(menu, startup_enabled())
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
            assert!(!startup_matches(HKEY_CURRENT_USER, &sub));
            let a = write_startup(HKEY_CURRENT_USER, &sub, true);
            let on = startup(HKEY_CURRENT_USER, &sub);
            assert!(startup_matches(HKEY_CURRENT_USER, &sub));
            let b = write_startup(HKEY_CURRENT_USER, &sub, false);
            let off = startup(HKEY_CURRENT_USER, &sub);
            assert!(!startup_matches(HKEY_CURRENT_USER, &sub));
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
    fn flags_survive_legacy_ini() {
        let path =
            std::env::temp_dir().join(format!("WindowLoop-flags-{}.ini", std::process::id()));
        std::fs::write(
            &path,
            "[panel]\r\nsize=150\r\nlayout=five\r\n[features]\r\npins=0\r\ndrag=0\r\nglass=0\r\n",
        )
        .unwrap();
        let legacy = Features::load(&path);
        assert!(legacy.on(Folders));
        assert!(!legacy.on(Glass));
        assert!(!legacy.on(PinMru));
        assert!(legacy.on(AutoUpdate));
        std::fs::write(&path, "[panel]\r\nsize=150\r\nlayout=five\r\n").unwrap();
        let mut flags = Features::load(&path);
        for &(f, _, _, _, def) in OPTIONS {
            assert_eq!(flags.on(f), def);
            flags.0 ^= 1 << f as u8;
            flags.save(&path).unwrap();
            assert_eq!(Features::load(&path), flags);
        }
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn menu_checks() {
        unsafe {
            let m = CreatePopupMenu();
            append(m, true);
            assert_ne!(GetMenuState(m, 5, MF_BYCOMMAND) & MF_CHECKED, 0);
            let mut flags = Features::default();
            flags.set(Glass, false);
            flags.set(PinMru, true);
            flags.menu(m);
            let features = GetSubMenu(m, 1);
            assert_eq!(GetMenuItemCount(features), 4);
            assert_ne!(GetMenuState(features, 300, MF_BYCOMMAND) & MF_CHECKED, 0);
            assert_eq!(GetMenuState(features, 301, MF_BYCOMMAND) & MF_CHECKED, 0);
            assert_ne!(GetMenuState(features, 302, MF_BYCOMMAND) & MF_CHECKED, 0);
            assert_ne!(GetMenuState(features, 303, MF_BYCOMMAND) & MF_CHECKED, 0);
            DestroyMenu(m);
        }
    }
}
