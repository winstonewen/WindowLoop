use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering::SeqCst};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Lang {
    En = 0,
    Zh = 1,
}

static CURRENT: AtomicU8 = AtomicU8::new(0);
static OVERRIDE: AtomicU8 = AtomicU8::new(0); // 0 = auto, 1 = en, 2 = zh

#[link(name = "kernel32")]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

pub fn detect_system() -> Lang {
    let primary = unsafe { GetUserDefaultUILanguage() } & 0x03ff;
    if primary == 0x04 {
        Lang::Zh
    } else {
        Lang::En
    }
}

pub fn parse(value: &str) -> Option<Lang> {
    let v = value.trim().to_ascii_lowercase();
    if v == "zh" || v.starts_with("zh-") || v.starts_with("zh_") {
        Some(Lang::Zh)
    } else if v == "en" || v.starts_with("en-") || v.starts_with("en_") {
        Some(Lang::En)
    } else {
        None
    }
}

pub fn init(ini_path: &Path) {
    let mut ini_override = None;
    if let Ok(text) = std::fs::read_to_string(ini_path) {
        for line in text.lines() {
            if let Some((key, val)) = line.trim().split_once('=') {
                if key.trim() == "lang" {
                    ini_override = parse(val);
                }
            }
        }
    }
    OVERRIDE.store(
        match ini_override {
            None => 0,
            Some(Lang::En) => 1,
            Some(Lang::Zh) => 2,
        },
        SeqCst,
    );
    let resolved = std::env::var("WINDOWLOOP_LANG")
        .ok()
        .and_then(|v| parse(&v))
        .or(ini_override)
        .unwrap_or_else(detect_system);
    CURRENT.store(resolved as u8, SeqCst);
}

pub fn is_zh() -> bool {
    CURRENT.load(SeqCst) == Lang::Zh as u8
}

pub fn ini_override_line() -> &'static str {
    match OVERRIDE.load(SeqCst) {
        1 => "lang=en\r\n",
        2 => "lang=zh\r\n",
        _ => "",
    }
}

pub fn tr<'a>(zh: &'a str, en: &'a str) -> &'a str {
    if is_zh() {
        zh
    } else {
        en
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_ini_override() {
        assert_eq!(parse("zh"), Some(Lang::Zh));
        assert_eq!(parse("zh-CN"), Some(Lang::Zh));
        assert_eq!(parse("ZH_TW"), Some(Lang::Zh));
        assert_eq!(parse("en"), Some(Lang::En));
        assert_eq!(parse("en-US"), Some(Lang::En));
        assert_eq!(parse("auto"), None);
        let path =
            std::env::temp_dir().join(format!("WindowLoop-lang-{}.ini", std::process::id()));
        std::fs::write(&path, "[features]\r\nlang=en\r\n").unwrap();
        init(&path);
        assert_eq!(ini_override_line(), "lang=en\r\n");
        std::fs::write(&path, "[features]\r\nlang=zh\r\n").unwrap();
        init(&path);
        assert_eq!(ini_override_line(), "lang=zh\r\n");
        std::fs::remove_file(&path).unwrap();
        init(&path);
        assert_eq!(ini_override_line(), "");
    }
}
