//! Personal presentation and agent edit approval live beside the database, owned by the core.
//! Every file here is a whole snapshot written atomically under the serialized writer.
use crate::agent::{ModelRef, ProviderKind};
use crate::{SettingsArea, Workbench, WorkbenchError};
use serde::{Deserialize, Serialize};

mod model_visibility;
pub use model_visibility::{
    ModelPickerState, ModelReasoningVisibility, ModelVisibility, ProviderModelGroup,
};

/// An auxiliary action either follows Discussions at admission or keeps its explicit selection.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ModelDefault {
    #[default]
    Inherit,
    Explicit {
        selection: InlineChatDefaults,
    },
}

impl<'de> Deserialize<'de> for ModelDefault {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        /// Empty struct variants reject extra fields; internally tagged unit variants do not.
        #[derive(Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
        enum StrictDefault {
            Inherit {},
            Explicit { selection: InlineChatDefaults },
        }
        Ok(match StrictDefault::deserialize(deserializer)? {
            StrictDefault::Inherit {} => Self::Inherit,
            StrictDefault::Explicit { selection } => Self::Explicit { selection },
        })
    }
}

impl ModelDefault {
    pub(crate) fn validate(&self) -> Result<(), WorkbenchError> {
        if let Self::Explicit { selection } = self {
            selection.validate()?;
        }
        Ok(())
    }

    /// Resolves inheritance from the current app default, never from a discussion's own choice.
    pub fn resolve(
        &self,
        discussions: Option<InlineChatDefaults>,
    ) -> Result<InlineChatDefaults, WorkbenchError> {
        match self {
            Self::Explicit { selection } => Ok(selection.clone()),
            Self::Inherit => discussions.ok_or_else(|| {
                WorkbenchError::Unavailable(
                    "Choose a Discussions model in Settings before starting this action.".into(),
                )
            }),
        }
    }

    /// Reads Discussions only for inheritance, within the caller's settings snapshot.
    pub(crate) fn resolve_at(
        &self,
        store: &crate::storage::Store,
    ) -> Result<InlineChatDefaults, WorkbenchError> {
        let discussions = match self {
            Self::Inherit => discussion_defaults_at(store)?,
            Self::Explicit { .. } => None,
        };
        self.resolve(discussions)
    }
}

fn diagram_defaults_at(
    directory: &std::path::Path,
) -> Result<(ModelDefault, bool), WorkbenchError> {
    let path = directory.join("diagram-repair-defaults.json");
    if !path.try_exists()? {
        return Ok((ModelDefault::Inherit, false));
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Current(ModelDefault),
        Legacy(InlineChatDefaults),
    }
    let invalid = |error| {
        WorkbenchError::InvalidInput(format!("Invalid diagram-repair-defaults.json: {error}"))
    };
    let mut value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path)?).map_err(invalid)?;
    crate::agent::legacy_model(&mut value, "/model");
    let result = match serde_json::from_value::<Stored>(value).map_err(invalid)? {
        Stored::Current(defaults) => (defaults, false),
        Stored::Legacy(selection) => (ModelDefault::Explicit { selection }, true),
    };
    result.0.validate()?;
    Ok(result)
}

fn discussion_defaults_at(
    store: &crate::storage::Store,
) -> Result<Option<InlineChatDefaults>, WorkbenchError> {
    let path = store.directory.join("inline-chat-defaults.json");
    if path.try_exists()? {
        let defaults = InlineChatDefaults::read_stored(&path)?;
        defaults.validate()?;
        return Ok(Some(defaults));
    }
    crate::agent::saved_default_model(store)
}

/// Personal edit approval, captured at run admission; missing settings retain explicit review.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentEditPreferences {
    pub automatically_apply: bool,
}

pub(crate) fn agent_edit_preferences(
    store: &crate::storage::Store,
) -> Result<AgentEditPreferences, WorkbenchError> {
    let path = store.directory.join("agent-edits.json");
    if !path.try_exists()? {
        return Ok(AgentEditPreferences::default());
    }
    Ok(serde_json::from_slice(&std::fs::read(path)?)?)
}

/// The look-again switch's default for this person on this device (SPEC-024 D14, REQ-185.5):
/// whether a new design request asks Peer Spec to look at the agent's result. On until the person
/// turns it off; the interface writes it when the tray's or the dialog's switch changes and reads
/// it when it starts a design draft, and each draft and sent request keeps its own value. It is
/// not a Settings page item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignLookAgainPreference {
    pub look_again: bool,
}

impl Default for DesignLookAgainPreference {
    fn default() -> Self {
        Self { look_again: true }
    }
}

/// The file of [`DesignLookAgainPreference`] in the data directory.
const DESIGN_LOOK_AGAIN_FILE: &str = "design-look-again.json";

/// The saved look-again default in the data `directory`; an absent file is the default (on), an
/// invalid one is an error.
fn design_look_again_at(
    directory: &std::path::Path,
) -> Result<DesignLookAgainPreference, WorkbenchError> {
    let path = directory.join(DESIGN_LOOK_AGAIN_FILE);
    if !path.try_exists()? {
        return Ok(DesignLookAgainPreference::default());
    }
    Ok(serde_json::from_slice(&std::fs::read(path)?)?)
}

/// Whether the desktop app checks its update feed by itself (SPEC-013 D8, REQ-262.1): a personal
/// setting on this device, on until the person turns it off. The desktop host reads it before each
/// scheduled check and saves it from Settings → About; Check now ignores it. It is not shared with
/// peers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct UpdateChecksPreference {
    pub automatic: bool,
}

impl Default for UpdateChecksPreference {
    fn default() -> Self {
        Self { automatic: true }
    }
}

/// The file of [`UpdateChecksPreference`] in the data directory.
const UPDATE_CHECKS_FILE: &str = "update-checks.json";

/// The person's name in shared specifications: what hosts and guests see in the Share dialog,
/// the people list and discussion authors. Absent until the person chooses one; interfaces
/// suggest a name (the operating-system user) rather than the core inventing it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CollaborationProfile {
    pub display_name: Option<String>,
}

impl CollaborationProfile {
    /// A saved name is a label of 1 to 128 bytes that is not only whitespace, as the peers
    /// of a share are shown it ([`MAX_LABEL_BYTES`](crate::collaboration::trust::MAX_LABEL_BYTES)).
    fn validate(&self) -> Result<(), WorkbenchError> {
        match &self.display_name {
            Some(name)
                if name.trim().is_empty()
                    || name.len() > crate::collaboration::trust::MAX_LABEL_BYTES =>
            {
                Err(WorkbenchError::InvalidInput(
                    "Enter a name of at most 128 bytes.".into(),
                ))
            }
            _ => Ok(()),
        }
    }
}

/// The saved collaboration profile in the data `directory`, read without the writer (an agent
/// admission names its owner with it, SPEC-020). An absent file is the default profile; an
/// invalid one is an error.
pub(crate) fn collaboration_profile_at(
    directory: &std::path::Path,
) -> Result<CollaborationProfile, WorkbenchError> {
    let path = directory.join("collaboration-profile.json");
    if !path.try_exists()? {
        return Ok(CollaborationProfile::default());
    }
    let profile: CollaborationProfile = serde_json::from_slice(&std::fs::read(path)?)?;
    profile.validate()?;
    Ok(profile)
}

/// The choices of the Settings default models table as they run: each explicit selection carries
/// the level its model offers ([`Workbench::default_models`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DefaultModels {
    /// The Discussions default; `None` while none is configured (setup required).
    pub discussions: Option<InlineChatDefaults>,
    pub prompt_refiner: ModelDefault,
    pub diagram_repair: ModelDefault,
}

/// Model and effort used for initial defaults or an explicit discussion selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct InlineChatDefaults {
    pub model: ModelRef,
    pub reasoning_effort: String,
}

impl InlineChatDefaults {
    /// This choice with the level its model offers among `models` ([`offered_effort`](crate::agent::offered_effort)).
    fn offered(self, models: &[crate::agent::AgentModel]) -> Self {
        let reasoning_effort =
            crate::agent::offered_effort(&self.model, self.reasoning_effort, models);
        Self {
            model: self.model,
            reasoning_effort,
        }
    }

    /// Reads a saved selection file. A file written before schema 12 names a bare Codex model,
    /// which is read as that Codex model ([`legacy_model`](crate::agent::legacy_model)).
    fn read_stored(path: &std::path::Path) -> Result<Self, WorkbenchError> {
        let invalid = |error| {
            WorkbenchError::InvalidInput(format!("Invalid inline-chat-defaults.json: {error}"))
        };
        let mut value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path)?).map_err(invalid)?;
        crate::agent::legacy_model(&mut value, "/model");
        serde_json::from_value(value).map_err(invalid)
    }

    pub(crate) fn validate(&self) -> Result<(), WorkbenchError> {
        if self.model.model_id.trim().is_empty() || self.reasoning_effort.trim().is_empty() {
            return Err(WorkbenchError::InvalidInput(
                "Inline chat defaults require a model and reasoning effort.".into(),
            ));
        }
        Ok(())
    }
}

/// The most entries either list of [`ModelVisibility`] keeps.
pub const MAX_SHOWN_CHOICES: usize = 64;

/// The reading font of documents and discussion messages (REQ-094.3). Interfaces map each to
/// their platform's family.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ReaderFont {
    #[default]
    SystemSans,
    SystemSerif,
    Monospace,
    Charter,
}

/// The reading line width: narrow 60, medium 70 or wide 100 characters, or full, which sets no
/// maximum and fills the reading area. A build older than `full` cannot read preferences saved
/// with it (the file's unknown-variant refusal), the same as for any other added value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ReaderMeasure {
    Narrow,
    #[default]
    Medium,
    Wide,
    Full,
}

/// The width of the discussion conversation column: fluid, which is the centred fluid column the
/// project pages use (75% of the thread area, at least 640 px and at most 1040 px, never wider
/// than the area), or a fixed share of the thread area like [`ReaderMeasure`]: narrow 60, medium
/// 70 or wide 100 characters, or full, which sets no maximum. Documents keep their own
/// [`ReaderMeasure`]. A build older than this value cannot read preferences saved with a variant
/// it does not know (the file's unknown-variant refusal).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DiscussionMeasure {
    #[default]
    Fluid,
    Narrow,
    Medium,
    Wide,
    Full,
}

/// The reading line spacing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ReaderLineSpacing {
    Compact,
    #[default]
    Comfortable,
}

/// The pixel range of [`PresentationPreferences::navigator_width`].
pub const NAVIGATOR_WIDTH: std::ops::RangeInclusive<u32> = 200..=360;
/// The pixel range of [`PresentationPreferences::discussions_panel_width`].
pub const DISCUSSIONS_PANEL_WIDTH: std::ops::RangeInclusive<u32> = 300..=520;
/// The pixel range of [`PresentationPreferences::side_chat_width`].
pub const SIDE_CHAT_WIDTH: std::ops::RangeInclusive<u32> = 280..=960;
/// The pixel range of [`PresentationPreferences::side_chat_height`].
pub const SIDE_CHAT_HEIGHT: std::ops::RangeInclusive<u32> = 320..=1600;
/// The pixel range of [`PresentationPreferences::reader_size`].
pub const READER_SIZE: std::ops::RangeInclusive<u32> = 12..=22;
/// The most projects [`PresentationPreferences::collapsed_projects`] names.
pub const MAX_COLLAPSED_PROJECTS: usize = 1000;

/// Saved presentation choices; absence of the file selects the initial platform defaults.
/// Fields added later read their default from older files.
///
/// The Discussions panel (SPEC-015 DD-03) keeps the earlier inline chat rail's fields and
/// serialized names: `inline_chat_rail_docked` is whether the panel is pinned and
/// `inline_chat_rail_expanded` whether it is open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PresentationPreferences {
    pub appearance: String,
    pub external_application_path: String,
    #[serde(default = "default_inline_discussion_tab_layout")]
    pub inline_discussion_tab_layout: String,
    /// Whether the Discussions panel is pinned beside the document.
    #[serde(default)]
    pub inline_chat_rail_docked: bool,
    /// Whether the Discussions panel is open.
    #[serde(default)]
    pub inline_chat_rail_expanded: bool,
    #[serde(default = "default_project_sort")]
    pub project_sort: String,
    #[serde(default = "default_specification_sort")]
    pub specification_sort: String,
    #[serde(default)]
    pub manual_project_order: Vec<String>,
    /// Whether the navigator is pinned; an unpinned one opens over the content.
    #[serde(default = "default_navigator_pinned")]
    pub navigator_pinned: bool,
    /// The pinned navigator's width in pixels, 200 to 360 ([`NAVIGATOR_WIDTH`]).
    #[serde(default = "default_navigator_width")]
    pub navigator_width: u32,
    /// The pinned Discussions panel's width in pixels, 300 to 520 ([`DISCUSSIONS_PANEL_WIDTH`]).
    #[serde(default = "default_discussions_panel_width")]
    pub discussions_panel_width: u32,
    /// The width in pixels of side chats on this device (SPEC-033 REQ-254.1), 280 to 960
    /// ([`SIDE_CHAT_WIDTH`]): a card's and the expanded browser's column. A side chat is never
    /// wider than the room it is shown in.
    #[serde(default = "default_side_chat_width")]
    pub side_chat_width: u32,
    /// The height in pixels of a side chat card on this device, 320 to 1600
    /// ([`SIDE_CHAT_HEIGHT`]). A card is never taller than its area.
    #[serde(default = "default_side_chat_height")]
    pub side_chat_height: u32,
    /// The ids of the projects collapsed in the navigator; every other project is expanded, so a
    /// newly added project starts expanded. Collapse all lists every open project and expand
    /// all clears the list. Ids of closed projects may remain; at most
    /// 1000 ([`MAX_COLLAPSED_PROJECTS`]), each once.
    #[serde(default)]
    pub collapsed_projects: Vec<String>,
    /// The providers whose group is collapsed in Settings > Models; every other group is
    /// expanded, so a newly reported provider starts expanded. Each provider at most once.
    #[serde(default)]
    pub collapsed_model_providers: Vec<ProviderKind>,
    #[serde(default)]
    pub reader_font: ReaderFont,
    /// The reading text size in pixels, 12 to 22 ([`READER_SIZE`]).
    #[serde(default = "default_reader_size")]
    pub reader_size: u32,
    #[serde(default)]
    pub reader_measure: ReaderMeasure,
    /// An optional custom column width, 30 to 100 percent of the available reading area.
    /// Absent keeps the selected preset; an invalid stored percentage is refused.
    #[serde(default)]
    pub reader_width_percent: Option<u32>,
    /// The width of the discussion conversation column; documents use `reader_measure`.
    #[serde(default)]
    pub discussion_measure: DiscussionMeasure,
    /// An optional custom discussion column width, 30 to 100 percent of the thread area. Absent
    /// keeps the selected preset; an invalid stored percentage is refused.
    #[serde(default)]
    pub discussion_width_percent: Option<u32>,
    #[serde(default)]
    pub reader_line_spacing: ReaderLineSpacing,
    /// Whether a ribbon connects the open block discussion's pin in the document to its quoted
    /// passage in the Discussions panel beside it. Off by default.
    #[serde(default)]
    pub discussion_tether: bool,
}
fn default_project_sort() -> String {
    "manual".into()
}
fn default_inline_discussion_tab_layout() -> String {
    "arrows".into()
}
fn default_specification_sort() -> String {
    "alphabetical_ascending".into()
}
fn default_navigator_pinned() -> bool {
    true
}
fn default_navigator_width() -> u32 {
    248
}
fn default_discussions_panel_width() -> u32 {
    360
}
fn default_side_chat_width() -> u32 {
    320
}
fn default_side_chat_height() -> u32 {
    480
}
fn default_reader_size() -> u32 {
    15
}
impl Default for PresentationPreferences {
    fn default() -> Self {
        Self {
            appearance: "system".into(),
            external_application_path: String::new(),
            inline_discussion_tab_layout: default_inline_discussion_tab_layout(),
            inline_chat_rail_docked: false,
            inline_chat_rail_expanded: false,
            project_sort: default_project_sort(),
            specification_sort: default_specification_sort(),
            manual_project_order: Vec::new(),
            navigator_pinned: default_navigator_pinned(),
            navigator_width: default_navigator_width(),
            discussions_panel_width: default_discussions_panel_width(),
            side_chat_width: default_side_chat_width(),
            side_chat_height: default_side_chat_height(),
            collapsed_projects: Vec::new(),
            collapsed_model_providers: Vec::new(),
            reader_font: ReaderFont::default(),
            reader_size: default_reader_size(),
            reader_measure: ReaderMeasure::default(),
            reader_width_percent: None,
            discussion_measure: DiscussionMeasure::default(),
            discussion_width_percent: None,
            reader_line_spacing: ReaderLineSpacing::default(),
            discussion_tether: false,
        }
    }
}
/// Whether `ids` are distinct project ids.
fn distinct_project_ids(ids: &[String]) -> bool {
    !ids.iter().any(|id| uuid::Uuid::parse_str(id).is_err())
        && ids.iter().collect::<std::collections::HashSet<_>>().len() == ids.len()
}
impl PresentationPreferences {
    fn validate(&self) -> Result<(), WorkbenchError> {
        if !matches!(
            self.project_sort.as_str(),
            "manual" | "last_update" | "last_activity"
        ) || !matches!(
            self.specification_sort.as_str(),
            "last_update" | "last_activity" | "alphabetical_ascending" | "alphabetical_descending"
        ) || self.manual_project_order.len() > 100
            || !distinct_project_ids(&self.manual_project_order)
        {
            return Err(WorkbenchError::InvalidInput(
                "Invalid catalog ordering preference.".into(),
            ));
        }
        if !matches!(self.appearance.as_str(), "system" | "light" | "dark") {
            return Err(WorkbenchError::InvalidInput(
                "Unknown appearance preference.".into(),
            ));
        }
        if !matches!(
            self.inline_discussion_tab_layout.as_str(),
            "arrows" | "wrap"
        ) {
            return Err(WorkbenchError::InvalidInput(
                "Unknown inline discussion tab layout.".into(),
            ));
        }
        if !self.external_application_path.is_empty()
            && !std::path::Path::new(&self.external_application_path).is_absolute()
        {
            return Err(WorkbenchError::InvalidInput(
                "The external application path must be absolute.".into(),
            ));
        }
        if !NAVIGATOR_WIDTH.contains(&self.navigator_width)
            || !DISCUSSIONS_PANEL_WIDTH.contains(&self.discussions_panel_width)
        {
            return Err(WorkbenchError::InvalidInput(
                "The navigator or Discussions panel width is out of range.".into(),
            ));
        }
        if !SIDE_CHAT_WIDTH.contains(&self.side_chat_width)
            || !SIDE_CHAT_HEIGHT.contains(&self.side_chat_height)
        {
            return Err(WorkbenchError::InvalidInput(
                "The side chat size is out of range.".into(),
            ));
        }
        if self.collapsed_projects.len() > MAX_COLLAPSED_PROJECTS
            || !distinct_project_ids(&self.collapsed_projects)
        {
            return Err(WorkbenchError::InvalidInput(
                "Invalid collapsed projects preference.".into(),
            ));
        }
        if self
            .collapsed_model_providers
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len()
            != self.collapsed_model_providers.len()
        {
            return Err(WorkbenchError::InvalidInput(
                "Invalid collapsed model providers preference.".into(),
            ));
        }
        if self
            .reader_width_percent
            .is_some_and(|percent| !(30..=100).contains(&percent))
        {
            return Err(WorkbenchError::InvalidInput(
                "The custom reading width must be 30 to 100 percent.".into(),
            ));
        }
        if self
            .discussion_width_percent
            .is_some_and(|percent| !(30..=100).contains(&percent))
        {
            return Err(WorkbenchError::InvalidInput(
                "The custom discussion width must be 30 to 100 percent.".into(),
            ));
        }
        if !READER_SIZE.contains(&self.reader_size) {
            return Err(WorkbenchError::InvalidInput(
                "The reading text size must be 12 to 22 pixels.".into(),
            ));
        }
        Ok(())
    }
}

/// Where the person last read one document: the Read view's scroll position as a share of the
/// document, so that it survives a changed text size or window width.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DocumentReading {
    pub specification_id: String,
    pub relative_path: String,
    /// From 0 (top) to 10000 (end), in ten-thousandths of the scrollable height.
    pub scroll_position: u32,
}

/// The documents the person read most recently, newest first, one entry per document and at
/// most 200 ([`MAX_READ_DOCUMENTS`], SPEC-015 Q2). Saved in `reading-history.json`, separate from
/// `presentation.json` so that recording a position rewrites neither the layout choices nor
/// races with their whole-snapshot saves. The newest entry of a specification is its last open
/// document; the specifications in order of their newest entry are the recent specifications.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ReadingHistory {
    pub documents: Vec<DocumentReading>,
}

/// The most documents [`ReadingHistory`] keeps.
pub const MAX_READ_DOCUMENTS: usize = 200;
/// [`DocumentReading::scroll_position`] at the end of a document.
pub const SCROLL_POSITION_END: u32 = 10_000;

impl DocumentReading {
    fn validate(&self) -> Result<(), WorkbenchError> {
        crate::spec_path::SpecPath::parse(&self.relative_path)?;
        if uuid::Uuid::parse_str(&self.specification_id).is_err()
            || self.scroll_position > SCROLL_POSITION_END
        {
            return Err(WorkbenchError::InvalidInput(
                "Invalid reading position.".into(),
            ));
        }
        Ok(())
    }

    fn is_same_document(&self, other: &Self) -> bool {
        self.specification_id == other.specification_id && self.relative_path == other.relative_path
    }
}

impl ReadingHistory {
    fn validate(&self) -> Result<(), WorkbenchError> {
        for (index, reading) in self.documents.iter().enumerate() {
            reading.validate()?;
            if self.documents[..index]
                .iter()
                .any(|earlier| earlier.is_same_document(reading))
            {
                return Err(WorkbenchError::InvalidInput(
                    "The reading history lists a document twice.".into(),
                ));
            }
        }
        if self.documents.len() > MAX_READ_DOCUMENTS {
            return Err(WorkbenchError::InvalidInput(
                "The reading history is longer than its limit.".into(),
            ));
        }
        Ok(())
    }

    /// Puts `reading` first, replacing the document's earlier entry, and forgets the oldest
    /// documents beyond the limit.
    fn record(&mut self, reading: DocumentReading) {
        self.documents
            .retain(|earlier| !earlier.is_same_document(&reading));
        self.documents.insert(0, reading);
        self.documents.truncate(MAX_READ_DOCUMENTS);
    }

    /// The newest entry of each specification, newest first.
    fn latest_per_specification(&self) -> Vec<DocumentReading> {
        let mut seen = std::collections::HashSet::new();
        self.documents
            .iter()
            .filter(|reading| seen.insert(reading.specification_id.as_str()))
            .cloned()
            .collect()
    }
}

fn reading_history(store: &crate::storage::Store) -> Result<ReadingHistory, WorkbenchError> {
    let path = store.directory.join("reading-history.json");
    if !path.try_exists()? {
        return Ok(ReadingHistory::default());
    }
    let history: ReadingHistory = serde_json::from_slice(&std::fs::read(path)?)?;
    history.validate()?;
    Ok(history)
}

impl Workbench {
    /// Reads approval independently of provider and presentation choices; corrupt settings fail.
    pub fn agent_edit_preferences(&self) -> Result<AgentEditPreferences, WorkbenchError> {
        agent_edit_preferences(&self.writer()?.store)
    }

    /// Atomically saves approval for future edit requests without changing already admitted runs.
    pub fn save_agent_edit_preferences(
        &self,
        preferences: AgentEditPreferences,
    ) -> Result<(), WorkbenchError> {
        let state = self.writer()?;
        state.save_personal_settings(
            "agent-edits.json",
            &serde_json::to_vec_pretty(&preferences)?,
            SettingsArea::AgentEdits,
        )
    }

    /// The look-again switch's default for new design requests (SPEC-024 D14); on until saved
    /// otherwise. Errors: a saved file that is not a valid preference.
    pub fn design_look_again(&self) -> Result<DesignLookAgainPreference, WorkbenchError> {
        design_look_again_at(&self.writer()?.store.directory)
    }

    /// Saves the look-again default; drafts and requests already made keep their own value.
    /// Publishes `SettingsChanged { area: DesignLookAgain }`.
    pub fn save_design_look_again(
        &self,
        preference: DesignLookAgainPreference,
    ) -> Result<(), WorkbenchError> {
        let state = self.writer()?;
        state.save_personal_settings(
            DESIGN_LOOK_AGAIN_FILE,
            &serde_json::to_vec_pretty(&preference)?,
            SettingsArea::DesignLookAgain,
        )
    }

    /// Whether the desktop app checks for updates by itself (SPEC-013 D8); on until saved
    /// otherwise. Errors: a saved file that is not a valid preference.
    pub fn update_checks(&self) -> Result<UpdateChecksPreference, WorkbenchError> {
        let path = self.writer()?.store.directory.join(UPDATE_CHECKS_FILE);
        if !path.try_exists()? {
            return Ok(UpdateChecksPreference::default());
        }
        Ok(serde_json::from_slice(&std::fs::read(path)?)?)
    }

    /// Saves whether the desktop app checks for updates by itself. Publishes
    /// `SettingsChanged { area: UpdateChecks }`.
    pub fn save_update_checks(
        &self,
        preference: UpdateChecksPreference,
    ) -> Result<(), WorkbenchError> {
        let state = self.writer()?;
        state.save_personal_settings(
            UPDATE_CHECKS_FILE,
            &serde_json::to_vec_pretty(&preference)?,
            SettingsArea::UpdateChecks,
        )
    }

    /// Reads the repair preference; a missing file follows Discussions. Legacy explicit files
    /// upgrade atomically, retaining their selection.
    pub fn diagram_repair_defaults(&self) -> Result<ModelDefault, WorkbenchError> {
        let state = self.writer()?;
        let (defaults, upgrade) = diagram_defaults_at(&state.store.directory)?;
        if upgrade {
            state.save_personal_settings(
                "diagram-repair-defaults.json",
                &serde_json::to_vec_pretty(&defaults)?,
                SettingsArea::DiagramRepairDefaults,
            )?;
        }
        Ok(defaults)
    }

    /// Saves the repair choice independently of discussion and prompt-refinement defaults.
    pub fn save_diagram_repair_defaults(
        &self,
        defaults: ModelDefault,
    ) -> Result<(), WorkbenchError> {
        defaults.validate()?;
        let state = self.writer()?;
        state.save_personal_settings(
            "diagram-repair-defaults.json",
            &serde_json::to_vec_pretty(&defaults)?,
            SettingsArea::DiagramRepairDefaults,
        )
    }

    /// Resolves the repair model immediately before the caller starts its diagram request.
    /// `None` keeps the native setup-required flow when Discussions itself is unconfigured.
    pub fn effective_diagram_repair_defaults(
        &self,
    ) -> Result<Option<InlineChatDefaults>, WorkbenchError> {
        match self.diagram_repair_defaults()? {
            ModelDefault::Inherit => self.discussion_model_defaults(),
            ModelDefault::Explicit { selection } => Ok(Some(selection)),
        }
    }

    /// The Settings default models table (SPEC-021 REQ-137.2): each saved choice with the reasoning
    /// level its model offers in the latest discovery, so a saved level the model no longer offers
    /// reads as that model's default, the level a turn runs at. Reads saved files and the latest
    /// discovery only; nothing is saved or started.
    pub fn default_models(&self) -> Result<DefaultModels, WorkbenchError> {
        let models = self.discovered_models();
        let explicit = |preference: ModelDefault| match preference {
            ModelDefault::Inherit => ModelDefault::Inherit,
            ModelDefault::Explicit { selection } => ModelDefault::Explicit {
                selection: selection.offered(&models),
            },
        };
        Ok(DefaultModels {
            discussions: self
                .discussion_model_defaults()?
                .map(|selection| selection.offered(&models)),
            prompt_refiner: explicit(self.prompt_refinement_settings()?.model),
            diagram_repair: explicit(self.diagram_repair_defaults()?),
        })
    }

    /// The app's Discussions choice: its dedicated defaults, then the saved provider selection.
    /// No provider starts and a genuinely unconfigured app remains unset.
    pub fn discussion_model_defaults(&self) -> Result<Option<InlineChatDefaults>, WorkbenchError> {
        discussion_defaults_at(&self.writer()?.store)
    }

    /// Reads explicit chat defaults; a missing file means the provider supplies the initial choice.
    /// Invalid saved data is reported rather than silently replaced.
    pub fn inline_chat_defaults(&self) -> Result<Option<InlineChatDefaults>, WorkbenchError> {
        let state = self.writer()?;
        let path = state.store.directory.join("inline-chat-defaults.json");
        if !path.try_exists()? {
            return Ok(None);
        }
        let defaults = InlineChatDefaults::read_stored(&path)?;
        defaults.validate()?;
        Ok(Some(defaults))
    }

    /// Atomically saves chat defaults independently of appearance and transient agent configuration.
    pub fn save_inline_chat_defaults(
        &self,
        defaults: InlineChatDefaults,
    ) -> Result<(), WorkbenchError> {
        defaults.validate()?;
        let state = self.writer()?;
        state.save_personal_settings(
            "inline-chat-defaults.json",
            &serde_json::to_vec_pretty(&defaults)?,
            SettingsArea::InlineChatDefaults,
        )
    }

    /// Reads the person's name for shared specifications; none is saved until they choose one.
    pub fn collaboration_profile(&self) -> Result<CollaborationProfile, WorkbenchError> {
        let state = self.writer()?;
        collaboration_profile_at(&state.store.directory)
    }

    /// Atomically replaces the name used in shared specifications. Names already given to hosts
    /// of joined specifications are not changed; the next share or join uses the new one.
    pub fn save_collaboration_profile(
        &self,
        profile: CollaborationProfile,
    ) -> Result<(), WorkbenchError> {
        profile.validate()?;
        let state = self.writer()?;
        state.save_personal_settings(
            "collaboration-profile.json",
            &serde_json::to_vec_pretty(&profile)?,
            SettingsArea::Collaboration,
        )
    }

    /// The documents read most recently, newest first. Invalid saved data is reported.
    pub fn reading_history(&self) -> Result<ReadingHistory, WorkbenchError> {
        reading_history(&self.writer()?.store)
    }

    /// The last document read in each registered specification, newest first: the recent
    /// specifications and where each was left. Specifications no longer registered are left out.
    pub fn recent_specifications(&self) -> Result<Vec<DocumentReading>, WorkbenchError> {
        let latest = reading_history(&self.writer()?.store)?.latest_per_specification();
        let reads = self.core.reads()?;
        let mut registered = reads.prepare("SELECT 1 FROM specifications WHERE id=?1")?;
        let mut recent = Vec::with_capacity(latest.len());
        for reading in latest {
            if registered.exists([&reading.specification_id])? {
                recent.push(reading);
            }
        }
        Ok(recent)
    }

    /// Records where a document of a registered specification was read, making it the newest
    /// entry of the reading history. Interfaces call it when scrolling rests and when a document
    /// is left. Publishes no change notice: only the window that reads records positions.
    pub fn record_document_reading(&self, reading: DocumentReading) -> Result<(), WorkbenchError> {
        reading.validate()?;
        crate::storage::spec_identity(&*self.core.reads()?, &reading.specification_id)?;
        let state = self.writer()?;
        let mut history = reading_history(&state.store)?;
        history.record(reading);
        crate::storage::write_personal_settings(
            &state.store.directory,
            "reading-history.json",
            &serde_json::to_vec(&history)?,
        )
    }

    /// Reads saved choices, reducing widths above the current maxima without rewriting the file.
    /// Other invalid or unreadable data, including widths below the minima, is reported.
    pub fn presentation_preferences(&self) -> Result<PresentationPreferences, WorkbenchError> {
        let state = self.writer()?;
        let path = state.store.directory.join("presentation.json");
        if !path.try_exists()? {
            return Ok(PresentationPreferences::default());
        }
        let mut preferences: PresentationPreferences =
            serde_json::from_slice(&std::fs::read(path)?)?;
        preferences.navigator_width = preferences.navigator_width.min(*NAVIGATOR_WIDTH.end());
        preferences.discussions_panel_width = preferences
            .discussions_panel_width
            .min(*DISCUSSIONS_PANEL_WIDTH.end());
        preferences.side_chat_width = preferences.side_chat_width.min(*SIDE_CHAT_WIDTH.end());
        preferences.side_chat_height = preferences.side_chat_height.min(*SIDE_CHAT_HEIGHT.end());
        preferences.validate()?;
        Ok(preferences)
    }

    /// Atomically replaces the complete preference snapshot under the serialized storage owner.
    pub fn save_presentation_preferences(
        &self,
        preferences: PresentationPreferences,
    ) -> Result<(), WorkbenchError> {
        preferences.validate()?;
        let state = self.writer()?;
        state.save_personal_settings(
            "presentation.json",
            &serde_json::to_vec_pretty(&preferences)?,
            SettingsArea::Presentation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_edit_approval_survives_restart_and_other_settings_saves() {
        let root =
            std::env::temp_dir().join(format!("peer-edit-approval-{}", uuid::Uuid::new_v4()));
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert!(!app.agent_edit_preferences().unwrap().automatically_apply);
        let approval = AgentEditPreferences {
            automatically_apply: true,
        };
        app.save_agent_edit_preferences(approval.clone()).unwrap();
        app.save_presentation_preferences(PresentationPreferences::default())
            .unwrap();
        app.save_inline_chat_defaults(InlineChatDefaults {
            model: crate::agent::ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
        })
        .unwrap();
        drop(app);
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert_eq!(app.agent_edit_preferences().unwrap(), approval);
        app.save_agent_edit_preferences(AgentEditPreferences::default())
            .unwrap();
        assert!(!app.agent_edit_preferences().unwrap().automatically_apply);
        for invalid in [r#"{}"#, r#"{"automatically_apply":"true"}"#] {
            std::fs::write(root.join("agent-edits.json"), invalid).unwrap();
            assert!(app.agent_edit_preferences().is_err());
        }
        // A field another build wrote is ignored.
        std::fs::write(
            root.join("agent-edits.json"),
            r#"{"automatically_apply":true,"unknown":true}"#,
        )
        .unwrap();
        assert!(app.agent_edit_preferences().unwrap().automatically_apply);
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// SPEC-013 D8: automatic update checks are on by default, stay off across a restart once
    /// turned off, and an invalid file is refused rather than read as on.
    #[test]
    fn update_checks_are_on_by_default_and_remembered() {
        let root = std::env::temp_dir().join(format!("peer-update-checks-{}", uuid::Uuid::new_v4()));
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert!(app.update_checks().unwrap().automatic);
        app.save_update_checks(UpdateChecksPreference { automatic: false })
            .unwrap();
        drop(app);
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert!(!app.update_checks().unwrap().automatic);
        for invalid in [r#"{}"#, r#"{"automatic":"no"}"#, r#"{"automatic":true,"x":1}"#] {
            std::fs::write(root.join(UPDATE_CHECKS_FILE), invalid).unwrap();
            assert!(app.update_checks().is_err(), "{invalid}");
        }
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// SPEC-024 D14, REQ-185.5: the look-again default is on, remembered per person across a
    /// restart once turned off, and an invalid file is refused rather than read as on.
    #[test]
    fn the_design_look_again_default_is_on_and_remembered() {
        let root = std::env::temp_dir().join(format!("peer-look-again-{}", uuid::Uuid::new_v4()));
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert!(app.design_look_again().unwrap().look_again);
        app.save_design_look_again(DesignLookAgainPreference { look_again: false })
            .unwrap();
        drop(app);
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert!(!app.design_look_again().unwrap().look_again);
        for invalid in [
            r#"{}"#,
            r#"{"look_again":"no"}"#,
            r#"{"look_again":true,"x":1}"#,
        ] {
            std::fs::write(root.join(DESIGN_LOOK_AGAIN_FILE), invalid).unwrap();
            assert!(app.design_look_again().is_err(), "{invalid}");
        }
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn collaboration_name_is_absent_until_saved_and_validated() {
        let root = std::env::temp_dir().join(format!("peer-profile-{}", uuid::Uuid::new_v4()));
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert_eq!(app.collaboration_profile().unwrap().display_name, None);
        for invalid in ["", "   ", &"x".repeat(129)] {
            assert!(
                app.save_collaboration_profile(CollaborationProfile {
                    display_name: Some(invalid.into()),
                })
                .is_err()
            );
        }
        let profile = CollaborationProfile {
            display_name: Some("Alex".into()),
        };
        app.save_collaboration_profile(profile.clone()).unwrap();
        drop(app);
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert_eq!(app.collaboration_profile().unwrap(), profile);
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn inline_chat_defaults_survive_restart_and_appearance_saves() {
        let root =
            std::env::temp_dir().join(format!("peer-chat-defaults-{}", uuid::Uuid::new_v4()));
        let defaults = InlineChatDefaults {
            model: crate::agent::ModelRef::codex("gpt-5.6-terra"),
            reasoning_effort: "high".into(),
        };
        {
            let app = Workbench::new(root.to_str().unwrap()).unwrap();
            assert_eq!(app.inline_chat_defaults().unwrap(), None);
            app.save_inline_chat_defaults(defaults.clone()).unwrap();
            app.save_presentation_preferences(PresentationPreferences::default())
                .unwrap();
        }
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert_eq!(app.inline_chat_defaults().unwrap(), Some(defaults.clone()));
        assert!(
            app.save_inline_chat_defaults(InlineChatDefaults {
                model: crate::agent::ModelRef::codex(" "),
                ..defaults.clone()
            })
            .is_err()
        );
        assert!(
            app.save_inline_chat_defaults(InlineChatDefaults {
                reasoning_effort: String::new(),
                ..defaults.clone()
            })
            .is_err()
        );
        assert_eq!(app.inline_chat_defaults().unwrap(), Some(defaults));
        // A file saved before schema 12 names a bare Codex model.
        std::fs::write(
            root.join("inline-chat-defaults.json"),
            b"{\"model\":\"gpt-5.6-terra\",\"reasoning_effort\":\"high\"}",
        )
        .unwrap();
        assert_eq!(
            app.inline_chat_defaults().unwrap().unwrap().model,
            crate::agent::ModelRef::codex("gpt-5.6-terra")
        );
        std::fs::write(
            root.join("inline-chat-defaults.json"),
            b"{\"model\":\"model\"}",
        )
        .unwrap();
        assert!(app.inline_chat_defaults().is_err());
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn diagram_repair_selection_is_independent_and_rejects_invalid_saved_data() {
        let root =
            std::env::temp_dir().join(format!("peer-diagram-repair-{}", uuid::Uuid::new_v4()));
        let selection = InlineChatDefaults {
            model: crate::agent::ModelRef::codex("repair-model"),
            reasoning_effort: "high".into(),
        };
        {
            let app = Workbench::new(root.to_str().unwrap()).unwrap();
            assert_eq!(
                app.diagram_repair_defaults().unwrap(),
                ModelDefault::Inherit
            );
            app.save_diagram_repair_defaults(ModelDefault::Explicit {
                selection: selection.clone(),
            })
            .unwrap();
            app.save_inline_chat_defaults(InlineChatDefaults {
                model: crate::agent::ModelRef::codex("chat-model"),
                reasoning_effort: "low".into(),
            })
            .unwrap();
            assert_eq!(
                app.diagram_repair_defaults().unwrap(),
                ModelDefault::Explicit {
                    selection: selection.clone()
                }
            );
        }
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert_eq!(
            app.diagram_repair_defaults().unwrap(),
            ModelDefault::Explicit { selection }
        );
        std::fs::write(
            root.join("diagram-repair-defaults.json"),
            b"{\"model\":\"repair-model\"}",
        )
        .unwrap();
        assert!(app.diagram_repair_defaults().is_err());
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_preferences_gain_order_defaults_and_new_orders_survive_restart() {
        let root = std::env::temp_dir().join(format!("peer-order-{}", uuid::Uuid::new_v4()));
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        std::fs::write(
            root.join("presentation.json"),
            br#"{"appearance":"dark","external_application_path":""}"#,
        )
        .unwrap();
        let mut preferences = app.presentation_preferences().unwrap();
        assert_eq!(preferences.project_sort, "manual");
        assert_eq!(preferences.specification_sort, "alphabetical_ascending");
        assert_eq!(preferences.inline_discussion_tab_layout, "arrows");
        assert!(!preferences.inline_chat_rail_docked);
        assert!(!preferences.inline_chat_rail_expanded);
        preferences.project_sort = "last_activity".into();
        preferences.specification_sort = "last_update".into();
        preferences.inline_discussion_tab_layout = "wrap".into();
        preferences.inline_chat_rail_docked = true;
        preferences.inline_chat_rail_expanded = true;
        preferences.manual_project_order = vec![
            uuid::Uuid::new_v4().to_string(),
            uuid::Uuid::new_v4().to_string(),
        ];
        app.save_presentation_preferences(preferences.clone())
            .unwrap();
        drop(app);
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert_eq!(app.presentation_preferences().unwrap(), preferences);
        let mut invalid = preferences.clone();
        invalid
            .manual_project_order
            .push(invalid.manual_project_order[0].clone());
        assert!(app.save_presentation_preferences(invalid).is_err());
        let mut invalid = preferences.clone();
        invalid.specification_sort = "unknown".into();
        assert!(app.save_presentation_preferences(invalid).is_err());
        let mut invalid = preferences.clone();
        invalid.inline_discussion_tab_layout = "unknown".into();
        assert!(app.save_presentation_preferences(invalid).is_err());
        assert_eq!(app.presentation_preferences().unwrap(), preferences);
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn inline_chat_disclosure_survives_restart_and_rejects_invalid_saved_data() {
        let root =
            std::env::temp_dir().join(format!("peer-chat-disclosure-{}", uuid::Uuid::new_v4()));
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        let mut preferences = app.presentation_preferences().unwrap();
        preferences.inline_chat_rail_expanded = true;
        preferences.inline_chat_rail_docked = true;
        app.save_presentation_preferences(preferences).unwrap();
        drop(app);

        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        let mut preferences = app.presentation_preferences().unwrap();
        assert!(preferences.inline_chat_rail_expanded);
        preferences.inline_chat_rail_expanded = false;
        preferences.appearance = "dark".into();
        app.save_presentation_preferences(preferences.clone())
            .unwrap();
        drop(app);

        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert_eq!(app.presentation_preferences().unwrap(), preferences);
        let mut invalid = serde_json::to_value(&preferences).unwrap();
        invalid["inline_chat_rail_expanded"] = serde_json::json!("true");
        std::fs::write(
            root.join("presentation.json"),
            serde_json::to_vec(&invalid).unwrap(),
        )
        .unwrap();
        assert!(app.presentation_preferences().is_err());
        // A provider id the core does not know is refused, not read as an empty list.
        let mut unknown = serde_json::to_value(&preferences).unwrap();
        unknown["collapsed_model_providers"] = serde_json::json!(["mystery"]);
        std::fs::write(
            root.join("presentation.json"),
            serde_json::to_vec(&unknown).unwrap(),
        )
        .unwrap();
        assert!(app.presentation_preferences().is_err());
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn preferences_are_isolated_durable_and_reject_invalid_data() {
        let a = crate::test_support::absolute;
        let root = std::env::temp_dir().join(format!("peer-preferences-{}", uuid::Uuid::new_v4()));
        let first = root.join("first");
        let second = root.join("second");
        let preferences = PresentationPreferences {
            appearance: "dark".into(),
            external_application_path: a("/Applications/TextEdit.app"),
            ..PresentationPreferences::default()
        };
        {
            let app = Workbench::new(first.to_str().unwrap()).unwrap();
            assert_eq!(
                app.presentation_preferences().unwrap(),
                PresentationPreferences::default()
            );
            app.save_presentation_preferences(preferences.clone())
                .unwrap();
        }
        let reopened = Workbench::new(first.to_str().unwrap()).unwrap();
        assert_eq!(reopened.presentation_preferences().unwrap(), preferences);
        let isolated = Workbench::new(second.to_str().unwrap()).unwrap();
        assert_eq!(
            isolated.presentation_preferences().unwrap(),
            PresentationPreferences::default()
        );
        let invalid = PresentationPreferences {
            appearance: "invalid".into(),
            ..preferences.clone()
        };
        assert!(reopened.save_presentation_preferences(invalid).is_err());
        assert_eq!(reopened.presentation_preferences().unwrap(), preferences);
        std::fs::write(first.join("presentation.json"), b"invalid").unwrap();
        assert!(reopened.presentation_preferences().is_err());
        drop(reopened);
        drop(isolated);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn layout_and_reading_preferences_default_round_trip_and_reject_out_of_range_values() {
        let root = std::env::temp_dir().join(format!("peer-layout-{}", uuid::Uuid::new_v4()));
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        // A file written before these fields existed reads their defaults.
        std::fs::write(
            root.join("presentation.json"),
            br#"{"appearance":"dark","external_application_path":""}"#,
        )
        .unwrap();
        let mut preferences = app.presentation_preferences().unwrap();
        assert!(preferences.navigator_pinned);
        assert_eq!(
            (
                preferences.navigator_width,
                preferences.discussions_panel_width
            ),
            (248, 360)
        );
        assert_eq!(
            (preferences.side_chat_width, preferences.side_chat_height),
            (320, 480)
        );
        assert!(preferences.collapsed_projects.is_empty());
        assert!(preferences.collapsed_model_providers.is_empty());
        assert_eq!(preferences.reader_font, ReaderFont::SystemSans);
        assert_eq!(preferences.reader_size, 15);
        assert_eq!(preferences.reader_measure, ReaderMeasure::Medium);
        assert_eq!(
            preferences.reader_line_spacing,
            ReaderLineSpacing::Comfortable
        );
        assert!(!preferences.discussion_tether);

        preferences.navigator_pinned = false;
        preferences.navigator_width = 200;
        preferences.discussions_panel_width = 520;
        preferences.side_chat_width = 280;
        preferences.side_chat_height = 1600;
        preferences.collapsed_projects = vec![uuid::Uuid::new_v4().to_string()];
        preferences.collapsed_model_providers = vec![ProviderKind::ClaudeCode];
        preferences.reader_font = ReaderFont::Charter;
        preferences.reader_size = 22;
        preferences.reader_measure = ReaderMeasure::Full;
        preferences.reader_line_spacing = ReaderLineSpacing::Compact;
        preferences.discussion_tether = true;
        app.save_presentation_preferences(preferences.clone())
            .unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root.join("presentation.json")).unwrap())
                .unwrap();
        assert_eq!(
            saved["collapsed_model_providers"],
            serde_json::json!(["claude"])
        );
        assert_eq!(saved["reader_font"], "charter");
        assert_eq!(saved["reader_line_spacing"], "compact");
        assert_eq!(saved["reader_measure"], "full");
        assert_eq!(saved["discussion_tether"], true);
        drop(app);
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert_eq!(app.presentation_preferences().unwrap(), preferences);

        let refused: [fn(&mut PresentationPreferences); 13] = [
            |p| p.navigator_width = 199,
            |p| p.navigator_width = 361,
            |p| p.discussions_panel_width = 299,
            |p| p.discussions_panel_width = 521,
            |p| p.side_chat_width = 279,
            |p| p.side_chat_width = 961,
            |p| p.side_chat_height = 319,
            |p| p.side_chat_height = 1601,
            |p| p.reader_size = 11,
            |p| p.reader_size = 23,
            |p| p.collapsed_projects.push(p.collapsed_projects[0].clone()),
            |p| p.collapsed_projects.push("not-an-id".into()),
            |p| p.collapsed_model_providers.push(ProviderKind::ClaudeCode),
        ];
        for change in refused {
            let mut invalid = preferences.clone();
            change(&mut invalid);
            assert!(matches!(
                app.save_presentation_preferences(invalid),
                Err(WorkbenchError::InvalidInput(_))
            ));
        }
        assert_eq!(app.presentation_preferences().unwrap(), preferences);
        let mut unknown = serde_json::to_value(&preferences).unwrap();
        unknown["reader_measure"] = serde_json::json!("enormous");
        std::fs::write(
            root.join("presentation.json"),
            serde_json::to_vec(&unknown).unwrap(),
        )
        .unwrap();
        assert!(app.presentation_preferences().is_err());
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn custom_reading_width_preserves_presets_and_refuses_invalid_saved_percentages() {
        let root = std::env::temp_dir().join(format!("peer-custom-width-{}", uuid::Uuid::new_v4()));
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        let mut preferences = app.presentation_preferences().unwrap();
        assert_eq!(preferences.reader_width_percent, None);
        for percent in [30, 80, 100] {
            preferences.reader_width_percent = Some(percent);
            app.save_presentation_preferences(preferences.clone())
                .unwrap();
            assert_eq!(app.presentation_preferences().unwrap(), preferences);
        }
        drop(app);
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert_eq!(app.presentation_preferences().unwrap(), preferences);
        for percent in [0, 29, 101, u32::MAX] {
            let mut invalid = preferences.clone();
            invalid.reader_width_percent = Some(percent);
            assert!(matches!(
                app.save_presentation_preferences(invalid.clone()),
                Err(WorkbenchError::InvalidInput(_))
            ));
            assert_eq!(app.presentation_preferences().unwrap(), preferences);
            let bytes = serde_json::to_vec(&invalid).unwrap();
            std::fs::write(root.join("presentation.json"), &bytes).unwrap();
            assert!(matches!(
                app.presentation_preferences(),
                Err(WorkbenchError::InvalidInput(_))
            ));
            assert_eq!(
                std::fs::read(root.join("presentation.json")).unwrap(),
                bytes
            );
            app.save_presentation_preferences(preferences.clone())
                .unwrap();
        }
        preferences.reader_width_percent = None;
        app.save_presentation_preferences(preferences.clone())
            .unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root.join("presentation.json")).unwrap())
                .unwrap();
        assert!(saved["reader_width_percent"].is_null());
        assert_eq!(saved["reader_measure"], "medium");
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn discussion_width_defaults_to_fluid_round_trips_and_refuses_invalid_percentages() {
        let root =
            std::env::temp_dir().join(format!("peer-discussion-width-{}", uuid::Uuid::new_v4()));
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        let path = root.join("presentation.json");
        let mut preferences = app.presentation_preferences().unwrap();
        assert_eq!(preferences.discussion_measure, DiscussionMeasure::Fluid);
        assert_eq!(preferences.discussion_width_percent, None);

        // A file saved before the discussion width existed keeps loading, with Fluid.
        let mut old = serde_json::to_value(&preferences).unwrap();
        old.as_object_mut().unwrap().remove("discussion_measure");
        old.as_object_mut().unwrap().remove("discussion_width_percent");
        std::fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
        let loaded = app.presentation_preferences().unwrap();
        assert_eq!(loaded.discussion_measure, DiscussionMeasure::Fluid);
        assert_eq!(loaded.discussion_width_percent, None);
        assert_eq!(loaded.reader_measure, preferences.reader_measure);

        preferences.discussion_measure = DiscussionMeasure::Narrow;
        preferences.discussion_width_percent = Some(80);
        preferences.reader_measure = ReaderMeasure::Wide;
        app.save_presentation_preferences(preferences.clone())
            .unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["discussion_measure"], "narrow");
        assert_eq!(saved["discussion_width_percent"], 80);
        assert_eq!(saved["reader_measure"], "wide");
        drop(app);
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert_eq!(app.presentation_preferences().unwrap(), preferences);

        for percent in [0, 29, 101, u32::MAX] {
            let mut invalid = preferences.clone();
            invalid.discussion_width_percent = Some(percent);
            assert!(matches!(
                app.save_presentation_preferences(invalid.clone()),
                Err(WorkbenchError::InvalidInput(_))
            ));
            assert_eq!(app.presentation_preferences().unwrap(), preferences);
            std::fs::write(&path, serde_json::to_vec(&invalid).unwrap()).unwrap();
            assert!(matches!(
                app.presentation_preferences(),
                Err(WorkbenchError::InvalidInput(_))
            ));
            app.save_presentation_preferences(preferences.clone())
                .unwrap();
        }
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn panel_widths_clamp_on_load_and_reject_below_minimum() {
        let root = std::env::temp_dir().join(format!("peer-widths-{}", uuid::Uuid::new_v4()));
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        let path = root.join("presentation.json");
        for (navigator_width, discussions_panel_width) in
            [(480, 720), (361, 521), (u32::MAX, u32::MAX)]
        {
            let saved = PresentationPreferences {
                navigator_width,
                discussions_panel_width,
                side_chat_width: discussions_panel_width.saturating_add(440),
                side_chat_height: discussions_panel_width.saturating_add(1080),
                appearance: "dark".into(),
                ..PresentationPreferences::default()
            };
            let bytes = serde_json::to_vec(&saved).unwrap();
            std::fs::write(&path, &bytes).unwrap();
            let loaded = app.presentation_preferences().unwrap();
            assert_eq!(loaded.navigator_width, 360);
            assert_eq!(loaded.discussions_panel_width, 520);
            assert_eq!(
                (loaded.side_chat_width, loaded.side_chat_height),
                (960, 1600)
            );
            assert_eq!(loaded.appearance, "dark");
            assert_eq!(std::fs::read(&path).unwrap(), bytes, "loading is read-only");
            app.save_presentation_preferences(loaded.clone()).unwrap();
            assert_eq!(app.presentation_preferences().unwrap(), loaded);
        }
        for (navigator_width, discussions_panel_width, side_chat_width, side_chat_height) in [
            (199, 720, 320, 480),
            (480, 299, 320, 480),
            (248, 360, 279, 480),
            (248, 360, 320, 319),
        ] {
            let invalid = PresentationPreferences {
                navigator_width,
                discussions_panel_width,
                side_chat_width,
                side_chat_height,
                ..PresentationPreferences::default()
            };
            std::fs::write(&path, serde_json::to_vec(&invalid).unwrap()).unwrap();
            assert!(matches!(
                app.presentation_preferences(),
                Err(WorkbenchError::InvalidInput(_))
            ));
        }
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reading_history_keeps_the_newest_position_per_document_within_its_limit() {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-reading-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("first")).unwrap();
        std::fs::create_dir_all(root.join("second")).unwrap();
        std::fs::write(root.join("first/README.md"), "# First\n").unwrap();
        std::fs::write(root.join("second/README.md"), "# Second\n").unwrap();
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let first = app
            .open_specification(root.join("first").to_str().unwrap())
            .unwrap()
            .id;
        let second = app
            .open_specification(root.join("second").to_str().unwrap())
            .unwrap()
            .id;
        let reading = |specification_id: &str, path: &str, scroll_position: u32| DocumentReading {
            specification_id: specification_id.into(),
            relative_path: path.into(),
            scroll_position,
        };
        assert!(app.reading_history().unwrap().documents.is_empty());
        app.record_document_reading(reading(&first, "README.md", 2500))
            .unwrap();
        app.record_document_reading(reading(&second, "README.md", 5000))
            .unwrap();
        app.record_document_reading(reading(&first, "design.md", 0))
            .unwrap();
        app.record_document_reading(reading(&first, "README.md", 7500))
            .unwrap();
        drop(app);
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        // One entry per document, newest first; a specification's newest is where it was left.
        assert_eq!(
            app.reading_history().unwrap().documents,
            [
                reading(&first, "README.md", 7500),
                reading(&first, "design.md", 0),
                reading(&second, "README.md", 5000),
            ]
        );
        assert_eq!(
            app.recent_specifications().unwrap(),
            [
                reading(&first, "README.md", 7500),
                reading(&second, "README.md", 5000),
            ]
        );
        for invalid in [
            reading(&first, "README.md", SCROLL_POSITION_END + 1),
            reading(&first, "../outside.md", 0),
            reading(&uuid::Uuid::new_v4().to_string(), "README.md", 0),
        ] {
            assert!(app.record_document_reading(invalid).is_err());
        }
        for index in 0..MAX_READ_DOCUMENTS {
            app.record_document_reading(reading(&second, &format!("{index}.md"), 0))
                .unwrap();
        }
        let documents = app.reading_history().unwrap().documents;
        assert_eq!(documents.len(), MAX_READ_DOCUMENTS);
        assert_eq!(documents[0], reading(&second, "199.md", 0));
        // The first specification's entries were the oldest and are forgotten.
        assert_eq!(
            app.recent_specifications().unwrap(),
            [reading(&second, "199.md", 0)]
        );
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }
}
