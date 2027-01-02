use serde::{Deserialize, Serialize};

use crate::errors::CoreError;

use super::reference::{ReferenceDecoration, ReferencesSnapshot};

/// Default maximum commits returned per history traversal in v0.1.0.
pub const DEFAULT_HISTORY_LIMIT: usize = 2_000;

/// Hard upper bound to prevent unbounded memory/UI usage on massive histories.
pub const MAX_HISTORY_LIMIT: usize = 50_000;

/// Current version of the serialized history pagination cursor format.
pub const HISTORY_CURSOR_VERSION: u32 = 1;

/// Maximum number of boundary parent OIDs stored in a serialized cursor frontier.
pub const MAX_CURSOR_FRONTIER_OIDS: usize = 128;

const CURSOR_TOKEN_PREFIX: &str = "rlc1:";

/// Options controlling commit history traversal.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct HistoryOptions {
    pub limit: Option<usize>,
    pub offset: Option<usize>,
    #[serde(default)]
    pub cursor: Option<String>,
    pub include_remote_branches: bool,
    pub include_tags: bool,
    pub reference_filter: Option<String>,
    pub bypass_cache: bool,
}

impl Default for HistoryOptions {
    fn default() -> Self {
        Self {
            limit: Some(DEFAULT_HISTORY_LIMIT),
            offset: None,
            cursor: None,
            include_remote_branches: true,
            include_tags: true,
            reference_filter: None,
            bypass_cache: false,
        }
    }
}

/// Serialized DAG-aware continuation cursor for incremental commit history pagination.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HistoryCursor {
    pub version: u32,
    pub fingerprint: String,
    pub scope_hash: String,
    pub next_offset: usize,
    pub last_oid: Option<String>,
    pub frontier_oids: Vec<String>,
    pub frontier_truncated: bool,
}

impl HistoryCursor {
    /// Serializes this cursor as a URL-safe token prefixed with `"rlc1:"`.
    pub fn encode(&self) -> Result<String, CoreError> {
        if self.version != HISTORY_CURSOR_VERSION
            || self.fingerprint.trim().is_empty()
            || self.scope_hash.trim().is_empty()
        {
            return Err(CoreError::UnsupportedRepositoryState(
                "History cursor payload is invalid or uses an unsupported version.".to_string(),
            ));
        }

        let json = serde_json::to_vec(self).map_err(|err| {
            CoreError::InternalError(format!("Failed to serialize history cursor: {err}"))
        })?;
        let mut out = String::with_capacity(CURSOR_TOKEN_PREFIX.len() + ((json.len() * 4) / 3) + 4);
        out.push_str(CURSOR_TOKEN_PREFIX);
        encode_base64_url(&json, &mut out);
        Ok(out)
    }

    /// Decodes and validates a `"rlc1:"` history cursor token.
    pub fn decode(token: &str) -> Result<Self, CoreError> {
        let trimmed = token.trim();
        let payload = trimmed.strip_prefix(CURSOR_TOKEN_PREFIX).ok_or_else(|| {
            CoreError::UnsupportedRepositoryState(
                "Malformed history pagination cursor token.".to_string(),
            )
        })?;

        if payload.is_empty() {
            return Err(CoreError::UnsupportedRepositoryState(
                "Malformed history pagination cursor token.".to_string(),
            ));
        }

        let decoded_bytes = decode_base64_url(payload)?;
        let cursor: Self = serde_json::from_slice(&decoded_bytes).map_err(|_| {
            CoreError::UnsupportedRepositoryState(
                "Malformed history pagination cursor payload.".to_string(),
            )
        })?;

        if cursor.version != HISTORY_CURSOR_VERSION
            || cursor.fingerprint.trim().is_empty()
            || cursor.scope_hash.trim().is_empty()
        {
            return Err(CoreError::UnsupportedRepositoryState(
                "Unsupported or invalid history pagination cursor version.".to_string(),
            ));
        }

        Ok(cursor)
    }
}

fn encode_base64_url(input: &[u8], out: &mut String) {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

    let (chunks, remainder) = input.as_chunks::<3>();
    for &[b0, b1, b2] in chunks {
        out.push(ALPHABET[(b0 >> 2) as usize] as char);
        out.push(ALPHABET[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        out.push(ALPHABET[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        out.push(ALPHABET[(b2 & 0x3f) as usize] as char);
    }

    match remainder {
        [b0] => {
            out.push(ALPHABET[(b0 >> 2) as usize] as char);
            out.push(ALPHABET[((b0 & 0x03) << 4) as usize] as char);
        }
        [b0, b1] => {
            out.push(ALPHABET[(b0 >> 2) as usize] as char);
            out.push(ALPHABET[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
            out.push(ALPHABET[((b1 & 0x0f) << 2) as usize] as char);
        }
        _ => {}
    }
}

fn decode_base64_url(encoded: &str) -> Result<Vec<u8>, CoreError> {
    let invalid = || {
        CoreError::UnsupportedRepositoryState(
            "Malformed history pagination cursor encoding.".to_string(),
        )
    };

    let bytes = encoded.as_bytes();
    if bytes.len() % 4 == 1 {
        return Err(invalid());
    }

    let decode_val = |byte: u8| -> Result<u8, CoreError> {
        match byte {
            b'A'..=b'Z' => Ok(byte - b'A'),
            b'a'..=b'z' => Ok(byte - b'a' + 26),
            b'0'..=b'9' => Ok(byte - b'0' + 52),
            b'-' => Ok(62),
            b'_' => Ok(63),
            _ => Err(invalid()),
        }
    };

    let mut out = Vec::with_capacity((bytes.len() * 3) / 4);
    let (chunks, remainder) = bytes.as_chunks::<4>();
    for &[c0, c1, c2, c3] in chunks {
        let v0 = decode_val(c0)?;
        let v1 = decode_val(c1)?;
        let v2 = decode_val(c2)?;
        let v3 = decode_val(c3)?;
        out.push((v0 << 2) | (v1 >> 4));
        out.push((v1 << 4) | (v2 >> 2));
        out.push((v2 << 6) | v3);
    }

    match remainder {
        [] => {}
        [c0, c1] => {
            let v0 = decode_val(*c0)?;
            let v1 = decode_val(*c1)?;
            if v1 & 0x0f != 0 {
                return Err(invalid());
            }
            out.push((v0 << 2) | (v1 >> 4));
        }
        [c0, c1, c2] => {
            let v0 = decode_val(*c0)?;
            let v1 = decode_val(*c1)?;
            let v2 = decode_val(*c2)?;
            if v2 & 0x03 != 0 {
                return Err(invalid());
            }
            out.push((v0 << 2) | (v1 >> 4));
            out.push((v1 << 4) | (v2 >> 2));
        }
        _ => return Err(invalid()),
    }

    Ok(out)
}

/// Serializable commit metadata returned by the commit traversal engine.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CommitSummary {
    pub oid: String,
    pub short_oid: String,
    pub summary: String,
    pub message: String,
    pub author_name: String,
    pub author_email: String,
    pub author_timestamp: i64,
    pub author_offset_minutes: i32,
    pub committer_name: String,
    pub committer_email: String,
    pub committer_timestamp: i64,
    pub committer_offset_minutes: i32,
    pub parent_oids: Vec<String>,
    pub is_root: bool,
    pub is_merge: bool,
    pub decorations: Vec<ReferenceDecoration>,
}

/// Paginated/bounded topological traversal result.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CommitHistory {
    pub commits: Vec<CommitSummary>,
    pub visible_commit_count: usize,
    pub history_truncated: bool,
    pub history_limit: usize,
    pub missing_parent_ids: Vec<String>,
    pub is_empty: bool,
    pub references: ReferencesSnapshot,
    #[serde(default)]
    pub offset: usize,
    #[serde(default)]
    pub has_more: bool,
    #[serde(default)]
    pub next_offset: Option<usize>,
    #[serde(default)]
    pub next_cursor: Option<String>,
    #[serde(default)]
    pub cursor_stale: bool,
    #[serde(default)]
    pub cache_hit: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_cursor_round_trips_and_rejects_malformed_tokens() {
        let cursor = HistoryCursor {
            version: HISTORY_CURSOR_VERSION,
            fingerprint: "abc123fingerprint".to_string(),
            scope_hash: "def456scope".to_string(),
            next_offset: 42,
            last_oid: Some("1111111111111111111111111111111111111111".to_string()),
            frontier_oids: vec!["2222222222222222222222222222222222222222".to_string()],
            frontier_truncated: false,
        };

        let encoded = cursor.encode().expect("encode");
        assert!(encoded.starts_with("rlc1:"));
        assert!(!encoded.contains('='));
        assert!(!encoded.contains('+'));
        assert!(!encoded.contains('/'));

        let decoded = HistoryCursor::decode(&encoded).expect("decode");
        assert_eq!(decoded, cursor);

        assert!(HistoryCursor::decode("").is_err());
        assert!(HistoryCursor::decode("rlc1:").is_err());
        assert!(HistoryCursor::decode("rlc2:abc").is_err());
        assert!(HistoryCursor::decode("rlc1:!!!").is_err());
        assert!(HistoryCursor::decode("rlc1:a").is_err());
    }
}
