// SPDX-License-Identifier: GPL-3.0-or-later
//! Public labels for the administrator's selection. No connection details.
use crate::I18n;
use askama::Template;

/// One approved provider and model combination.
pub struct CaptureOption {
    /// Fingerprint of the host configuration.
    pub id: String,
    /// Public name.
    pub provider: String,
    /// API format.
    pub protocol: String,
    /// Photograph reader.
    pub vision: String,
    /// Optional missing-field reader.
    pub text: Option<String>,
    /// Total timeout in seconds.
    pub seconds: u64,
}

/// The tokens the provider counted.
#[derive(Clone, Copy)]
pub struct AiTokens {
    /// Everything the model read.
    pub input: u128,
    /// What of it came from the provider's cache.
    pub cached: u128,
    /// What it wrote.
    pub output: u128,
}

impl AiTokens {
    /// How much came from the cache, when anything did.
    fn told_cached(&self, t: &I18n) -> Option<String> {
        let count = self.cached.to_string();
        (self.cached > 0).then(|| t.get_with("ai-usage-cached", "count", &count))
    }
}

/// One day's institution-wide activity, stripped of audit identities.
pub struct CaptureTotals {
    /// Operations that may have reached the provider.
    pub used: u64,
    /// Configured allowance and remaining slots.
    pub allowance: Option<(u32, u64)>,
    /// Authorized questions to the assistant.
    pub questions: u64,
    /// Authorized photo batches.
    pub photos: u64,
    /// Authorized requests for suggestions.
    pub suggestions: u64,
    /// Failed operations with an outcome.
    pub failed: u64,
    /// Authorizations without an outcome.
    pub unfinished: u64,
    /// Outcomes reporting counters.
    pub reported: u64,
    /// Reported input and output tokens, when known.
    pub tokens: Option<AiTokens>,
}

/// The profile in service and the selection for the next start.
#[derive(Template)]
#[template(path = "staff_ai_settings.html")]
pub struct StaffCaptureSettings<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Session token.
    pub csrf: &'a str,
    /// Committed revision.
    pub revision: i64,
    /// Current reader.
    pub active: Option<&'a CaptureOption>,
    /// Offered profiles.
    pub profiles: &'a [CaptureOption],
    /// Selected fingerprint or off.
    pub selected: &'a str,
    /// The saved profile is no longer available.
    pub missing: bool,
    /// A selection was saved.
    pub saved: bool,
    /// The activity query failed.
    pub usage_error: bool,
    /// Present when the adapter supports activity review and the read succeeded.
    pub totals: Option<CaptureTotals>,
}

/// What one person asked of one function in the period.
pub struct AiUsageLine {
    /// The person's login.
    pub login: String,
    /// The function's name.
    pub function: String,
    /// Exchanges that may have reached the provider.
    pub exchanges: u64,
    /// Those that brought no usable answer.
    pub failed: u64,
    /// Reported input and output tokens, when any were.
    pub tokens: Option<AiTokens>,
}

/// Use and limits of AI (docs/specs/interface/assistant.md, item 2.7).
#[derive(Template)]
#[template(path = "staff_ai_use.html")]
pub struct StaffAiUsage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Session token.
    pub csrf: &'a str,
    /// Revision of the settings shown.
    pub revision: i64,
    /// What was just done.
    pub notice: Option<String>,
    /// Why nothing was done.
    pub refused: Option<String>,
    /// The activity query failed.
    pub usage_error: bool,
    /// The day's activity.
    pub totals: Option<CaptureTotals>,
    /// The file decides the institution's limit: which limit it is.
    pub by_file: Option<String>,
    /// Limit of the institution, as typed.
    pub institution: &'a str,
    /// Limit of each person, as typed.
    pub operator: &'a str,
    /// Periods offered: days, name and whether it is the one shown.
    pub periods: [(u16, String, bool); 4],
    /// Use of the period.
    pub lines: Vec<AiUsageLine>,
    /// Some exchanges have no token counts.
    pub partial: bool,
}

/// One provider the AI Center offers by name.
pub struct AiPresetShown {
    /// Value of the form.
    pub id: &'static str,
    /// Its name.
    pub name: &'static str,
    /// Where a person gets a key.
    pub keys: &'static str,
}

/// One use of AI: its model and its switch.
pub struct AiUseShown {
    /// Name of the form's fields.
    pub id: &'static str,
    /// What the use is.
    pub label: String,
    /// The model chosen, or empty.
    pub model: String,
    /// What the test showed of it.
    pub hint: String,
    /// What leaves the library when it is used.
    pub sends: String,
    /// Whether it is on, or proposed to be.
    pub on: bool,
    /// Whether it can be turned on.
    pub can: bool,
    /// What it lacks.
    pub missing: Option<String>,
    /// How many accounts may use it, when that depends on a permission of its own, and
    /// where a viewer who may give permissions gives it.
    pub users: Option<(String, Option<&'static str>)>,
}

/// One step of the connection test, in a sentence.
pub struct AiStepShown {
    /// `passed`, `not_shown`, `skipped` or `failed`.
    pub result: &'static str,
    /// The sentence.
    pub text: String,
    /// Technical detail of a failure.
    pub detail: Option<String>,
}

/// The test of one model.
pub struct AiModelTest {
    /// The model.
    pub name: String,
    /// Its steps, in the order they ran.
    pub steps: Vec<AiStepShown>,
}

/// The last connection test.
pub struct AiTestShown {
    /// When it ran.
    pub when: String,
    /// One result per model.
    pub models: Vec<AiModelTest>,
}

/// What the library accepts from the people who use AI, for the AI Center.
pub struct AiAccepted {
    /// Whether a person may bring a key of their own.
    pub own_keys: bool,
    /// How many people have one, in a sentence.
    pub own_count: String,
    /// Whether the assistant may answer about patrons.
    pub patrons: bool,
}

/// The page of a person's own key (docs/specs/interface/assistant.md, item 2.11). It has no
/// field for the key saved.
#[derive(Template)]
#[template(path = "staff_own_key.html")]
pub struct StaffOwnKey<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Session token.
    pub csrf: &'a str,
    /// Revision of what is shown.
    pub revision: i64,
    /// What was just done.
    pub notice: Option<String>,
    /// Why nothing was done.
    pub refused: Option<String>,
    /// Stable name of whose key answers this person.
    pub state: &'static str,
    /// The same, in a sentence.
    pub state_text: String,
    /// What to do about it.
    pub state_next: Option<String>,
    /// Whether this person may register a key here now.
    pub offered: bool,
    /// The key saved, by its end and its date.
    pub key_text: Option<String>,
    /// Providers offered.
    pub presets: Vec<AiPresetShown>,
    /// The provider picked, `other`, or empty.
    pub picked: &'a str,
    /// Name typed for another provider.
    pub name: &'a str,
    /// Address typed for another provider.
    pub address: &'a str,
    /// Protocol picked for another provider.
    pub protocol: &'a str,
    /// What the provider answered to the request for its models.
    pub listing: Option<String>,
    /// Whether there are a provider and a key for it.
    pub ready: bool,
    /// Names the provider listed.
    pub names: Vec<String>,
    /// The model chosen, or empty.
    pub model: String,
    /// What the test showed of it.
    pub hint: String,
    /// The last test.
    pub test: Option<AiTestShown>,
}

/// The AI Center (docs/specs/interface/assistant.md, section 2). It has no field for a key.
#[derive(Template)]
#[template(path = "staff_ai_center.html")]
pub struct StaffAiCenter<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Session token.
    pub csrf: &'a str,
    /// Revision of the settings shown.
    pub revision: i64,
    /// What was just done.
    pub notice: Option<String>,
    /// Why nothing was done.
    pub refused: Option<String>,
    /// Stable name of the state.
    pub state: &'static str,
    /// The state, in a sentence.
    pub state_text: String,
    /// What to do about it.
    pub state_next: Option<String>,
    /// Whether AI was turned on.
    pub enabled: bool,
    /// The activity query failed.
    pub usage_error: bool,
    /// The day's activity.
    pub totals: Option<CaptureTotals>,
    /// The key saved, by its end and its date. `None`: there is no key file.
    pub key_text: Option<String>,
    /// Providers offered.
    pub presets: Vec<AiPresetShown>,
    /// The provider picked, `other`, or empty.
    pub picked: &'a str,
    /// Name typed for another provider.
    pub name: &'a str,
    /// Address typed for another provider.
    pub address: &'a str,
    /// Protocol picked for another provider.
    pub protocol: &'a str,
    /// Whose the first key is, as answered: `library`, `mine` or empty.
    pub whose: &'a str,
    /// What the library accepts from the people who use AI.
    pub accepted: AiAccepted,
    /// What the provider answered to the request for its models.
    pub listing: Option<String>,
    /// Whether there are a provider and a key for it.
    pub ready: bool,
    /// Names the provider listed.
    pub names: Vec<String>,
    /// The uses of AI.
    pub uses: Vec<AiUseShown>,
    /// The last test.
    pub test: Option<AiTestShown>,
    /// What to tell whoever helps with a problem, as name and value. Never the key.
    pub diagnosis: Vec<(String, String)>,
}

impl StaffAiCenter<'_> {
    /// Whether no provider was ever chosen, and the page explains before it asks.
    fn first_time(&self) -> bool {
        self.picked.is_empty() && self.key_text.is_none()
    }

    /// Whether a model passed what some use asks of it.
    fn models_done(&self) -> bool {
        self.ready && self.uses.iter().any(|one| one.can)
    }

    /// Whether any use has a model, so that there is something to turn on.
    fn functions_ready(&self) -> bool {
        self.ready && self.uses.iter().any(|one| !one.model.is_empty())
    }
}
