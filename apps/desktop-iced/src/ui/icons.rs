//! Lucide icons (ISC, `assets/icons/LICENSE`): every icon the React UI imports from `lucide-react`, as SVG files
//! written from the installed package's icon data (stroke `currentColor`, so [`icon`] tints them).
//!
//! Variants carry the React import names; where lucide renamed an icon the file has the new name (`Smile` is
//! `face-slightly-smiling.svg`). [`Icons`] parses each SVG once at startup into an `svg::Handle` and hands out clones.

use iced::widget::svg;
use iced::{Color, Element, Length, Theme};

/// A lucide icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    /// `alarm-clock`
    AlarmClock,
    /// `arrow-down`
    ArrowDown,
    /// `arrow-left`
    ArrowLeft,
    /// `arrow-right`
    ArrowRight,
    /// `arrow-up`
    ArrowUp,
    /// `arrow-up-down`
    ArrowUpDown,
    /// `at-sign`
    AtSign,
    /// `badge-check`
    BadgeCheck,
    /// `ban`
    Ban,
    /// `bell`
    Bell,
    /// `bell-off`
    BellOff,
    /// `bell-ring`
    BellRing,
    /// `bookmark`
    Bookmark,
    /// `bookmark-x`
    BookmarkX,
    /// `bot`
    Bot,
    /// `camera`
    Camera,
    /// `chart-bar`
    ChartBar,
    /// `check` (also imported as `CheckIcon`)
    Check,
    /// `chevron-down`
    ChevronDown,
    /// `chevron-right` (also imported as `ChevronRightIcon`)
    ChevronRight,
    /// `chevron-up`
    ChevronUp,
    /// `circle` (also imported as `CircleIcon`)
    Circle,
    /// `circle-alert` (also imported as `AlertCircle`)
    CircleAlert,
    /// `circle-check`
    CircleCheck,
    /// `clock`
    Clock,
    /// `copy`
    Copy,
    /// `download`
    Download,
    /// `ellipsis`
    Ellipsis,
    /// `ellipsis-vertical`
    EllipsisVertical,
    /// `external-link`
    ExternalLink,
    /// `file`
    File,
    /// `file-archive`
    FileArchive,
    /// `file-headphone`
    FileAudio,
    /// `file-code`
    FileCode,
    /// `file-text`
    FileText,
    /// `file-play`
    FileVideo,
    /// `folder`
    Folder,
    /// `folder-down`
    FolderDown,
    /// `folder-input`
    FolderInput,
    /// `folder-open`
    FolderOpen,
    /// `folder-plus`
    FolderPlus,
    /// `forward`
    Forward,
    /// `hash`
    Hash,
    /// `headphones`
    Headphones,
    /// `image`
    Image,
    /// `inbox`
    Inbox,
    /// `info`
    Info,
    /// `key-round`
    KeyRound,
    /// `layers`
    Layers,
    /// `life-buoy`
    LifeBuoy,
    /// `link`
    Link,
    /// `link-2`
    Link2,
    /// `loader-circle`
    Loader2,
    /// `lock`
    Lock,
    /// `log-out`
    LogOut,
    /// `mail`
    Mail,
    /// `maximize`
    Maximize,
    /// `message-circle`
    MessageCircle,
    /// `message-square`
    MessageSquare,
    /// `mic`
    Mic,
    /// `mic-off`
    MicOff,
    /// `minimize`
    Minimize,
    /// `minus`
    Minus,
    /// `monitor`
    Monitor,
    /// `monitor-off`
    MonitorOff,
    /// `palette`
    Palette,
    /// `panel-right`
    PanelRight,
    /// `paperclip`
    Paperclip,
    /// `pause`
    Pause,
    /// `pencil`
    Pencil,
    /// `phone`
    Phone,
    /// `phone-off`
    PhoneOff,
    /// `pin`
    Pin,
    /// `pin-off`
    PinOff,
    /// `play`
    Play,
    /// `plus`
    Plus,
    /// `radio`
    Radio,
    /// `refresh-cw`
    RefreshCw,
    /// `reply`
    Reply,
    /// `rotate-ccw`
    RotateCcw,
    /// `rotate-cw`
    RotateCw,
    /// `search`
    Search,
    /// `send-horizontal`
    SendHorizontal,
    /// `server`
    Server,
    /// `settings`
    Settings,
    /// `settings-2`
    Settings2,
    /// `shield`
    Shield,
    /// `shield-alert`
    ShieldAlert,
    /// `shield-check`
    ShieldCheck,
    /// `shield-minus`
    ShieldMinus,
    /// `shield-plus`
    ShieldPlus,
    /// `face-slightly-smiling`
    Smile,
    /// `face-slightly-smiling-plus`
    SmilePlus,
    /// `square`
    Square,
    /// `trash`
    Trash2,
    /// `triangle-alert`
    TriangleAlert,
    /// `undo-2`
    Undo2,
    /// `upload`
    Upload,
    /// `user`
    User,
    /// `user-plus`
    UserPlus,
    /// `user-round`
    UserRound,
    /// `users`
    Users,
    /// `users-round`
    UsersRound,
    /// `video`
    Video,
    /// `video-off`
    VideoOff,
    /// `volume-2`
    Volume2,
    /// `volume-x`
    VolumeX,
    /// `wifi`
    Wifi,
    /// `x`
    X,
}

impl Icon {
    pub const ALL: [Icon; 109] = [
        Icon::AlarmClock,
        Icon::ArrowDown,
        Icon::ArrowLeft,
        Icon::ArrowRight,
        Icon::ArrowUp,
        Icon::ArrowUpDown,
        Icon::AtSign,
        Icon::BadgeCheck,
        Icon::Ban,
        Icon::Bell,
        Icon::BellOff,
        Icon::BellRing,
        Icon::Bookmark,
        Icon::BookmarkX,
        Icon::Bot,
        Icon::Camera,
        Icon::ChartBar,
        Icon::Check,
        Icon::ChevronDown,
        Icon::ChevronRight,
        Icon::ChevronUp,
        Icon::Circle,
        Icon::CircleAlert,
        Icon::CircleCheck,
        Icon::Clock,
        Icon::Copy,
        Icon::Download,
        Icon::Ellipsis,
        Icon::EllipsisVertical,
        Icon::ExternalLink,
        Icon::File,
        Icon::FileArchive,
        Icon::FileAudio,
        Icon::FileCode,
        Icon::FileText,
        Icon::FileVideo,
        Icon::Folder,
        Icon::FolderDown,
        Icon::FolderInput,
        Icon::FolderOpen,
        Icon::FolderPlus,
        Icon::Forward,
        Icon::Hash,
        Icon::Headphones,
        Icon::Image,
        Icon::Inbox,
        Icon::Info,
        Icon::KeyRound,
        Icon::Layers,
        Icon::LifeBuoy,
        Icon::Link,
        Icon::Link2,
        Icon::Loader2,
        Icon::Lock,
        Icon::LogOut,
        Icon::Mail,
        Icon::Maximize,
        Icon::MessageCircle,
        Icon::MessageSquare,
        Icon::Mic,
        Icon::MicOff,
        Icon::Minimize,
        Icon::Minus,
        Icon::Monitor,
        Icon::MonitorOff,
        Icon::Palette,
        Icon::PanelRight,
        Icon::Paperclip,
        Icon::Pause,
        Icon::Pencil,
        Icon::Phone,
        Icon::PhoneOff,
        Icon::Pin,
        Icon::PinOff,
        Icon::Play,
        Icon::Plus,
        Icon::Radio,
        Icon::RefreshCw,
        Icon::Reply,
        Icon::RotateCcw,
        Icon::RotateCw,
        Icon::Search,
        Icon::SendHorizontal,
        Icon::Server,
        Icon::Settings,
        Icon::Settings2,
        Icon::Shield,
        Icon::ShieldAlert,
        Icon::ShieldCheck,
        Icon::ShieldMinus,
        Icon::ShieldPlus,
        Icon::Smile,
        Icon::SmilePlus,
        Icon::Square,
        Icon::Trash2,
        Icon::TriangleAlert,
        Icon::Undo2,
        Icon::Upload,
        Icon::User,
        Icon::UserPlus,
        Icon::UserRound,
        Icon::Users,
        Icon::UsersRound,
        Icon::Video,
        Icon::VideoOff,
        Icon::Volume2,
        Icon::VolumeX,
        Icon::Wifi,
        Icon::X,
    ];

    /// The SVG source.
    pub fn svg(self) -> &'static [u8] {
        match self {
            Icon::AlarmClock => include_bytes!("../../assets/icons/alarm-clock.svg"),
            Icon::ArrowDown => include_bytes!("../../assets/icons/arrow-down.svg"),
            Icon::ArrowLeft => include_bytes!("../../assets/icons/arrow-left.svg"),
            Icon::ArrowRight => include_bytes!("../../assets/icons/arrow-right.svg"),
            Icon::ArrowUp => include_bytes!("../../assets/icons/arrow-up.svg"),
            Icon::ArrowUpDown => include_bytes!("../../assets/icons/arrow-up-down.svg"),
            Icon::AtSign => include_bytes!("../../assets/icons/at-sign.svg"),
            Icon::BadgeCheck => include_bytes!("../../assets/icons/badge-check.svg"),
            Icon::Ban => include_bytes!("../../assets/icons/ban.svg"),
            Icon::Bell => include_bytes!("../../assets/icons/bell.svg"),
            Icon::BellOff => include_bytes!("../../assets/icons/bell-off.svg"),
            Icon::BellRing => include_bytes!("../../assets/icons/bell-ring.svg"),
            Icon::Bookmark => include_bytes!("../../assets/icons/bookmark.svg"),
            Icon::BookmarkX => include_bytes!("../../assets/icons/bookmark-x.svg"),
            Icon::Bot => include_bytes!("../../assets/icons/bot.svg"),
            Icon::Camera => include_bytes!("../../assets/icons/camera.svg"),
            Icon::ChartBar => include_bytes!("../../assets/icons/chart-bar.svg"),
            Icon::Check => include_bytes!("../../assets/icons/check.svg"),
            Icon::ChevronDown => include_bytes!("../../assets/icons/chevron-down.svg"),
            Icon::ChevronRight => include_bytes!("../../assets/icons/chevron-right.svg"),
            Icon::ChevronUp => include_bytes!("../../assets/icons/chevron-up.svg"),
            Icon::Circle => include_bytes!("../../assets/icons/circle.svg"),
            Icon::CircleAlert => include_bytes!("../../assets/icons/circle-alert.svg"),
            Icon::CircleCheck => include_bytes!("../../assets/icons/circle-check.svg"),
            Icon::Clock => include_bytes!("../../assets/icons/clock.svg"),
            Icon::Copy => include_bytes!("../../assets/icons/copy.svg"),
            Icon::Download => include_bytes!("../../assets/icons/download.svg"),
            Icon::Ellipsis => include_bytes!("../../assets/icons/ellipsis.svg"),
            Icon::EllipsisVertical => include_bytes!("../../assets/icons/ellipsis-vertical.svg"),
            Icon::ExternalLink => include_bytes!("../../assets/icons/external-link.svg"),
            Icon::File => include_bytes!("../../assets/icons/file.svg"),
            Icon::FileArchive => include_bytes!("../../assets/icons/file-archive.svg"),
            Icon::FileAudio => include_bytes!("../../assets/icons/file-headphone.svg"),
            Icon::FileCode => include_bytes!("../../assets/icons/file-code.svg"),
            Icon::FileText => include_bytes!("../../assets/icons/file-text.svg"),
            Icon::FileVideo => include_bytes!("../../assets/icons/file-play.svg"),
            Icon::Folder => include_bytes!("../../assets/icons/folder.svg"),
            Icon::FolderDown => include_bytes!("../../assets/icons/folder-down.svg"),
            Icon::FolderInput => include_bytes!("../../assets/icons/folder-input.svg"),
            Icon::FolderOpen => include_bytes!("../../assets/icons/folder-open.svg"),
            Icon::FolderPlus => include_bytes!("../../assets/icons/folder-plus.svg"),
            Icon::Forward => include_bytes!("../../assets/icons/forward.svg"),
            Icon::Hash => include_bytes!("../../assets/icons/hash.svg"),
            Icon::Headphones => include_bytes!("../../assets/icons/headphones.svg"),
            Icon::Image => include_bytes!("../../assets/icons/image.svg"),
            Icon::Inbox => include_bytes!("../../assets/icons/inbox.svg"),
            Icon::Info => include_bytes!("../../assets/icons/info.svg"),
            Icon::KeyRound => include_bytes!("../../assets/icons/key-round.svg"),
            Icon::Layers => include_bytes!("../../assets/icons/layers.svg"),
            Icon::LifeBuoy => include_bytes!("../../assets/icons/life-buoy.svg"),
            Icon::Link => include_bytes!("../../assets/icons/link.svg"),
            Icon::Link2 => include_bytes!("../../assets/icons/link-2.svg"),
            Icon::Loader2 => include_bytes!("../../assets/icons/loader-circle.svg"),
            Icon::Lock => include_bytes!("../../assets/icons/lock.svg"),
            Icon::LogOut => include_bytes!("../../assets/icons/log-out.svg"),
            Icon::Mail => include_bytes!("../../assets/icons/mail.svg"),
            Icon::Maximize => include_bytes!("../../assets/icons/maximize.svg"),
            Icon::MessageCircle => include_bytes!("../../assets/icons/message-circle.svg"),
            Icon::MessageSquare => include_bytes!("../../assets/icons/message-square.svg"),
            Icon::Mic => include_bytes!("../../assets/icons/mic.svg"),
            Icon::MicOff => include_bytes!("../../assets/icons/mic-off.svg"),
            Icon::Minimize => include_bytes!("../../assets/icons/minimize.svg"),
            Icon::Minus => include_bytes!("../../assets/icons/minus.svg"),
            Icon::Monitor => include_bytes!("../../assets/icons/monitor.svg"),
            Icon::MonitorOff => include_bytes!("../../assets/icons/monitor-off.svg"),
            Icon::Palette => include_bytes!("../../assets/icons/palette.svg"),
            Icon::PanelRight => include_bytes!("../../assets/icons/panel-right.svg"),
            Icon::Paperclip => include_bytes!("../../assets/icons/paperclip.svg"),
            Icon::Pause => include_bytes!("../../assets/icons/pause.svg"),
            Icon::Pencil => include_bytes!("../../assets/icons/pencil.svg"),
            Icon::Phone => include_bytes!("../../assets/icons/phone.svg"),
            Icon::PhoneOff => include_bytes!("../../assets/icons/phone-off.svg"),
            Icon::Pin => include_bytes!("../../assets/icons/pin.svg"),
            Icon::PinOff => include_bytes!("../../assets/icons/pin-off.svg"),
            Icon::Play => include_bytes!("../../assets/icons/play.svg"),
            Icon::Plus => include_bytes!("../../assets/icons/plus.svg"),
            Icon::Radio => include_bytes!("../../assets/icons/radio.svg"),
            Icon::RefreshCw => include_bytes!("../../assets/icons/refresh-cw.svg"),
            Icon::Reply => include_bytes!("../../assets/icons/reply.svg"),
            Icon::RotateCcw => include_bytes!("../../assets/icons/rotate-ccw.svg"),
            Icon::RotateCw => include_bytes!("../../assets/icons/rotate-cw.svg"),
            Icon::Search => include_bytes!("../../assets/icons/search.svg"),
            Icon::SendHorizontal => include_bytes!("../../assets/icons/send-horizontal.svg"),
            Icon::Server => include_bytes!("../../assets/icons/server.svg"),
            Icon::Settings => include_bytes!("../../assets/icons/settings.svg"),
            Icon::Settings2 => include_bytes!("../../assets/icons/settings-2.svg"),
            Icon::Shield => include_bytes!("../../assets/icons/shield.svg"),
            Icon::ShieldAlert => include_bytes!("../../assets/icons/shield-alert.svg"),
            Icon::ShieldCheck => include_bytes!("../../assets/icons/shield-check.svg"),
            Icon::ShieldMinus => include_bytes!("../../assets/icons/shield-minus.svg"),
            Icon::ShieldPlus => include_bytes!("../../assets/icons/shield-plus.svg"),
            Icon::Smile => include_bytes!("../../assets/icons/face-slightly-smiling.svg"),
            Icon::SmilePlus => include_bytes!("../../assets/icons/face-slightly-smiling-plus.svg"),
            Icon::Square => include_bytes!("../../assets/icons/square.svg"),
            Icon::Trash2 => include_bytes!("../../assets/icons/trash.svg"),
            Icon::TriangleAlert => include_bytes!("../../assets/icons/triangle-alert.svg"),
            Icon::Undo2 => include_bytes!("../../assets/icons/undo-2.svg"),
            Icon::Upload => include_bytes!("../../assets/icons/upload.svg"),
            Icon::User => include_bytes!("../../assets/icons/user.svg"),
            Icon::UserPlus => include_bytes!("../../assets/icons/user-plus.svg"),
            Icon::UserRound => include_bytes!("../../assets/icons/user-round.svg"),
            Icon::Users => include_bytes!("../../assets/icons/users.svg"),
            Icon::UsersRound => include_bytes!("../../assets/icons/users-round.svg"),
            Icon::Video => include_bytes!("../../assets/icons/video.svg"),
            Icon::VideoOff => include_bytes!("../../assets/icons/video-off.svg"),
            Icon::Volume2 => include_bytes!("../../assets/icons/volume-2.svg"),
            Icon::VolumeX => include_bytes!("../../assets/icons/volume-x.svg"),
            Icon::Wifi => include_bytes!("../../assets/icons/wifi.svg"),
            Icon::X => include_bytes!("../../assets/icons/x.svg"),
        }
    }
}

/// Every icon's parsed handle. Build one at startup and pass it down: a handle made per frame would re-hash the SVG
/// every frame and miss the renderer's raster cache.
pub struct Icons {
    handles: Vec<svg::Handle>,
}

impl Default for Icons {
    fn default() -> Self {
        Self::new()
    }
}

impl Icons {
    pub fn new() -> Self {
        Self { handles: Icon::ALL.iter().map(|i| svg::Handle::from_memory(i.svg())).collect() }
    }

    /// The icon's handle: a cheap clone of the one made at startup.
    pub fn handle(&self, icon: Icon) -> svg::Handle {
        self.handles[icon as usize].clone()
    }

    /// The icon as a square `size` px widget tinted `color`. Use `.style(..)` on the result for a hover colour.
    pub fn view<'a>(&self, icon: Icon, size: f32, color: Color) -> svg::Svg<'a, Theme> {
        svg(self.handle(icon))
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .style(move |_, _| svg::Style { color: Some(color) })
    }

    /// Like [`Icons::view`], with the colour picked from the palette when drawn, so it follows the theme.
    pub fn themed<'a>(
        &self,
        icon: Icon,
        size: f32,
        color: impl Fn(&super::Palette) -> Color + 'a,
    ) -> svg::Svg<'a, Theme> {
        svg(self.handle(icon))
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .style(move |theme, _| svg::Style { color: Some(color(super::Palette::of(theme))) })
    }
}

/// `icons.view(..)` as an element.
pub fn icon<'a, M: 'a>(icons: &Icons, which: Icon, size: f32, color: Color) -> Element<'a, M> {
    icons.view(which, size, color).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_its_own_slot_and_parses_as_svg() {
        for (i, icon) in Icon::ALL.iter().enumerate() {
            assert_eq!(*icon as usize, i, "ALL is in declaration order");
            let src = std::str::from_utf8(icon.svg()).expect("utf-8");
            assert!(src.starts_with("<svg") && src.contains("viewBox=\"0 0 24 24\"") && src.contains("currentColor"), "{icon:?}");
        }
        let icons = Icons::new();
        assert_eq!(icons.handle(Icon::X).id(), icons.handle(Icon::X).id(), "handles are shared, not rebuilt");
    }
}
