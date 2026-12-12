//! The stand-in process. It is copied to a path that matches a detectable
//! executable and does nothing but exist: a regular AppKit app with one small
//! window, like the upstream's blank_window.exe. It must be a regular app (with
//! a Dock icon): Discord's native Phoenix client only matches entries from
//! `NSWorkspace.runningApplications` whose activation policy is regular.
//! It exits when the process that started it goes away.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSTextField, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use std::time::Duration;

fn main() {
    let parent = unsafe { libc::getppid() };
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(1));
            if unsafe { libc::getppid() } != parent {
                std::process::exit(0);
            }
        }
    });

    let title = std::env::var("YORHA_SPOOF_TITLE").unwrap_or_else(|_| "YoRHa spoof".into());
    let show_window = std::env::var("YORHA_SPOOF_WINDOW").map(|v| v != "0").unwrap_or(true);

    let mtm = MainThreadMarker::new().expect("main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);

    let _window: Option<Retained<NSWindow>> = show_window.then(|| {
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(300.0, 90.0));
        // No close button: stop it from the spoofer, which also cleans up.
        let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Miniaturizable;
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect,
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str(&title));

        let label = NSTextField::labelWithString(&NSString::from_str(&format!("SPOOFING // {title}")), mtm);
        label.setFrame(NSRect::new(NSPoint::new(16.0, 34.0), NSSize::new(268.0, 22.0)));
        if let Some(content) = window.contentView() {
            content.addSubview(&label);
        }
        window.center();
        window.orderFrontRegardless();
        window
    });

    app.run();
}
