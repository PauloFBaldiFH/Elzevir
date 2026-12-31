// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library chooses of the cataloging: what it expects of a record, what a new one
//! starts with, and the templates of its form.

use std::sync::Arc;

use crate::AppState;

impl AppState {
    /// Connects what the library expects of a record (docs/specs/catalog/quality-rules.md,
    /// item 12). Without it, its page answers 404.
    #[must_use]
    pub fn with_quality_rules(
        mut self,
        rules: Arc<dyn elzevir_app::quality_rules::QualityRulesStore>,
    ) -> Self {
        self.quality_rules = Some(rules);
        self
    }

    /// Connects the default values of a new record (docs/specs/catalog/record-creation.md,
    /// items 37 to 46). Without them, a new family starts as a printed book.
    #[must_use]
    pub fn with_record_defaults(
        mut self,
        defaults: Arc<dyn elzevir_app::record_defaults::RecordDefaultsStore>,
    ) -> Self {
        self.record_defaults = Some(defaults);
        self
    }

    /// Connects the record templates (docs/specs/catalog/record-templates.md, item 13).
    /// Without them, their page answers 404.
    #[must_use]
    pub fn with_form_templates(
        mut self,
        templates: Arc<dyn elzevir_app::form_templates::FormTemplates>,
    ) -> Self {
        self.form_templates = Some(templates);
        self
    }
}
