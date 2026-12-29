//! Sealed pictures (a port of the web UI's `lib/pictures.ts`): the engine writes avatars, icons, banners and
//! thumbnails as sealed files, and a view names them by path. The web UI turned each path into a URL of its `dimg`
//! scheme; the native app opens the path through the vault instead. Both need to know which values are local paths
//! and which keys of a view hold pictures, which is what lives here. The conversion is the caller's.

use serde_json::Value;

/// An absolute file path as the engine writes one: `C:\...` or `\\server\...` on Windows, `/...` elsewhere. A URL
/// (`http://...`, `data:...`) or a protocol-relative `//...` is not one.
pub fn is_local_path(value: &str) -> bool {
    let b = value.as_bytes();
    let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/');
    drive || value.starts_with("\\\\") || (value.starts_with('/') && !value.starts_with("//"))
}

/// A picture's source: a local path through `convert`, or the value as it is when it is already a URL. `None` for no
/// picture, or when `convert` cannot convert it.
pub fn picture_src(path: Option<&str>, convert: impl Fn(&str) -> Option<String>) -> Option<String> {
    let path = path.filter(|p| !p.is_empty())?;
    if !is_local_path(path) {
        return Some(path.to_string());
    }
    convert(path)
}

/// The keys under which a view holds a sealed picture.
pub const PICTURE_KEYS: [&str; 7] =
    ["avatar", "icon", "icon_poster", "banner", "banner_poster", "decoration_image", "decoration_poster"];

/// Converts the local picture paths in a JSON view, under [`PICTURE_KEYS`] only, through `convert` (a path it cannot
/// convert is left as it is). Downloads (`local_path`) and thumbnails (`thumb.path`) are not pictures of a view.
pub fn picture_urls(value: &mut Value, convert: &impl Fn(&str) -> Option<String>) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(|v| picture_urls(v, convert)),
        Value::Object(record) => {
            for (key, field) in record.iter_mut() {
                match field {
                    Value::String(s) if PICTURE_KEYS.contains(&key.as_str()) && is_local_path(s) => {
                        if let Some(url) = convert(s) {
                            *s = url;
                        }
                    }
                    Value::Array(_) | Value::Object(_) => picture_urls(field, convert),
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // encodeURIComponent: everything but A-Z a-z 0-9 - _ . ! ~ * ' ( ) is percent-encoded.
    fn encode_uri_component(s: &str) -> String {
        let mut out = String::new();
        for b in s.bytes() {
            if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
                out.push(b as char);
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
        out
    }

    // Tauri's convertFileSrc, as it builds a URL on Windows.
    fn dimg(path: &str) -> Option<String> {
        Some(format!("http://dimg.localhost/{}", encode_uri_component(path)))
    }

    #[test]
    fn a_local_path_is_converted_and_a_url_stays() {
        assert_eq!(picture_src(Some("C:\\data\\avatars\\a.webp"), dimg).as_deref(), Some("http://dimg.localhost/C%3A%5Cdata%5Cavatars%5Ca.webp"));
        assert_eq!(picture_src(Some("/home/ada/avatars/a.webp"), dimg).as_deref(), Some("http://dimg.localhost/%2Fhome%2Fada%2Favatars%2Fa.webp"));
        let url = "http://dimg.localhost/C%3A%5Cx.png";
        assert_eq!(picture_src(Some(url), dimg).as_deref(), Some(url), "a converted path is not converted twice");
        assert_eq!(picture_src(Some("data:image/png;base64,AAAA"), dimg).as_deref(), Some("data:image/png;base64,AAAA"));
        assert_eq!(picture_src(None, dimg), None);
        assert!(is_local_path("\\\\server\\share\\a.png"));
        assert!(!is_local_path("//cdn.example/a.png"));
    }

    #[test]
    fn a_view_has_its_picture_paths_converted_under_the_picture_keys_only() {
        let mut view = json!({
            "root_id": "r",
            "avatar": "C:\\p\\avatars\\a.webp",
            "banner": "/p/avatars/b.webp",
            "banner_preset": 3,
            "servers": [{ "id": "s", "icon": "C:\\p\\avatars\\i.webp", "icon_poster": null, "name": "/not/a/picture" }],
            "attachments": [{ "local_path": "C:\\Users\\ada\\Downloads\\photo.png", "thumb": { "path": "C:\\p\\thumbnails\\t.jpg" } }],
            "already": { "avatar": "http://dimg.localhost/x" },
        });
        picture_urls(&mut view, &dimg);
        assert_eq!(view["avatar"], "http://dimg.localhost/C%3A%5Cp%5Cavatars%5Ca.webp");
        assert_eq!(view["banner"], "http://dimg.localhost/%2Fp%2Favatars%2Fb.webp");
        assert_eq!(view["servers"][0]["icon"], "http://dimg.localhost/C%3A%5Cp%5Cavatars%5Ci.webp");
        assert_eq!(view["servers"][0]["icon_poster"], Value::Null);
        assert_eq!(view["servers"][0]["name"], "/not/a/picture", "other keys are left alone");
        // Downloads load as plain files, and a thumbnail through picture_src where it is shown.
        assert_eq!(view["attachments"][0]["local_path"], "C:\\Users\\ada\\Downloads\\photo.png");
        assert_eq!(view["attachments"][0]["thumb"]["path"], "C:\\p\\thumbnails\\t.jpg");
        assert_eq!(view["already"]["avatar"], "http://dimg.localhost/x");
    }
}
