use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct PageCursor {
    pub sort_value: String,
    pub id: String,
}

pub fn encode_cursor(sort_value: impl ToString, id: &str) -> String {
    serde_json::to_string(&PageCursor { sort_value: sort_value.to_string(), id: id.to_string() })
        .expect("PageCursor always serializes")
}

pub fn decode_cursor(after: &str) -> Result<PageCursor, String> {
    serde_json::from_str(after).map_err(|e| format!("invalid pagination cursor: {e}"))
}
