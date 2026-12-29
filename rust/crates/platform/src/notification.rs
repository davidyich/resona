use block2::{DynBlock, RcBlock};
use objc2::{
    AnyThread, DefinedClass, define_class, msg_send,
    rc::Retained,
    runtime::{Bool, ProtocolObject},
};
use objc2_foundation::{NSArray, NSError, NSObject, NSObjectProtocol, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
    UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

type Callback = Arc<dyn Fn() + Send + Sync>;
type Actions = Mutex<HashMap<String, Callback>>;

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "ResonaReminderDelegate"]
    #[ivars = Actions]
    struct Delegate;
    unsafe impl NSObjectProtocol for Delegate {}
    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn foreground(
            &self,
            _: &UNUserNotificationCenter,
            _: &UNNotification,
            completion: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            completion
                .call((UNNotificationPresentationOptions::Banner
                    | UNNotificationPresentationOptions::List,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn clicked(
            &self,
            _: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            completion: &DynBlock<dyn Fn()>,
        ) {
            let id = response.notification().request().identifier().to_string();
            let action = self
                .ivars()
                .lock()
                .ok()
                .and_then(|actions| actions.get(&id).cloned());
            if let Some(activate) = action {
                activate();
            }
            completion.call(());
        }
    }
);

// UNUserNotificationCenter has one weak delegate. Keep it alive on the GPUI
// thread so a second notice can't replace the first notice's click handler.
thread_local! {
    static DELEGATE: Retained<Delegate> = {
        let delegate = Delegate::alloc().set_ivars(Actions::default());
        // SAFETY: Delegate is an NSObject subclass with initialized ivars.
        let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
        UNUserNotificationCenter::currentNotificationCenter()
            .setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        delegate
    };
}

pub struct Reminder {
    id: String,
    delegate: Retained<Delegate>,
    active: Arc<Mutex<bool>>,
}

impl Reminder {
    pub fn dictation_model(
        app: &str,
        title: &str,
        body: &str,
        activate: impl Fn() + Send + Sync + 'static,
    ) -> std::io::Result<Self> {
        Self::tagged("model", app, title, body, activate)
    }

    pub fn show(
        app: &str,
        title: &str,
        body: &str,
        activate: impl Fn() + Send + Sync + 'static,
    ) -> std::io::Result<Self> {
        Self::tagged("quiet", app, title, body, activate)
    }

    fn tagged(
        tag: &str,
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
        let id = format!("{app}.{tag}");
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let delegate = DELEGATE.with(Clone::clone);
        delegate
            .ivars()
            .lock()
            .map_err(|_| std::io::Error::other("Notification actions unavailable"))?
            .insert(id.clone(), Arc::new(activate));
        let request_id = id.clone();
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
                &NSString::from_str(&request_id),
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
        Ok(Self {
            id,
            delegate,
            active,
        })
    }
}

impl Drop for Reminder {
    fn drop(&mut self) {
        if let Ok(mut active) = self.active.lock() {
            *active = false;
        }
        if let Ok(mut actions) = self.delegate.ivars().lock() {
            actions.remove(&self.id);
        }
        let ids = NSArray::from_retained_slice(&[NSString::from_str(&self.id)]);
        let center = UNUserNotificationCenter::currentNotificationCenter();
        center.removePendingNotificationRequestsWithIdentifiers(&ids);
        center.removeDeliveredNotificationsWithIdentifiers(&ids);
    }
}
