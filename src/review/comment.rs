use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Old,
    New,
}

impl Side {
    pub fn as_str(self) -> &'static str {
        match self {
            Side::Old => "old",
            Side::New => "new",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Resolution {
    Open,
    Resolved,
}

impl Resolution {
    pub fn as_str(self) -> &'static str {
        match self {
            Resolution::Open => "open",
            Resolution::Resolved => "resolved",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnchorStatus {
    Exact,
    Relocated,
    Outdated,
}

impl AnchorStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            AnchorStatus::Exact => "exact",
            AnchorStatus::Relocated => "relocated",
            AnchorStatus::Outdated => "outdated",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineRange {
    pub start_line: u32,
    pub end_line: u32,
}

impl LineRange {
    pub fn new(start_line: u32, end_line: u32) -> LineRange {
        LineRange {
            start_line,
            end_line,
        }
    }

    pub fn contains(&self, line: u32) -> bool {
        (self.start_line..=self.end_line).contains(&line)
    }

    pub fn label(&self) -> String {
        if self.start_line == self.end_line {
            self.start_line.to_string()
        } else {
            format!("{}–{}", self.start_line, self.end_line)
        }
    }
}

/// The selection made by the reviewer. Automatic relocation only changes the current range.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Original {
    pub path: String,
    pub start_line: u32,
    pub end_line: u32,
    pub content_hash: String,
    pub revision: Option<String>,
    pub blob_oid: Option<String>,
}

impl Original {
    pub fn range(&self) -> LineRange {
        LineRange::new(self.start_line, self.end_line)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Anchor {
    pub side: Side,
    pub status: AnchorStatus,
    pub original: Original,
    pub current: Option<LineRange>,
    pub selected_text: String,
    pub context_before: Vec<String>,
    pub context_after: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub enclosing: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: String,
    pub session_id: String,
    pub path: String,
    pub body: String,
    pub status: Resolution,
    pub anchor: Option<Anchor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_anchor: Option<Box<Anchor>>,
    pub created_at: String,
    pub updated_at: String,
}

impl Comment {
    pub fn original_path(&self) -> &str {
        self.first_anchor
            .as_deref()
            .or(self.anchor.as_ref())
            .map(|a| a.original.path.as_str())
            .or(self.original_file.as_deref())
            .unwrap_or(&self.path)
    }

    pub fn is_open(&self) -> bool {
        self.status == Resolution::Open
    }

    pub fn is_outdated(&self) -> bool {
        self.anchor
            .as_ref()
            .is_some_and(|a| a.status == AnchorStatus::Outdated)
    }

    /// Sort key within a file: file-level comments first, then by the best
    /// known line.
    pub fn position(&self) -> u32 {
        self.anchor.as_ref().map_or(0, |a| {
            a.current.map_or(a.original.start_line, |r| r.start_line)
        })
    }

    pub fn location(&self) -> String {
        match &self.anchor {
            None => self.path.clone(),
            Some(anchor) => format!(
                "{}:{}",
                self.path,
                anchor.current.unwrap_or(anchor.original.range()).label()
            ),
        }
    }
}
