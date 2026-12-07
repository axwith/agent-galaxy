//! Zero-dependency UIAutomator XML and AgentHelper JSON Accessibility tree parsers.
//!
//! Enforces defense-in-depth password redaction (`password="true"` -> empty text) and
//! maps idle-state errors to `AX_IDLE_TIMEOUT`.

use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;

use crate::error::{ProtocolError, ProtocolResult};
use crate::types::{AxBounds, AxNode, normalize_role};

fn bounds_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^\[\s*(-?\d+)\s*,\s*(-?\d+)\s*\]\[\s*(-?\d+)\s*,\s*(-?\d+)\s*\]$").unwrap()
    })
}

/// Parse UIAutomator bounds `"[x1,y1][x2,y2]"` into `AxBounds`.
pub fn parse_bounds(raw: &str) -> ProtocolResult<AxBounds> {
    let caps = bounds_re().captures(raw.trim()).ok_or_else(|| {
        ProtocolError::coded(
            "AX_ERROR",
            format!("Invalid UIAutomator bounds string: {raw:?}"),
        )
    })?;
    let x1: i32 = caps[1].parse().unwrap_or(0);
    let y1: i32 = caps[2].parse().unwrap_or(0);
    let x2: i32 = caps[3].parse().unwrap_or(0);
    let y2: i32 = caps[4].parse().unwrap_or(0);
    Ok(AxBounds::new(x1, y1, (x2 - x1).max(0), (y2 - y1).max(0)))
}

fn unescape_xml(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(semi) = s[i..].find(';') {
                let ent = &s[i + 1..i + semi];
                match ent {
                    "amp" => out.push('&'),
                    "lt" => out.push('<'),
                    "gt" => out.push('>'),
                    "quot" => out.push('"'),
                    "apos" => out.push('\''),
                    _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                        if let Some(ch) = u32::from_str_radix(&ent[2..], 16)
                            .ok()
                            .and_then(char::from_u32)
                        {
                            out.push(ch);
                        }
                    }
                    _ if ent.starts_with('#') => {
                        if let Some(ch) = ent[1..].parse::<u32>().ok().and_then(char::from_u32) {
                            out.push(ch);
                        }
                    }
                    _ => {
                        out.push('&');
                        out.push_str(ent);
                        out.push(';');
                    }
                }
                i += semi + 1;
                continue;
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn parse_xml_attributes(tag_body: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let bytes = tag_body.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    // Skip tag name
    while i < len && !bytes[i].is_ascii_whitespace() {
        i += 1;
    }

    while i < len {
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len || bytes[i] == b'/' || bytes[i] == b'>' {
            break;
        }
        let key_start = i;
        while i < len && bytes[i] != b'=' && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let key = &tag_body[key_start..i];
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len {
            break;
        }
        let quote = bytes[i];
        if quote != b'"' && quote != b'\'' {
            continue;
        }
        i += 1;
        let val_start = i;
        while i < len && bytes[i] != quote {
            i += 1;
        }
        let raw_val = &tag_body[val_start..i];
        if i < len {
            i += 1;
        }
        map.insert(key.to_string(), unescape_xml(raw_val));
    }
    map
}

fn attr_bool(attrs: &HashMap<String, String>, key: &str, default: bool) -> bool {
    attrs
        .get(key)
        .map(|v| v.eq_ignore_ascii_case("true"))
        .unwrap_or(default)
}

/// Parse raw `uiautomator dump` XML into normalized `AxNode`s.
pub fn parse_uiautomator_xml(
    raw_xml: &str,
    interactive_only: bool,
    include_empty: bool,
) -> ProtocolResult<Vec<AxNode>> {
    let lowered = raw_xml.to_ascii_lowercase();
    if lowered.contains("could not get idle state") {
        return Err(ProtocolError::with_hint(
            "AX_IDLE_TIMEOUT",
            "UIAutomator timed out waiting for idle state (active animations/video).",
            "Use `agent-android-helper.dex` (zero-idle) or `observe --elements ocr`.",
        ));
    }
    if lowered.contains("null root node") {
        return Err(ProtocolError::coded(
            "AX_NULL_ROOT",
            "UIAutomator returned a null root node.",
        ));
    }
    let Some(start) = raw_xml.find("<hierarchy") else {
        return Err(ProtocolError::coded(
            "AX_ERROR",
            "UIAutomator output missing <hierarchy> root.",
        ));
    };
    let xml = &raw_xml[start..];

    // Walk `<node ...>` and `</node>` tags tracking depth and child counts
    let mut raw_nodes: Vec<(AxNode, bool)> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let bytes = xml.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        let Some(rel_lt) = xml[i..].find('<') else {
            break;
        };
        i += rel_lt;
        // Find matching `>` outside quotes
        let mut j = i + 1;
        let mut in_quote: Option<u8> = None;
        while j < len {
            let b = bytes[j];
            if let Some(q) = in_quote {
                if b == q {
                    in_quote = None;
                }
            } else if b == b'"' || b == b'\'' {
                in_quote = Some(b);
            } else if b == b'>' {
                break;
            }
            j += 1;
        }
        if j >= len {
            return Err(ProtocolError::coded(
                "AX_ERROR",
                "Malformed UIAutomator XML: unclosed tag.",
            ));
        }

        let inner = xml[i + 1..j].trim();
        i = j + 1;

        if let Some(stripped) = inner.strip_prefix('/') {
            if stripped.trim() == "node" {
                stack.pop();
            }
            continue;
        }
        if inner.starts_with('?') || inner.starts_with('!') {
            continue;
        }
        let self_closing = inner.ends_with('/');
        let tag_name = inner
            .split(|c: char| c.is_ascii_whitespace() || c == '/')
            .next()
            .unwrap_or("");
        if tag_name != "node" {
            continue;
        }

        let attrs = parse_xml_attributes(inner);
        let bounds = attrs
            .get("bounds")
            .and_then(|b| parse_bounds(b).ok())
            .unwrap_or(AxBounds::new(0, 0, 0, 0));
        let visible = bounds.area() > 0;
        let password = attr_bool(&attrs, "password", false);
        let content_desc = attrs.get("content-desc").cloned().unwrap_or_default();
        let hint = attrs.get("hint").cloned().unwrap_or_default();
        let resource_id = attrs.get("resource-id").cloned().unwrap_or_default();
        let class_name = attrs.get("class").cloned().unwrap_or_default();
        let role = normalize_role(&class_name);

        let (text, label) = if password {
            let safe_label = if !content_desc.trim().is_empty() {
                content_desc.trim().to_string()
            } else {
                hint.trim().to_string()
            };
            (String::new(), safe_label)
        } else {
            let t = attrs.get("text").cloned().unwrap_or_default();
            let lbl = if !t.trim().is_empty() {
                t.trim().to_string()
            } else if !content_desc.trim().is_empty() {
                content_desc.trim().to_string()
            } else {
                hint.trim().to_string()
            };
            (t, lbl)
        };

        let depth = stack.len();
        if let Some(&parent_idx) = stack.last() {
            raw_nodes[parent_idx].0.child_count += 1;
        }

        let node = AxNode {
            element_ref: None,
            index: attrs
                .get("index")
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(0),
            package: attrs.get("package").cloned().unwrap_or_default(),
            class_name,
            role,
            text,
            content_desc,
            label,
            resource_id,
            hint,
            bounds,
            clickable: attr_bool(&attrs, "clickable", false),
            long_clickable: attr_bool(&attrs, "long-clickable", false),
            enabled: attr_bool(&attrs, "enabled", true),
            focused: attr_bool(&attrs, "focused", false),
            selected: attr_bool(&attrs, "selected", false),
            checked: attr_bool(&attrs, "checked", false),
            scrollable: attr_bool(&attrs, "scrollable", false),
            password,
            depth,
            child_count: 0,
        };
        let my_idx = raw_nodes.len();
        raw_nodes.push((node, visible));
        if !self_closing {
            stack.push(my_idx);
        }
    }

    let mut nodes = Vec::new();
    let mut ref_counter = 0usize;
    for (mut node, visible) in raw_nodes {
        let keep = if interactive_only {
            visible && node.is_interactive()
        } else if !include_empty {
            visible
                && (!node.label.is_empty() || !node.resource_id.is_empty() || node.is_interactive())
        } else {
            true
        };
        if !keep {
            continue;
        }
        if visible {
            ref_counter += 1;
            node.element_ref = Some(format!("@e{ref_counter}"));
        }
        nodes.push(node);
    }

    Ok(nodes)
}

/// Parse JSON returned by `AgentHelper.dex` `dump` into normalized `AxNode`s.
pub fn parse_helper_ax_json(
    payload: &Value,
    interactive_only: bool,
    include_empty: bool,
) -> ProtocolResult<Vec<AxNode>> {
    if !payload.get("ok").and_then(Value::as_bool).unwrap_or(false) {
        let code = payload
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("AX_ERROR");
        let msg = payload
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Helper AX dump failed");
        return Err(ProtocolError::coded(code, msg));
    }

    let raw_nodes = payload
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            ProtocolError::coded("AX_ERROR", "Helper AX payload missing 'nodes' list.")
        })?;

    let mut nodes = Vec::new();
    let mut ref_counter = 0usize;

    for item in raw_nodes {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let bounds = obj
            .get("bounds")
            .and_then(Value::as_object)
            .map(|b| {
                AxBounds::new(
                    b.get("x").and_then(Value::as_i64).unwrap_or(0) as i32,
                    b.get("y").and_then(Value::as_i64).unwrap_or(0) as i32,
                    b.get("width").and_then(Value::as_i64).unwrap_or(0) as i32,
                    b.get("height").and_then(Value::as_i64).unwrap_or(0) as i32,
                )
            })
            .unwrap_or(AxBounds::new(0, 0, 0, 0));

        let visible =
            obj.get("visible").and_then(Value::as_bool).unwrap_or(true) && bounds.area() > 0;
        let class_name = obj
            .get("class_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let role = normalize_role(&class_name);
        let content_desc = obj
            .get("content_desc")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let hint = obj
            .get("hint")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let resource_id = obj
            .get("resource_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let password = obj
            .get("password")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let (text, label) = if password {
            let safe_label = if !content_desc.trim().is_empty() {
                content_desc.trim().to_string()
            } else {
                hint.trim().to_string()
            };
            (String::new(), safe_label)
        } else {
            let t = obj
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let lbl = if !t.trim().is_empty() {
                t.trim().to_string()
            } else if !content_desc.trim().is_empty() {
                content_desc.trim().to_string()
            } else {
                hint.trim().to_string()
            };
            (t, lbl)
        };

        let editable = obj
            .get("editable")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut node = AxNode {
            element_ref: None,
            index: obj.get("index").and_then(Value::as_i64).unwrap_or(0) as i32,
            package: obj
                .get("package")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            class_name,
            role,
            text,
            content_desc,
            label,
            resource_id,
            hint,
            bounds,
            clickable: obj
                .get("clickable")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            long_clickable: obj
                .get("long_clickable")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            enabled: obj.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            focused: obj.get("focused").and_then(Value::as_bool).unwrap_or(false),
            selected: obj
                .get("selected")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            checked: obj.get("checked").and_then(Value::as_bool).unwrap_or(false),
            scrollable: obj
                .get("scrollable")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            password,
            depth: obj.get("depth").and_then(Value::as_u64).unwrap_or(0) as usize,
            child_count: obj.get("child_count").and_then(Value::as_u64).unwrap_or(0) as usize,
        };

        let is_inter = node.is_interactive() || editable;
        let keep = if interactive_only {
            visible && is_inter
        } else if !include_empty {
            visible && (!node.label.is_empty() || !node.resource_id.is_empty() || is_inter)
        } else {
            true
        };
        if !keep {
            continue;
        }
        if visible {
            ref_counter += 1;
            node.element_ref = Some(format!("@e{ref_counter}"));
        }
        nodes.push(node);
    }

    Ok(nodes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_xml_redacts_password_and_assigns_refs() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<hierarchy rotation="0">
  <node index="0" text="" class="android.widget.FrameLayout" package="com.android.settings" bounds="[0,0][1080,2400]">
    <node index="0" text="Wi-Fi &amp; Network" resource-id="com.android.settings:id/wifi" class="android.widget.TextView" package="com.android.settings" clickable="true" enabled="true" bounds="[40,200][500,280]" />
    <node index="1" text="SuperSecret123" content-desc="PIN field" password="true" class="android.widget.EditText" package="com.android.settings" clickable="true" enabled="true" bounds="[40,300][500,380]" />
  </node>
</hierarchy>"#;
        let nodes = parse_uiautomator_xml(xml, false, false).unwrap();
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0].element_ref.as_deref(), Some("@e1"));
        assert_eq!(nodes[0].label, "Wi-Fi & Network");
        assert!(nodes[1].password);
        assert_eq!(nodes[1].text, "");
        assert_eq!(nodes[1].label, "PIN field");
    }

    #[test]
    fn maps_idle_timeout_error() {
        let err =
            parse_uiautomator_xml("ERROR: could not get idle state.\n", false, false).unwrap_err();
        assert_eq!(err.code(), "AX_IDLE_TIMEOUT");
    }
}
