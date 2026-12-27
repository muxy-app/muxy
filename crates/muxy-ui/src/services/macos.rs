use std::path::PathBuf;

use async_channel::Sender;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, ClassType, DefinedClass, MainThreadMarker, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSPasteboard};
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSString, NSURL};

use super::Request;

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "MuxyUIServicesProvider"]
    #[ivars = Sender<Request>]
    #[derive(Debug)]
    struct Provider;

    unsafe impl NSObjectProtocol for Provider {}

    impl Provider {
        #[unsafe(method(openTab:userData:error:))]
        fn open_tab(&self, pasteboard: &NSPasteboard, _: Option<&NSString>, _: *mut *mut NSString) {
            self.send(pasteboard, false);
        }

        #[unsafe(method(openWindow:userData:error:))]
        fn open_window(&self, pasteboard: &NSPasteboard, _: Option<&NSString>, _: *mut *mut NSString) {
            self.send(pasteboard, true);
        }
    }
);

impl Provider {
    fn new(requests: Sender<Request>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(requests);
        unsafe { msg_send![super(this), init] }
    }

    fn send(&self, pasteboard: &NSPasteboard, own_window: bool) {
        let folders = folders(pasteboard);
        if !folders.is_empty() {
            let _ = self.ivars().try_send(Request {
                folders,
                own_window,
            });
        }
    }
}

fn folders(pasteboard: &NSPasteboard) -> Vec<PathBuf> {
    let classes = NSArray::from_slice(&[NSURL::class()]);
    let objects: Option<Retained<NSArray<AnyObject>>> =
        unsafe { pasteboard.readObjectsForClasses_options(&classes, None) };
    objects
        .iter()
        .flat_map(|objects| objects.iter())
        .filter_map(|object| object.downcast::<NSURL>().ok())
        .filter(|url| url.isFileURL())
        .filter_map(|url| {
            url.filePathURL()
                .and_then(|url| url.path())
                .or_else(|| url.absoluteString())
        })
        .map(|path| PathBuf::from(path.to_string()))
        .collect()
}

pub(super) fn provide(requests: Sender<Request>) {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let provider = Provider::new(requests);
    unsafe { NSApplication::sharedApplication(main).setServicesProvider(Some(&provider)) };
    std::mem::forget(provider);
}

#[cfg(test)]
mod tests {
    use objc2::runtime::ProtocolObject;
    use objc2_app_kit::NSPasteboardWriting;

    use super::*;

    #[test]
    fn each_entry_reads_every_folder_and_says_where_to_open_it() {
        let paths = ["/tmp/Muxy services", "/tmp/\u{6f22}\u{5b57} #2?"];
        let urls: Vec<_> = paths
            .iter()
            .map(|path| NSURL::fileURLWithPath_isDirectory(&NSString::from_str(path), true))
            .collect();
        let writers: Vec<&ProtocolObject<dyn NSPasteboardWriting>> = urls
            .iter()
            .map(|url| ProtocolObject::from_ref(&**url))
            .collect();
        let pasteboard = NSPasteboard::pasteboardWithUniqueName();
        pasteboard.clearContents();
        assert!(pasteboard.writeObjects(&NSArray::from_slice(&writers)));
        let (sender, requests) = async_channel::unbounded();
        let provider = Provider::new(sender);
        let none: Option<&NSString> = None;
        let error: *mut *mut NSString = std::ptr::null_mut();
        unsafe {
            let () = msg_send![&*provider, openTab: &*pasteboard, userData: none, error: error];
        }
        unsafe {
            let () = msg_send![&*provider, openWindow: &*pasteboard, userData: none, error: error];
        }
        for own_window in [false, true] {
            assert_eq!(
                requests.try_recv().ok(),
                Some(Request {
                    folders: paths.iter().map(PathBuf::from).collect(),
                    own_window,
                })
            );
        }
        let () = unsafe { msg_send![&*pasteboard, releaseGlobally] };
    }
}
