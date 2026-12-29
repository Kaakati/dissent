//! macOS: `dissent://` links that arrive while the app runs, or that launch it. LaunchServices sends them as an Apple
//! Event (`kInternetEventClass`/`kAEGetURL`), not as arguments, and winit 0.30 does not pass it on. [`AppleLinks`]
//! registers a handler for that event with `NSAppleEventManager` and pushes each accepted link into the same
//! [`Inbox<Activation>`] the single-instance listener uses, so the app brings its window forward and offers the link
//! exactly as for a second launch.
//!
//! Install it in `App::boot`: winit has made `NSApplication` by then but not started its run loop, so the event for a
//! link that launched the app is not missed. Keep the value for the life of the app; dropping it removes the handler.
//! Messages are sent with `msg_send!` because the typed methods for these selectors need `objc2-core-services`, for
//! no more than its `u32` aliases (`AEEventClass`, `AEEventID`, `AEKeyword` are all `FourCharCode`).

use dissent_app::deep_link;
use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager};

use super::instance::Activation;
use super::Inbox;

const fn four_cc(code: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*code)
}

/// `kInternetEventClass` and `kAEGetURL` (both `'GURL'`), and `keyDirectObject` (`'----'`), the URL itself.
const INTERNET_EVENT_CLASS: u32 = four_cc(b"GURL");
const GET_URL: u32 = four_cc(b"GURL");
const DIRECT_OBJECT: u32 = four_cc(b"----");

struct Ivars {
    inbox: Inbox<Activation>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and LinkHandler does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct LinkHandler;

    impl LinkHandler {
        /// `- (void)handleGetURLEvent:(NSAppleEventDescriptor *)event withReplyEvent:(NSAppleEventDescriptor *)reply`,
        /// the signature `setEventHandler:andSelector:...` calls.
        #[unsafe(method(handleGetURLEvent:withReplyEvent:))]
        fn handle_get_url(&self, event: Option<&NSAppleEventDescriptor>, _reply: Option<&NSAppleEventDescriptor>) {
            let Some(event) = event else { return };
            // SAFETY: paramDescriptorForKeyword: takes an AEKeyword (a u32) and returns a descriptor or nil.
            let param: Option<Retained<NSAppleEventDescriptor>> = unsafe { msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT] };
            let Some(url) = param.and_then(|p| p.stringValue()) else { return };
            let url = url.to_string();
            match deep_link::accept(&url) {
                Some(link) => {
                    if !self.ivars().inbox.push(Activation { links: vec![link] }) {
                        tracing::debug!("links are queued up; dropped one");
                    }
                }
                None => tracing::debug!(len = url.len(), "ignored a URL that is not a dissent:// link"),
            }
        }
    }
);

/// The registered Apple Event handler. Dropping it unregisters it.
pub struct AppleLinks {
    /// Kept alive while registered: the manager holds no reference of its own.
    _handler: Retained<LinkHandler>,
}

impl AppleLinks {
    /// Registers the handler, pushing links into `inbox`. `None` (logged) off the main thread.
    pub fn install(inbox: Inbox<Activation>) -> Option<Self> {
        let Some(mtm) = MainThreadMarker::new() else {
            tracing::warn!("dissent:// links from macOS need the main thread; not listening for them");
            return None;
        };
        let this = mtm.alloc::<LinkHandler>().set_ivars(Ivars { inbox });
        // SAFETY: NSObject's init on a freshly allocated object.
        let handler: Retained<LinkHandler> = unsafe { msg_send![super(this), init] };
        let manager = NSAppleEventManager::sharedAppleEventManager();
        // SAFETY: the handler implements the selector with the signature the manager calls, and stays alive (owned
        // by the returned value) until Drop removes it. The manager does not retain its handlers.
        unsafe {
            let _: () = msg_send![
                &*manager,
                setEventHandler: &*handler,
                andSelector: sel!(handleGetURLEvent:withReplyEvent:),
                forEventClass: INTERNET_EVENT_CLASS,
                andEventID: GET_URL
            ];
        }
        Some(Self { _handler: handler })
    }
}

impl Drop for AppleLinks {
    fn drop(&mut self) {
        let manager = NSAppleEventManager::sharedAppleEventManager();
        // SAFETY: removes the handler registered in `install`, before it is released.
        unsafe {
            let _: () = msg_send![&*manager, removeEventHandlerForEventClass: INTERNET_EVENT_CLASS, andEventID: GET_URL];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_event_codes_are_the_carbon_four_char_codes() {
        assert_eq!(INTERNET_EVENT_CLASS, 0x4755_524c, "'GURL'");
        assert_eq!(GET_URL, INTERNET_EVENT_CLASS);
        assert_eq!(DIRECT_OBJECT, 0x2d2d_2d2d, "'----'");
    }
}
