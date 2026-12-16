use std::collections::{BTreeMap, HashSet};
use unicode_normalization::UnicodeNormalization;
use url::Url;

use crate::core::error::{AppError, AppResult};
use crate::core::models::MAX_SKILL_MD_BYTES;

#[derive(Debug, Clone)]
pub struct ParsedSkillMd {
    pub name: String,
    pub description: String,
    pub compatibility: Option<String>,
    pub license: Option<String>,
    pub metadata: BTreeMap<String, String>,
    pub raw_frontmatter: String,
    pub body: String,
}

pub fn normalize_nfc(input: &str) -> String {
    input.nfc().collect::<String>().trim().to_string()
}

pub fn normalize_key(input: &str) -> String {
    normalize_nfc(input).to_lowercase()
}

/// Validates portable Agent Skill slug (§16.1):
/// 1-64 chars, ASCII lowercase [a-z0-9-], no leading/trailing '-', no '--'
pub fn validate_slug(slug: &str) -> AppResult<()> {
    if slug.is_empty() || slug.len() > 64 {
        return Err(AppError::validation(
            "name phải dài 1–64 ký tự, chữ thường ASCII, số và dấu gạch ngang.",
        ));
    }
    if slug.starts_with('-') || slug.ends_with('-') || slug.contains("--") {
        return Err(AppError::validation(
            "name không được bắt đầu/kết thúc bằng dấu '-' hoặc chứa '--'.",
        ));
    }
    if !slug
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(AppError::validation(
            "name chỉ cho phép chữ thường ASCII (a-z), chữ số (0-9) và dấu gạch ngang (-).",
        ));
    }
    Ok(())
}

pub fn validate_display_name(raw: &str) -> AppResult<String> {
    let clean = normalize_nfc(raw);
    if clean.is_empty() || clean.chars().count() > 256 {
        return Err(AppError::validation_field(
            "name",
            "Tên hiển thị phải dài từ 1 đến 256 ký tự.",
        ));
    }
    if clean.chars().any(|c| c.is_control()) {
        return Err(AppError::validation_field(
            "name",
            "Tên hiển thị không được chứa ký tự điều khiển.",
        ));
    }
    Ok(clean)
}

pub fn validate_description_override(raw: &str) -> AppResult<Option<String>> {
    let clean = normalize_nfc(raw);
    if clean.is_empty() {
        return Ok(None);
    }
    if clean.chars().count() > 1024 {
        return Err(AppError::validation_field(
            "description",
            "Mô tả ngắn tối đa 1.024 ký tự.",
        ));
    }
    Ok(Some(clean))
}

pub fn validate_short_entity_name(raw: &str, label: &str) -> AppResult<String> {
    let clean = normalize_nfc(raw);
    if clean.is_empty() || clean.chars().count() > 80 {
        return Err(AppError::validation(format!(
            "{} phải dài từ 1 đến 80 ký tự.",
            label
        )));
    }
    if clean.chars().any(|c| c.is_control()) {
        return Err(AppError::validation(format!(
            "{} không được chứa ký tự điều khiển.",
            label
        )));
    }
    Ok(clean)
}

/// Safe UTF-8 SKILL.md YAML frontmatter parser (§16.1):
/// - Rejects missing frontmatter, custom tags (!foo), duplicate top-level keys
/// - Supports multi-line YAML scalars, comments, and preserves extended fields
/// - Validates name (portable slug), description (1-1024 non-null/bool string),
///   compatibility (optional 1-500), license (optional string), metadata (optional string->string map)
pub fn parse_and_validate_skill_md(content: &str) -> AppResult<ParsedSkillMd> {
    if content.len() as u64 > MAX_SKILL_MD_BYTES {
        return Err(AppError::validation("SKILL.md vượt quá giới hạn 1 MiB."));
    }
    let stripped = content.strip_prefix('\u{feff}').unwrap_or(content);
    let after_open = if let Some(rest) = stripped.strip_prefix("---\r\n") {
        rest
    } else if let Some(rest) = stripped.strip_prefix("---\n") {
        rest
    } else {
        return Err(AppError::validation(
            "Thiếu YAML frontmatter mở và đóng bằng ---.",
        ));
    };

    let (frontmatter, body) = find_closing_frontmatter(after_open).ok_or_else(|| {
        AppError::validation("Thiếu dòng đóng --- cho YAML frontmatter.")
    })?;

    // Guard against YAML custom tags & duplicate top-level keys
    check_yaml_safety_and_duplicates(frontmatter)?;

    let doc: serde_yaml::Value = serde_yaml::from_str(frontmatter).map_err(|e| {
        AppError::validation(format!("YAML frontmatter không hợp lệ: {}", e))
    })?;

    fn has_tag(value: &serde_yaml::Value) -> bool {
        match value {
            serde_yaml::Value::Tagged(_) => true,
            serde_yaml::Value::Sequence(items) => items.iter().any(has_tag),
            serde_yaml::Value::Mapping(map) => {
                map.iter().any(|(key, val)| has_tag(key) || has_tag(val))
            }
            _ => false,
        }
    }
    if has_tag(&doc) {
        return Err(AppError::validation("YAML chứa thẻ tùy chỉnh."));
    }
    let mapping = doc.as_mapping().ok_or_else(|| {
        AppError::validation("YAML frontmatter phải là dạng khóa: giá trị (mapping).")
    })?;

    let name_val = mapping
        .get(serde_yaml::Value::String("name".into()))
        .ok_or_else(|| AppError::validation("Thiếu trường bắt buộc 'name' trong YAML."))?;
    let name = name_val
        .as_str()
        .ok_or_else(|| AppError::validation("Trường 'name' phải là chuỗi văn bản."))?
        .trim()
        .to_string();
    validate_slug(&name)?;

    let desc_val = mapping
        .get(serde_yaml::Value::String("description".into()))
        .ok_or_else(|| AppError::validation("Thiếu trường bắt buộc 'description' trong YAML."))?;
    let description = desc_val
        .as_str()
        .ok_or_else(|| {
            AppError::validation(
                "description cần là chuỗi không rỗng, tối đa 1024 ký tự (không dùng null/boolean).",
            )
        })?
        .trim()
        .to_string();
    if description.is_empty()
        || description.chars().count() > 1024
        || matches!(
            description.to_ascii_lowercase().as_str(),
            "null" | "true" | "false" | "~"
        )
    {
        return Err(AppError::validation(
            "description cần là chuỗi không rỗng, tối đa 1024 ký tự.",
        ));
    }

    let compatibility = match mapping.get(serde_yaml::Value::String("compatibility".into())) {
        None | Some(serde_yaml::Value::Null) => None,
        Some(v) => {
            let s = v
                .as_str()
                .ok_or_else(|| AppError::validation("compatibility phải là chuỗi văn bản."))?
                .trim()
                .to_string();
            if s.is_empty() || s.chars().count() > 500 {
                return Err(AppError::validation(
                    "compatibility phải dài từ 1 đến 500 ký tự.",
                ));
            }
            Some(s)
        }
    };

    let license = match mapping.get(serde_yaml::Value::String("license".into())) {
        None | Some(serde_yaml::Value::Null) => None,
        Some(v) => {
            let s = v
                .as_str()
                .ok_or_else(|| AppError::validation("license phải là chuỗi văn bản."))?
                .trim()
                .to_string();
            Some(s)
        }
    };

    let mut metadata = BTreeMap::new();
    if let Some(meta_val) = mapping.get(serde_yaml::Value::String("metadata".into())) {
        if !meta_val.is_null() {
            let meta_map = meta_val.as_mapping().ok_or_else(|| {
                AppError::validation("metadata phải là bản đồ khóa → giá trị kiểu chuỗi.")
            })?;
            for (k, v) in meta_map {
                let ks = k
                    .as_str()
                    .ok_or_else(|| AppError::validation("Khóa trong metadata phải là chuỗi."))?;
                let vs = v.as_str().ok_or_else(|| {
                    AppError::validation(format!(
                        "Giá trị metadata '{}' phải là chuỗi văn bản.",
                        ks
                    ))
                })?;
                metadata.insert(ks.to_string(), vs.to_string());
            }
        }
    }

    Ok(ParsedSkillMd {
        name,
        description,
        compatibility,
        license,
        metadata,
        raw_frontmatter: frontmatter.to_string(),
        body: body.to_string(),
    })
}

fn find_closing_frontmatter(s: &str) -> Option<(&str, &str)> {
    let mut offset = 0;
    for line in s.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
        if trimmed == "---" {
            let fm = &s[..offset];
            let rest = &s[offset + line.len()..];
            return Some((fm, rest));
        }
        offset += line.len();
    }
    if s.trim_end_matches('\r') == "---" {
        return Some(("", ""));
    }
    None
}

fn check_yaml_safety_and_duplicates(frontmatter: &str) -> AppResult<()> {
    let mut top_keys = HashSet::new();
    let mut in_block_scalar = false;
    let mut block_indent: usize = 0;

    for line in frontmatter.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if in_block_scalar {
            if indent > block_indent {
                continue;
            }
            in_block_scalar = false;
        }

        // Reject custom YAML tags like !!python/object or !custom
        if trimmed.starts_with("!!")
            || trimmed
                .split_once(':')
                .is_some_and(|(_, v)| v.trim_start().starts_with("!!"))
            || trimmed.starts_with("- !!")
        {
            return Err(AppError::validation(
                "YAML không được chứa thẻ tùy chỉnh hoặc thẻ thực thi (!!).",
            ));
        }

        if indent == 0 {
            if let Some(colon) = line.find(':') {
                let key = line[..colon].trim();
                let after = line[colon + 1..].trim();
                if !key.is_empty() && !key.starts_with('-') {
                    if !top_keys.insert(key.to_string()) {
                        return Err(AppError::validation(format!(
                            "Trường YAML bị trùng lặp: {}",
                            key
                        )));
                    }
                    if after.starts_with('!') {
                        return Err(AppError::validation(format!(
                            "YAML không cho phép thẻ tùy chỉnh tại trường: {}",
                            key
                        )));
                    }
                    if after == "|"
                        || after == ">"
                        || after == "|-"
                        || after == ">-"
                        || after == "|+"
                        || after == ">+"
                    {
                        in_block_scalar = true;
                        block_indent = indent;
                    }
                }
            }
        }
    }
    Ok(())
}

/// Checks if a standalone SKILL.md references local relative resources like references/... or scripts/... (AC64)
pub fn detect_missing_standalone_references(skill_md: &str) -> Vec<String> {
    let mut missing = Vec::new();
    for token in skill_md.split_whitespace() {
        let cleaned = token.trim_matches(|c: char| {
            matches!(c, '`' | '\'' | '"' | '(' | ')' | '[' | ']' | ',' | '.' | ';')
        });
        if (cleaned.starts_with("references/")
            || cleaned.starts_with("scripts/")
            || cleaned.starts_with("assets/"))
            && !missing.contains(&cleaned.to_string())
        {
            missing.push(cleaned.to_string());
        }
    }
    missing
}

/// Parses and validates public HTTPS GitHub URLs (§16.1, §8.4, AC35)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedGitHubUrl {
    pub owner: String,
    pub repo: String,
    pub canonical_repo: String,
    pub kind: Option<String>, // "tree" | "blob"
    pub tail_segments: Vec<String>,
}

pub fn parse_github_url(raw: &str, repo_only: bool) -> AppResult<ParsedGitHubUrl> {
    let trimmed = raw.trim();
    if trimmed.contains(['\\', '%']) || trimmed.split('/').any(|v| matches!(v, "." | "..")) {
        return Err(AppError::validation("Đường dẫn GitHub không hợp lệ."));
    }
    let u = Url::parse(trimmed).map_err(|_| {
        AppError::validation("Nhập URL HTTPS GitHub hợp lệ (ví dụ: https://github.com/owner/repo).")
    })?;
    if u.scheme() != "https"
        || u.host_str() != Some("github.com")
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
    {
        return Err(AppError::validation(
            "Chỉ chấp nhận URL HTTPS trên github.com, không chứa thông tin đăng nhập, query hoặc fragment.",
        ));
    }

    let segments: Vec<&str> = u
        .path_segments()
        .map(|s| s.filter(|p| !p.is_empty()).collect())
        .unwrap_or_default();

    if segments.len() < 2 {
        return Err(AppError::validation(
            "URL GitHub phải có dạng https://github.com/owner/repo.",
        ));
    }

    let owner = segments[0];
    let repo = segments[1].trim_end_matches(".git");
    let valid_part = |s: &str| {
        !s.is_empty()
            && s != "."
            && s != ".."
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'-')
    };
    if !valid_part(owner) || !valid_part(repo) {
        return Err(AppError::validation("Tên owner hoặc repository GitHub không hợp lệ."));
    }

    if repo_only && segments.len() > 2 {
        return Err(AppError::validation(
            "Nhập URL HTTPS GitHub ở cấp repository (https://github.com/owner/repo).",
        ));
    }

    let mut kind = None;
    let mut tail_segments = Vec::new();
    if segments.len() > 2 {
        if segments[2] != "tree" && segments[2] != "blob" || segments.len() < 4 {
            return Err(AppError::validation(
                "Đường dẫn chi tiết phải có dạng /tree/<branch>/<path> hoặc /blob/<branch>/<path>.",
            ));
        }
        kind = Some(segments[2].to_string());
        tail_segments = segments[3..].iter().map(|s| s.to_string()).collect();
    }

    Ok(ParsedGitHubUrl {
        owner: owner.to_string(),
        repo: repo.to_string(),
        canonical_repo: format!("{}/{}", owner, repo),
        kind,
        tail_segments,
    })
}

/// Static local secret / sensitive file scanner (§16.1, §21, AC08)
/// Never sends any content to external services.
pub fn scan_for_secrets(rel_path: &str, bytes: &[u8]) -> Vec<String> {
    let mut reasons = Vec::new();
    let lower = rel_path.to_ascii_lowercase();
    let file_name = lower.rsplit('/').next().unwrap_or(&lower);

    let sensitive_names = [
        ".env",
        ".env.local",
        ".env.production",
        ".env.development",
        "id_rsa",
        "id_ed25519",
        "credentials.json",
        "service-account.json",
        ".npmrc",
        ".netrc",
        "secrets.json",
        "secrets.yaml",
        "secrets.yml",
    ];
    if sensitive_names.contains(&file_name)
        || file_name.starts_with(".env.")
        || file_name.ends_with(".pem")
        || file_name.ends_with(".key")
        || file_name.ends_with(".p12")
        || file_name.ends_with(".pfx")
    {
        reasons.push(format!("Tệp nhạy cảm: {}", rel_path));
    }

    {
        let text = String::from_utf8_lossy(bytes);
        let patterns: &[(&str, &str)] = &[
            ("-----BEGIN PRIVATE KEY-----", "Chứa khóa riêng tư (Private Key)"),
            ("-----BEGIN RSA PRIVATE KEY-----", "Chứa khóa RSA riêng tư"),
            ("-----BEGIN OPENSSH PRIVATE KEY-----", "Chứa khóa OpenSSH riêng tư"),
            ("-----BEGIN EC PRIVATE KEY-----", "Chứa khóa EC riêng tư"),
            ("ghp_", "Phát hiện chuỗi giống GitHub Personal Access Token"),
            ("github_pat_", "Phát hiện chuỗi giống GitHub Fine-grained Token"),
            ("AIzaSy", "Phát hiện chuỗi giống Google API Key"),
            ("AKIA", "Phát hiện chuỗi giống AWS Access Key"),
            ("sk-ant-", "Phát hiện chuỗi giống Anthropic API Key"),
            ("sk-proj-", "Phát hiện chuỗi giống OpenAI API Key"),
            ("xoxb-", "Phát hiện chuỗi giống Slack Bot Token"),
        ];
        for (needle, desc) in patterns {
            if text.contains(needle) {
                // For short prefixes like AKIA/ghp_, ensure token-like alphanumeric tail
                let confirmed = if needle.len() <= 5 {
                    has_token_tail(&text, needle, 12)
                } else {
                    true
                };
                if confirmed {
                    reasons.push(format!("{}: {}", desc, rel_path));
                }
            }
        }
    }

    reasons
}

fn has_token_tail(text: &str, prefix: &str, min_tail: usize) -> bool {
    let mut rest = text;
    while let Some(idx) = rest.find(prefix) {
        let tail = &rest[idx + prefix.len()..];
        let count = tail
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .count();
        if count >= min_tail {
            return true;
        }
        rest = &rest[idx + prefix.len()..];
    }
    false
}

/// Redacts sensitive tokens from text before showing in previews or logs (AC08)
pub fn redact_secrets(input: &str) -> (String, bool) {
    let mut out = input.to_string();
    let mut changed = false;

    for marker in [
        "-----BEGIN PRIVATE KEY-----",
        "-----BEGIN RSA PRIVATE KEY-----",
        "-----BEGIN OPENSSH PRIVATE KEY-----",
        "-----BEGIN EC PRIVATE KEY-----",
    ] {
        if out.contains(marker) {
            out = "[Nội dung chứa khóa riêng tư đã được ẩn để bảo mật]".to_string();
            return (out, true);
        }
    }

    for prefix in ["ghp_", "github_pat_", "AIzaSy", "sk-ant-", "sk-proj-", "xoxb-", "AKIA"] {
        let mut search_from = 0;
        while let Some(pos) = out[search_from..].find(prefix) {
            let start = search_from + pos;
            let tail_start = start + prefix.len();
            let tail_len = out[tail_start..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .map(|c| c.len_utf8())
                .sum::<usize>();
            if tail_len >= 10 {
                let replacement = format!("{}***REDACTED***", prefix);
                out.replace_range(start..tail_start + tail_len, &replacement);
                search_from = start + replacement.len();
                changed = true;
            } else {
                search_from = tail_start;
            }
        }
    }

    (out, changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_slug_validation_ac61() {
        assert!(validate_slug("prompt-engineer").is_ok());
        assert!(validate_slug("a").is_ok());
        assert!(validate_slug("skill-2-v1").is_ok());
        assert!(validate_slug("bad--slug").is_err());
        assert!(validate_slug("-leading").is_err());
        assert!(validate_slug("trailing-").is_err());
        assert!(validate_slug("Upper").is_err());
        assert!(validate_slug(&"a".repeat(65)).is_err());
    }

    #[test]
    fn test_yaml_multiline_and_extended_fields_ac13_ac62() {
        let md = "---\nname: multi-line-skill\ndescription: >\n  Mo ta nhieu dong\n  hop le.\ncompatibility: Claude Code, Codex\nlicense: MIT\nmetadata:\n  author: Kien\n  tier: core\nallowed-tools: Read, Write\n---\n# Body\n";
        let parsed = parse_and_validate_skill_md(md).expect("valid YAML");
        assert_eq!(parsed.name, "multi-line-skill");
        assert!(parsed.description.contains("Mo ta nhieu dong"));
        assert_eq!(parsed.compatibility.as_deref(), Some("Claude Code, Codex"));
        assert_eq!(parsed.license.as_deref(), Some("MIT"));
        assert_eq!(parsed.metadata.get("author").map(String::as_str), Some("Kien"));

        // Duplicate key rejected
        let dup = "---\nname: a\nname: b\ndescription: ok\n---\n";
        assert!(parse_and_validate_skill_md(dup).is_err());

        // Compatibility > 500 rejected
        let long_compat = format!(
            "---\nname: a\ndescription: ok\ncompatibility: {}\n---\n",
            "x".repeat(501)
        );
        assert!(parse_and_validate_skill_md(&long_compat).is_err());

        // Non-string metadata rejected
        let bad_meta = "---\nname: a\ndescription: ok\nmetadata:\n  count: 42\n---\n";
        assert!(parse_and_validate_skill_md(bad_meta).is_err());
    }

    #[test]
    fn test_github_url_parsing_ac35() {
        let u = parse_github_url("https://github.com/anthropics/skills", true).unwrap();
        assert_eq!(u.canonical_repo, "anthropics/skills");

        let tree = parse_github_url(
            "https://github.com/anthropics/skills/tree/release/v2/skills/pdf",
            false,
        )
        .unwrap();
        assert_eq!(tree.kind.as_deref(), Some("tree"));
        assert_eq!(tree.tail_segments, vec!["release", "v2", "skills", "pdf"]);

        assert!(parse_github_url("http://github.com/a/b", false).is_err());
        assert!(parse_github_url("https://example.com/a/b", false).is_err());
        assert!(parse_github_url("https://user:pass@github.com/a/b", false).is_err());
    }

    #[test]
    fn test_secret_scanner_and_redaction_ac08() {
        let reasons = scan_for_secrets(".env", b"API_KEY=123");
        assert!(!reasons.is_empty());

        let token = "token: ghp_1234567890abcdef123456";
        let reasons2 = scan_for_secrets("notes.md", token.as_bytes());
        assert!(!reasons2.is_empty());
        let (redacted, changed) = redact_secrets(token);
        assert!(changed);
        assert!(!redacted.contains("1234567890abcdef"));
    }
}
