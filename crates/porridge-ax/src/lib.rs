//! Accessibility (AX) automation for meeting apps: posting "this meeting is
//! being transcribed" in a call's chat, the way a person would, without
//! touching the clipboard or the keyboard, and reading who's talking.
//!
//! The logic works on any [`Node`] tree, so it's tested against fake trees
//! built from what Zoom really exposes; [`macos::AxNode`] is the real one.

#[cfg(target_os = "macos")]
pub mod macos;

/// One element of an app's Accessibility tree.
pub trait Node: Sized + Clone {
    /// `AXButton`, `AXTextArea`, `AXWindow`, `AXMenuItem`…
    fn role(&self) -> String;
    fn title(&self) -> String;
    fn description(&self) -> String;
    fn value(&self) -> String;
    /// The address of a web page (`AXWebArea`); empty for anything else.
    fn url(&self) -> String {
        String::new()
    }
    /// The CSS classes of a web page's element; empty for anything else.
    fn classes(&self) -> Vec<String> {
        Vec::new()
    }
    fn enabled(&self) -> bool;
    fn children(&self) -> Vec<Self>;
    /// `AXPress`. False if the app refused.
    fn press(&self) -> bool;
    /// Sets `AXValue`. False if the app refused.
    fn set_value(&self, value: &str) -> bool;

    /// What a screen reader would call it: the title, else the description.
    fn label(&self) -> String {
        let t = self.title();
        if t.is_empty() { self.description() } else { t }
    }
}

/// Breadth-first search, visiting at most `limit` elements.
pub fn find<N: Node>(root: &N, limit: usize, pred: impl Fn(&N) -> bool) -> Option<N> {
    find_skipping(root, limit, |_| false, pred)
}

/// Like [`find`], but never looks inside elements `skip` matches.
pub fn find_skipping<N: Node>(
    root: &N,
    limit: usize,
    skip: impl Fn(&N) -> bool,
    pred: impl Fn(&N) -> bool,
) -> Option<N> {
    let mut queue = std::collections::VecDeque::from([root.clone()]);
    let mut seen = 0;
    while let Some(n) = queue.pop_front() {
        if pred(&n) {
            return Some(n);
        }
        seen += 1;
        if seen >= limit {
            return None;
        }
        if !skip(&n) {
            queue.extend(n.children());
        }
    }
    None
}

/// Where posting the message stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Porridge isn't allowed to use Accessibility.
    Permission,
    FindMeeting,
    OpenChat,
    FindInput,
    Type,
    Send,
    Verify,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub stage: Stage,
    pub reason: String,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason)
    }
}

/// How hard each stage tries before giving up.
#[derive(Clone, Copy)]
pub struct Patience {
    pub attempts: u32,
    pub pause: std::time::Duration,
    /// Give up rather than type after this long: a message that turns up
    /// late could land in a different call.
    pub within: std::time::Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            attempts: 10,
            pause: std::time::Duration::from_millis(300),
            within: std::time::Duration::from_secs(15),
        }
    }
}

fn retry<T>(
    stage: Stage,
    p: Patience,
    why: &str,
    mut f: impl FnMut() -> Option<T>,
) -> Result<T, Failure> {
    for i in 0..p.attempts.max(1) {
        if let Some(t) = f() {
            return Ok(t);
        }
        if i + 1 < p.attempts && !p.pause.is_zero() {
            std::thread::sleep(p.pause);
        }
    }
    Err(Failure {
        stage,
        reason: why.into(),
    })
}

pub mod zoom {
    //! Zoom's in-meeting chat (Zoom Workplace for macOS, English UI).

    use super::{Failure, Node, Patience, Stage, find, find_skipping, retry};

    pub const BUNDLE_ID: &str = "us.zoom.xos";
    /// The app's main window holds Team Chat: never post there.
    const WORKPLACE: &str = "Zoom Workplace";
    const LIMIT: usize = 4000;

    fn is_button(n: &impl Node, prefix: &str) -> bool {
        n.role() == "AXButton" && n.label().trim().starts_with(prefix)
    }

    fn is_input(n: &impl Node) -> bool {
        matches!(n.role().as_str(), "AXTextArea" | "AXTextField")
            && n.label().trim().starts_with("Message ")
    }

    /// Controls only a meeting window has. A chat box alone doesn't count:
    /// a popped-out Team Chat conversation has one too ("Message <name>").
    fn is_meeting_control(n: &impl Node) -> bool {
        [
            "End",
            "Leave",
            "Open chat panel",
            "Close chat panel",
            "Open participants panel",
            "Close participants panel",
        ]
        .iter()
        .any(|p| is_button(n, p))
    }

    /// The meeting window(s). A popped-out meeting chat isn't recognised
    /// yet; posting then fails with Copy message as the way out.
    pub fn meeting_windows<N: Node>(app: &N) -> Vec<N> {
        app.children()
            .into_iter()
            .filter(|w| w.role() == "AXWindow" && w.title() != WORKPLACE)
            .filter(|w| {
                w.title() == "Zoom Meeting"
                    || find_skipping(w, LIMIT, is_history, is_meeting_control).is_some()
            })
            .collect()
    }

    /// Chat history is a table: what people wrote there can look like a
    /// button or the chat box ("Message everyone…"), so controls are only
    /// looked for outside tables.
    fn is_history(n: &impl Node) -> bool {
        matches!(n.role().as_str(), "AXTable" | "AXList" | "AXOutline")
    }

    fn in_windows<N: Node>(ws: &[N], pred: impl Fn(&N) -> bool + Copy) -> Option<N> {
        ws.iter()
            .find_map(|w| find_skipping(w, LIMIT, is_history, pred))
    }

    fn menu_item<N: Node>(app: &N, title: &str) -> Option<N> {
        let bar = app
            .children()
            .into_iter()
            .find(|c| c.role() == "AXMenuBar")?;
        find(&bar, LIMIT, |n| {
            n.role() == "AXMenuItem" && n.title() == title
        })
    }

    /// People in the call, from the participants button ("…, 3 participants").
    pub fn participants<N: Node>(app: &N) -> Option<u32> {
        let ws = meeting_windows(app);
        let b = in_windows(&ws, |n| {
            is_button(n, "Open participants panel") || is_button(n, "Close participants panel")
        })?;
        let label = b.label();
        let before = label.trim().strip_suffix("participants")?.trim_end();
        before.rsplit([' ', ',']).next()?.parse().ok()
    }

    /// Posts `message` to everyone in the current Zoom meeting's chat, then
    /// leaves the chat panel as it was. Never overwrites a draft, and never
    /// posts to one person or to Team Chat.
    pub fn post<N: Node>(app: &N, message: &str, p: Patience) -> Result<(), Failure> {
        let started = std::time::Instant::now();
        let windows = retry(
            Stage::FindMeeting,
            p,
            "No Zoom meeting window is open.",
            || {
                let w = meeting_windows(app);
                (!w.is_empty()).then_some(w)
            },
        )?;

        let mut opened = false;
        let input = match in_windows(&windows, is_input) {
            Some(i) => i,
            None => {
                retry(Stage::OpenChat, p, "Couldn't open Zoom's chat.", || {
                    let ws = meeting_windows(app);
                    let toggle = in_windows(&ws, |n| is_button(n, "Open chat panel"))
                        .or_else(|| menu_item(app, "Show chat"))?;
                    toggle.press().then_some(())
                })?;
                opened = true;
                retry(
                    Stage::FindInput,
                    p,
                    "Zoom's chat box didn't appear.",
                    || in_windows(&meeting_windows(app), is_input),
                )?
            }
        };
        let result = if started.elapsed() > p.within {
            Err(Failure {
                stage: Stage::Type,
                reason: "Zoom took too long to respond; not posting late.".into(),
            })
        } else {
            send(app, &input, message, p)
        };
        if opened {
            let ws = meeting_windows(app);
            if let Some(b) = in_windows(&ws, |n| is_button(n, "Close chat panel"))
                .or_else(|| menu_item(app, "Hide chat"))
            {
                b.press();
            }
        }
        result
    }

    fn send<N: Node>(app: &N, input: &N, message: &str, p: Patience) -> Result<(), Failure> {
        let to = input.label();
        if !to.trim().starts_with("Message everyone") {
            return Err(Failure {
                stage: Stage::FindInput,
                reason: format!("Zoom's chat is set to \"{}\", not everyone.", to.trim()),
            });
        }
        if !input.value().trim().is_empty() {
            return Err(Failure {
                stage: Stage::Type,
                reason: "There's a draft in Zoom's chat box; not replacing it.".into(),
            });
        }
        retry(
            Stage::Type,
            p,
            "Couldn't type into Zoom's chat box.",
            || (input.set_value(message) && input.value() == message).then_some(()),
        )?;
        let sent = retry(Stage::Send, p, "Zoom's Send button didn't work.", || {
            let ws = meeting_windows(app);
            let b = in_windows(&ws, |n| is_button(n, "Send") && n.enabled())?;
            b.press().then_some(())
        })
        .and_then(|()| {
            retry(
                Stage::Verify,
                p,
                "The message didn't show up in Zoom's chat.",
                || {
                    let ws = meeting_windows(app);
                    let shown = ws.iter().any(|w| {
                        find(w, LIMIT, |n| n.value() == message && !is_input(n)).is_some()
                    });
                    (shown && input.value().trim().is_empty()).then_some(())
                },
            )
        });
        if sent.is_err() && input.value() == message {
            // Don't leave our text sitting in their chat box.
            input.set_value("");
        }
        sent
    }
}

pub mod meet;

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

    /// A Zoom meeting as its Accessibility tree looks (labels from a real
    /// dump, Zoom 6 on macOS 27), with the state that buttons change.
    struct World {
        meeting: bool,
        toolbar: bool,
        chat_open: bool,
        everyone: bool,
        draft: String,
        sent: Vec<String>,
        send_works: bool,
        team_chat_draft: String,
        /// A popped-out Team Chat conversation with someone called "everyone…".
        dm_window: bool,
        presses: Vec<&'static str>,
    }

    impl Default for World {
        fn default() -> Self {
            Self {
                meeting: true,
                toolbar: true,
                chat_open: false,
                everyone: true,
                draft: String::new(),
                sent: vec![],
                send_works: true,
                team_chat_draft: String::new(),
                dm_window: false,
                presses: vec![],
            }
        }
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Id {
        App,
        MenuBar,
        ShowChat,
        HideChat,
        Workplace,
        TeamChatInput,
        DmWindow,
        Meeting,
        History,
        InputBox,
        End,
        People,
        Toggle,
        Input,
        Send,
        Row(usize),
    }

    #[derive(Clone)]
    struct Fake(Rc<RefCell<World>>, Id);

    impl Node for Fake {
        fn role(&self) -> String {
            match self.1 {
                Id::App => "AXApplication",
                Id::MenuBar => "AXMenuBar",
                Id::ShowChat | Id::HideChat => "AXMenuItem",
                Id::Workplace | Id::Meeting | Id::DmWindow => "AXWindow",
                Id::History => "AXTable",
                Id::InputBox => "AXScrollArea",
                Id::TeamChatInput | Id::Input | Id::Row(_) => "AXTextArea",
                Id::End | Id::People | Id::Toggle | Id::Send => "AXButton",
            }
            .into()
        }
        fn title(&self) -> String {
            match self.1 {
                Id::ShowChat => "Show chat",
                Id::HideChat => "Hide chat",
                Id::Workplace => "Zoom Workplace",
                Id::DmWindow => "Everyone Team",
                Id::Meeting => "Zoom Meeting",
                _ => "",
            }
            .into()
        }
        fn description(&self) -> String {
            let w = self.0.borrow();
            match self.1 {
                Id::Row(i) => w.sent[i].clone(),
                Id::TeamChatInput => "Message everyone".into(),
                Id::End => "End".into(),
                Id::People => "Open participants panel, closed, 3 participants".into(),
                Id::Toggle if w.chat_open => "Close chat panel".into(),
                Id::Toggle => "Open chat panel ".into(),
                Id::Input if w.everyone => "Message everyone, Shift+Command+E".into(),
                Id::Input => "Message Ada".into(),
                Id::Send => "Send".into(),
                _ => String::new(),
            }
        }
        fn value(&self) -> String {
            let w = self.0.borrow();
            match self.1 {
                Id::Input => w.draft.clone(),
                Id::TeamChatInput => w.team_chat_draft.clone(),
                Id::Row(i) => w.sent[i].clone(),
                _ => String::new(),
            }
        }
        fn enabled(&self) -> bool {
            self.1 != Id::Send || !self.0.borrow().draft.is_empty()
        }
        fn children(&self) -> Vec<Self> {
            let w = self.0.borrow();
            let ids: Vec<Id> = match self.1 {
                Id::App => {
                    let mut v = vec![Id::Workplace];
                    if w.dm_window {
                        v.push(Id::DmWindow);
                    }
                    if w.meeting {
                        v.push(Id::Meeting);
                    }
                    v.push(Id::MenuBar);
                    v
                }
                Id::MenuBar if w.meeting => vec![Id::ShowChat, Id::HideChat],
                Id::Workplace | Id::DmWindow => vec![Id::TeamChatInput],
                Id::History => (0..w.sent.len()).map(Id::Row).collect(),
                Id::InputBox => vec![Id::Input],
                Id::Meeting => {
                    let mut v = vec![];
                    if w.toolbar {
                        v.extend([Id::End, Id::People, Id::Toggle]);
                    }
                    if w.chat_open {
                        v.extend([Id::History, Id::InputBox, Id::Send]);
                    }
                    v
                }
                _ => vec![],
            };
            ids.into_iter().map(|i| Fake(self.0.clone(), i)).collect()
        }
        fn press(&self) -> bool {
            let mut w = self.0.borrow_mut();
            match self.1 {
                Id::Toggle => {
                    w.presses.push("toggle");
                    w.chat_open = !w.chat_open;
                }
                Id::ShowChat => {
                    w.presses.push("menu show");
                    w.chat_open = true;
                }
                Id::HideChat => {
                    w.presses.push("menu hide");
                    w.chat_open = false;
                }
                Id::Send => {
                    w.presses.push("send");
                    if w.send_works && !w.draft.is_empty() {
                        let d = std::mem::take(&mut w.draft);
                        w.sent.push(d);
                    }
                }
                _ => return false,
            }
            true
        }
        fn set_value(&self, value: &str) -> bool {
            let mut w = self.0.borrow_mut();
            match self.1 {
                Id::Input => w.draft = value.into(),
                Id::TeamChatInput => w.team_chat_draft = value.into(),
                _ => return false,
            }
            true
        }
    }

    const MSG: &str = "Hi all, I'm using Porridge to transcribe this meeting for my notes.";
    const QUICK: Patience = Patience {
        attempts: 3,
        pause: std::time::Duration::ZERO,
        within: std::time::Duration::from_secs(60),
    };

    fn zoom(w: World) -> (Rc<RefCell<World>>, Fake) {
        let w = Rc::new(RefCell::new(w));
        (w.clone(), Fake(w, Id::App))
    }

    #[test]
    fn opens_the_chat_posts_and_closes_it_again() {
        let (w, app) = zoom(World::default());
        assert_eq!(zoom::post(&app, MSG, QUICK), Ok(()));
        let w = w.borrow();
        assert_eq!(w.sent, [MSG]);
        assert!(!w.chat_open, "left as it was");
        assert_eq!(w.presses, ["toggle", "send", "toggle"]);
        assert!(w.team_chat_draft.is_empty());
    }

    #[test]
    fn leaves_an_open_chat_open() {
        let (w, app) = zoom(World {
            chat_open: true,
            ..World::default()
        });
        assert_eq!(zoom::post(&app, MSG, QUICK), Ok(()));
        assert!(w.borrow().chat_open);
        assert_eq!(w.borrow().presses, ["send"]);
    }

    #[test]
    fn uses_the_menu_when_the_toolbar_is_hidden() {
        let (w, app) = zoom(World {
            toolbar: false,
            ..World::default()
        });
        assert_eq!(zoom::post(&app, MSG, QUICK), Ok(()));
        let w = w.borrow();
        assert_eq!(w.sent, [MSG]);
        assert_eq!(w.presses, ["menu show", "send", "menu hide"]);
    }

    #[test]
    fn never_replaces_a_draft() {
        let (w, app) = zoom(World {
            chat_open: true,
            draft: "hang on".into(),
            ..World::default()
        });
        let e = zoom::post(&app, MSG, QUICK).unwrap_err();
        assert_eq!(e.stage, Stage::Type);
        assert_eq!(w.borrow().draft, "hang on");
        assert!(w.borrow().sent.is_empty());
    }

    #[test]
    fn never_posts_to_one_person() {
        let (w, app) = zoom(World {
            chat_open: true,
            everyone: false,
            ..World::default()
        });
        let e = zoom::post(&app, MSG, QUICK).unwrap_err();
        assert_eq!(e.stage, Stage::FindInput);
        assert!(e.reason.contains("Message Ada"), "{e}");
        assert!(w.borrow().sent.is_empty() && w.borrow().draft.is_empty());
    }

    #[test]
    fn never_touches_team_chat_when_no_meeting_is_open() {
        let (w, app) = zoom(World {
            meeting: false,
            ..World::default()
        });
        let e = zoom::post(&app, MSG, QUICK).unwrap_err();
        assert_eq!(e.stage, Stage::FindMeeting);
        assert!(w.borrow().team_chat_draft.is_empty());
    }

    #[test]
    fn a_popped_out_team_chat_is_never_mistaken_for_the_meeting() {
        let (w, app) = zoom(World {
            dm_window: true,
            ..World::default()
        });
        assert_eq!(zoom::post(&app, MSG, QUICK), Ok(()));
        let w = w.borrow();
        assert_eq!(w.sent, [MSG]);
        assert!(w.team_chat_draft.is_empty());

        let (w, app) = zoom(World {
            dm_window: true,
            meeting: false,
            ..World::default()
        });
        assert_eq!(
            zoom::post(&app, MSG, QUICK).unwrap_err().stage,
            Stage::FindMeeting
        );
        assert!(w.borrow().team_chat_draft.is_empty());
    }

    #[test]
    fn a_failed_send_clears_our_text_and_says_so() {
        let (w, app) = zoom(World {
            send_works: false,
            ..World::default()
        });
        let e = zoom::post(&app, MSG, QUICK).unwrap_err();
        assert_eq!(e.stage, Stage::Verify);
        let w = w.borrow();
        assert!(w.draft.is_empty(), "our text isn't left behind");
        assert!(!w.chat_open, "panel restored even on failure");
    }

    #[test]
    fn a_chat_message_that_looks_like_the_chat_box_is_ignored() {
        let earlier = "Message everyone, Shift+Command+E: lunch at 1?".to_string();
        let (w, app) = zoom(World {
            chat_open: true,
            sent: vec![earlier.clone()],
            ..World::default()
        });
        assert_eq!(zoom::post(&app, MSG, QUICK), Ok(()));
        assert_eq!(w.borrow().sent, [earlier, MSG.to_string()]);
    }

    #[test]
    fn never_posts_late() {
        let (w, app) = zoom(World::default());
        let slow = Patience {
            within: std::time::Duration::ZERO,
            ..QUICK
        };
        std::thread::sleep(std::time::Duration::from_millis(2));
        assert_eq!(zoom::post(&app, MSG, slow).unwrap_err().stage, Stage::Type);
        let w = w.borrow();
        assert!(w.sent.is_empty() && w.draft.is_empty());
        assert!(!w.chat_open, "panel restored");
    }

    #[test]
    fn counts_participants() {
        let (_, app) = zoom(World::default());
        assert_eq!(zoom::participants(&app), Some(3));
    }
}
