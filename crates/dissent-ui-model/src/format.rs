//! Sizes, rates and file rules for the composer, message cards and transfer views: a port of the web UI's
//! `lib/attachments.ts`, `components/transfers/format.ts` and the pure half of `lib/limits.ts`. Units are binary
//! (1 KB = 1024 bytes), as the engine counts them.

use crate::text::{js_trim, rounded, to_fixed1};

pub const KB: u64 = 1024;
pub const MB: u64 = 1024 * KB;
pub const GB: u64 = 1024 * MB;
pub const TB: u64 = 1024 * GB;

/// The file format's ceiling: no download can take a larger file.
pub const MAX_FILE_BYTES: u64 = TB;
pub const MAX_FILE_LABEL: &str = "1 TB";

/// A byte count: "512 B", "1.5 KB", "12.0 MB", "1.2 GB" (one decimal from KB up; GB is the largest unit).
pub fn format_bytes(n: f64) -> String {
    let (kb, mb, gb) = (KB as f64, MB as f64, GB as f64);
    if n >= gb {
        format!("{} GB", to_fixed1(n / gb))
    } else if n >= mb {
        format!("{} MB", to_fixed1(n / mb))
    } else if n >= kb {
        format!("{} KB", to_fixed1(n / kb))
    } else {
        // JavaScript prints a whole number without a fraction, as Rust's `{}` does for an f64.
        format!("{n} B")
    }
}

/// A file's size, or "size unknown".
pub fn format_size(bytes: Option<u64>) -> String {
    match bytes {
        Some(n) => format_bytes(n as f64),
        None => "size unknown".into(),
    }
}

/// A rate: from 1 MB/s up in MB/s, slower ones as a size per second.
pub fn format_rate(bytes_per_second: f64) -> String {
    let mb = MB as f64;
    if bytes_per_second >= mb {
        format!("{} MB/s", to_fixed1(bytes_per_second / mb))
    } else {
        format!("{}/s", format_bytes(bytes_per_second))
    }
}

/// Transferred and total for long downloads: "1.2 GB of 9.8 GB · 12%". `progress` is 0 to 1 (clamped). With no size
/// (or 0), only the percentage.
pub fn transfer_text(progress: f64, size: Option<u64>) -> String {
    let p = if progress.is_nan() { 0.0 } else { progress.clamp(0.0, 1.0) };
    let pct = format!("{}%", (p * 100.0).round());
    match size {
        Some(size) if size > 0 => format!("{} of {} · {pct}", format_bytes(p * size as f64), format_size(Some(size))),
        _ => pct,
    }
}

/// The real extension, lowercase: the part after the last dot (1 to 8 ASCII letters or digits), so "invoice.pdf.exe"
/// reports "exe". Empty when there is none.
pub fn ext_of(name: &str) -> String {
    let name = js_trim(name);
    let Some(dot) = name.rfind('.') else { return String::new() };
    let ext = &name[dot + 1..];
    if (1..=8).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()) {
        ext.to_ascii_lowercase()
    } else {
        String::new()
    }
}

/// The last part of a path, by `/` or `\`, or "file".
pub fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().filter(|s| !s.is_empty()).unwrap_or("file")
}

/// Whether a file is over [`MAX_FILE_BYTES`].
pub fn is_over_limit(size: Option<u64>) -> bool {
    size.is_some_and(|s| s > MAX_FILE_BYTES)
}

const MIME_BY_EXT: [(&str, &str); 18] = [
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("svg", "image/svg+xml"),
    ("mp3", "audio/mpeg"),
    ("wav", "audio/wav"),
    ("ogg", "audio/ogg"),
    ("mp4", "video/mp4"),
    ("mkv", "video/x-matroska"),
    ("webm", "video/webm"),
    ("pdf", "application/pdf"),
    ("zip", "application/zip"),
    ("txt", "text/plain"),
    ("md", "text/markdown"),
    ("csv", "text/csv"),
    ("json", "application/json"),
];

/// The type a file's name suggests, or `application/octet-stream`.
pub fn guess_mime(name: &str) -> &'static str {
    let ext = ext_of(name);
    MIME_BY_EXT.iter().find(|(e, _)| *e == ext).map_or("application/octet-stream", |(_, m)| m)
}

/// An image the app shows as a picture. SVG never is: it stays a file card.
pub fn is_image(mime: Option<&str>) -> bool {
    mime.is_some_and(|m| m.starts_with("image/") && !m.contains("svg"))
}

/// A video file. The engine sends its first frame as a thumbnail when it can decode it.
pub fn is_video(mime: Option<&str>) -> bool {
    mime.is_some_and(|m| m.starts_with("video/"))
}

/// The icon a file card shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileIcon {
    Image,
    Audio,
    Video,
    Archive,
    Code,
    Text,
    File,
}

const ARCHIVE: [&str; 8] = ["zip", "7z", "rar", "gz", "tgz", "tar", "xz", "bz2"];
const CODE: [&str; 17] = ["js", "mjs", "ts", "rs", "py", "json", "html", "css", "toml", "yaml", "yml", "sh", "c", "h", "cpp", "go", "java"];
const TEXT: [&str; 8] = ["md", "txt", "pdf", "doc", "docx", "rtf", "csv", "log"];

/// The icon for a file, by its type and name.
pub fn icon_for(mime: Option<&str>, name: Option<&str>) -> FileIcon {
    let m = mime.unwrap_or("");
    let ext = ext_of(name.unwrap_or(""));
    let ext = ext.as_str();
    if is_image(mime) {
        FileIcon::Image
    } else if m.starts_with("audio/") {
        FileIcon::Audio
    } else if m.starts_with("video/") {
        FileIcon::Video
    } else if ARCHIVE.contains(&ext) || ["zip", "tar", "gzip", "7z", "rar", "compressed"].iter().any(|w| m.contains(w)) {
        FileIcon::Archive
    } else if CODE.contains(&ext) {
        FileIcon::Code
    } else if TEXT.contains(&ext) || m.starts_with("text/") || m == "application/pdf" {
        FileIcon::Text
    } else {
        FileIcon::File
    }
}

/// What the engine says a risky file is (`FileDanger` on the wire, snake_case).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileDanger {
    Program,
    Installer,
    Script,
    Shortcut,
    Macro,
    DiskImage,
    Unchecked,
}

impl FileDanger {
    /// What the file card says about it.
    pub fn text(self) -> &'static str {
        match self {
            Self::Program => "This is a program. Opening it runs it on this computer.",
            Self::Installer => "This is an installer. Opening it can change this computer.",
            Self::Script => "This is a script. Opening it can run commands on this computer.",
            Self::Shortcut => "This is a shortcut. Opening it can start a program or a web page.",
            Self::Macro => "This document has macros, which can run code on this computer.",
            Self::DiskImage => "This is a disk image. It can hold programs that run on this computer.",
            Self::Unchecked => "Dissent could not check what this file is, so treat it like a program.",
        }
    }
}

/// The smallest and largest size limit, and the default.
pub const MIN_LIMIT: u64 = MB;
pub const MAX_LIMIT: u64 = TB;
pub const DEFAULT_LIMIT: u64 = 10 * GB;
/// The most Dissent 0.1.35 and earlier accept.
pub const RELEASED_LIMIT: u64 = 10 * GB;
pub const OLDER_VERSIONS_NOTE: &str = "Members on Dissent 0.1.35 or earlier can’t download files over 10 GB.";

/// The unit a size limit is typed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeUnit {
    Mb,
    Gb,
    Tb,
}

impl SizeUnit {
    pub fn bytes(self) -> u64 {
        match self {
            Self::Mb => MB,
            Self::Gb => GB,
            Self::Tb => TB,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Mb => "MB",
            Self::Gb => "GB",
            Self::Tb => "TB",
        }
    }
}

/// A limit as people read it: "10 GB", "1.5 GB", "512 MB".
pub fn limit_label(bytes: u64) -> String {
    let unit = if bytes >= TB {
        SizeUnit::Tb
    } else if bytes >= GB {
        SizeUnit::Gb
    } else {
        SizeUnit::Mb
    };
    format!("{} {}", rounded(bytes as f64 / unit.bytes() as f64, 1), unit.label())
}

/// The unit a stored limit is shown in, and its number in that unit (up to three decimals).
pub fn split_limit(bytes: u64) -> (String, SizeUnit) {
    let unit = if bytes >= TB {
        SizeUnit::Tb
    } else if bytes >= GB {
        SizeUnit::Gb
    } else {
        SizeUnit::Mb
    };
    (rounded(bytes as f64 / unit.bytes() as f64, 3), unit)
}

/// The bytes a typed number and unit mean, or why they are not a limit.
pub fn parse_limit(value: &str, unit: SizeUnit) -> Result<u64, &'static str> {
    let typed = js_trim(value);
    let n = typed.parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0).ok_or("Enter a size.")?;
    let bytes = (n * unit.bytes() as f64).round();
    if bytes < MIN_LIMIT as f64 {
        return Err("The smallest limit is 1 MB.");
    }
    if bytes > MAX_LIMIT as f64 {
        return Err("The largest limit is 1 TB.");
    }
    Ok(bytes as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_use_binary_units_with_one_decimal() {
        assert_eq!(format_size(None), "size unknown");
        assert_eq!(format_size(Some(0)), "0 B");
        assert_eq!(format_size(Some(1023)), "1023 B");
        assert_eq!(format_size(Some(1024)), "1.0 KB");
        assert_eq!(format_size(Some(1280)), "1.3 KB", "an exact tie rounds up, as toFixed does");
        assert_eq!(format_size(Some(5 * MB)), "5.0 MB");
        assert_eq!(format_size(Some(3 * TB)), "3072.0 GB");
        assert_eq!(format_rate(2.5 * MB as f64), "2.5 MB/s");
        assert_eq!(format_rate(512.0), "512 B/s");
        assert_eq!(format_rate(2048.0), "2.0 KB/s");
    }

    #[test]
    fn transfer_text_shows_done_of_total_and_percent() {
        assert_eq!(transfer_text(0.12, Some(10 * GB)), "1.2 GB of 10.0 GB · 12%");
        assert_eq!(transfer_text(0.5, None), "50%");
        assert_eq!(transfer_text(2.0, Some(0)), "100%");
        assert_eq!(transfer_text(-1.0, Some(100)), "0 B of 100 B · 0%");
        assert_eq!(transfer_text(f64::NAN, Some(100)), "0 B of 100 B · 0%");
        assert_eq!(transfer_text(0.005, Some(1000)), "5 B of 1000 B · 1%");
    }

    #[test]
    fn extensions_names_and_types() {
        assert_eq!(ext_of("invoice.pdf.exe"), "exe");
        assert_eq!(ext_of(" Photo.JPG "), "jpg");
        assert_eq!(ext_of("noext"), "");
        assert_eq!(ext_of("a.toolongext"), "");
        assert_eq!(ext_of("a.b-c"), "");
        assert_eq!(base_name("C:\\a\\b.png"), "b.png");
        assert_eq!(base_name("/x/y/"), "file");
        assert_eq!(guess_mime("a.PNG"), "image/png");
        assert_eq!(guess_mime("a.bin"), "application/octet-stream");
        assert!(is_over_limit(Some(TB + 1)));
        assert!(!is_over_limit(Some(TB)));
        assert!(!is_over_limit(None));
    }

    #[test]
    fn svg_is_never_an_image_and_icons_follow_type_then_name() {
        assert!(is_image(Some("image/png")));
        assert!(!is_image(Some("image/svg+xml")));
        assert!(is_video(Some("video/mp4")));
        assert_eq!(icon_for(Some("image/svg+xml"), Some("a.svg")), FileIcon::File);
        assert_eq!(icon_for(Some("image/webp"), None), FileIcon::Image);
        assert_eq!(icon_for(Some("audio/ogg"), None), FileIcon::Audio);
        assert_eq!(icon_for(Some("application/x-7z-compressed"), Some("a.bin")), FileIcon::Archive);
        assert_eq!(icon_for(None, Some("main.rs")), FileIcon::Code);
        assert_eq!(icon_for(Some("application/pdf"), Some("x")), FileIcon::Text);
        assert_eq!(icon_for(None, Some("x.exe")), FileIcon::File);
    }

    #[test]
    fn danger_kinds_decode_from_the_engine() {
        let d: FileDanger = serde_json::from_str("\"disk_image\"").unwrap();
        assert_eq!(d, FileDanger::DiskImage);
        assert!(d.text().starts_with("This is a disk image."));
    }

    #[test]
    fn limits_read_and_parse() {
        assert_eq!(limit_label(10 * GB), "10 GB");
        assert_eq!(limit_label(GB + GB / 2), "1.5 GB");
        assert_eq!(limit_label(512 * MB), "512 MB");
        assert_eq!(limit_label(TB), "1 TB");
        assert_eq!(split_limit(1536 * MB), ("1.5".into(), SizeUnit::Gb));
        assert_eq!(parse_limit(" 2 ", SizeUnit::Gb), Ok(2 * GB));
        assert_eq!(parse_limit("", SizeUnit::Gb), Err("Enter a size."));
        assert_eq!(parse_limit("-1", SizeUnit::Gb), Err("Enter a size."));
        assert_eq!(parse_limit("abc", SizeUnit::Gb), Err("Enter a size."));
        assert_eq!(parse_limit("0.5", SizeUnit::Mb), Err("The smallest limit is 1 MB."));
        assert_eq!(parse_limit("1.1", SizeUnit::Tb), Err("The largest limit is 1 TB."));
    }
}
