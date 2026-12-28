//! `{{variable}}` prompt templates.

use std::collections::HashMap;

/// Values substituted into action prompts.
#[derive(Clone, Debug, Default)]
pub struct TemplateVars {
    /// Full transcript text.
    pub transcript: String,
    /// Meeting app name.
    pub app: String,
    /// Date string.
    pub date: String,
    /// Duration string.
    pub duration: String,
    /// Language code.
    pub language: String,
}

impl TemplateVars {
    fn map(&self) -> HashMap<&'static str, &str> {
        HashMap::from([
            ("transcript", self.transcript.as_str()),
            ("app", self.app.as_str()),
            ("date", self.date.as_str()),
            ("duration", self.duration.as_str()),
            ("language", self.language.as_str()),
        ])
    }
}

/// Replace `{{name}}` placeholders. Unknown names are left unchanged.
#[must_use]
pub fn render_template(template: &str, vars: &TemplateVars) -> String {
    let mut out = template.to_string();
    for (key, value) in vars.map() {
        let needle = format!("{{{{{key}}}}}");
        out = out.replace(&needle, value);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{render_template, TemplateVars};

    #[test]
    fn substitutes_all_documented_variables() {
        let vars = TemplateVars {
            transcript: "hello".into(),
            app: "Zoom".into(),
            date: "2026-12-28".into(),
            duration: "12m".into(),
            language: "en".into(),
        };
        let rendered = render_template(
            "{{app}} {{date}} {{duration}} {{language}} :: {{transcript}}",
            &vars,
        );
        assert_eq!(rendered, "Zoom 2026-12-28 12m en :: hello");
    }
}
