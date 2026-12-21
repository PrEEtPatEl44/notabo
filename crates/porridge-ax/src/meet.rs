//! Google Meet's in-call chat, in a browser (English UI). Browsers show only
//! the page of each window's front tab, so the call has to be the front tab
//! of its window; the window itself can be behind others.

use super::{Failure, Node, Patience, Stage, find, find_skipping, retry};

const LIMIT: usize = 6000;
const NOT_IN_FRONT: &str = "The Google Meet tab isn't in front in its window.";

/// A web page that is a Meet call: `https://meet.google.com/abc-defg-hij`.
/// The address decides, not the title, so another site can't pass for Meet.
fn is_call_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://meet.google.com/") else {
        return false;
    };
    let code = rest.split(['?', '#', '/']).next().unwrap_or_default();
    let parts: Vec<&str> = code.split('-').collect();
    parts.iter().map(|p| p.len()).eq([3, 4, 3])
        && parts
            .iter()
            .all(|p| p.bytes().all(|b| b.is_ascii_lowercase()))
}

fn is_button(n: &impl Node, label: &str) -> bool {
    n.role() == "AXButton" && n.label().trim() == label
}

/// Pages at a call's address that are in front in their window.
fn pages<N: Node>(browser: &N) -> Vec<N> {
    browser
        .children()
        .into_iter()
        .filter(|w| w.role() == "AXWindow")
        .filter_map(|w| {
            // Other pages in the window (side bars) aren't searched.
            find_skipping(
                &w,
                LIMIT,
                |n| n.role() == "AXWebArea",
                |n| n.role() == "AXWebArea" && is_call_url(&n.url()),
            )
        })
        .collect()
}

/// The pages of joined calls ("Ready to join?" has no "Leave call").
pub fn calls<N: Node>(browser: &N) -> Vec<N> {
    pages(browser)
        .into_iter()
        .filter(|page| find(page, LIMIT, |n| is_button(n, "Leave call")).is_some())
        .collect()
}

/// What can be seen of a Meet call right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Joined,
    /// "Ready to join?", or waiting for the host to let you in.
    Lobby,
    /// No Meet page in front in any window.
    Hidden,
}

pub fn look<N: Node>(browser: &N) -> Look {
    if !calls(browser).is_empty() {
        Look::Joined
    } else if !pages(browser).is_empty() {
        Look::Lobby
    } else {
        Look::Hidden
    }
}

/// Time between looks while waiting to join.
pub const LOOK_EVERY: std::time::Duration = std::time::Duration::from_secs(2);
/// Looks before giving up: 10 minutes in the lobby, 1 minute hidden.
const LOBBY_LOOKS: u32 = 300;
const HIDDEN_LOOKS: u32 = 30;

/// Waits for the call to be joined: Meet already uses the mic in its lobby,
/// so a note can start before the call does. `Ok(false)` if `wanted` turned
/// false meanwhile (the note stopped): then nothing should be posted.
pub fn wait_to_join(
    mut look: impl FnMut() -> Look,
    wanted: impl Fn() -> bool,
    mut pause: impl FnMut(),
) -> Result<bool, Failure> {
    let (mut lobby, mut hidden) = (0, 0);
    loop {
        if !wanted() {
            return Ok(false);
        }
        let reason = match look() {
            Look::Joined => return Ok(true),
            Look::Lobby => {
                lobby += 1;
                hidden = 0;
                (lobby >= LOBBY_LOOKS).then_some("You hadn't joined the Google Meet call yet.")
            }
            Look::Hidden => {
                hidden += 1;
                (hidden >= HIDDEN_LOOKS).then_some(NOT_IN_FRONT)
            }
        };
        if let Some(reason) = reason {
            return Err(Failure {
                stage: Stage::FindMeeting,
                reason: reason.into(),
            });
        }
        pause();
    }
}

/// The open chat panel: the side panel headed "In-call messages".
fn chat_panel<N: Node>(page: &N) -> Option<N> {
    let panel = find(page, LIMIT, |n| {
        n.role() == "AXGroup" && n.label().trim() == "Side panel"
    })?;
    find(&panel, LIMIT, |n| {
        n.role() == "AXHeading" && n.label().trim() == "In-call messages"
    })
    .map(|_| panel)
}

fn is_input(n: &impl Node) -> bool {
    n.role() == "AXTextArea" && n.label().trim() == "Send a message"
}

/// People in the call, if the People panel is open ("Contributors 3").
pub fn participants<N: Node>(browser: &N) -> Option<u32> {
    let page = calls(browser).into_iter().next()?;
    let b = find(&page, LIMIT, |n| {
        n.role() == "AXButton" && n.label().trim().starts_with("Contributors ")
    })?;
    b.label().trim().rsplit(' ').next()?.parse().ok()
}

/// Posts `message` in the chat of the Meet call open in `browser`, then
/// closes the chat again if it was closed. Never overwrites a draft.
pub fn post<N: Node>(browser: &N, message: &str, p: Patience) -> Result<(), Failure> {
    let started = std::time::Instant::now();
    let open = retry(Stage::FindMeeting, p, NOT_IN_FRONT, || {
        let c = calls(browser);
        (!c.is_empty()).then_some(c)
    })?;
    let [page] = open.as_slice() else {
        return Err(Failure {
            stage: Stage::FindMeeting,
            reason: "More than one Google Meet call is open.".into(),
        });
    };

    let toggle = |page: &N| {
        find(page, LIMIT, |n| is_button(n, "Chat with everyone")).is_some_and(|b| b.press())
    };
    let was_open = chat_panel(page).is_some();
    if !was_open {
        retry(
            Stage::OpenChat,
            p,
            "Couldn't open Google Meet's chat.",
            || toggle(page).then_some(()),
        )?;
    }
    let result = retry(
        Stage::FindInput,
        p,
        "Google Meet's chat box didn't appear.",
        || find(&chat_panel(page)?, LIMIT, is_input),
    )
    .and_then(|input| {
        if started.elapsed() > p.within {
            return Err(Failure {
                stage: Stage::Type,
                reason: "Google Meet took too long to respond; not posting late.".into(),
            });
        }
        send(page, &input, message, p)
    });
    // The button toggles, so only press it while the chat is showing.
    if !was_open && chat_panel(page).is_some() {
        toggle(page);
    }
    result
}

fn send<N: Node>(page: &N, input: &N, message: &str, p: Patience) -> Result<(), Failure> {
    let fail = |stage, reason: &str| {
        Err(Failure {
            stage,
            reason: reason.into(),
        })
    };
    if !input.enabled() {
        return fail(Stage::Type, "The host has turned off chat in this call.");
    }
    if !input.value().trim().is_empty() {
        return fail(
            Stage::Type,
            "There's a draft in Google Meet's chat box; not replacing it.",
        );
    }
    retry(
        Stage::Type,
        p,
        "Couldn't type into Google Meet's chat box.",
        || (input.set_value(message) && input.value() == message).then_some(()),
    )?;
    let sent = retry(
        Stage::Send,
        p,
        "Google Meet's Send button didn't work.",
        || {
            let b = find(&chat_panel(page)?, LIMIT, |n| {
                is_button(n, "Send a message") && n.enabled()
            })?;
            b.press().then_some(())
        },
    )
    .and_then(|()| {
        retry(
            Stage::Verify,
            p,
            "The message didn't show up in Google Meet's chat.",
            || {
                let panel = chat_panel(page)?;
                let shown = find_skipping(&panel, LIMIT, is_input, |n| {
                    n.role() == "AXStaticText" && begins(message, &n.value())
                });
                (shown.is_some() && input.value().trim().is_empty()).then_some(())
            },
        )
    });
    if sent.is_err() && input.value() == message {
        // Don't leave our text sitting in their chat box.
        input.set_value("");
    }
    sent
}

/// `text` is the message, or the first stretch of it: Meet splits a message
/// at links and line breaks.
fn begins(message: &str, text: &str) -> bool {
    let (message, text) = (message.trim(), text.trim());
    text == message || (text.chars().count() >= 12 && message.starts_with(text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc, time::Duration};

    const CALL: &str = "https://meet.google.com/abc-defg-hij?authuser=0";

    /// A browser with a Meet call, as its Accessibility tree looks (labels
    /// from a real dump, Brave 159 on macOS 27).
    struct World {
        /// The address of each window's front tab.
        windows: Vec<&'static str>,
        joined: bool,
        chat_open: bool,
        chat_allowed: bool,
        opens: bool,
        send_works: bool,
        draft: String,
        sent: Vec<String>,
        /// A box with the same label on some other site.
        other_box: String,
        presses: Vec<&'static str>,
    }

    impl Default for World {
        fn default() -> Self {
            Self {
                windows: vec!["https://example.com/", CALL],
                joined: true,
                chat_open: false,
                chat_allowed: true,
                opens: true,
                send_works: true,
                draft: String::new(),
                sent: vec![],
                other_box: String::new(),
                presses: vec![],
            }
        }
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Id {
        App,
        Window(usize),
        Page(usize),
        OtherLeave,
        OtherBox,
        Side,
        Heading,
        InputWrap,
        Input,
        Send,
        Row(usize),
        Leave,
        Toggle,
    }

    #[derive(Clone)]
    struct Fake(Rc<RefCell<World>>, Id);

    impl Node for Fake {
        fn role(&self) -> String {
            match self.1 {
                Id::App => "AXApplication",
                Id::Window(_) => "AXWindow",
                Id::Page(_) => "AXWebArea",
                Id::Side | Id::InputWrap => "AXGroup",
                Id::Heading => "AXHeading",
                Id::Input | Id::OtherBox => "AXTextArea",
                Id::Send | Id::Leave | Id::Toggle | Id::OtherLeave => "AXButton",
                Id::Row(_) => "AXStaticText",
            }
            .into()
        }
        fn title(&self) -> String {
            match self.1 {
                // Any site can call itself this.
                Id::Window(_) | Id::Page(_) => "Meet – abc-defg-hij",
                Id::Side => "Side panel",
                Id::Heading => "In-call messages",
                Id::Input | Id::Send | Id::OtherBox => "Send a message",
                Id::Leave | Id::OtherLeave => "Leave call",
                Id::Toggle => "Chat with everyone",
                _ => "",
            }
            .into()
        }
        fn description(&self) -> String {
            String::new()
        }
        fn url(&self) -> String {
            match self.1 {
                Id::Page(i) => self.0.borrow().windows[i].into(),
                _ => String::new(),
            }
        }
        fn value(&self) -> String {
            let w = self.0.borrow();
            match self.1 {
                Id::Input => w.draft.clone(),
                Id::OtherBox => w.other_box.clone(),
                Id::Row(i) => w.sent[i].clone(),
                _ => String::new(),
            }
        }
        fn enabled(&self) -> bool {
            let w = self.0.borrow();
            match self.1 {
                Id::Input => w.chat_allowed,
                Id::Send => !w.draft.is_empty(),
                _ => true,
            }
        }
        fn children(&self) -> Vec<Self> {
            let w = self.0.borrow();
            let ids: Vec<Id> = match self.1 {
                Id::App => (0..w.windows.len()).map(Id::Window).collect(),
                Id::Window(i) => vec![Id::Page(i)],
                Id::Page(i) if !is_call_url(w.windows[i]) => vec![Id::OtherLeave, Id::OtherBox],
                Id::Page(_) => {
                    let mut v = vec![Id::Side, Id::Toggle];
                    if w.joined {
                        v.push(Id::Leave);
                    }
                    v
                }
                Id::Side if w.chat_open => {
                    let mut v = vec![Id::Heading];
                    v.extend((0..w.sent.len()).map(Id::Row));
                    v.extend([Id::InputWrap, Id::Send]);
                    v
                }
                Id::InputWrap => vec![Id::Input],
                _ => vec![],
            };
            ids.into_iter().map(|i| Fake(self.0.clone(), i)).collect()
        }
        fn press(&self) -> bool {
            let mut w = self.0.borrow_mut();
            match self.1 {
                Id::Toggle => {
                    w.presses.push("toggle");
                    w.chat_open = !w.chat_open && w.opens;
                }
                Id::Send => {
                    w.presses.push("send");
                    if w.send_works && !w.draft.is_empty() {
                        let d = std::mem::take(&mut w.draft);
                        // Meet shows each line as its own text.
                        w.sent.extend(d.split('\n').map(String::from));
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
                Id::OtherBox => w.other_box = value.into(),
                _ => return false,
            }
            true
        }
    }

    const MSG: &str = "Hi all, I'm using Porridge to transcribe this meeting for my notes.";
    const QUICK: Patience = Patience {
        attempts: 3,
        pause: Duration::ZERO,
        within: Duration::from_secs(60),
    };

    fn meet(w: World) -> (Rc<RefCell<World>>, Fake) {
        let w = Rc::new(RefCell::new(w));
        (w.clone(), Fake(w, Id::App))
    }

    #[test]
    fn opens_the_chat_posts_and_closes_it_again() {
        let (w, app) = meet(World::default());
        assert_eq!(post(&app, MSG, QUICK), Ok(()));
        let w = w.borrow();
        assert_eq!(w.sent, [MSG]);
        assert!(!w.chat_open, "left as it was");
        assert_eq!(w.presses, ["toggle", "send", "toggle"]);
        assert!(w.other_box.is_empty(), "other sites are never touched");
    }

    #[test]
    fn leaves_an_open_chat_open() {
        let (w, app) = meet(World {
            chat_open: true,
            ..World::default()
        });
        assert_eq!(post(&app, MSG, QUICK), Ok(()));
        assert!(w.borrow().chat_open);
        assert_eq!(w.borrow().presses, ["send"]);
    }

    #[test]
    fn only_a_joined_call_on_meets_own_address_counts() {
        for windows in [
            vec![],
            vec!["https://example.com/"],
            vec!["https://meet.google.com.example.com/abc-defg-hij"],
            vec!["https://example.com/?u=https://meet.google.com/abc-defg-hij"],
            vec!["https://meet.google.com/landing"],
        ] {
            let (w, app) = meet(World {
                windows: windows.clone(),
                ..World::default()
            });
            let e = post(&app, MSG, QUICK).unwrap_err();
            assert_eq!(e.stage, Stage::FindMeeting, "{windows:?}");
            assert!(w.borrow().other_box.is_empty() && w.borrow().presses.is_empty());
        }
        // Still on the "Ready to join?" page.
        let (w, app) = meet(World {
            joined: false,
            ..World::default()
        });
        assert_eq!(
            post(&app, MSG, QUICK).unwrap_err().stage,
            Stage::FindMeeting
        );
        assert!(w.borrow().presses.is_empty());
    }

    #[test]
    fn two_calls_at_once_are_not_guessed_between() {
        let (w, app) = meet(World {
            windows: vec![CALL, "https://meet.google.com/xyz-abcd-efg"],
            ..World::default()
        });
        let e = post(&app, MSG, QUICK).unwrap_err();
        assert!(e.reason.contains("More than one"), "{e}");
        assert!(w.borrow().presses.is_empty());
    }

    #[test]
    fn never_replaces_a_draft() {
        let (w, app) = meet(World {
            draft: "hang on".into(),
            ..World::default()
        });
        assert_eq!(post(&app, MSG, QUICK).unwrap_err().stage, Stage::Type);
        let w = w.borrow();
        assert_eq!(w.draft, "hang on");
        assert!(w.sent.is_empty() && !w.chat_open);
    }

    #[test]
    fn says_so_when_the_host_turned_chat_off() {
        let (w, app) = meet(World {
            chat_allowed: false,
            ..World::default()
        });
        let e = post(&app, MSG, QUICK).unwrap_err();
        assert!(e.reason.contains("host"), "{e}");
        assert!(w.borrow().draft.is_empty() && !w.borrow().chat_open);
    }

    #[test]
    fn a_failed_send_clears_our_text_and_says_so() {
        let (w, app) = meet(World {
            send_works: false,
            ..World::default()
        });
        assert_eq!(post(&app, MSG, QUICK).unwrap_err().stage, Stage::Verify);
        let w = w.borrow();
        assert!(w.draft.is_empty() && !w.chat_open);
    }

    #[test]
    fn a_chat_that_never_opens_is_a_clean_failure() {
        let (w, app) = meet(World {
            opens: false,
            ..World::default()
        });
        assert_eq!(post(&app, MSG, QUICK).unwrap_err().stage, Stage::FindInput);
        assert_eq!(w.borrow().presses, ["toggle"], "not pressed back and forth");
    }

    #[test]
    fn a_message_split_over_lines_counts_as_shown() {
        let (w, app) = meet(World::default());
        let msg = "I'm using Porridge to take notes.\nAsk me anything about it.";
        assert_eq!(post(&app, msg, QUICK), Ok(()));
        assert_eq!(w.borrow().sent.len(), 2);
        assert!(!begins(msg, "I'm"), "too short to tell");
        assert!(!begins(msg, "Something else entirely"));
    }

    #[test]
    fn looks_tell_joined_lobby_and_hidden_apart() {
        let (_, app) = meet(World::default());
        assert_eq!(look(&app), Look::Joined);
        let (_, app) = meet(World {
            joined: false,
            ..World::default()
        });
        assert_eq!(look(&app), Look::Lobby);
        let (_, app) = meet(World {
            windows: vec!["https://example.com/"],
            ..World::default()
        });
        assert_eq!(look(&app), Look::Hidden);
    }

    /// Runs `wait_to_join` over scripted looks (the last one repeats), with
    /// the note stopping after `stop_after` looks. Returns the looks taken.
    fn wait(looks: &[Look], stop_after: usize) -> (Result<bool, Failure>, usize) {
        let taken = std::cell::Cell::new(0);
        let r = wait_to_join(
            || {
                let i = taken.get();
                taken.set(i + 1);
                looks[i.min(looks.len() - 1)]
            },
            || taken.get() < stop_after,
            || {},
        );
        (r, taken.get())
    }

    #[test]
    fn waits_in_the_lobby_until_joined() {
        use Look::*;
        assert_eq!(wait(&[Joined], 999), (Ok(true), 1));
        assert_eq!(wait(&[Hidden, Lobby, Lobby, Joined], 999), (Ok(true), 4));
        assert_eq!(wait(&[Lobby], 5), (Ok(false), 5), "the note stopped");
        let (r, n) = wait(&[Lobby], 999);
        assert!(r.unwrap_err().reason.contains("joined"));
        assert_eq!(n, 300);
        let (r, n) = wait(&[Hidden], 999);
        assert_eq!(r.unwrap_err().reason, NOT_IN_FRONT);
        assert_eq!(n, 30);
    }

    #[test]
    fn never_posts_late() {
        let (w, app) = meet(World::default());
        let slow = Patience {
            within: Duration::ZERO,
            ..QUICK
        };
        std::thread::sleep(Duration::from_millis(2));
        assert_eq!(post(&app, MSG, slow).unwrap_err().stage, Stage::Type);
        assert!(w.borrow().sent.is_empty() && !w.borrow().chat_open);
    }
}
