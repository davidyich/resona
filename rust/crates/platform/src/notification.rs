use block2::{DynBlock, RcBlock};
use objc2::{
    AnyThread, DefinedClass, define_class, msg_send,
    rc::Retained,
    runtime::{Bool, ProtocolObject},
};
use objc2_foundation::{NSArray, NSError, NSObject, NSObjectProtocol, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest,
    UNNotificationResponse, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use std::sync::{Arc, Mutex};

struct Callback {
    id: String,
    activate: Box<dyn Fn() + Send + Sync>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "ResonaReminderDelegate"]
    #[ivars = Callback]
    struct Delegate;
    unsafe impl NSObjectProtocol for Delegate {}
    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn clicked(
            &self,
            _: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            completion: &DynBlock<dyn Fn()>,
        ) {
            if response.notification().request().identifier().to_string() == self.ivars().id {
                (self.ivars().activate)();
            }
            completion.call(());
        }
    }
);

pub struct Reminder {
    delegate: Retained<Delegate>,
    active: Arc<Mutex<bool>>,
}

impl Reminder {
    pub fn show(
        app: &str,
        title: &str,
        body: &str,
        activate: impl Fn() + Send + Sync + 'static,
    ) -> std::io::Result<Self> {
        // UNUserNotificationCenter requires a real application bundle.
        if !std::env::current_exe()?
            .ancestors()
            .any(|a| a.extension().is_some_and(|s| s == "app"))
        {
            return Err(std::io::Error::other("No application bundle"));
        }
        let id = format!("{app}.quiet");
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let delegate = Delegate::alloc().set_ivars(Callback {
            id: id.clone(),
            activate: Box::new(activate),
        });
        // SAFETY: Delegate is an NSObject subclass with initialized ivars.
        let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        let active = Arc::new(Mutex::new(true));
        let current = active.clone();
        let title = title.to_owned();
        let body = body.to_owned();
        let granted = RcBlock::new(move |allow: Bool, _: *mut NSError| {
            let Ok(valid) = current.lock() else { return };
            if !*valid || !allow.as_bool() {
                return;
            }
            let content = UNMutableNotificationContent::new();
            content.setTitle(&NSString::from_str(&title));
            content.setBody(&NSString::from_str(&body));
            let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
                &NSString::from_str(&id),
                &content,
                None,
            );
            UNUserNotificationCenter::currentNotificationCenter()
                .addNotificationRequest_withCompletionHandler(&request, None);
        });
        center.requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert,
            &granted,
        );
        Ok(Self { delegate, active })
    }
}

impl Drop for Reminder {
    fn drop(&mut self) {
        if let Ok(mut active) = self.active.lock() {
            *active = false;
        }
        let ids = NSArray::from_retained_slice(&[NSString::from_str(&self.delegate.ivars().id)]);
        let center = UNUserNotificationCenter::currentNotificationCenter();
        center.removePendingNotificationRequestsWithIdentifiers(&ids);
        center.removeDeliveredNotificationsWithIdentifiers(&ids);
        center.setDelegate(None);
    }
}
