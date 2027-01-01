//! The game's texts for leaving or restarting a mission.
//!
//! A text has a group and a number, which are the same in all languages.

/// The groups that the game's code is known to use for menus and dialogs.
pub const GROUPS: [i32; 3] = [200, 202, 204];
/// No text in these groups is known to have a higher number.
pub const LAST: i32 = 1_000_000;

/// The pause menu's option that gives up a mission.
const QUIT_MISSION: &str = "QUIT MISSION";

/// Group and number of a text.
pub type Key = (i32, i32);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    pub key: Key,
    pub text: String,
}

impl Label {
    /// The text, if it has to do with leaving or restarting. Only known in English.
    pub fn new(key: Key, text: &str) -> Option<Self> {
        const ABOUT: [&str; 7] = ["QUIT", "RESTART", "CHECKPOINT", "TITLE", "DESKTOP", "ABANDON", "RETRY"];
        /// Explanations are longer.
        const LONGEST: usize = 120;
        let upper = text.to_uppercase();
        let words = || upper.split(|c: char| !c.is_alphanumeric());
        let about = text.chars().count() <= LONGEST && words().any(|w| ABOUT.contains(&w));
        about.then(|| Self {
            key,
            text: text.split_whitespace().collect::<Vec<_>>().join(" "),
        })
    }

    /// Whether this is the option that resets the run.
    pub fn resets_run(&self) -> bool {
        self.text.eq_ignore_ascii_case(QUIT_MISSION)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_texts_about_leaving() {
        let label = |text: &str| Label::new((200, 1), text);
        let explanation = "quit ".repeat(30);
        for text in ["QUIT MISSION", "Restart from Checkpoint", "Return to title screen?"] {
            assert_eq!(label(text).unwrap().text, text);
        }
        for text in ["", "MISSION", "Subtitles", "Untitled", "ミッション"] {
            assert_eq!(label(text), None, "{text}");
        }
        assert_eq!(label(&explanation), None, "an explanation");
        assert_eq!(label("Quit\nGame").unwrap().text, "Quit Game");
    }

    #[test]
    fn renames_only_the_option() {
        let resets = |text| Label::new((200, 1), text).unwrap().resets_run();
        assert!(resets("QUIT MISSION"));
        assert!(resets("Quit Mission"));
        assert!(!resets("QUIT PROGRAM"));
        assert!(!resets("Quit mission?"));
        assert!(!resets("RESTART MISSION"));
    }
}
