#[derive(Clone)]
pub(crate) enum Fixture<P, C> {
    Idle,
    Empty(P),
    Ready(P, C),
    Refused,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Command {
    Diagnostic,
    Begin,
    End,
    NewProject,
    NewComp,
    Edit,
    Unknown,
}

impl Command {
    pub(crate) fn parse(line: &str) -> Self {
        if matches!(line, "state" | "invoke ping") {
            return Self::Diagnostic;
        }
        let mut words = line.split_whitespace();
        match words.next() {
            Some("invoke") => match words.next() {
                Some(
                    "comp_context" | "ae_counts" | "comp_info" | "comp_layer_names"
                    | "comp_layer_count" | "layer_labels" | "layers_by_name",
                ) => Self::Diagnostic,
                Some("session_begin") => Self::Begin,
                Some("session_end") => Self::End,
                Some("new_project") => Self::NewProject,
                Some("new_comp") => Self::NewComp,
                Some(_) => Self::Edit,
                None => Self::Unknown,
            },
            Some("click" | "key" | "key_text" | "key_os" | "scroll") => Self::Edit,
            _ => Self::Unknown,
        }
    }
}

impl<P: Eq, C: Eq> Fixture<P, C> {
    pub(crate) fn authorize(
        &self,
        command: Command,
        observe: impl FnOnce() -> Result<(P, Option<C>), String>,
    ) -> Result<(), String> {
        match (self, command) {
            (_, Command::Diagnostic) | (Self::Idle, Command::Begin) => return Ok(()),
            (Self::Empty(_), Command::NewProject | Command::NewComp | Command::End)
            | (Self::Ready(_, _), Command::Edit | Command::End) => {}
            _ => {
                return Err(format!(
                    "command not permitted for {} E2E fixture",
                    self.stage()
                ))
            }
        }
        let (project, comp) = observe()?;
        let (project_matches, comp_matches) = self.matches(&project, comp.as_ref());
        if project_matches != Some(true) {
            return Err("E2E fixture project identity changed".into());
        }
        if comp_matches != Some(true) {
            return Err("E2E fixture composition identity changed".into());
        }
        Ok(())
    }

    pub(crate) fn begin(self, project: P) -> Result<Self, String> {
        match self {
            Self::Idle => Ok(Self::Empty(project)),
            _ => Err(format!("cannot begin {} E2E fixture", self.stage())),
        }
    }

    pub(crate) fn bind(self, project: P, comp: Option<C>) -> Result<Self, String> {
        match self {
            Self::Empty(expected) if expected == project => {
                let comp = comp.ok_or("E2E fixture composition was not observed")?;
                Ok(Self::Ready(project, comp))
            }
            Self::Empty(_) => {
                Err("E2E fixture project identity changed during comp creation".into())
            }
            _ => Err("E2E fixture is not empty".into()),
        }
    }

    pub(crate) fn finish(
        self,
        observe: impl FnOnce() -> Result<(P, Option<C>), String>,
    ) -> Result<Self, String> {
        self.authorize(Command::End, observe)?;
        Ok(Self::Refused)
    }

    pub(crate) fn stage(&self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Empty(_) => "empty",
            Self::Ready(_, _) => "ready",
            Self::Refused => "refused",
        }
    }

    pub(crate) fn matches(&self, project: &P, comp: Option<&C>) -> (Option<bool>, Option<bool>) {
        match self {
            Self::Empty(expected) => (Some(expected == project), Some(comp.is_none())),
            Self::Ready(expected_project, expected_comp) => (
                Some(expected_project == project),
                Some(comp == Some(expected_comp)),
            ),
            Self::Idle | Self::Refused => (None, None),
        }
    }
}

pub(crate) fn required_text_focus(line: &str) -> Option<bool> {
    let mut words = line.split_whitespace();
    match words.next() {
        Some("key_text") => Some(true),
        // Guard the physical Z key regardless of modifier aliases or trailing text.
        Some("key_os") if words.next()?.eq_ignore_ascii_case("z") => Some(false),
        _ => None,
    }
}

pub(crate) fn check_text_target(
    view: Option<&str>,
    focused: Option<bool>,
    expected_focus: bool,
) -> Result<(), String> {
    if view == Some("labels") && focused == Some(expected_focus) {
        Ok(())
    } else {
        Err(format!(
            "E2E text input focus must be {expected_focus} in the Labels view"
        ))
    }
}

pub(crate) fn check_target<C: Eq>(
    expected: &C,
    current: &C,
    recent: bool,
    has_active_item: bool,
    dom_kind: Option<&str>,
) -> Result<(), String> {
    if expected != current {
        return Err("E2E editing target does not match the fixture composition".into());
    }
    if recent {
        if has_active_item || dom_kind.is_some() {
            return Err("E2E recent composition requires no active project item".into());
        }
    } else if !has_active_item || !matches!(dom_kind, None | Some("comp")) {
        return Err("E2E editing target conflicts with the active project item".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, PartialEq, Eq)]
    struct Project {
        name: &'static str,
        root: u8,
    }

    #[derive(Clone, PartialEq, Eq)]
    struct Comp {
        project: Project,
        name: &'static str,
        item_id: u8,
        allocation: u8,
    }

    type State = Fixture<Project, Comp>;

    fn observation(root: u8, allocation: u8) -> (Project, Option<Comp>) {
        let project = Project {
            name: "Untitled",
            root,
        };
        let comp = Comp {
            project: project.clone(),
            name: "E2E Comp",
            item_id: 2,
            allocation,
        };
        (project, Some(comp))
    }

    fn ready() -> State {
        let (project, comp) = observation(1, 1);
        Fixture::Ready(project, comp.unwrap())
    }

    #[test]
    fn diagnostics_remain_available_without_observation() {
        for state in [State::Idle, State::Refused, ready()] {
            for line in [
                "state",
                "invoke ping",
                "invoke comp_context",
                "invoke ae_counts",
                "invoke comp_info",
                "invoke comp_layer_names",
                "invoke comp_layer_count",
                "invoke layer_labels",
                r#"invoke layers_by_name {"names":["a"]}"#,
            ] {
                assert!(state
                    .authorize(Command::parse(line), || panic!(
                        "diagnostics do not require identity"
                    ))
                    .is_ok());
            }
        }
    }

    #[test]
    fn only_idle_can_begin_and_unbound_states_cannot_dispatch_edits() {
        assert!(State::Idle
            .authorize(Command::parse("invoke session_begin"), || panic!(
                "begin captures its identity"
            ))
            .is_ok());
        for state in [State::Idle, State::Refused] {
            for line in [
                "click 1 2",
                "invoke session_end",
                "invoke new_comp",
                "invoke definitely_not_registered",
                "state extra",
            ] {
                assert!(state
                    .authorize(Command::parse(line), || panic!("must not query"))
                    .is_err());
            }
        }
        for state in [State::Empty(observation(1, 1).0), ready(), State::Refused] {
            assert!(state
                .authorize(Command::parse("invoke\t session_begin"), || panic!(
                    "must not rebind"
                ))
                .is_err());
        }
    }

    #[test]
    fn empty_allows_only_verified_setup_and_close() {
        let project = observation(1, 1).0;
        let empty = State::Empty(project.clone());
        for line in [
            "invoke new_project",
            "invoke new_comp",
            "invoke session_end",
        ] {
            assert!(empty
                .authorize(Command::parse(line), || Ok((project.clone(), None)))
                .is_ok());
            assert!(empty
                .authorize(Command::parse(line), || Ok((observation(2, 1).0, None)))
                .is_err());
            assert!(empty
                .authorize(Command::parse(line), || Ok(observation(1, 1)))
                .is_err());
        }
        assert!(empty
            .authorize(Command::parse("invoke create_null"), || panic!(
                "must not query"
            ))
            .is_err());
    }

    #[test]
    fn os_z_requires_cleared_focus_regardless_of_spelling() {
        for line in [
            "key_os Z COMMAND",
            "key_os z cmd+cmd",
            "key_os z cmd ignored",
            "key_os  Z  cmd",
            "key_os z cmd",
            "key_os z",
        ] {
            assert_eq!(required_text_focus(line), Some(false), "{line:?}");
        }
        assert_eq!(required_text_focus("key_text a cmd"), Some(true));
        assert_eq!(required_text_focus("key z cmd"), None);
        assert_eq!(required_text_focus("key_os x cmd"), None);
    }

    #[test]
    fn key_text_requires_labels_focus_and_fixture_identity() {
        for expected in [true, false] {
            assert!(check_text_target(Some("labels"), Some(expected), expected).is_ok());
            for (view, focused) in [
                (Some("components"), Some(expected)),
                (Some("labels"), Some(!expected)),
                (Some("labels"), None),
                (None, Some(expected)),
                (None, None),
            ] {
                assert!(check_text_target(view, focused, expected).is_err());
            }
        }
        let command = Command::parse("key_text a cmd");
        assert!(command == Command::Edit);
        let fixture = ready();
        assert!(fixture.authorize(command, || Ok(observation(1, 1))).is_ok());
        assert!(fixture
            .authorize(command, || Ok(observation(2, 1)))
            .is_err());
        assert!(fixture
            .authorize(command, || Ok(observation(1, 2)))
            .is_err());
    }

    #[test]
    fn ready_allows_edits_and_close_but_not_setup() {
        let state = ready();
        for line in [
            "click 1 2",
            "key a",
            "key_os z cmd",
            "scroll 1 2 3 4",
            "invoke create_null",
            "invoke definitely_not_registered",
            "invoke session_end",
        ] {
            assert!(state
                .authorize(Command::parse(line), || Ok(observation(1, 1)))
                .is_ok());
        }
        for line in ["invoke new_project", "invoke new_comp"] {
            assert!(state
                .authorize(Command::parse(line), || panic!("must not replace fixture"))
                .is_err());
        }
    }

    #[test]
    fn reused_names_and_ids_do_not_authorize_edits_or_close() {
        let state = ready();
        for line in [
            "click 1 2",
            "key a",
            "key_os z cmd",
            "invoke apply_label {\"label\":3}",
            "invoke session_end",
        ] {
            let command = Command::parse(line);
            assert!(state
                .authorize(command, || Ok(observation(2, 1)))
                .unwrap_err()
                .contains("project identity"));
            assert!(state
                .authorize(command, || Ok(observation(1, 2)))
                .unwrap_err()
                .contains("composition identity"));
            assert!(state
                .authorize(command, || Ok((observation(1, 1).0, None)))
                .is_err());
            assert_eq!(
                state.authorize(command, || Err("query failed".into())),
                Err("query failed".into())
            );
        }
    }

    #[test]
    fn fixture_lifecycle_binds_once_and_consumes_close() {
        let (project, comp) = observation(1, 1);
        let empty = State::Idle.begin(project.clone()).unwrap();
        assert_eq!(empty.stage(), "empty");
        assert!(empty.clone().begin(project.clone()).is_err());
        let (other_project, other_comp) = observation(2, 1);
        assert!(empty.clone().bind(other_project, other_comp).is_err());
        assert!(empty.clone().bind(project.clone(), None).is_err());
        let bound = empty.bind(project, comp).unwrap();
        assert_eq!(bound.stage(), "ready");
        assert!(bound.clone().finish(|| Ok(observation(2, 1))).is_err());
        assert!(bound.clone().finish(|| Ok(observation(1, 2))).is_err());
        let finished = bound.finish(|| Ok(observation(1, 1))).unwrap();
        assert_eq!(finished.stage(), "refused");
        assert!(finished.finish(|| panic!("must not close twice")).is_err());
    }

    #[test]
    fn editing_requires_a_matching_active_or_genuinely_recent_comp() {
        assert!(check_target(&1, &1, false, true, Some("comp")).is_ok());
        assert!(check_target(&1, &1, false, true, None).is_ok());
        assert!(check_target(&1, &1, true, false, None).is_ok());
        for kind in ["footage", "folder", "unknown"] {
            assert!(check_target(&1, &1, true, true, Some(kind)).is_err());
            assert!(check_target(&1, &1, true, false, Some(kind)).is_err());
            assert!(check_target(&1, &1, false, true, Some(kind)).is_err());
        }
        assert!(check_target(&1, &1, true, true, None).is_err());
        assert!(check_target(&1, &1, true, false, Some("comp")).is_err());
        assert!(check_target(&1, &2, false, true, Some("comp")).is_err());
        assert!(check_target(&1, &2, true, false, None).is_err());
    }
}
