//! Opening the pictures the engine keeps. Avatars, server icons, banners, thumbnails and link-preview pictures are
//! sealed at rest, so the views carry the sealed file's path and the UI asks here for the picture: the engine opens it
//! (`Engine::open_picture`, which refuses anything outside the picture folders) and the plaintext stays in memory.

use std::path::{Path, PathBuf};

use dissent_core::{CoreError, Engine};

/// An opened picture: its bytes and MIME type, such as `image/png`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
}

/// Why a picture could not be opened.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PictureError {
    /// The path is outside the picture folders, or leads out of them. Never served.
    #[error("that picture is not one Dissent keeps")]
    Forbidden,
    /// The picture is not there (yet).
    #[error("that picture is not there")]
    NotFound,
    #[error("could not open that picture: {0}")]
    Failed(String),
}

/// Opens the sealed picture at `path`, off the async runtime. The path is one a view gave (`avatar`, `icon`,
/// `banner`, a thumbnail's `path`, ...).
pub async fn open_picture(engine: &Engine, path: impl Into<PathBuf>) -> Result<Picture, PictureError> {
    let (engine, path) = (engine.clone(), path.into());
    match tokio::task::spawn_blocking(move || open_picture_blocking(&engine, &path)).await {
        Ok(result) => result,
        Err(e) => Err(PictureError::Failed(e.to_string())),
    }
}

/// [`open_picture`] on the calling thread. It reads and decrypts a file.
pub fn open_picture_blocking(engine: &Engine, path: &Path) -> Result<Picture, PictureError> {
    match engine.open_picture(path) {
        Ok((bytes, mime)) => Ok(Picture { bytes, mime }),
        Err(CoreError::Invalid(_)) => Err(PictureError::Forbidden),
        Err(CoreError::NotFound(_)) => Err(PictureError::NotFound),
        Err(e) => Err(PictureError::Failed(e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn ask(engine: &Engine, path: &Path) -> Result<Picture, PictureError> {
        open_picture(engine, path).await
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn kept_pictures_open_and_nothing_else_does() {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("dissent-dimg-{}-{nanos}", std::process::id()));
        let profile = dir.join("profile");
        std::fs::create_dir_all(&profile).unwrap();
        let net = dissent_core::NodeConfig {
            relay: dissent_core::RelayChoice::Disabled,
            loopback_only: true,
            dht_lookup: false,
            ..Default::default()
        };
        let (engine, _events) = Engine::start_with_options(
            dissent_identity::Identity::create(1_700_000_000_000),
            profile.clone(),
            net,
            dissent_core::test_support::vault_for(&profile),
            dissent_core::test_support::fast_timings(),
            None,
        )
        .await
        .expect("engine starts");

        let mut png = Vec::new();
        image::RgbaImage::from_pixel(1, 1, image::Rgba([1, 2, 3, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        engine.set_avatar(png.clone()).await.expect("avatar set");
        let avatar = PathBuf::from(engine.me().avatar.expect("the avatar is kept"));
        assert_ne!(std::fs::read(&avatar).unwrap(), png, "the avatar is sealed at rest");

        // A kept picture comes back decrypted and typed.
        let ok = ask(&engine, &avatar).await.expect("the avatar opens");
        assert_eq!(ok, Picture { bytes: png.clone(), mime: "image/png" });

        // So do the other folder's pictures, and a server's icon and banner: a photo's thumbnail is a JPEG.
        let server = engine.create_community("Pictures".into()).await.expect("server");
        let id: dissent_core::CommunityId = server.id.parse().unwrap();
        engine.set_community_icon(id, png.clone()).await.expect("icon");
        engine.set_community_banner(id, png.clone()).await.expect("banner");
        let view = engine.community_view(id).expect("the server opens");
        let general = view.channels.iter().find(|c| c.name == "general").expect("general").id.parse().unwrap();
        let photo = dir.join("photo.png");
        image::RgbImage::from_pixel(800, 400, image::Rgb([200, 40, 90])).save(&photo).unwrap();
        let sent = engine.send_files(id, general, vec![photo], String::new(), false).await.expect("photo sent");
        let thumb = PathBuf::from(sent.attachments[0].thumb.as_ref().and_then(|t| t.path.clone()).expect("own thumbnail kept"));
        assert_eq!(thumb.parent().and_then(|p| p.file_name()), Some(std::ffi::OsStr::new("thumbnails")));
        let thumb_answer = ask(&engine, &thumb).await.expect("the thumbnail opens");
        assert_eq!(thumb_answer.mime, "image/jpeg");
        assert!(image::load_from_memory(&thumb_answer.bytes).is_ok(), "the thumbnail decodes");
        for picture in [view.icon.clone(), view.banner.clone()] {
            let answer = ask(&engine, Path::new(&picture.expect("the server picture is kept"))).await;
            assert_eq!(answer.expect("the server picture opens").bytes, png);
        }

        // A store file beside the picture folders, a `..` escape out of them, a relative path and a file elsewhere on
        // disk are all refused.
        let outside = dir.join("outside.png");
        std::fs::write(&outside, &png).unwrap();
        let store_file = std::fs::read_dir(&profile)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.is_file())
            .expect("the profile holds a store file");
        let avatars = avatar.parent().unwrap();
        let escape = avatars.join("..").join(store_file.file_name().unwrap());
        for (what, path) in [
            ("a store file", store_file.clone()),
            ("a `..` escape", escape),
            ("a relative path", PathBuf::from("avatars/x.png")),
            ("a file elsewhere", outside.clone()),
        ] {
            assert_eq!(ask(&engine, &path).await, Err(PictureError::Forbidden), "{what} is refused");
        }

        // A link inside a picture folder that leads out of it is refused too. Windows needs developer mode or admin
        // rights to make one, so there the case runs only when it can.
        let link = avatars.join("link.png");
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&outside, &link).is_ok();
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_file(&outside, &link).is_ok();
        if linked {
            assert_eq!(ask(&engine, &link).await, Err(PictureError::Forbidden), "a link out is refused");
        } else {
            eprintln!("no rights to make a symlink here; the link case runs on Unix");
        }

        // A picture that isn't there is a 404.
        let missing = ask(&engine, &avatars.join("missing.png")).await;
        assert_eq!(missing, Err(PictureError::NotFound));

        engine.shutdown().await.expect("clean shutdown");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
