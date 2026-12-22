//! The real Accessibility tree, through `cidre`.

use cidre::{arc, ax, cf};

use crate::Node;

/// One element of another app's Accessibility tree.
#[derive(Clone)]
pub struct AxNode(arc::R<ax::UiElement>);

impl AxNode {
    /// The app with this process ID. Each call to it waits at most
    /// `timeout_secs`, so a busy app can't hang Porridge.
    pub fn app(pid: i32, timeout_secs: f32) -> Self {
        let app = ax::UiElement::with_app_pid(pid);
        let _ = app.set_messaging_timeout_secs(timeout_secs);
        Self(app)
    }

    fn string(&self, attr: &ax::Attr) -> String {
        self.0
            .attr_value(attr)
            .ok()
            .and_then(|v| v.try_as_string().map(|s| s.to_string()))
            .unwrap_or_default()
    }
}

/// Porridge has been allowed to use Accessibility (System Settings ›
/// Privacy & Security › Accessibility). Never shows the system prompt.
pub fn trusted() -> bool {
    ax::is_process_trusted()
}

impl Node for AxNode {
    fn role(&self) -> String {
        self.0.role().map(|r| r.to_string()).unwrap_or_default()
    }

    fn title(&self) -> String {
        self.string(ax::attr::title())
    }

    fn description(&self) -> String {
        self.string(ax::attr::desc())
    }

    fn value(&self) -> String {
        self.string(ax::attr::value())
    }

    fn url(&self) -> String {
        let Ok(v) = self.0.attr_value(ax::attr::url()) else {
            return String::new();
        };
        if v.get_type_id() != cf::Url::type_id() {
            return String::new();
        }
        // SAFETY: the type ID says this CFType is a CFURL.
        let url: &cf::Url = unsafe { std::mem::transmute::<&cf::Type, &cf::Url>(&v) };
        url.cf_string().to_string()
    }

    fn enabled(&self) -> bool {
        self.0.is_enabled().map(|b| b.value()).unwrap_or(true)
    }

    fn children(&self) -> Vec<Self> {
        self.0
            .children()
            .map(|c| c.iter().map(|e| Self(e.retained())).collect())
            .unwrap_or_default()
    }

    fn press(&self) -> bool {
        self.0.perform_action(ax::action::press()).is_ok()
    }

    fn set_value(&self, value: &str) -> bool {
        let mut e = self.0.clone();
        let s = cf::String::from_str(value);
        e.set_attr(ax::attr::value(), s.as_type_ref()).is_ok()
    }
}
