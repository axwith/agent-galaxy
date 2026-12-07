//! Cross-platform Accessibility selector DSL (`label~=`, `/regex/`, `role=`, `id=`, `hint=`,
//! `within=`, `index=`, `enabled=`, `focused=`, `selected=`, `checked=`, `clickable=`).

use agent_galaxy_protocol::AxNode;
use regex::Regex;
use serde_json::Value;

use crate::error::{CoreError, CoreResult};

#[derive(Debug, Clone)]
enum TextMatcher {
    Exact(String),
    Contains(String),
    Regex(Regex),
}

impl TextMatcher {
    fn matches(&self, candidate: &str) -> bool {
        match self {
            Self::Exact(s) => candidate.trim().eq_ignore_ascii_case(s.trim()),
            Self::Contains(s) => candidate
                .to_ascii_lowercase()
                .contains(&s.to_ascii_lowercase()),
            Self::Regex(re) => re.is_match(candidate),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SelectorQuery {
    label: Option<TextMatcher>,
    role: Option<String>,
    id: Option<TextMatcher>,
    hint: Option<TextMatcher>,
    package: Option<TextMatcher>,
    within: Option<String>,
    index: Option<usize>,
    enabled: Option<bool>,
    focused: Option<bool>,
    selected: Option<bool>,
    checked: Option<bool>,
    clickable: Option<bool>,
}

fn tokenize_dsl(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_quote: Option<char> = None;
    let mut in_slash = false;
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if let Some(q) = in_quote {
            if ch == '\\' {
                if let Some(next) = chars.next() {
                    cur.push(next);
                }
            } else if ch == q {
                in_quote = None;
            } else {
                cur.push(ch);
            }
            continue;
        }
        if in_slash {
            cur.push(ch);
            if ch == '/' {
                in_slash = false;
            }
            continue;
        }
        match ch {
            '"' | '\'' => in_quote = Some(ch),
            '/' if cur.is_empty() || cur.ends_with('=') || cur.ends_with("~=") => {
                in_slash = true;
                cur.push(ch);
            }
            c if c.is_whitespace() => {
                if !cur.is_empty() {
                    tokens.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

fn parse_text_matcher(raw: &str, contains: bool) -> CoreResult<TextMatcher> {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('/') && trimmed.ends_with('/') {
        let pat = &trimmed[1..trimmed.len() - 1];
        let re = Regex::new(&format!("(?i){pat}")).map_err(|e| {
            CoreError::coded("INVALID_SELECTOR", format!("Invalid regex /{pat}/: {e}"))
        })?;
        return Ok(TextMatcher::Regex(re));
    }
    if contains {
        Ok(TextMatcher::Contains(trimmed.to_string()))
    } else {
        Ok(TextMatcher::Exact(trimmed.to_string()))
    }
}

fn parse_bool(raw: &str) -> CoreResult<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Ok(true),
        "false" | "0" | "no" => Ok(false),
        other => Err(CoreError::coded(
            "INVALID_SELECTOR",
            format!("Expected boolean value, got '{other}'"),
        )),
    }
}

impl SelectorQuery {
    /// Parse either a DSL string (`'label~="Wi-Fi" role=toggle'`) or structured JSON object.
    pub fn parse_value(val: &Value) -> CoreResult<Self> {
        if let Some(s) = val.as_str() {
            return Self::parse_str(s);
        }
        let Some(obj) = val.as_object() else {
            return Err(CoreError::coded(
                "INVALID_SELECTOR",
                "Selector must be a string or JSON object.",
            ));
        };
        let mut q = Self::default();
        if let Some(s) = obj.get("label").and_then(Value::as_str) {
            q.label = Some(parse_text_matcher(s, true)?);
        }
        if let Some(s) = obj.get("text").and_then(Value::as_str) {
            q.label = Some(parse_text_matcher(s, true)?);
        }
        if let Some(s) = obj.get("role").and_then(Value::as_str) {
            q.role = Some(s.trim().to_ascii_lowercase());
        }
        if let Some(s) = obj
            .get("id")
            .or_else(|| obj.get("identifier"))
            .or_else(|| obj.get("resource_id"))
            .and_then(Value::as_str)
        {
            q.id = Some(parse_text_matcher(s, true)?);
        }
        if let Some(s) = obj.get("hint").and_then(Value::as_str) {
            q.hint = Some(parse_text_matcher(s, true)?);
        }
        if let Some(s) = obj.get("package").and_then(Value::as_str) {
            q.package = Some(parse_text_matcher(s, true)?);
        }
        if let Some(s) = obj.get("within").and_then(Value::as_str) {
            q.within = Some(s.trim().to_string());
        }
        if let Some(i) = obj.get("index").and_then(Value::as_u64) {
            q.index = Some(i as usize);
        }
        q.enabled = obj.get("enabled").and_then(Value::as_bool);
        q.focused = obj.get("focused").and_then(Value::as_bool);
        q.selected = obj.get("selected").and_then(Value::as_bool);
        q.checked = obj.get("checked").and_then(Value::as_bool);
        q.clickable = obj.get("clickable").and_then(Value::as_bool);
        Ok(q)
    }

    pub fn parse_str(raw: &str) -> CoreResult<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(CoreError::coded(
                "INVALID_SELECTOR",
                "Selector string cannot be empty.",
            ));
        }
        let tokens = tokenize_dsl(trimmed);
        let mut q = Self::default();
        let mut bare_parts = Vec::new();

        for tok in tokens {
            let (key, val, contains) = if let Some((k, v)) = tok.split_once("~=") {
                (k.trim().to_ascii_lowercase(), v, true)
            } else if let Some((k, v)) = tok.split_once('=') {
                (k.trim().to_ascii_lowercase(), v, false)
            } else {
                bare_parts.push(tok);
                continue;
            };
            match key.as_str() {
                "label" | "text" => q.label = Some(parse_text_matcher(val, contains)?),
                "role" => q.role = Some(val.trim().to_ascii_lowercase()),
                "id" | "identifier" | "resource_id" => {
                    q.id = Some(parse_text_matcher(val, contains)?)
                }
                "hint" => q.hint = Some(parse_text_matcher(val, contains)?),
                "package" | "pkg" => q.package = Some(parse_text_matcher(val, contains)?),
                "within" => q.within = Some(val.trim().to_string()),
                "index" => {
                    q.index = Some(val.trim().parse::<usize>().map_err(|_| {
                        CoreError::coded("INVALID_SELECTOR", format!("Invalid index '{val}'"))
                    })?);
                }
                "enabled" => q.enabled = Some(parse_bool(val)?),
                "focused" => q.focused = Some(parse_bool(val)?),
                "selected" => q.selected = Some(parse_bool(val)?),
                "checked" => q.checked = Some(parse_bool(val)?),
                "clickable" => q.clickable = Some(parse_bool(val)?),
                other => {
                    return Err(CoreError::coded(
                        "INVALID_SELECTOR",
                        format!("Unknown selector attribute '{other}'"),
                    ));
                }
            }
        }

        if !bare_parts.is_empty() && q.label.is_none() {
            let joined = bare_parts.join(" ");
            q.label = Some(parse_text_matcher(&joined, true)?);
        }
        Ok(q)
    }

    pub fn matches_node(&self, node: &AxNode, container: Option<&AxNode>) -> bool {
        if let Some(ref m) = self.label {
            let ok =
                m.matches(&node.label) || m.matches(&node.text) || m.matches(&node.content_desc);
            if !ok {
                return false;
            }
        }
        if let Some(ref r) = self.role {
            if !node.role.eq_ignore_ascii_case(r) {
                return false;
            }
        }
        if let Some(ref m) = self.id {
            if !m.matches(&node.resource_id) {
                return false;
            }
        }
        if let Some(ref m) = self.hint {
            if !m.matches(&node.hint) {
                return false;
            }
        }
        if let Some(ref m) = self.package {
            if !m.matches(&node.package) {
                return false;
            }
        }
        if let Some(b) = self.enabled {
            if node.enabled != b {
                return false;
            }
        }
        if let Some(b) = self.focused {
            if node.focused != b {
                return false;
            }
        }
        if let Some(b) = self.selected {
            if node.selected != b {
                return false;
            }
        }
        if let Some(b) = self.checked {
            if node.checked != b {
                return false;
            }
        }
        if let Some(b) = self.clickable {
            if node.clickable != b {
                return false;
            }
        }
        if let Some(c) = container {
            if !c.bounds.contains(&node.bounds, 4) {
                return false;
            }
        }
        true
    }

    /// Filter `nodes` matching this selector query (applying `within=` containment and `index=`).
    pub fn find_matches<'a>(&self, nodes: &'a [AxNode]) -> Vec<&'a AxNode> {
        let container = self.within.as_deref().and_then(|w| {
            let needle = w.to_ascii_lowercase();
            nodes.iter().find(|n| {
                n.label.to_ascii_lowercase().contains(&needle)
                    || n.resource_id.to_ascii_lowercase().contains(&needle)
            })
        });
        let matched: Vec<&AxNode> = nodes
            .iter()
            .filter(|n| self.matches_node(n, container))
            .collect();
        if let Some(idx) = self.index {
            matched.into_iter().nth(idx).into_iter().collect()
        } else {
            matched
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_galaxy_protocol::AxBounds;

    #[test]
    fn matches_label_role_checked_and_regex() {
        let n = AxNode {
            element_ref: Some("@e1".into()),
            index: 0,
            package: "com.android.settings".into(),
            class_name: "android.widget.Switch".into(),
            role: "toggle".into(),
            text: "Wi-Fi".into(),
            content_desc: "Wi-Fi toggle".into(),
            label: "Wi-Fi".into(),
            resource_id: "com.android.settings:id/wifi_switch".into(),
            hint: String::new(),
            bounds: AxBounds::new(800, 400, 140, 80),
            clickable: true,
            long_clickable: false,
            enabled: true,
            focused: false,
            selected: false,
            checked: true,
            scrollable: false,
            password: false,
            depth: 2,
            child_count: 0,
        };
        let q = SelectorQuery::parse_str(r#"label~="wi-fi" role=toggle checked=true"#).unwrap();
        assert_eq!(q.find_matches(&[n.clone()]).len(), 1);
        let q_re = SelectorQuery::parse_str(r#"id=/wifi_switch$/"#).unwrap();
        assert_eq!(q_re.find_matches(&[n]).len(), 1);
    }
}
