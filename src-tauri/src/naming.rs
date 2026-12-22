use serde_json::Value;

const DEFAULT_TEMPLATE: &str = "Recording_{yyyyMMdd}_{HHmmss}[ - {title}][ - {participants}]";

pub fn validate(settings: &Value) -> Result<(), String> {
    let template = settings
        .get("template")
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_TEMPLATE);
    let fields = settings
        .get("fields")
        .and_then(Value::as_array)
        .ok_or("settings.fields must be an array")?;
    let mut keys = Vec::new();
    for field in fields {
        let key = field
            .get("key")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or("each field needs a non-empty key")?;
        if keys.contains(&key) {
            return Err(format!("duplicate field key: {key}"));
        }
        keys.push(key);
        if field.get("label").and_then(Value::as_str).is_none() {
            return Err(format!("field {key} needs a label"));
        }
        let kind = field
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("field {key} needs a type"))?;
        if !["text", "list", "select"].contains(&kind) {
            return Err(format!("unsupported field type for {key}: {kind}"));
        }
        if kind == "select"
            && !field
                .get("options")
                .and_then(Value::as_array)
                .is_some_and(|a| a.iter().all(Value::is_string))
        {
            return Err(format!("select field {key} needs string options"));
        }
        if field.get("required").is_some_and(|v| !v.is_boolean()) {
            return Err(format!("field {key}.required must be boolean"));
        }
    }
    let mut depth = 0;
    let mut chars = template.chars();
    while let Some(c) = chars.next() {
        match c {
            '[' if depth > 0 => return Err("Nested optional groups are not supported".into()),
            '[' => depth += 1,
            ']' if depth == 0 => return Err("unmatched ] in template".into()),
            ']' => depth -= 1,
            '{' => {
                let mut token = String::new();
                let mut closed = false;
                for c in chars.by_ref() {
                    if c == '}' {
                        closed = true;
                        break;
                    }
                    token.push(c);
                }
                if !closed {
                    return Err("unclosed template token".into());
                }
                if token.is_empty() || !is_known_token(&token, &keys) {
                    return Err(format!("unknown or empty template token: {{{token}}}"));
                }
            }
            '}' => return Err("unmatched } in template".into()),
            _ => {}
        }
    }
    if depth != 0 {
        return Err("unclosed optional segment in template".into());
    }
    Ok(())
}

pub fn render(
    settings: &Value,
    fields: &Value,
    stamp: &str,
    source: &str,
    seconds: u64,
) -> Result<String, String> {
    validate(settings)?;
    let schema = settings["fields"].as_array().expect("validated");
    for field in schema
        .iter()
        .filter(|f| f["required"].as_bool() == Some(true))
    {
        let key = field["key"].as_str().unwrap();
        if fields
            .get(key)
            .and_then(Value::as_str)
            .is_none_or(|v| v.trim().trim_end_matches(',').trim().is_empty())
        {
            return Err(format!("required field is missing: {key}"));
        }
    }
    let template = settings
        .get("template")
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_TEMPLATE);
    let mut values = fields.clone();
    for field in schema {
        let k = field["key"].as_str().unwrap();
        if let Some(v) = values[k].as_str() {
            let value = v.trim().trim_end_matches(',').trim();
            if field["type"] == "select"
                && !value.is_empty()
                && !field["options"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|o| o == value)
            {
                return Err(format!("Choose a valid option for {k}"));
            }
            values[k] = Value::String(value.into());
        }
    }
    let fields = &values;
    if template == DEFAULT_TEMPLATE {
        let title = fields["title"].as_str().unwrap_or_default();
        let people = fields["participants"].as_str().unwrap_or_default();
        if title.contains(" - ")
            || people.contains(" - ")
            || (!people.is_empty()
                && (title.is_empty() || people.split(',').any(|s| s.trim().is_empty())))
        {
            return Err(
                "Use a title and comma-separated names without the reserved ' - ' separator".into(),
            );
        }
    }
    let date = parse_stamp(stamp)?;
    let mut out = String::new();
    let mut chars = template.chars();
    while let Some(c) = chars.next() {
        if c == '[' {
            let mut segment = String::new();
            segment.extend(chars.by_ref().take_while(|&c| c != ']'));
            if segment_tokens(&segment).iter().all(|t| {
                token_value(t, fields, &date, source, seconds)
                    .trim()
                    .is_empty()
            }) {
                continue;
            }
            out.push_str(&render_part(&segment, fields, &date, source, seconds));
        } else if c == '{' {
            let token: String = chars.by_ref().take_while(|c| *c != '}').collect();
            out.push_str(&token_value(&token, fields, &date, source, seconds));
        } else {
            out.push(c);
        }
    }
    let out = sanitize(&out).trim_matches([' ', '.']).to_string();
    if out.is_empty() {
        return Err("template produced an empty filename".into());
    }
    let base = out.split('.').next().unwrap().trim().to_ascii_uppercase();
    if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((base.starts_with("COM") || base.starts_with("LPT"))
            && base.len() == 4
            && base.ends_with(|c: char| c.is_ascii_digit()))
        || out.encode_utf16().count() > 251
    {
        return Err("Reserved or too long filename".into());
    }
    Ok(format!("{out}.mp3"))
}

fn is_known_token(t: &str, keys: &[&str]) -> bool {
    matches!(
        t,
        "date" | "time" | "duration" | "source" | "counter" | "title" | "participants"
    ) || is_datetime(t)
        || keys.contains(&t)
}
fn is_datetime(t: &str) -> bool {
    !t.is_empty()
        && t.chars().all(|c| {
            matches!(
                c,
                'y' | 'M' | 'd' | 'H' | 'h' | 'm' | 's' | '_' | '-' | '.' | ' '
            )
        })
        && t.chars()
            .any(|c| matches!(c, 'y' | 'M' | 'd' | 'H' | 'h' | 'm' | 's'))
}
fn parse_stamp(s: &str) -> Result<[u32; 6], String> {
    if !s.is_ascii() || s.len() != 15 || s.as_bytes().get(8) != Some(&b'_') {
        return Err("stamp must use yyyyMMdd_HHmmss".into());
    }
    let nums = [
        &s[0..4],
        &s[4..6],
        &s[6..8],
        &s[9..11],
        &s[11..13],
        &s[13..15],
    ];
    let mut v = [0; 6];
    for (i, n) in nums.iter().enumerate() {
        v[i] = n.parse().map_err(|_| "invalid timestamp")?;
    }
    if !(1..=12).contains(&v[1]) || !(1..=31).contains(&v[2]) || v[3] > 23 || v[4] > 59 || v[5] > 59
    {
        return Err("invalid timestamp".into());
    }
    Ok(v)
}
fn token_value(t: &str, fields: &Value, d: &[u32; 6], source: &str, secs: u64) -> String {
    match t {
        "date" => format!("{:04}{:02}{:02}", d[0], d[1], d[2]),
        "time" => format!("{:02}{:02}{:02}", d[3], d[4], d[5]),
        "duration" => format!(
            "{:02}:{:02}:{:02}",
            secs / 3600,
            (secs / 60) % 60,
            secs % 60
        ),
        "source" => source.into(),
        "counter" => fields
            .get("counter")
            .and_then(Value::as_str)
            .unwrap_or("1")
            .into(),
        _ if is_datetime(t) => format_date(t, d),
        _ => fields.get(t).and_then(Value::as_str).unwrap_or("").into(),
    }
}
fn format_date(t: &str, d: &[u32; 6]) -> String {
    let mut out = String::new();
    let mut i = 0;
    let b = t.as_bytes();
    while i < b.len() {
        let c = b[i] as char;
        if matches!(c, 'y' | 'M' | 'd' | 'H' | 'h' | 'm' | 's') {
            let mut j = i + 1;
            while j < b.len() && b[j] == b[i] {
                j += 1;
            }
            let n = match c {
                'y' => d[0],
                'M' => d[1],
                'd' => d[2],
                'H' => d[3],
                'h' => {
                    if d[3].is_multiple_of(12) {
                        12
                    } else {
                        d[3] % 12
                    }
                }
                'm' => d[4],
                _ => d[5],
            };
            let n = if c == 'y' && j - i == 2 { n % 100 } else { n };
            out.push_str(&format!("{n:0width$}", width = j - i));
            i = j;
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}
fn segment_tokens(s: &str) -> Vec<String> {
    let mut v = Vec::new();
    let mut c = s.chars();
    while let Some(ch) = c.next() {
        if ch == '{' {
            v.push(c.by_ref().take_while(|x| *x != '}').collect());
        }
    }
    v
}
fn render_part(s: &str, f: &Value, d: &[u32; 6], src: &str, sec: u64) -> String {
    let mut out = String::new();
    let mut c = s.chars();
    while let Some(x) = c.next() {
        if x == '{' {
            let t: String = c.by_ref().take_while(|x| *x != '}').collect();
            out.push_str(&token_value(&t, f, d, src, sec));
        } else {
            out.push(x)
        }
    }
    out
}
fn sanitize(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_control() || "<>:\"/\\|?*".contains(c) {
            out.push('_')
        } else {
            out.push(c)
        }
    }
    while out.contains("__") {
        out = out.replace("__", "_");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn option_values_and_clock_formats() {
        let config = json!({"fields":[{"key":"team","label":"Team","type":"select","options":["R&D","QA"]}],"template":"{yy}_{hh}___{team}"});
        assert!(render(
            &config,
            &json!({"team":"Ops"}),
            "20260101_000000",
            "system",
            0
        )
        .is_err());
        assert_eq!(
            render(
                &config,
                &json!({"team":"QA"}),
                "20260101_000000",
                "system",
                0
            )
            .unwrap(),
            "26_12_QA.mp3"
        );
    }
    #[test]
    fn defaults() {
        let s = json!({"fields":[]});
        assert_eq!(
            render(
                &s,
                &json!({"title":"Talk","participants":"Ana, Ben"}),
                "20261222_134506",
                "mic",
                65
            )
            .unwrap(),
            "Recording_20261222_134506 - Talk - Ana, Ben.mp3"
        );
        assert_eq!(
            render(&s, &json!({}), "20261222_134506", "mic", 65).unwrap(),
            "Recording_20261222_134506.mp3"
        );
    }
    #[test]
    fn custom_tokens_and_safety() {
        let s = json!({"template":"{yyyy-MM-dd}_{HHmmss}_{duration}_{source}_{custom}","fields":[{"key":"custom","label":"Custom","type":"text","required":true}]});
        assert_eq!(
            render(&s, &json!({"custom":"a/b"}), "20261222_134506", "sys", 3661).unwrap(),
            "2026-12-22_134506_01_01_01_sys_a_b.mp3"
        );
        assert!(render(&s, &json!({}), "20261222_134506", "sys", 1).is_err());
        assert!(validate(&json!({"template":"{wat}","fields":[]})).is_err());
    }
    #[test]
    fn validation_rejects_bad_field_definitions() {
        assert!(validate(&json!({})).is_err());
        assert!(validate(&json!({"fields":[{}]})).is_err());
        assert!(validate(&json!({"fields":[{"key":"x","label":2,"type":"text"}]})).is_err());
        assert!(validate(&json!({"fields":[{"key":"x","label":"X"}]})).is_err());
        assert!(validate(&json!({"fields":[{"key":"x","label":"X","type":"bad"}]})).is_err());
        assert!(validate(&json!({"fields":[{"key":"x","label":"X","type":"select"}]})).is_err());
        assert!(validate(
            &json!({"fields":[{"key":"x","label":"X","type":"select","options":["a",2]}]})
        )
        .is_err());
        assert!(validate(
            &json!({"fields":[{"key":"x","label":"X","type":"list","required":"yes"}]})
        )
        .is_err());
        assert!(validate(&json!({"fields":[{"key":"x","label":"X","type":"list"},{"key":"x","label":"Again","type":"text"}]})).is_err());
    }
    #[test]
    fn validation_rejects_template_syntax() {
        for template in ["[[x]]", "x]", "x[", "x}", "x{", "{}", "{unknown}"] {
            assert!(
                validate(&json!({"template":template,"fields":[]})).is_err(),
                "{template}"
            );
        }
        assert!(validate(
            &json!({"template":"{field}","fields":[{"key":"field","label":"F","type":"list"}]})
        )
        .is_ok());
    }
    #[test]
    fn date_and_source_formats_and_empty_template() {
        let s = json!({"template":"{date}_{time}_{yyyyMMdd}_{HHmmss}_{h}_{counter}_{source}","fields":[]});
        assert_eq!(
            render(&s, &json!({}), "20261222_134506", "mic/system", 0).unwrap(),
            "20261222_134506_20261222_134506_1_1_mic_system.mp3"
        );
        assert!(render(
            &json!({"template":"...","fields":[]}),
            &json!({}),
            "20261222_134506",
            "mic",
            0
        )
        .is_err());
    }
    #[test]
    fn rejects_invalid_timestamps() {
        let s = json!({"fields":[]});
        for stamp in [
            "2026-12-22_134506",
            "20261322_134506",
            "20260232_134506",
            "20261222_246006",
            "20261222_134560",
            "20261222_13450x",
        ] {
            assert!(render(&s, &json!({}), stamp, "mic", 0).is_err(), "{stamp}");
        }
    }
}
