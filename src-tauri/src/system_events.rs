use std::cell::RefCell;
use std::ptr::NonNull;
use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::MainThreadMarker;
use objc2_app_kit::NSScreen;
use objc2_foundation::{NSDistributedNotificationCenter, NSNotification, NSNotificationCenter, NSObjectProtocol, NSOperationQueue, NSString};
pub(crate) struct UnlockObserver {
    center: Retained<NSDistributedNotificationCenter>,
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Drop for UnlockObserver {
    fn drop(&mut self) {
        unsafe { self.center.removeObserver((&*self.token).as_ref()) }
    }
}

thread_local! {
    static OBSERVER: RefCell<Option<UnlockObserver>> = const { RefCell::new(None) };
    static DISPLAY_OBSERVER: RefCell<Option<DisplayObserver>> = const { RefCell::new(None) };
}

struct DisplayObserver {
    center: Retained<NSNotificationCenter>,
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Drop for DisplayObserver {
    fn drop(&mut self) {
        unsafe { self.center.removeObserver((&*self.token).as_ref()) }
    }
}

pub struct DisplayCount(Arc<AtomicUsize>);

impl DisplayCount {
    pub fn has_multiple(&self) -> bool { self.0.load(Ordering::SeqCst) > 1 }
}

pub fn observe_displays(on_added: impl Fn() + Send + Sync + 'static) -> Result<DisplayCount, String> {
    let mtm = MainThreadMarker::new().ok_or("无法在主线程读取显示器。")?;
    let count = Arc::new(AtomicUsize::new(NSScreen::screens(mtm).count()));
    let observed_count = count.clone();
    let center = NSNotificationCenter::defaultCenter();
    let name = NSString::from_str("NSApplicationDidChangeScreenParametersNotification");
    let queue = NSOperationQueue::mainQueue();
    let callback = RcBlock::new(move |_: NonNull<NSNotification>| {
        if let Some(mtm) = MainThreadMarker::new() {
            let next = NSScreen::screens(mtm).count();
            if next > observed_count.swap(next, Ordering::SeqCst) { on_added(); }
        }
    });
    let token = unsafe { center.addObserverForName_object_queue_usingBlock(Some(&name), None, Some(&queue), &callback) };
    DISPLAY_OBSERVER.with(|slot| *slot.borrow_mut() = Some(DisplayObserver { center, token }));
    Ok(DisplayCount(count))
}

pub(crate) fn register(name: &str, queue: Option<&NSOperationQueue>, on_unlock: impl Fn() + Send + Sync + 'static) -> UnlockObserver {
    let center = NSDistributedNotificationCenter::defaultCenter();
    let name = NSString::from_str(name);
    let callback = RcBlock::new(move |_: NonNull<NSNotification>| on_unlock());
    let token = unsafe {
        center.addObserverForName_object_queue_usingBlock(Some(&name), None, queue, &callback)
    };
    UnlockObserver { center, token }
}

pub fn observe_screen_unlock(on_unlock: impl Fn() + Send + Sync + 'static) {
    let queue = NSOperationQueue::mainQueue();
    let observer = register("com.apple.screenIsUnlocked", Some(&queue), on_unlock);
    OBSERVER.with(|slot| *slot.borrow_mut() = Some(observer));
}
