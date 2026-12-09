use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ClipboardMode {
    Copy,
    Cut,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PaneOrigin {
    Android,
    Mac,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardItem {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppClipboard {
    pub mode: Option<ClipboardMode>,
    pub origin: Option<PaneOrigin>,
    pub items: Vec<ClipboardItem>,
    pub last_pasteboard_change_count: isize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UndoAction {
    Rename {
        origin: PaneOrigin,
        old_path: String,
        new_path: String,
        old_name: String,
    },
    Move {
        origin: PaneOrigin,
        moved_pairs: Vec<(String, String)>, // (original_path, new_path)
    },
}

pub struct ClipboardManager {
    pub state: AppClipboard,
    pub undo_stack: VecDeque<UndoAction>,
}

impl Default for ClipboardManager {
    fn default() -> Self {
        Self {
            state: AppClipboard {
                mode: None,
                origin: None,
                items: Vec::new(),
                last_pasteboard_change_count: 0,
            },
            undo_stack: VecDeque::with_capacity(20),
        }
    }
}

impl ClipboardManager {
    pub fn set_clipboard(
        &mut self,
        mode: ClipboardMode,
        origin: PaneOrigin,
        items: Vec<ClipboardItem>,
        pasteboard_change_count: isize,
    ) {
        self.state = AppClipboard {
            mode: Some(mode),
            origin: Some(origin),
            items,
            last_pasteboard_change_count: pasteboard_change_count,
        };
    }

    pub fn clear(&mut self) {
        self.state.mode = None;
        self.state.origin = None;
        self.state.items.clear();
    }

    pub fn push_undo(&mut self, action: UndoAction) {
        if self.undo_stack.len() >= 20 {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(action);
    }

    pub fn pop_undo(&mut self) -> Option<UndoAction> {
        self.undo_stack.pop_back()
    }

    /// Guard against pasting a folder inside itself.
    pub fn validate_self_containment(sources: &[ClipboardItem], dest_dir: &str) -> Result<(), String> {
        let norm_dest = dest_dir.trim_end_matches('/');
        for item in sources {
            if item.is_dir {
                let norm_src = item.path.trim_end_matches('/');
                if norm_dest == norm_src || norm_dest.starts_with(&format!("{norm_src}/")) {
                    return Err(format!("Cannot paste folder '{}' inside itself", item.name));
                }
            }
        }
        Ok(())
    }
}
