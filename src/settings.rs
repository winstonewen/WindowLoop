use super::*;
use crate::layout::{Preferences, LAYOUTS, SIZES};
use windows_sys::Win32::System::Registry::*;
#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u8)]
pub enum Feature {
    Switcher,
    Folders,
    Pins,
    Promote,
    Drag,
    Click,
    Close,
    Previews,
    Glass,
    Wheel,
    Navigation,
    MergeDrag,
    RaiseGroup,
    NormalFirst,
}
const OPTIONS: &[(Feature, &str, &str)] = &[
    (Switcher, "switcher", "接管 Alt+Tab"),
    (Folders, "folders", "窗口文件夹"),
    (MergeDrag, "merge_drag", "拖到中央合并窗口"),
    (RaiseGroup, "raise_group", "切换文件夹时调出全部窗口"),
    (NormalFirst, "normal_first", "文件夹内普通窗口优先"),
    (Pins, "pins", "固定窗口"),
    (Promote, "promote", "最近使用的未固定窗口置前"),
    (Drag, "drag", "拖动排序"),
    (Click, "click", "单击切换"),
    (Close, "close", "窗口关闭按钮"),
    (Previews, "previews", "实时缩略图"),
    (Glass, "glass", "毛玻璃背景"),
    (Wheel, "wheel", "鼠标滚轮翻页"),
    (Navigation, "navigation", "方向键和翻页键"),
];
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Features(u32);
impl Features {
    pub fn on(self, f: Feature) -> bool {
        self.0 & (1 << f as u8) == 0
    }
    pub fn load(path: &std::path::Path) -> Self {
        let mut flags = Self::default();
        let text = std::fs::read_to_string(path).unwrap_or_default();
        for line in text.lines() {
            if let Some((key, "0")) = line.trim().split_once('=') {
                if let Some(&(f, _, _)) = OPTIONS.iter().find(|(_, name, _)| *name == key) {
                    flags.0 |= 1 << f as u8;
                }
            }
        }
        flags
    }
    pub fn save(self, prefs: Preferences, path: &std::path::Path) -> std::io::Result<()> {
        let mut text = String::from("[features]\r\n");
        for &(f, key, _) in OPTIONS {
            text.push_str(&format!("{key}={}\r\n", self.on(f) as u8));
        }
        prefs.save_with(path, &text)
    }
    pub unsafe fn menu(self, parent: HMENU) {
        let m = CreatePopupMenu();
        for (i, &(f, _, title)) in OPTIONS.iter().enumerate() {
            AppendMenuW(
                m,
                MF_STRING | if self.on(f) { MF_CHECKED } else { 0 },
                300 + i,
                w(title).as_ptr(),
            );
        }
        AppendMenuW(parent, MF_POPUP, m as usize, w("功能开关").as_ptr());
    }
}
impl State {
    pub fn apply_features(&mut self) {
        ENABLED.store(self.features.on(Switcher), SeqCst);
        NAVIGATION.store(self.features.on(Navigation), SeqCst);
        self.order.expand = !self.features.on(Folders);
        self.order.ignore_pins = !self.features.on(Pins);
        self.order.normalize();
        self.ids = self.order.active();
    }
    pub unsafe fn toggle_feature(&mut self, index: usize) {
        let Some(&(f, _, _)) = OPTIONS.get(index) else {
            return;
        };
        let mut next = self.features;
        next.0 ^= 1 << f as u8;
        if next
            .save(self.prefs, &self.path.with_extension("ini"))
            .is_err()
        {
            notify("无法保存功能开关，请检查定序目录的写入权限。");
            return;
        }
        self.features = next;
        self.apply_features();
        if self.tray_ready {
            tray(self, NIM_MODIFY);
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
    append(menu, p, startup_enabled())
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
    if s.features.save(p, &s.path.with_extension("ini")).is_err() {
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
    fn flags_survive_layout_changes_and_legacy_ini() {
        let path =
            std::env::temp_dir().join(format!("WindowLoop-flags-{}.ini", std::process::id()));
        std::fs::write(&path, "[panel]\r\nsize=150\r\nlayout=five\r\n").unwrap();
        let mut flags = Features::load(&path);
        let prefs = Preferences::load(&path);
        assert_eq!(prefs.layout, 6);
        for &(f, _, _) in OPTIONS {
            assert!(flags.on(f));
            flags.0 ^= 1 << f as u8;
            flags.save(prefs, &path).unwrap();
            assert_eq!(Features::load(&path), flags);
            assert_eq!(Preferences::load(&path), prefs);
        }
        flags.save(Preferences::default(), &path).unwrap();
        assert_eq!(Features::load(&path), flags);
        std::fs::remove_file(path).unwrap();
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
