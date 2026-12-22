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
        // Browsers show no web pages at all until they're asked this.
        let _ = app.role();
        Self(app)
    }

    /// `AXEnhancedUserInterface`: a screen reader is in use.
    fn enhanced(&self) -> bool {
        let attr = cf::String::from_str("AXEnhancedUserInterface");
        self.0
            .attr_value(ax::Attr::with_string(&attr))
            .is_ok_and(|v| v.equal(cf::Boolean::value_true()))
    }

    fn set_enhanced(&self, on: bool) {
        let attr = cf::String::from_str("AXEnhancedUserInterface");
        let value = if on {
            cf::Boolean::value_true()
        } else {
            cf::Boolean::value_false()
        };
        // Browsers answer with an error, but do it.
        let _ = self
            .0
            .clone()
            .set_attr(ax::Attr::with_string(&attr), value.as_type_ref());
    }

    fn string(&self, attr: &ax::Attr) -> String {
        self.0
            .attr_value(attr)
            .ok()
            .and_then(|v| v.try_as_string().map(|s| s.to_string()))
            .unwrap_or_default()
    }
}

/// Keeps a browser showing every element of its pages, instead of only what
/// has a meaning of its own (tiles in a call don't). That makes the browser
/// work a little harder, so it's undone when this is dropped, unless something
/// else had already asked for it.
pub struct WholePages {
    browser: AxNode,
    ours: bool,
}

impl WholePages {
    pub fn of(browser: &AxNode) -> Self {
        let mut pages = Self {
            browser: browser.clone(),
            ours: false,
        };
        pages.keep();
        pages
    }

    /// Asks again if something turned it off meanwhile.
    pub fn keep(&mut self) {
        if !self.browser.enhanced() {
            self.browser.set_enhanced(true);
            self.ours = true;
        }
    }
}

impl Drop for WholePages {
    fn drop(&mut self) {
        if self.ours {
            self.browser.set_enhanced(false);
        }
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

    fn classes(&self) -> Vec<String> {
        let attr = cf::String::from_str("AXDOMClassList");
        let Ok(v) = self.0.attr_value(ax::Attr::with_string(&attr)) else {
            return Vec::new();
        };
        if v.get_type_id() != cf::Array::type_id() {
            return Vec::new();
        }
        // SAFETY: the type ID says this CFType is a CFArray.
        let list: &cf::ArrayOf<cf::Type> =
            unsafe { std::mem::transmute::<&cf::Type, &cf::ArrayOf<cf::Type>>(&v) };
        list.iter()
            .filter_map(|c| c.try_as_string().map(|s| s.to_string()))
            .collect()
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
