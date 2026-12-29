use windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::TypedEventHandler,
    UI::Notifications::{ToastNotification, ToastNotificationManager, ToastNotifier},
    core::{HSTRING, IInspectable, Result},
};

pub struct Reminder {
    notifier: ToastNotifier,
    toast: ToastNotification,
    activated: i64,
}

fn content(title: &str, body: &str) -> Result<XmlDocument> {
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(r#"<toast><visual><binding template="ToastGeneric"><text/><text/></binding></visual></toast>"#))?;
    let fields = doc.GetElementsByTagName(&HSTRING::from("text"))?;
    fields.Item(0)?.SetInnerText(&HSTRING::from(title))?;
    fields.Item(1)?.SetInnerText(&HSTRING::from(body))?;
    Ok(doc)
}

impl Reminder {
    pub fn dictation_model(
        app: &str,
        title: &str,
        body: &str,
        activate: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        Self::tagged("resona-model", app, title, body, activate)
    }

    pub fn hidden_in_tray(
        app: &str,
        title: &str,
        body: &str,
        activate: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        Self::tagged("resona-tray", app, title, body, activate)
    }

    pub fn show(
        app: &str,
        title: &str,
        body: &str,
        activate: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        Self::tagged("resona-quiet", app, title, body, activate)
    }

    fn tagged(
        tag: &str,
        app: &str,
        title: &str,
        body: &str,
        activate: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&app.into())?;
        let toast = ToastNotification::CreateToastNotification(&content(title, body)?)?;
        toast.SetTag(&HSTRING::from(tag))?;
        let handler = TypedEventHandler::<ToastNotification, IInspectable>::new(move |_, _| {
            activate();
            Ok(())
        });
        let activated = toast.Activated(&handler)?;
        let reminder = Self {
            notifier,
            toast,
            activated,
        };
        reminder.notifier.Show(&reminder.toast)?;
        Ok(reminder)
    }
}

impl Drop for Reminder {
    fn drop(&mut self) {
        let _ = self.toast.RemoveActivated(self.activated);
        let _ = self.notifier.Hide(&self.toast);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_toast_text_round_trips_without_posting() -> Result<()> {
        let doc = content("Продолжать запись встречи?", "One <two> & three")?;
        let text = doc.GetElementsByTagName(&HSTRING::from("text"))?;
        assert_eq!(text.Length()?, 2);
        assert_eq!(text.Item(0)?.InnerText()?, "Продолжать запись встречи?");
        assert_eq!(text.Item(1)?.InnerText()?, "One <two> & three");
        Ok(())
    }
}
