//! Portuguese and English. Both texts sit side by side where they are used, so none can be missing.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Pt,
    En,
}

impl Lang {
    pub fn t(self, pt: &'static str, en: &'static str) -> &'static str {
        match self {
            Lang::Pt => pt,
            Lang::En => en,
        }
    }

    pub fn of_windows() -> Lang {
        const PORTUGUESE: u16 = 0x16;
        let id = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
        if id & 0x3ff == PORTUGUESE { Lang::Pt } else { Lang::En }
    }
}
