//! Numbers the way each language writes them: 1.652.077 and 1,5 KB, or 1,652,077 and 1.5 KB.

use crate::i18n::Lang;

fn decimal(text: String, l: Lang) -> String {
    if l == Lang::Pt { text.replace('.', ",") } else { text }
}

pub fn size(bytes: u64, l: Lang) -> String {
    if bytes < 1024 {
        return format!("{bytes} bytes");
    }
    let mut n = bytes as f64;
    let mut unit = "";
    for u in ["KB", "MB", "GB", "TB", "PB"] {
        n /= 1024.0;
        unit = u;
        if n < 1000.0 {
            break;
        }
    }
    decimal(if n < 100.0 { format!("{n:.1} {unit}") } else { format!("{n:.0} {unit}") }, l)
}

pub fn number(n: u64, l: Lang) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(if l == Lang::Pt { '.' } else { ',' });
        }
        out.push(c);
    }
    out
}

pub fn percent(fraction: f64, l: Lang) -> String {
    let n = format!("{:.1}", fraction * 100.0);
    decimal(if l == Lang::Pt { n + " %" } else { n + "%" }, l)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_each_language() {
        assert_eq!(size(500, Lang::Pt), "500 bytes");
        assert_eq!(size(1536, Lang::Pt), "1,5 KB");
        assert_eq!(size(1536, Lang::En), "1.5 KB");
        assert_eq!(size(250 << 30, Lang::Pt), "250 GB");
        assert_eq!(size((1.7 * (1u64 << 40) as f64) as u64, Lang::Pt), "1,7 TB");
        assert_eq!(size(u64::MAX, Lang::En), "16384 PB");
        assert_eq!(number(1_652_077, Lang::Pt), "1.652.077");
        assert_eq!(number(152_077, Lang::En), "152,077");
        assert_eq!(number(7, Lang::En), "7");
        assert_eq!(percent(0.574, Lang::Pt), "57,4 %");
    }
}
