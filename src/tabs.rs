// --- Gestor multipestaña con árbol binario de tiling (BSP) ---

use std::collections::{HashMap, VecDeque};

use serde::{Deserialize, Serialize};
#[cfg(test)]
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{Rect, WebView};

use crate::browser::{
    apply_tab_surface, apply_webview_bounds_sync, canonical_url, is_transparent_url,
    resume_webview, sync_webview_position,
};
use crate::ipc::{DockZone, TabId, TabInfo, TabResourceInfo, TabResourceStatus};
use crate::settings::PhysRect;

pub const MIN_SPLIT_RATIO: f32 = 0.2;
pub const MAX_SPLIT_RATIO: f32 = 0.8;
pub const DEFAULT_SPLIT_RATIO: f32 = 0.5;
pub const MAX_CLOSED_TABS: usize = 20;
pub const MAX_SNAPSHOT_LEAVES: usize = 8;
pub const MAX_SNAPSHOT_DEPTH: usize = 8;
pub const MAX_SNAPSHOT_TITLE_LEN: usize = 200;
pub const MAX_SNAPSHOT_URL_LEN: usize = 2048;

// --- Snapshots serializables del árbol BSP ---

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WorkspaceSnapshotNode {
    Leaf {
        url: String,
        title: String,
    },
    Split {
        direction: SplitDir,
        ratio: f32,
        first: Box<WorkspaceSnapshotNode>,
        second: Box<WorkspaceSnapshotNode>,
    },
}

pub fn normalize_snapshot_ratios(node: &mut WorkspaceSnapshotNode) {
    if let WorkspaceSnapshotNode::Split {
        ratio,
        first,
        second,
        ..
    } = node
    {
        *ratio = clamp_split_ratio(*ratio);
        normalize_snapshot_ratios(first);
        normalize_snapshot_ratios(second);
    }
}

pub fn validate_snapshot_node(node: &WorkspaceSnapshotNode) -> Result<usize, String> {
    fn visit(node: &WorkspaceSnapshotNode, depth: usize) -> Result<usize, String> {
        if depth > MAX_SNAPSHOT_DEPTH {
            return Err("Snapshot layout exceeds maximum nesting depth".to_string());
        }
        match node {
            WorkspaceSnapshotNode::Leaf { url, title } => {
                if url.len() > MAX_SNAPSHOT_URL_LEN {
                    return Err("Snapshot URL exceeds maximum length".to_string());
                }
                if !crate::security::is_allowed_snapshot_url(url) {
                    return Err("Snapshot contains a disallowed URL scheme".to_string());
                }
                if title.chars().count() > MAX_SNAPSHOT_TITLE_LEN {
                    return Err("Snapshot title exceeds maximum length".to_string());
                }
                Ok(1)
            }
            WorkspaceSnapshotNode::Split {
                ratio,
                first,
                second,
                ..
            } => {
                if !ratio.is_finite() {
                    return Err("Snapshot split ratio must be finite".to_string());
                }
                let left = visit(first, depth + 1)?;
                let right = visit(second, depth + 1)?;
                let total = left + right;
                if total > MAX_SNAPSHOT_LEAVES {
                    return Err(format!(
                        "Snapshot exceeds maximum pane limit ({MAX_SNAPSHOT_LEAVES})"
                    ));
                }
                Ok(total)
            }
        }
    }

    let count = visit(node, 0)?;
    if count == 0 {
        return Err("Snapshot must contain at least one pane".to_string());
    }
    Ok(count)
}

// --- Tipos del árbol BSP ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitDir {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TileNode {
    Leaf {
        tab_id: TabId,
    },
    Split {
        id: u64,
        direction: SplitDir,
        ratio: f32,
        first: Box<TileNode>,
        second: Box<TileNode>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileRect {
    pub tab_id: TabId,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplitDivider {
    pub split_id: u64,
    pub horizontal: bool,
    pub container: PhysRect,
    pub hit_rect: PhysRect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TilePreviewHit {
    pub target_tab_id: TabId,
    pub zone: DockZone,
    pub preview: PhysRect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneDropHit {
    Swap {
        target_tab_id: TabId,
        preview: PhysRect,
    },
    Split {
        target_tab_id: TabId,
        zone: DockZone,
        preview: PhysRect,
    },
}

pub fn zone_label(zone: DockZone, _language: &str) -> &'static str {
    match zone {
        DockZone::Left => "Left",
        DockZone::Right => "Right",
        DockZone::Top => "Top",
        DockZone::Bottom => "Bottom",
    }
}

pub fn detect_tile_zone(panel: PhysRect, px: i32, py: i32) -> Option<DockZone> {
    if panel.width == 0 || panel.height == 0 {
        return None;
    }
    let x2 = panel.x + panel.width as i32;
    let y2 = panel.y + panel.height as i32;
    if px < panel.x || px >= x2 || py < panel.y || py >= y2 {
        return None;
    }
    let rx = (px - panel.x) as f64 / panel.width as f64;
    let ry = (py - panel.y) as f64 / panel.height as f64;

    let mut best: Option<(f64, DockZone)> = None;
    let mut consider = |norm_dist: f64, zone: DockZone| {
        if best.map(|(d, _)| norm_dist < d).unwrap_or(true) {
            best = Some((norm_dist, zone));
        }
    };
    if rx <= 0.30 {
        consider(rx / 0.30, DockZone::Left);
    }
    if rx >= 0.70 {
        consider((1.0 - rx) / 0.30, DockZone::Right);
    }
    if ry <= 0.25 {
        consider(ry / 0.25, DockZone::Top);
    }
    if ry >= 0.75 {
        consider((1.0 - ry) / 0.25, DockZone::Bottom);
    }
    best.map(|(_, zone)| zone)
}

pub fn detect_tab_drop_zone(panel: PhysRect, px: i32, py: i32) -> Option<DockZone> {
    if panel.width == 0 || panel.height == 0 {
        return None;
    }
    let x2 = panel.x + panel.width as i32;
    let y2 = panel.y + panel.height as i32;
    if px < panel.x || px >= x2 || py < panel.y || py >= y2 {
        return None;
    }
    if let Some(zone) = detect_tile_zone(panel, px, py) {
        return Some(zone);
    }
    let rx = (px - panel.x) as f64 / panel.width as f64;
    let ry = (py - panel.y) as f64 / panel.height as f64;
    let d_left = rx;
    let d_right = 1.0 - rx;
    let d_top = ry;
    let d_bottom = 1.0 - ry;
    let min_d = d_left.min(d_right).min(d_top).min(d_bottom);
    Some(if min_d == d_left {
        DockZone::Left
    } else if min_d == d_right {
        DockZone::Right
    } else if min_d == d_top {
        DockZone::Top
    } else {
        DockZone::Bottom
    })
}

pub fn compute_zone_preview_rect(panel: PhysRect, zone: DockZone, gap: f64) -> PhysRect {
    let g = gap.max(0.0);
    let w = panel.width as f64;
    let h = panel.height as f64;
    match zone {
        DockZone::Left => {
            let avail = (w - g).max(0.0);
            let first_w = (avail * 0.5).floor();
            PhysRect {
                x: panel.x,
                y: panel.y,
                width: first_w.max(0.0).round() as u32,
                height: panel.height,
            }
        }
        DockZone::Right => {
            let avail = (w - g).max(0.0);
            let first_w = (avail * 0.5).floor();
            let second_w = (avail - first_w).max(0.0);
            PhysRect {
                x: (panel.x as f64 + first_w + g).round() as i32,
                y: panel.y,
                width: second_w.round() as u32,
                height: panel.height,
            }
        }
        DockZone::Top => {
            let avail = (h - g).max(0.0);
            let first_h = (avail * 0.5).floor();
            PhysRect {
                x: panel.x,
                y: panel.y,
                width: panel.width,
                height: first_h.max(0.0).round() as u32,
            }
        }
        DockZone::Bottom => {
            let avail = (h - g).max(0.0);
            let first_h = (avail * 0.5).floor();
            let second_h = (avail - first_h).max(0.0);
            PhysRect {
                x: panel.x,
                y: (panel.y as f64 + first_h + g).round() as i32,
                width: panel.width,
                height: second_h.round() as u32,
            }
        }
    }
}

pub fn clamp_split_ratio(ratio: f32) -> f32 {
    if !ratio.is_finite() {
        return DEFAULT_SPLIT_RATIO;
    }
    ratio.clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO)
}

impl TileNode {
    // --- Operaciones recursivas BSP ---

    pub fn leaf(tab_id: TabId) -> Self {
        Self::Leaf { tab_id }
    }

    #[cfg(test)]
    pub fn has_duplicate_tabs(&self) -> bool {
        let mut ids = Vec::new();
        self.visible_tabs(&mut ids);
        let total = ids.len();
        ids.sort_unstable();
        ids.dedup();
        ids.len() != total
    }

    pub fn contains_tab(&self, target: TabId) -> bool {
        match self {
            Self::Leaf { tab_id } => *tab_id == target,
            Self::Split { first, second, .. } => {
                first.contains_tab(target) || second.contains_tab(target)
            }
        }
    }

    pub fn visible_tabs(&self, out: &mut Vec<TabId>) {
        match self {
            Self::Leaf { tab_id } => out.push(*tab_id),
            Self::Split { first, second, .. } => {
                first.visible_tabs(out);
                second.visible_tabs(out);
            }
        }
    }

    pub fn axis_weight(&self, axis: SplitDir) -> usize {
        match self {
            Self::Split {
                direction,
                first,
                second,
                ..
            } if *direction == axis => first.axis_weight(axis) + second.axis_weight(axis),
            _ => 1,
        }
    }

    pub fn rebalance_axis_run(&mut self, axis: SplitDir) {
        if let Self::Split {
            direction,
            ratio,
            first,
            second,
            ..
        } = self
            && *direction == axis
        {
            first.rebalance_axis_run(axis);
            second.rebalance_axis_run(axis);
            let w1 = first.axis_weight(axis) as f32;
            let w2 = second.axis_weight(axis) as f32;
            *ratio = clamp_split_ratio(w1 / (w1 + w2));
        }
    }

    fn split_leaf_inner(
        &mut self,
        target: TabId,
        new_tab: TabId,
        split_id: u64,
        direction: SplitDir,
        ratio: f32,
        put_first: bool,
    ) -> (bool, bool) {
        match self {
            Self::Leaf { tab_id } if *tab_id == target => {
                let target_leaf = Box::new(Self::Leaf { tab_id: target });
                let new_leaf = Box::new(Self::Leaf { tab_id: new_tab });
                let (first, second) = if put_first {
                    (new_leaf, target_leaf)
                } else {
                    (target_leaf, new_leaf)
                };
                *self = Self::Split {
                    id: split_id,
                    direction,
                    ratio: clamp_split_ratio(ratio),
                    first,
                    second,
                };
                (true, true)
            }
            Self::Leaf { .. } => (false, false),
            Self::Split {
                direction: node_dir,
                first,
                second,
                ..
            } => {
                let left =
                    first.split_leaf_inner(target, new_tab, split_id, direction, ratio, put_first);
                let (changed, prop) = if left.0 {
                    left
                } else {
                    second.split_leaf_inner(target, new_tab, split_id, direction, ratio, put_first)
                };
                if !changed {
                    return (false, false);
                }
                if prop && *node_dir == direction {
                    self.rebalance_axis_run(direction);
                    (true, true)
                } else {
                    (true, false)
                }
            }
        }
    }

    pub fn split_leaf(
        &mut self,
        target: TabId,
        new_tab: TabId,
        split_id: u64,
        direction: SplitDir,
        ratio: f32,
    ) -> bool {
        self.split_leaf_inner(target, new_tab, split_id, direction, ratio, false)
            .0
    }

    pub fn split_leaf_in_zone(
        &mut self,
        target: TabId,
        new_tab: TabId,
        split_id: u64,
        zone: DockZone,
        ratio: f32,
    ) -> bool {
        let (direction, put_first) = match zone {
            DockZone::Left => (SplitDir::Horizontal, true),
            DockZone::Right => (SplitDir::Horizontal, false),
            DockZone::Top => (SplitDir::Vertical, true),
            DockZone::Bottom => (SplitDir::Vertical, false),
        };
        self.split_leaf_inner(target, new_tab, split_id, direction, ratio, put_first)
            .0
    }

    pub fn swap_leaves(&mut self, a: TabId, b: TabId) -> bool {
        if a == b || !self.contains_tab(a) || !self.contains_tab(b) {
            return false;
        }
        fn swap_inner(node: &mut TileNode, a: TabId, b: TabId) {
            match node {
                TileNode::Leaf { tab_id } => {
                    if *tab_id == a {
                        *tab_id = b;
                    } else if *tab_id == b {
                        *tab_id = a;
                    }
                }
                TileNode::Split { first, second, .. } => {
                    swap_inner(first, a, b);
                    swap_inner(second, a, b);
                }
            }
        }
        swap_inner(self, a, b);
        true
    }

    fn remove_leaf_inner(self, target: TabId) -> (Option<Self>, Option<SplitDir>) {
        match self {
            Self::Leaf { tab_id } => {
                if tab_id == target {
                    (None, None)
                } else {
                    (Some(self), None)
                }
            }
            Self::Split {
                id,
                direction,
                ratio,
                first,
                second,
            } => {
                if let Self::Leaf { tab_id } = *first
                    && tab_id == target
                {
                    return (Some(*second), Some(direction));
                }
                if let Self::Leaf { tab_id } = *second
                    && tab_id == target
                {
                    return (Some(*first), Some(direction));
                }
                let (next_first, dir_first) = first.remove_leaf_inner(target);
                let Some(next_first) = next_first else {
                    return (None, None);
                };
                let (next_second, dir_second) = second.remove_leaf_inner(target);
                let Some(next_second) = next_second else {
                    return (None, None);
                };
                let mut node = Self::Split {
                    id,
                    direction,
                    ratio,
                    first: Box::new(next_first),
                    second: Box::new(next_second),
                };
                let removed_dir = dir_first.or(dir_second);
                if removed_dir == Some(direction) {
                    node.rebalance_axis_run(direction);
                    (Some(node), Some(direction))
                } else {
                    (Some(node), None)
                }
            }
        }
    }

    pub fn remove_leaf_rebalanced(self, target: TabId) -> Option<Self> {
        self.remove_leaf_inner(target).0
    }

    #[cfg(test)]
    pub fn remove_leaf(self, target: TabId) -> Option<Self> {
        match self {
            Self::Leaf { tab_id } => {
                if tab_id == target {
                    None
                } else {
                    Some(self)
                }
            }
            Self::Split {
                id,
                direction,
                ratio,
                first,
                second,
            } => {
                if let Self::Leaf { tab_id } = *first
                    && tab_id == target
                {
                    return Some(*second);
                }
                if let Self::Leaf { tab_id } = *second
                    && tab_id == target
                {
                    return Some(*first);
                }
                let next_first = first.remove_leaf(target)?;
                let next_second = second.remove_leaf(target)?;
                Some(Self::Split {
                    id,
                    direction,
                    ratio,
                    first: Box::new(next_first),
                    second: Box::new(next_second),
                })
            }
        }
    }

    pub fn set_split_ratio(&mut self, split_id: u64, ratio: f32) -> bool {
        match self {
            Self::Leaf { .. } => false,
            Self::Split {
                id,
                ratio: current,
                first,
                second,
                ..
            } => {
                if *id == split_id {
                    *current = clamp_split_ratio(ratio);
                    return true;
                }
                first.set_split_ratio(split_id, ratio) || second.set_split_ratio(split_id, ratio)
            }
        }
    }

    pub fn compute_rects(
        &self,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        gap: f64,
        out: &mut Vec<TileRect>,
    ) {
        match self {
            Self::Leaf { tab_id } => {
                out.push(TileRect {
                    tab_id: *tab_id,
                    x,
                    y,
                    width: width.max(0.0),
                    height: height.max(0.0),
                });
            }
            Self::Split {
                direction,
                ratio,
                first,
                second,
                ..
            } => {
                let r = clamp_split_ratio(*ratio) as f64;
                let g = gap.max(0.0);
                match direction {
                    SplitDir::Horizontal => {
                        let avail = (width - g).max(0.0);
                        let first_w = (avail * r).floor();
                        let second_w = (avail - first_w).max(0.0);
                        first.compute_rects(x, y, first_w, height, gap, out);
                        second.compute_rects(x + first_w + g, y, second_w, height, gap, out);
                    }
                    SplitDir::Vertical => {
                        let avail = (height - g).max(0.0);
                        let first_h = (avail * r).floor();
                        let second_h = (avail - first_h).max(0.0);
                        first.compute_rects(x, y, width, first_h, gap, out);
                        second.compute_rects(x, y + first_h + g, width, second_h, gap, out);
                    }
                }
            }
        }
    }

    pub fn compute_dividers(
        &self,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        gap: f64,
        out: &mut Vec<SplitDivider>,
    ) {
        if let Self::Split {
            id,
            direction,
            ratio,
            first,
            second,
        } = self
        {
            let r = clamp_split_ratio(*ratio) as f64;
            let g = gap.max(0.0);
            let container = PhysRect {
                x: x.round() as i32,
                y: y.round() as i32,
                width: width.max(0.0).round() as u32,
                height: height.max(0.0).round() as u32,
            };
            match direction {
                SplitDir::Horizontal => {
                    let avail = (width - g).max(0.0);
                    let first_w = (avail * r).floor();
                    let second_w = (avail - first_w).max(0.0);
                    let hit_w = g.max(6.0);
                    let hit_x = (x + first_w + (g - hit_w) * 0.5).max(x);
                    let hit_rect = PhysRect {
                        x: hit_x.round() as i32,
                        y: y.round() as i32,
                        width: hit_w.round() as u32,
                        height: height.max(0.0).round() as u32,
                    };
                    out.push(SplitDivider {
                        split_id: *id,
                        horizontal: true,
                        container,
                        hit_rect,
                    });
                    first.compute_dividers(x, y, first_w, height, gap, out);
                    second.compute_dividers(x + first_w + g, y, second_w, height, gap, out);
                }
                SplitDir::Vertical => {
                    let avail = (height - g).max(0.0);
                    let first_h = (avail * r).floor();
                    let second_h = (avail - first_h).max(0.0);
                    let hit_h = g.max(6.0);
                    let hit_y = (y + first_h + (g - hit_h) * 0.5).max(y);
                    let hit_rect = PhysRect {
                        x: x.round() as i32,
                        y: hit_y.round() as i32,
                        width: width.max(0.0).round() as u32,
                        height: hit_h.round() as u32,
                    };
                    out.push(SplitDivider {
                        split_id: *id,
                        horizontal: false,
                        container,
                        hit_rect,
                    });
                    first.compute_dividers(x, y, width, first_h, gap, out);
                    second.compute_dividers(x, y + first_h + g, width, second_h, gap, out);
                }
            }
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        match self {
            Self::Leaf { tab_id } => serde_json::json!({
                "kind": "leaf",
                "tab_id": tab_id,
            }),
            Self::Split {
                id,
                direction,
                ratio,
                first,
                second,
            } => serde_json::json!({
                "kind": "split",
                "id": id,
                "direction": direction,
                "ratio": ratio,
                "first": first.to_json(),
                "second": second.to_json(),
            }),
        }
    }
}

// --- Pila LIFO de pestañas cerradas ---

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedTabEntry {
    pub title: String,
    pub url: String,
}

#[derive(Debug, Default)]
pub struct ClosedTabStack {
    entries: VecDeque<ClosedTabEntry>,
}

impl ClosedTabStack {
    pub fn push(&mut self, entry: ClosedTabEntry) {
        if self.entries.len() >= MAX_CLOSED_TABS {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
    }

    pub fn pop(&mut self) -> Option<ClosedTabEntry> {
        self.entries.pop_back()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

// --- Tab y TabManager ---

pub struct Tab {
    pub id: TabId,
    pub title: String,
    pub url: String,
    pub favicon: String,
    pub is_transparent: bool,
    pub is_playing_audio: bool,
    pub is_muted: bool,
    pub pinned: bool,
    pub hibernated: bool,
    pub last_active_at: std::time::Instant,
    pub zoom_factor: f64,
    pub webview: Option<WebView>,
}

pub fn is_internal_url_for_hibernate(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("app://")
        || lower.starts_with("http://app.localhost")
        || lower.starts_with("https://app.localhost")
        || lower.starts_with("about:")
}

pub fn auto_hibernate_threshold(
    eco_mode: bool,
    auto_hibernate_minutes: u32,
) -> std::time::Duration {
    if eco_mode {
        std::time::Duration::from_secs(3 * 60)
    } else {
        std::time::Duration::from_secs(u64::from(auto_hibernate_minutes.max(1)) * 60)
    }
}

pub fn is_tab_hibernate_eligible(
    is_active: bool,
    is_tiled: bool,
    url: &str,
    is_playing_audio: bool,
    hibernated: bool,
    has_webview: bool,
) -> bool {
    !is_active
        && !is_tiled
        && !is_internal_url_for_hibernate(url)
        && !is_playing_audio
        && !hibernated
        && has_webview
}

pub fn is_tab_auto_hibernate_due(
    last_active_at: std::time::Instant,
    now: std::time::Instant,
    eco_mode: bool,
    auto_hibernate_minutes: u32,
) -> bool {
    now.saturating_duration_since(last_active_at)
        >= auto_hibernate_threshold(eco_mode, auto_hibernate_minutes)
}

pub fn strip_navito_prefix(title: &str) -> String {
    let trimmed = title.trim();
    const PREFIXES: [&str; 3] = ["navito - ", "navito – ", "navito — "];
    for prefix in PREFIXES {
        if trimmed
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
        {
            let cleaned = trimmed[prefix.len()..].trim();
            if !cleaned.is_empty() {
                return cleaned.to_string();
            }
        }
    }
    trimmed.to_string()
}

pub const TILE_HEADER_HEIGHT: f64 = 24.0;

pub struct TabManager {
    tabs: HashMap<TabId, Tab>,
    order: Vec<TabId>,
    active_id: Option<TabId>,
    tile_root: Option<TileNode>,
    saved_tile_root: Option<TileNode>,
    tile_gap: f64,
    dpi_scale: f64,
    closed_tabs: ClosedTabStack,
    next_id: TabId,
    next_split_id: u64,
}

impl Default for TabManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrossWindowTransferOutcome {
    pub transferred_tab_id: TabId,
    pub close_source_window: bool,
    pub target_tab_ids: Vec<TabId>,
}

#[cfg(test)]
pub fn transfer_tab_between_managers(
    source: &mut TabManager,
    source_tab_id: TabId,
    target: &mut TabManager,
    insert_index: Option<usize>,
    target_bounds: Rect,
) -> Option<CrossWindowTransferOutcome> {
    let pos = source.order.iter().position(|&id| id == source_tab_id)?;
    let source_tab = source.tabs.remove(&source_tab_id)?;
    source.order.remove(pos);

    let next_root = source
        .tile_root
        .take()
        .and_then(|root| root.remove_leaf_rebalanced(source_tab_id));
    source.tile_root = next_root;
    let next_saved = source
        .saved_tile_root
        .take()
        .and_then(|root| root.remove_leaf_rebalanced(source_tab_id));
    source.saved_tile_root = match next_saved {
        Some(node @ TileNode::Split { .. }) => Some(node),
        _ => None,
    };
    if let Some(wv) = source_tab.webview.as_ref() {
        let _ = wv.set_visible(false);
    }
    let url = source_tab.url.clone();
    let title = source_tab.title.clone();
    let favicon = source_tab.favicon.clone();
    let is_transparent = source_tab.is_transparent;
    let zoom_factor = source_tab.zoom_factor;
    drop(source_tab);

    let close_source_window = source.order.is_empty();
    if close_source_window {
        source.active_id = None;
        source.tile_root = None;
        source.saved_tile_root = None;
    } else if source.active_id == Some(source_tab_id) {
        let next_idx = if pos == 0 {
            0
        } else {
            (pos - 1).min(source.order.len() - 1)
        };
        let fallback = source.order[next_idx];
        source.active_id = Some(fallback);
        if source.tile_root.is_none() {
            source.tile_root = Some(TileNode::leaf(fallback));
        }
    }

    let mut new_id = target.allocate_id();
    while target.tabs.contains_key(&new_id) {
        new_id = target.allocate_id();
    }
    let new_tab = Tab {
        id: new_id,
        title,
        url,
        favicon,
        is_transparent,
        is_playing_audio: false,
        is_muted: false,
        pinned: false,
        hibernated: false,
        last_active_at: std::time::Instant::now(),
        zoom_factor,
        webview: None,
    };
    target.insert_and_activate(new_tab, target_bounds);
    if let Some(idx) = insert_index {
        target.reorder_tab(new_id, idx);
    }

    Some(CrossWindowTransferOutcome {
        transferred_tab_id: new_id,
        close_source_window,
        target_tab_ids: target.order.clone(),
    })
}

impl TabManager {
    // --- Inicialización y ciclo de vida ---

    pub fn new() -> Self {
        Self {
            tabs: HashMap::new(),
            order: Vec::new(),
            active_id: None,
            tile_root: None,
            saved_tile_root: None,
            tile_gap: 0.0,
            dpi_scale: 1.0,
            closed_tabs: ClosedTabStack::default(),
            next_id: 1,
            next_split_id: 1,
        }
    }

    pub fn set_dpi_scale(&mut self, scale: f64) {
        self.dpi_scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
    }

    pub fn tile_header_px(&self, pane_count: usize) -> f64 {
        if pane_count > 1 {
            (TILE_HEADER_HEIGHT * self.dpi_scale).round()
        } else {
            0.0
        }
    }

    pub fn effective_tile_gap(&self) -> f64 {
        let Some(root) = self.tile_root.as_ref() else {
            return 0.0;
        };
        let mut visible = Vec::new();
        root.visible_tabs(&mut visible);
        let has_opaque_web = visible.into_iter().any(|id| {
            self.tabs
                .get(&id)
                .map(|tab| !tab.is_transparent)
                .unwrap_or(false)
        });
        if has_opaque_web { 0.0 } else { self.tile_gap }
    }

    pub fn set_tile_gap(&mut self, gap_px: f64) {
        self.tile_gap = gap_px.clamp(0.0, 16.0);
    }

    pub fn reorder_tab(&mut self, tab_id: TabId, new_index: usize) -> bool {
        let Some(old_pos) = self.order.iter().position(|&id| id == tab_id) else {
            return false;
        };
        let is_pinned = self.tabs.get(&tab_id).map(|t| t.pinned).unwrap_or(false);
        let pinned_count = self
            .order
            .iter()
            .filter(|id| self.tabs.get(id).map(|t| t.pinned).unwrap_or(false))
            .count();
        let (min_idx, max_idx) = if is_pinned {
            (0, pinned_count.saturating_sub(1))
        } else {
            (pinned_count, self.order.len().saturating_sub(1))
        };
        let target = new_index.clamp(min_idx, max_idx);
        if old_pos == target {
            return false;
        }
        let item = self.order.remove(old_pos);
        self.order.insert(target, item);
        true
    }

    pub fn toggle_pin(&mut self, tab_id: TabId) -> bool {
        let Some(tab) = self.tabs.get_mut(&tab_id) else {
            return false;
        };
        tab.pinned = !tab.pinned;
        self.regroup_pinned();
        true
    }

    pub fn set_pinned(&mut self, tab_id: TabId, pinned: bool) {
        if let Some(tab) = self.tabs.get_mut(&tab_id) {
            tab.pinned = pinned;
            self.regroup_pinned();
        }
    }

    pub fn is_tab_pinned(&self, tab_id: TabId) -> bool {
        self.tabs.get(&tab_id).map(|t| t.pinned).unwrap_or(false)
    }

    fn regroup_pinned(&mut self) {
        let mut pinned_ids = Vec::new();
        let mut regular_ids = Vec::new();
        for &id in &self.order {
            if self.tabs.get(&id).map(|t| t.pinned).unwrap_or(false) {
                pinned_ids.push(id);
            } else {
                regular_ids.push(id);
            }
        }
        pinned_ids.extend(regular_ids);
        self.order = pinned_ids;
    }

    pub fn attach_tab_to_panel_zone(
        &mut self,
        tab_id: TabId,
        target_tab_id: TabId,
        zone: DockZone,
        area: (f64, f64, f64, f64),
    ) -> bool {
        if tab_id == target_tab_id
            || !self.tabs.contains_key(&tab_id)
            || !self.tabs.contains_key(&target_tab_id)
        {
            return false;
        }
        let split_id = self.allocate_split_id();
        let (direction, put_first) = match zone {
            DockZone::Left => (SplitDir::Horizontal, true),
            DockZone::Right => (SplitDir::Horizontal, false),
            DockZone::Top => (SplitDir::Vertical, true),
            DockZone::Bottom => (SplitDir::Vertical, false),
        };
        let mut existing = self.tile_root.take();
        while let Some(root) = existing {
            if root.contains_tab(tab_id) {
                existing = root.remove_leaf_rebalanced(tab_id);
            } else {
                existing = Some(root);
                break;
            }
        }
        match existing {
            Some(mut base) => {
                if base.split_leaf_in_zone(
                    target_tab_id,
                    tab_id,
                    split_id,
                    zone,
                    DEFAULT_SPLIT_RATIO,
                ) {
                    self.tile_root = Some(base);
                } else {
                    let leaf = Box::new(TileNode::leaf(tab_id));
                    let other = Box::new(base);
                    let (first, second) = if put_first {
                        (leaf, other)
                    } else {
                        (other, leaf)
                    };
                    let mut wrapped = TileNode::Split {
                        id: split_id,
                        direction,
                        ratio: DEFAULT_SPLIT_RATIO,
                        first,
                        second,
                    };
                    wrapped.rebalance_axis_run(direction);
                    self.tile_root = Some(wrapped);
                }
            }
            None => {
                let leaf = Box::new(TileNode::leaf(tab_id));
                let partner = Box::new(TileNode::leaf(target_tab_id));
                let (first, second) = if put_first {
                    (leaf, partner)
                } else {
                    (partner, leaf)
                };
                self.tile_root = Some(TileNode::Split {
                    id: split_id,
                    direction,
                    ratio: DEFAULT_SPLIT_RATIO,
                    first,
                    second,
                });
            }
        }
        self.active_id = Some(tab_id);
        self.resize_layout(area.0, area.1, area.2, area.3);
        self.focus_active();
        true
    }

    pub fn swap_tiled_panes(
        &mut self,
        source_tab_id: TabId,
        target_tab_id: TabId,
        area: (f64, f64, f64, f64),
    ) -> bool {
        if source_tab_id == target_tab_id {
            return false;
        }
        let Some(root) = self.tile_root.as_mut() else {
            return false;
        };
        if !root.swap_leaves(source_tab_id, target_tab_id) {
            return false;
        }
        self.active_id = Some(source_tab_id);
        self.resize_layout(area.0, area.1, area.2, area.3);
        self.focus_active();
        true
    }

    pub fn preview_pane_drop_hit(
        &self,
        area: PhysRect,
        px: i32,
        py: i32,
        source_tab_id: TabId,
    ) -> Option<PaneDropHit> {
        let rects = self.raw_visible_pane_rects(area);
        if rects.len() <= 1 {
            return None;
        }
        for (tab_id, rect) in rects {
            if tab_id == source_tab_id {
                continue;
            }
            let x2 = rect.x + rect.width as i32;
            let y2 = rect.y + rect.height as i32;
            if px < rect.x || px >= x2 || py < rect.y || py >= y2 {
                continue;
            }
            if let Some(zone) = detect_tile_zone(rect, px, py) {
                let preview = compute_zone_preview_rect(rect, zone, self.effective_tile_gap());
                return Some(PaneDropHit::Split {
                    target_tab_id: tab_id,
                    zone,
                    preview,
                });
            }
            return Some(PaneDropHit::Swap {
                target_tab_id: tab_id,
                preview: rect,
            });
        }
        None
    }

    pub fn partner_tab_id(&self, tab_id: TabId) -> Option<TabId> {
        self.order.iter().copied().find(|&id| id != tab_id)
    }

    pub fn preview_tile_hit(
        &self,
        area: PhysRect,
        px: i32,
        py: i32,
        dragged_tab_id: Option<TabId>,
    ) -> Option<TilePreviewHit> {
        let rects = self.visible_tab_rects(area);
        let rect_count = rects.len();
        let skip_dragged = rect_count > 1;
        for (tab_id, rect) in rects {
            if skip_dragged && Some(tab_id) == dragged_tab_id {
                continue;
            }
            if rect_count == 1 && Some(tab_id) == dragged_tab_id && self.len() <= 1 {
                continue;
            }
            if let Some(zone) = detect_tab_drop_zone(rect, px, py) {
                let preview = compute_zone_preview_rect(rect, zone, self.effective_tile_gap());
                return Some(TilePreviewHit {
                    target_tab_id: tab_id,
                    zone,
                    preview,
                });
            }
        }
        None
    }

    pub fn set_active_if_visible(&mut self, tab_id: TabId) -> bool {
        if self.active_id == Some(tab_id) {
            return false;
        }
        let visible = self
            .tile_root
            .as_ref()
            .map(|r| r.contains_tab(tab_id))
            .unwrap_or(false);
        if visible {
            let now = std::time::Instant::now();
            if let Some(prev_id) = self.active_id
                && let Some(prev) = self.tabs.get_mut(&prev_id)
            {
                prev.last_active_at = now;
            }
            if let Some(next) = self.tabs.get_mut(&tab_id) {
                next.last_active_at = now;
            }
            self.active_id = Some(tab_id);
            return true;
        }
        false
    }

    pub fn attach_tab_to_zone(
        &mut self,
        tab_id: TabId,
        zone: crate::ipc::DockZone,
        area: (f64, f64, f64, f64),
    ) -> bool {
        if !self.tabs.contains_key(&tab_id) {
            return false;
        }
        let (direction, put_first) = match zone {
            crate::ipc::DockZone::Left => (SplitDir::Horizontal, true),
            crate::ipc::DockZone::Right => (SplitDir::Horizontal, false),
            crate::ipc::DockZone::Top => (SplitDir::Vertical, true),
            crate::ipc::DockZone::Bottom => (SplitDir::Vertical, false),
        };
        let split_id = self.allocate_split_id();
        let existing = self
            .tile_root
            .take()
            .and_then(|root| root.remove_leaf_rebalanced(tab_id));
        match existing {
            Some(base) => {
                let leaf = Box::new(TileNode::leaf(tab_id));
                let other = Box::new(base);
                let (first, second) = if put_first {
                    (leaf, other)
                } else {
                    (other, leaf)
                };
                let mut wrapped = TileNode::Split {
                    id: split_id,
                    direction,
                    ratio: DEFAULT_SPLIT_RATIO,
                    first,
                    second,
                };
                wrapped.rebalance_axis_run(direction);
                self.tile_root = Some(wrapped);
            }
            None => {
                self.tile_root = Some(TileNode::leaf(tab_id));
            }
        }
        self.active_id = Some(tab_id);
        self.resize_layout(area.0, area.1, area.2, area.3);
        self.focus_active();
        true
    }

    pub fn build_grid_2x2(&mut self, area: (f64, f64, f64, f64)) -> bool {
        let ids: Vec<TabId> = self.order.iter().copied().take(4).collect();
        if ids.is_empty() {
            return false;
        }
        let root = match ids.len() {
            1 => TileNode::leaf(ids[0]),
            2 => TileNode::Split {
                id: self.allocate_split_id(),
                direction: SplitDir::Horizontal,
                ratio: 0.5,
                first: Box::new(TileNode::leaf(ids[0])),
                second: Box::new(TileNode::leaf(ids[1])),
            },
            3 => TileNode::Split {
                id: self.allocate_split_id(),
                direction: SplitDir::Horizontal,
                ratio: 0.5,
                first: Box::new(TileNode::leaf(ids[0])),
                second: Box::new(TileNode::Split {
                    id: self.allocate_split_id(),
                    direction: SplitDir::Vertical,
                    ratio: 0.5,
                    first: Box::new(TileNode::leaf(ids[1])),
                    second: Box::new(TileNode::leaf(ids[2])),
                }),
            },
            _ => TileNode::Split {
                id: self.allocate_split_id(),
                direction: SplitDir::Vertical,
                ratio: 0.5,
                first: Box::new(TileNode::Split {
                    id: self.allocate_split_id(),
                    direction: SplitDir::Horizontal,
                    ratio: 0.5,
                    first: Box::new(TileNode::leaf(ids[0])),
                    second: Box::new(TileNode::leaf(ids[1])),
                }),
                second: Box::new(TileNode::Split {
                    id: self.allocate_split_id(),
                    direction: SplitDir::Horizontal,
                    ratio: 0.5,
                    first: Box::new(TileNode::leaf(ids[2])),
                    second: Box::new(TileNode::leaf(ids[3])),
                }),
            },
        };
        self.tile_root = Some(root);
        self.saved_tile_root = None;
        self.resize_layout(area.0, area.1, area.2, area.3);
        self.focus_active();
        true
    }

    pub fn allocate_id(&mut self) -> TabId {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn allocate_split_id(&mut self) -> u64 {
        let id = self.next_split_id;
        self.next_split_id += 1;
        id
    }

    pub fn capture_workspace_snapshot(&self) -> Result<(WorkspaceSnapshotNode, usize), String> {
        let build_leaf = |tab_id: TabId| -> Result<WorkspaceSnapshotNode, String> {
            let tab = self
                .tabs
                .get(&tab_id)
                .ok_or_else(|| "Snapshot references a missing tab".to_string())?;
            let safe_url = if crate::security::is_allowed_snapshot_url(&tab.url) {
                tab.url.clone()
            } else {
                "app://newtab".to_string()
            };
            let safe_title: String = tab
                .title
                .chars()
                .filter(|c| !c.is_control())
                .take(MAX_SNAPSHOT_TITLE_LEN)
                .collect();
            Ok(WorkspaceSnapshotNode::Leaf {
                url: safe_url,
                title: safe_title,
            })
        };

        let capture_node = |root: &TileNode| -> Result<WorkspaceSnapshotNode, String> {
            fn walk(
                node: &TileNode,
                build_leaf: &impl Fn(TabId) -> Result<WorkspaceSnapshotNode, String>,
            ) -> Result<WorkspaceSnapshotNode, String> {
                match node {
                    TileNode::Leaf { tab_id } => build_leaf(*tab_id),
                    TileNode::Split {
                        direction,
                        ratio,
                        first,
                        second,
                        ..
                    } => Ok(WorkspaceSnapshotNode::Split {
                        direction: *direction,
                        ratio: clamp_split_ratio(*ratio),
                        first: Box::new(walk(first, build_leaf)?),
                        second: Box::new(walk(second, build_leaf)?),
                    }),
                }
            }
            walk(root, &build_leaf)
        };

        let mut snapshot = if let Some(root) = self.tile_root.as_ref() {
            capture_node(root)?
        } else if let Some(active_id) = self.active_id {
            build_leaf(active_id)?
        } else {
            return Err("No active tab available to snapshot".to_string());
        };
        normalize_snapshot_ratios(&mut snapshot);
        let leaf_count = validate_snapshot_node(&snapshot)?;
        Ok((snapshot, leaf_count))
    }

    pub fn insert_tab_for_restore(&mut self, mut tab: Tab) -> TabId {
        let id = tab.id;
        tab.last_active_at = std::time::Instant::now();
        if let Some(wv) = tab.webview.as_ref() {
            let _ = wv.set_visible(false);
        }
        self.order.push(id);
        self.tabs.insert(id, tab);
        id
    }

    pub fn replace_tile_root(&mut self, root: TileNode, active_id: TabId, area: (f64, f64, f64, f64)) {
        self.saved_tile_root = None;
        self.tile_root = Some(root);
        self.active_id = Some(active_id);
        self.resize_layout(area.0, area.1, area.2, area.3);
        self.focus_active();
    }

    pub fn insert_and_activate(&mut self, mut tab: Tab, bounds: Rect) -> TabId {
        let now = std::time::Instant::now();
        let id = tab.id;
        tab.last_active_at = now;

        let pos = bounds.position.to_physical::<i32>(1.0);
        let sz = bounds.size.to_physical::<u32>(1.0);
        let valid_bounds = sz.width > 0 && sz.height > 0;

        if let Some(wv) = tab.webview.as_ref() {
            if valid_bounds {
                apply_webview_bounds_sync(
                    wv,
                    crate::settings::PhysRect {
                        x: pos.x,
                        y: pos.y,
                        width: sz.width.max(1),
                        height: sz.height.max(1),
                    },
                );
            }
            let _ = wv.set_visible(true);
            resume_webview(wv);
            apply_tab_surface(wv, tab.is_transparent);
            sync_webview_position(wv);
        }

        let is_tiled = matches!(self.tile_root, Some(TileNode::Split { .. }));
        if is_tiled {
            if let Some(root) = self.tile_root.take() {
                let mut visible_ids = Vec::new();
                root.visible_tabs(&mut visible_ids);
                for vis_id in visible_ids {
                    if vis_id != id
                        && let Some(prev) = self.tabs.get_mut(&vis_id)
                    {
                        prev.last_active_at = now;
                        if let Some(wv) = prev.webview.as_ref() {
                            let _ = wv.set_visible(false);
                        }
                    }
                }
                self.saved_tile_root = Some(root);
            }
            self.tile_root = Some(TileNode::leaf(id));
        } else {
            if let Some(prev_id) = self.active_id
                && prev_id != id
                && let Some(prev) = self.tabs.get_mut(&prev_id)
            {
                prev.last_active_at = now;
                if let Some(wv) = prev.webview.as_ref() {
                    let _ = wv.set_visible(false);
                }
            }
            self.tile_root = Some(TileNode::leaf(id));
        }

        let new_url = tab.url.clone();
        self.order.push(id);
        self.tabs.insert(id, tab);
        self.active_id = Some(id);

        if valid_bounds
            && new_url != "app://newtab"
            && let Some(wv) = self.tabs.get(&id).and_then(|t| t.webview.as_ref())
        {
            let _ = crate::browser::focus_webview_safe(wv);
        }
        id
    }

    pub fn insert_lazy_background(&mut self, id: TabId, raw_url: &str) -> TabId {
        let canonical = canonical_url(raw_url);
        let is_transparent = is_transparent_url(&canonical);
        let title = if canonical == "app://newtab" {
            "New Tab".to_string()
        } else if canonical == "app://settings" {
            "Settings".to_string()
        } else if canonical == "app://downloads" {
            "Downloads".to_string()
        } else {
            canonical.clone()
        };
        let tab = Tab {
            id,
            title,
            url: canonical,
            favicon: String::new(),
            is_transparent,
            pinned: false,
            hibernated: false,
            last_active_at: std::time::Instant::now(),
            is_playing_audio: false,
            is_muted: false,
            zoom_factor: 1.0,
            webview: None,
        };
        self.order.push(id);
        self.tabs.insert(id, tab);
        id
    }

    pub fn untile_tab(&mut self, id: TabId, area: (f64, f64, f64, f64)) -> bool {
        let Some(root) = self.tile_root.take() else {
            return false;
        };
        if !matches!(root, TileNode::Split { .. }) || !root.contains_tab(id) {
            self.tile_root = Some(root);
            return false;
        }
        let now = std::time::Instant::now();
        let mut prev_visible = Vec::new();
        root.visible_tabs(&mut prev_visible);
        for vis_id in prev_visible {
            if vis_id != id
                && let Some(tab) = self.tabs.get_mut(&vis_id)
            {
                tab.last_active_at = now;
                if let Some(wv) = tab.webview.as_ref() {
                    let _ = wv.set_visible(false);
                }
            }
        }
        if let Some(active) = self.tabs.get_mut(&id) {
            active.last_active_at = now;
        }
        let remaining = root.remove_leaf_rebalanced(id);
        self.saved_tile_root = match remaining {
            Some(node @ TileNode::Split { .. }) => Some(node),
            _ => None,
        };
        self.tile_root = Some(TileNode::leaf(id));
        self.active_id = Some(id);
        self.resize_layout(area.0, area.1, area.2, area.3);
        self.focus_active();
        true
    }

    pub fn split_active(
        &mut self,
        tab: Tab,
        direction: SplitDir,
        area: (f64, f64, f64, f64),
    ) -> TabId {
        let new_id = tab.id;
        let split_id = self.allocate_split_id();
        let active_id = self.active_id;

        self.order.push(new_id);
        self.tabs.insert(new_id, tab);

        match (active_id, self.tile_root.as_mut()) {
            (Some(target_id), Some(root)) => {
                if !root.split_leaf(target_id, new_id, split_id, direction, DEFAULT_SPLIT_RATIO) {
                    self.tile_root = Some(TileNode::Split {
                        id: split_id,
                        direction,
                        ratio: DEFAULT_SPLIT_RATIO,
                        first: Box::new(TileNode::leaf(target_id)),
                        second: Box::new(TileNode::leaf(new_id)),
                    });
                }
            }
            _ => {
                self.tile_root = Some(TileNode::leaf(new_id));
            }
        }

        self.active_id = Some(new_id);
        self.saved_tile_root = None;
        self.resize_layout(area.0, area.1, area.2, area.3);
        self.focus_active();
        new_id
    }

    pub fn set_split_ratio(
        &mut self,
        split_id: u64,
        ratio: f32,
        area: (f64, f64, f64, f64),
    ) -> bool {
        let changed = self
            .tile_root
            .as_mut()
            .map(|root| root.set_split_ratio(split_id, ratio))
            .unwrap_or(false);
        if changed {
            self.resize_layout(area.0, area.1, area.2, area.3);
        }
        changed
    }

    pub fn exit_split(&mut self, area: (f64, f64, f64, f64)) {
        self.saved_tile_root = None;
        let Some(active_id) = self.active_id else {
            self.tile_root = None;
            return;
        };
        self.tile_root = Some(TileNode::leaf(active_id));
        self.resize_layout(area.0, area.1, area.2, area.3);
        self.focus_active();
    }

    pub fn switch_to(&mut self, id: TabId, bounds: Rect) -> Option<TabId> {
        if !self.tabs.contains_key(&id) {
            return None;
        }
        let now = std::time::Instant::now();
        if self.active_id == Some(id) {
            if let Some(target) = self.tabs.get_mut(&id) {
                target.last_active_at = now;
                if let Some(wv) = target.webview.as_ref() {
                    let _ = wv.focus();
                }
            }
            return Some(id);
        }

        let already_visible = self
            .tile_root
            .as_ref()
            .map(|root| root.contains_tab(id))
            .unwrap_or(false);

        if already_visible {
            if let Some(prev_id) = self.active_id
                && let Some(prev) = self.tabs.get_mut(&prev_id)
            {
                prev.last_active_at = now;
            }
            self.active_id = Some(id);
            if let Some(target) = self.tabs.get_mut(&id) {
                target.last_active_at = now;
                if let Some(wv) = target.webview.as_ref() {
                    let _ = wv.focus();
                }
            }
            return Some(id);
        }

        let in_saved_group = self
            .saved_tile_root
            .as_ref()
            .map(|root| root.contains_tab(id))
            .unwrap_or(false);
        if in_saved_group {
            if let Some(prev_root) = self.tile_root.take() {
                let mut prev_visible = Vec::new();
                prev_root.visible_tabs(&mut prev_visible);
                for vis_id in prev_visible {
                    if let Some(tab) = self.tabs.get_mut(&vis_id) {
                        tab.last_active_at = now;
                        if let Some(wv) = tab.webview.as_ref() {
                            let _ = wv.set_visible(false);
                        }
                    }
                }
            }
            self.tile_root = self.saved_tile_root.take();
            if let Some(target) = self.tabs.get_mut(&id) {
                target.last_active_at = now;
            }
            self.active_id = Some(id);
            let pos = bounds.position.to_physical::<i32>(1.0);
            let sz = bounds.size.to_physical::<u32>(1.0);
            self.resize_layout(
                pos.x as f64,
                pos.y as f64,
                sz.width as f64,
                sz.height as f64,
            );
            self.focus_active();
            return Some(id);
        }

        if matches!(self.tile_root, Some(TileNode::Split { .. })) {
            if let Some(root) = self.tile_root.take() {
                let mut prev_visible = Vec::new();
                root.visible_tabs(&mut prev_visible);
                for vis_id in prev_visible {
                    if vis_id != id
                        && let Some(tab) = self.tabs.get_mut(&vis_id)
                    {
                        tab.last_active_at = now;
                        if let Some(wv) = tab.webview.as_ref() {
                            let _ = wv.set_visible(false);
                        }
                    }
                }
                self.saved_tile_root = Some(root);
            }
        } else {
            let mut prev_visible = Vec::new();
            if let Some(root) = self.tile_root.as_ref() {
                root.visible_tabs(&mut prev_visible);
            }
            for vis_id in prev_visible {
                if vis_id != id
                    && let Some(tab) = self.tabs.get_mut(&vis_id)
                {
                    tab.last_active_at = now;
                    if let Some(wv) = tab.webview.as_ref() {
                        let _ = wv.set_visible(false);
                    }
                }
            }
        }
        self.tile_root = Some(TileNode::leaf(id));
        if let Some(target) = self.tabs.get_mut(&id) {
            target.last_active_at = now;
            if let Some(wv) = target.webview.as_ref() {
                let pos = bounds.position.to_physical::<i32>(1.0);
                let sz = bounds.size.to_physical::<u32>(1.0);
                apply_webview_bounds_sync(
                    wv,
                    crate::settings::PhysRect {
                        x: pos.x,
                        y: pos.y,
                        width: sz.width,
                        height: sz.height,
                    },
                );
                let _ = wv.set_visible(true);
                apply_tab_surface(wv, target.is_transparent);
                sync_webview_position(wv);
                let _ = wv.focus();
            }
        }
        self.active_id = Some(id);
        Some(id)
    }

    fn prune_missing_tabs(node: TileNode, tabs: &HashMap<TabId, Tab>) -> (Option<TileNode>, bool) {
        match node {
            TileNode::Leaf { tab_id } => {
                if tabs.contains_key(&tab_id) {
                    (Some(TileNode::Leaf { tab_id }), false)
                } else {
                    (None, true)
                }
            }
            TileNode::Split {
                id,
                direction,
                ratio,
                first,
                second,
            } => {
                let (next_first, changed_first) = Self::prune_missing_tabs(*first, tabs);
                let (next_second, changed_second) = Self::prune_missing_tabs(*second, tabs);
                let changed = changed_first || changed_second;
                match (next_first, next_second) {
                    (Some(f), Some(s)) => {
                        let mut rebuilt = TileNode::Split {
                            id,
                            direction,
                            ratio,
                            first: Box::new(f),
                            second: Box::new(s),
                        };
                        if changed {
                            rebuilt.rebalance_axis_run(direction);
                        }
                        (Some(rebuilt), changed)
                    }
                    (Some(f), None) => (Some(f), true),
                    (None, Some(s)) => (Some(s), true),
                    (None, None) => (None, true),
                }
            }
        }
    }

    pub fn insert_pending_reveal(&mut self, mut tab: Tab, bounds: Rect) -> TabId {
        let now = std::time::Instant::now();
        let id = tab.id;
        tab.last_active_at = now;
        if let Some(wv) = tab.webview.as_ref() {
            let pos = bounds.position.to_physical::<i32>(1.0);
            let sz = bounds.size.to_physical::<u32>(1.0);
            apply_webview_bounds_sync(
                wv,
                crate::settings::PhysRect {
                    x: pos.x,
                    y: pos.y,
                    width: sz.width,
                    height: sz.height,
                },
            );
            let _ = wv.set_visible(false);
        }
        self.order.push(id);
        self.tabs.insert(id, tab);
        id
    }

    pub fn finalize_revealed_tab(&mut self, id: TabId) -> Vec<TabId> {
        let now = std::time::Instant::now();
        let mut to_hide = Vec::new();
        let is_tiled = matches!(self.tile_root, Some(TileNode::Split { .. }));
        if is_tiled {
            if let Some(root) = self.tile_root.take() {
                let mut visible_ids = Vec::new();
                root.visible_tabs(&mut visible_ids);
                for vis_id in visible_ids {
                    if vis_id != id {
                        if let Some(prev) = self.tabs.get_mut(&vis_id) {
                            prev.last_active_at = now;
                        }
                        to_hide.push(vis_id);
                    }
                }
                self.saved_tile_root = Some(root);
            }
        } else if let Some(prev_id) = self.active_id
            && prev_id != id
        {
            if let Some(prev) = self.tabs.get_mut(&prev_id) {
                prev.last_active_at = now;
            }
            to_hide.push(prev_id);
        }
        self.tile_root = Some(TileNode::leaf(id));
        if let Some(tab) = self.tabs.get_mut(&id) {
            tab.last_active_at = now;
        }
        self.active_id = Some(id);
        to_hide
    }

    pub fn close_tab(&mut self, id: TabId, area: (f64, f64, f64, f64)) -> Option<Option<TabId>> {
        let pos = self.order.iter().position(|&item| item == id)?;
        self.order.remove(pos);
        let removed = self.tabs.remove(&id)?;
        if !removed.url.is_empty() && removed.url != "app://newtab" {
            self.closed_tabs.push(ClosedTabEntry {
                title: removed.title.clone(),
                url: removed.url.clone(),
            });
        }
        if let Some(wv) = removed.webview.as_ref() {
            let _ = wv.set_visible(false);
        }
        drop(removed);

        let next_root = self
            .tile_root
            .take()
            .and_then(|root| root.remove_leaf_rebalanced(id));
        self.tile_root = next_root;
        let next_saved = self
            .saved_tile_root
            .take()
            .and_then(|root| root.remove_leaf_rebalanced(id))
            .and_then(|root| Self::prune_missing_tabs(root, &self.tabs).0);
        self.saved_tile_root = match next_saved {
            Some(node @ TileNode::Split { .. }) => Some(node),
            _ => None,
        };

        if self.active_id == Some(id) {
            let standard_next = if self.order.is_empty() {
                None
            } else {
                let next_idx = if pos == 0 {
                    0
                } else {
                    (pos - 1).min(self.order.len() - 1)
                };
                self.order.get(next_idx).copied()
            };

            let next_active = if let Some(root) = self.tile_root.as_ref() {
                if let Some(candidate) = standard_next
                    && root.contains_tab(candidate)
                {
                    Some(candidate)
                } else {
                    let mut remaining = Vec::new();
                    root.visible_tabs(&mut remaining);
                    remaining.first().copied()
                }
            } else if let Some(candidate) = standard_next {
                let in_saved_bsp = self
                    .saved_tile_root
                    .as_ref()
                    .is_some_and(|saved| saved.contains_tab(candidate));
                if in_saved_bsp
                    && let Some(saved @ TileNode::Split { .. }) = self.saved_tile_root.take()
                {
                    self.tile_root = Some(saved);
                    Some(candidate)
                } else {
                    self.tile_root = Some(TileNode::leaf(candidate));
                    Some(candidate)
                }
            } else {
                None
            };
            self.active_id = next_active;
        }

        if self.tile_root.is_some() {
            self.resize_layout(area.0, area.1, area.2, area.3);
            self.focus_active();
        }

        Some(self.active_id)
    }

    pub fn pop_closed_tab(&mut self) -> Option<ClosedTabEntry> {
        self.closed_tabs.pop()
    }

    pub fn cycle_tab_id(&self, delta: isize) -> Option<TabId> {
        if self.order.is_empty() {
            return None;
        }
        let current = self
            .active_id
            .and_then(|aid| self.order.iter().position(|&id| id == aid))
            .unwrap_or(0) as isize;
        let len = self.order.len() as isize;
        let target = (current + delta).rem_euclid(len) as usize;
        self.order.get(target).copied()
    }

    pub fn tab_id_at_index(&self, index: usize) -> Option<TabId> {
        if self.order.is_empty() {
            return None;
        }
        if index == 8 {
            return self.order.last().copied();
        }
        self.order.get(index).copied()
    }

    pub fn focus_active(&self) {
        if let Some(tab) = self.active_tab()
            && let Some(wv) = tab.webview.as_ref()
        {
            let _ = crate::browser::focus_webview_safe(wv);
        }
    }

    pub fn hide_and_clear_all(&mut self) {
        self.tile_root = None;
        self.saved_tile_root = None;
        self.active_id = None;
        self.order.clear();
        for (_, tab) in self.tabs.drain() {
            if let Some(wv) = tab.webview.as_ref() {
                let _ = wv.set_visible(false);
            }
            drop(tab);
        }
    }

    // --- Consultas y layout BSP ---

    pub fn active_id(&self) -> Option<TabId> {
        self.active_id
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.active_id.and_then(|id| self.tabs.get(&id))
    }

    pub fn get(&self, id: TabId) -> Option<&Tab> {
        self.tabs.get(&id)
    }

    pub fn all_tabs(&self) -> impl Iterator<Item = &Tab> {
        self.tabs.values()
    }

    pub fn compute_dividers(&self, area: PhysRect) -> Vec<SplitDivider> {
        let Some(root) = self.tile_root.as_ref() else {
            return Vec::new();
        };
        let mut dividers = Vec::new();
        root.compute_dividers(
            area.x as f64,
            area.y as f64,
            area.width as f64,
            area.height as f64,
            self.effective_tile_gap(),
            &mut dividers,
        );
        dividers
    }

    pub fn raw_visible_pane_rects(
        &self,
        area: crate::settings::PhysRect,
    ) -> Vec<(TabId, crate::settings::PhysRect)> {
        let Some(root) = self.tile_root.as_ref() else {
            return Vec::new();
        };
        let mut rects = Vec::new();
        root.compute_rects(
            area.x as f64,
            area.y as f64,
            area.width as f64,
            area.height as f64,
            self.effective_tile_gap(),
            &mut rects,
        );
        rects
            .into_iter()
            .map(|r| {
                (
                    r.tab_id,
                    crate::settings::PhysRect {
                        x: r.x.round() as i32,
                        y: r.y.round() as i32,
                        width: r.width.max(0.0).round() as u32,
                        height: r.height.max(0.0).round() as u32,
                    },
                )
            })
            .collect()
    }

    pub fn visible_tab_rects(
        &self,
        area: crate::settings::PhysRect,
    ) -> Vec<(TabId, crate::settings::PhysRect)> {
        let Some(root) = self.tile_root.as_ref() else {
            return Vec::new();
        };
        let mut rects = Vec::new();
        root.compute_rects(
            area.x as f64,
            area.y as f64,
            area.width as f64,
            area.height as f64,
            self.effective_tile_gap(),
            &mut rects,
        );
        let header_px = self.tile_header_px(rects.len());
        rects
            .into_iter()
            .map(|r| {
                (
                    r.tab_id,
                    crate::settings::PhysRect {
                        x: r.x.round() as i32,
                        y: (r.y + header_px).round() as i32,
                        width: r.width.max(0.0).round() as u32,
                        height: (r.height - header_px).max(0.0).round() as u32,
                    },
                )
            })
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    pub fn tile_layout_json(&self) -> Option<serde_json::Value> {
        self.tile_root.as_ref().map(TileNode::to_json)
    }

    pub fn resize_active(&self, bounds: Rect) {
        let pos = bounds.position.to_physical::<i32>(1.0);
        let sz = bounds.size.to_physical::<u32>(1.0);
        if sz.width == 0 || sz.height == 0 {
            return;
        }
        if let Some(tab) = self.active_tab()
            && let Some(wv) = tab.webview.as_ref()
        {
            apply_webview_bounds_sync(
                wv,
                crate::settings::PhysRect {
                    x: pos.x,
                    y: pos.y,
                    width: sz.width.max(1),
                    height: sz.height.max(1),
                },
            );
            let _ = wv.set_visible(true);
            apply_tab_surface(wv, tab.is_transparent);
            sync_webview_position(wv);
        }
    }

    pub fn resize_layout(&self, x: f64, y: f64, width: f64, height: f64) {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return;
        }
        let safe_w = width.max(1.0);
        let safe_h = height.max(1.0);
        let Some(root) = self.tile_root.as_ref() else {
            if let Some(active) = self.active_tab()
                && let Some(wv) = active.webview.as_ref()
            {
                apply_webview_bounds_sync(
                    wv,
                    crate::settings::PhysRect {
                        x: x.round() as i32,
                        y: y.round() as i32,
                        width: safe_w.round().max(1.0) as u32,
                        height: safe_h.round().max(1.0) as u32,
                    },
                );
                let _ = wv.set_visible(true);
                apply_tab_surface(wv, active.is_transparent);
                sync_webview_position(wv);
            }
            return;
        };
        let mut rects = Vec::new();
        root.compute_rects(x, y, safe_w, safe_h, self.effective_tile_gap(), &mut rects);
        let header_px = self.tile_header_px(rects.len());

        let visible_ids: Vec<TabId> = rects.iter().map(|r| r.tab_id).collect();
        for (tab_id, tab) in &self.tabs {
            if !visible_ids.contains(tab_id)
                && let Some(wv) = tab.webview.as_ref()
            {
                let _ = wv.set_visible(false);
            }
        }
        let mut shown_any = false;
        for tile in rects {
            let rect_w = tile.width.max(1.0).round() as u32;
            let rect_h = (tile.height - header_px).max(1.0).round() as u32;
            if let Some(tab) = self.tabs.get(&tile.tab_id)
                && let Some(wv) = tab.webview.as_ref()
            {
                apply_webview_bounds_sync(
                    wv,
                    crate::settings::PhysRect {
                        x: tile.x.round() as i32,
                        y: (tile.y + header_px).round() as i32,
                        width: rect_w,
                        height: rect_h,
                    },
                );
                let _ = wv.set_visible(true);
                apply_tab_surface(wv, tab.is_transparent);
                sync_webview_position(wv);
                shown_any = true;
            }
        }
        if !shown_any
            && let Some(active) = self.active_tab()
            && let Some(wv) = active.webview.as_ref()
        {
            apply_webview_bounds_sync(
                wv,
                crate::settings::PhysRect {
                    x: x.round() as i32,
                    y: y.round() as i32,
                    width: safe_w.round().max(1.0) as u32,
                    height: safe_h.round().max(1.0) as u32,
                },
            );
            let _ = wv.set_visible(true);
            apply_tab_surface(wv, active.is_transparent);
            sync_webview_position(wv);
        }
    }

    pub fn update_url(&mut self, id: TabId, raw_url: &str) -> Option<(String, String, bool)> {
        let tab = self.tabs.get_mut(&id)?;
        let normalized = canonical_url(raw_url);
        let transparent = is_transparent_url(&normalized);
        tab.url = normalized.clone();
        if tab.is_transparent != transparent {
            tab.is_transparent = transparent;
            if let Some(wv) = tab.webview.as_ref() {
                apply_tab_surface(wv, transparent);
            }
        }
        if normalized == "app://newtab" {
            tab.title = "New Tab".to_string();
        } else if normalized == "app://settings" {
            tab.title = "Settings".to_string();
        } else if normalized == "app://downloads" {
            tab.title = "Downloads".to_string();
        }
        Some((normalized, tab.title.clone(), transparent))
    }

    pub fn update_title(&mut self, id: TabId, title: &str) -> Option<String> {
        let tab = self.tabs.get_mut(&id)?;
        let clean = strip_navito_prefix(title);
        if !clean.is_empty() && !tab.is_transparent {
            tab.title = clean;
        }
        Some(tab.title.clone())
    }

    pub fn update_favicon(&mut self, id: TabId, favicon: &str) -> Option<String> {
        let tab = self.tabs.get_mut(&id)?;
        let clean = favicon.trim().to_string();
        if tab.favicon == clean {
            return None;
        }
        tab.favicon = clean.clone();
        Some(clean)
    }

    pub fn set_audio_state(&mut self, id: TabId, is_playing: bool, is_muted: bool) -> bool {
        let Some(tab) = self.tabs.get_mut(&id) else {
            return false;
        };
        let changed = tab.is_playing_audio != is_playing || tab.is_muted != is_muted;
        if tab.is_playing_audio && !is_playing {
            tab.last_active_at = std::time::Instant::now();
        }
        tab.is_playing_audio = is_playing;
        tab.is_muted = is_muted;
        changed
    }

    pub fn set_zoom(&mut self, id: TabId, factor: f64) {
        if let Some(tab) = self.tabs.get_mut(&id) {
            tab.zoom_factor = factor;
        }
    }

    pub fn can_hibernate(&self, id: TabId) -> bool {
        let is_active = self.active_id == Some(id);
        let is_tiled = self
            .tile_root
            .as_ref()
            .map(|root| root.contains_tab(id))
            .unwrap_or(false);
        match self.tabs.get(&id) {
            Some(tab) => is_tab_hibernate_eligible(
                is_active,
                is_tiled,
                &tab.url,
                tab.is_playing_audio,
                tab.hibernated,
                tab.webview.is_some(),
            ),
            None => false,
        }
    }

    pub fn can_auto_hibernate(
        &self,
        id: TabId,
        now: std::time::Instant,
        eco_mode: bool,
        auto_hibernate_minutes: u32,
    ) -> bool {
        if !self.can_hibernate(id) {
            return false;
        }
        self.tabs
            .get(&id)
            .map(|tab| {
                is_tab_auto_hibernate_due(tab.last_active_at, now, eco_mode, auto_hibernate_minutes)
            })
            .unwrap_or(false)
    }

    pub fn hibernate_eligible_ids(&self) -> Vec<TabId> {
        self.order
            .iter()
            .copied()
            .filter(|&id| self.can_hibernate(id))
            .collect()
    }

    pub fn auto_hibernate_candidates(
        &self,
        now: std::time::Instant,
        eco_mode: bool,
        auto_hibernate_minutes: u32,
    ) -> Vec<TabId> {
        self.order
            .iter()
            .copied()
            .filter(|&id| self.can_auto_hibernate(id, now, eco_mode, auto_hibernate_minutes))
            .collect()
    }

    pub fn mark_soft_hibernated(&mut self, id: TabId) -> bool {
        if !self.can_hibernate(id) {
            return false;
        }
        if let Some(tab) = self.tabs.get_mut(&id) {
            tab.hibernated = true;
            return true;
        }
        false
    }

    pub fn clear_hibernated(&mut self, id: TabId) -> bool {
        if let Some(tab) = self.tabs.get_mut(&id) {
            tab.last_active_at = std::time::Instant::now();
            if tab.hibernated {
                tab.hibernated = false;
                return true;
            }
        }
        false
    }

    pub fn hibernate_tab(&mut self, id: TabId) -> bool {
        if !self.can_hibernate(id) {
            return false;
        }
        if let Some(tab) = self.tabs.get_mut(&id) {
            if let Some(wv) = tab.webview.take() {
                let _ = wv.set_visible(false);
                drop(wv);
            }
            tab.hibernated = true;
            return true;
        }
        false
    }

    pub fn hibernate_all_inactive(&mut self) -> usize {
        let targets: Vec<TabId> = self
            .order
            .iter()
            .copied()
            .filter(|&id| self.can_hibernate(id))
            .collect();
        let mut count = 0;
        for id in targets {
            if self.hibernate_tab(id) {
                count += 1;
            }
        }
        count
    }

    pub fn set_tab_webview(&mut self, id: TabId, webview: WebView, bounds: Rect) {
        if let Some(tab) = self.tabs.get_mut(&id) {
            let pos = bounds.position.to_physical::<i32>(1.0);
            let sz = bounds.size.to_physical::<u32>(1.0);
            apply_webview_bounds_sync(
                &webview,
                crate::settings::PhysRect {
                    x: pos.x,
                    y: pos.y,
                    width: sz.width,
                    height: sz.height,
                },
            );
            let _ = webview.set_visible(true);
            resume_webview(&webview);
            apply_tab_surface(&webview, tab.is_transparent);
            sync_webview_position(&webview);
            let _ = webview.focus();
            tab.webview = Some(webview);
            tab.hibernated = false;
            tab.last_active_at = std::time::Instant::now();
        }
    }

    pub fn resource_stats(&self) -> (Vec<TabResourceInfo>, usize, usize) {
        let mut list = Vec::with_capacity(self.order.len());
        let mut active_count = 0_usize;
        let mut hibernated_count = 0_usize;
        for &id in &self.order {
            if let Some(tab) = self.tabs.get(&id) {
                let status = if tab.hibernated || tab.webview.is_none() {
                    hibernated_count += 1;
                    TabResourceStatus::Hibernated
                } else if self.active_id == Some(id)
                    || self
                        .tile_root
                        .as_ref()
                        .map(|r| r.contains_tab(id))
                        .unwrap_or(false)
                {
                    active_count += 1;
                    TabResourceStatus::Active
                } else {
                    TabResourceStatus::Background
                };
                list.push(TabResourceInfo {
                    tab_id: tab.id,
                    title: tab.title.clone(),
                    url: tab.url.clone(),
                    status,
                    is_playing_audio: tab.is_playing_audio,
                    pinned: tab.pinned,
                });
            }
        }
        (list, active_count, hibernated_count)
    }

    pub fn pinned_indices(&self) -> Vec<usize> {
        self.order
            .iter()
            .enumerate()
            .filter_map(|(idx, id)| {
                if self.tabs.get(id).map(|t| t.pinned).unwrap_or(false) {
                    Some(idx)
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn session_snapshot(&self) -> (Vec<String>, usize, String) {
        let urls: Vec<String> = self
            .order
            .iter()
            .filter_map(|id| self.tabs.get(id))
            .map(|tab| tab.url.clone())
            .collect();
        let active_index = self
            .active_id
            .and_then(|aid| self.order.iter().position(|&id| id == aid))
            .unwrap_or(0);
        let layout_json = self
            .tile_layout_json()
            .and_then(|v| serde_json::to_string(&v).ok())
            .unwrap_or_else(|| "{\"kind\":\"leaf\"}".to_string());
        (urls, active_index, layout_json)
    }

    pub fn snapshot(&self) -> (Vec<TabInfo>, Option<TabId>) {
        let infos = self
            .order
            .iter()
            .filter_map(|id| self.tabs.get(id))
            .map(|tab| TabInfo {
                id: tab.id,
                title: tab.title.clone(),
                url: tab.url.clone(),
                favicon: tab.favicon.clone(),
                is_transparent: tab.is_transparent,
                can_go_back: tab
                    .webview
                    .as_ref()
                    .and_then(|wv| wv.can_go_back().ok())
                    .unwrap_or(false),
                can_go_forward: tab
                    .webview
                    .as_ref()
                    .and_then(|wv| wv.can_go_forward().ok())
                    .unwrap_or(false),
                is_playing_audio: tab.is_playing_audio,
                is_muted: tab.is_muted,
                pinned: tab.pinned,
                hibernated: tab.hibernated,
            })
            .collect();
        (infos, self.active_id)
    }
}

// --- Pruebas unitarias de árbol BSP y pila LIFO ---

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bsp_nested_split_and_geometry() {
        let mut root = TileNode::leaf(1);
        assert!(root.split_leaf(1, 2, 10, SplitDir::Horizontal, 0.5));
        assert!(root.split_leaf(2, 3, 11, SplitDir::Vertical, 0.25));
        assert!(root.set_split_ratio(10, 0.95));
        assert!(root.set_split_ratio(11, 0.05));

        let mut rects = Vec::new();
        root.compute_rects(0.0, 0.0, 1000.0, 500.0, 0.0, &mut rects);
        assert_eq!(rects.len(), 3);
        assert_eq!(rects[0].tab_id, 1);
        assert_eq!(rects[0].width, 800.0);
        assert_eq!(rects[1].tab_id, 2);
        assert_eq!(rects[1].x, 800.0);
        assert_eq!(rects[1].height, 100.0);
        assert_eq!(rects[2].tab_id, 3);
        assert_eq!(rects[2].y, 100.0);
        assert_eq!(rects[2].height, 400.0);

        let collapsed = root.remove_leaf(2).unwrap();
        let mut after = Vec::new();
        collapsed.compute_rects(0.0, 0.0, 1000.0, 500.0, 0.0, &mut after);
        assert_eq!(after.len(), 2);
        assert_eq!(after[1].tab_id, 3);
        assert_eq!(after[1].height, 500.0);
    }

    #[test]
    fn clamp_ratio_handles_edges_and_nan() {
        assert_eq!(clamp_split_ratio(0.01), MIN_SPLIT_RATIO);
        assert_eq!(clamp_split_ratio(0.99), MAX_SPLIT_RATIO);
        assert_eq!(clamp_split_ratio(f32::NAN), DEFAULT_SPLIT_RATIO);
        assert_eq!(clamp_split_ratio(0.45), 0.45);
    }

    #[test]
    fn closed_tabs_lifo_respects_limit() {
        let mut stack = ClosedTabStack::default();
        for idx in 1..=25 {
            stack.push(ClosedTabEntry {
                title: format!("Tab {idx}"),
                url: format!("https://example.com/{idx}"),
            });
        }

        assert_eq!(stack.len(), MAX_CLOSED_TABS);
        assert_eq!(stack.pop().unwrap().title, "Tab 25");
        assert_eq!(stack.pop().unwrap().title, "Tab 24");

        let mut last = None;
        while let Some(item) = stack.pop() {
            last = Some(item);
        }
        assert_eq!(last.unwrap().title, "Tab 6");
        assert!(stack.is_empty());
    }

    #[test]
    fn detects_hyprland_tile_zones_and_center() {
        let panel = PhysRect {
            x: 0,
            y: 78,
            width: 1000,
            height: 800,
        };
        assert_eq!(detect_tile_zone(panel, 100, 478), Some(DockZone::Left));
        assert_eq!(detect_tile_zone(panel, 900, 478), Some(DockZone::Right));
        assert_eq!(detect_tile_zone(panel, 500, 120), Some(DockZone::Top));
        assert_eq!(detect_tile_zone(panel, 500, 780), Some(DockZone::Bottom));
        assert_eq!(detect_tile_zone(panel, 500, 478), None);
        assert_eq!(detect_tile_zone(panel, -10, 478), None);
        assert_eq!(detect_tile_zone(panel, 1000, 478), None);
        assert_eq!(detect_tile_zone(panel, 40, 220), Some(DockZone::Left));
        assert_eq!(detect_tile_zone(panel, 280, 90), Some(DockZone::Top));
    }

    #[test]
    fn bsp_subdivides_one_to_two_to_three_without_overlap() {
        let gap = 6.0;
        let mut root = TileNode::leaf(1);

        let mut rects1 = Vec::new();
        root.compute_rects(0.0, 0.0, 1200.0, 800.0, gap, &mut rects1);
        assert_eq!(rects1.len(), 1);
        assert_eq!(rects1[0].width, 1200.0);
        assert_eq!(rects1[0].height, 800.0);

        assert!(root.split_leaf_in_zone(1, 2, 1, DockZone::Right, 0.5));
        let mut rects2 = Vec::new();
        root.compute_rects(0.0, 0.0, 1200.0, 800.0, gap, &mut rects2);
        assert_eq!(rects2.len(), 2);
        assert_eq!(rects2[0].width, 597.0);
        assert_eq!(rects2[1].x, 603.0);
        assert_eq!(rects2[1].width, 597.0);
        assert_eq!(rects2[1].x - (rects2[0].x + rects2[0].width), gap);

        assert!(root.split_leaf_in_zone(2, 3, 2, DockZone::Top, 0.5));
        let mut rects3 = Vec::new();
        root.compute_rects(0.0, 0.0, 1200.0, 800.0, gap, &mut rects3);
        assert_eq!(rects3.len(), 3);
        for i in 0..rects3.len() {
            assert!(rects3[i].x >= 0.0);
            assert!(rects3[i].y >= 0.0);
            assert!(rects3[i].x + rects3[i].width <= 1200.0);
            assert!(rects3[i].y + rects3[i].height <= 800.0);
            for j in (i + 1)..rects3.len() {
                let a = rects3[i];
                let b = rects3[j];
                let overlaps = a.x < b.x + b.width
                    && a.x + a.width > b.x
                    && a.y < b.y + b.height
                    && a.y + a.height > b.y;
                assert!(!overlaps, "rects {:?} and {:?} overlap", a, b);
            }
        }
        assert_eq!(rects3[1].tab_id, 3);
        assert_eq!(rects3[2].tab_id, 2);
        assert_eq!(rects3[2].y - (rects3[1].y + rects3[1].height), gap);
    }

    #[test]
    fn dragging_active_single_tab_previews_and_pairs_with_partner() {
        let mut mgr = TabManager::new();
        mgr.set_tile_gap(6.0);
        for id in [1_u64, 2_u64] {
            mgr.order.push(id);
            mgr.tabs.insert(
                id,
                Tab {
                    id,
                    title: format!("T{id}"),
                    url: "app://newtab".to_string(),
                    favicon: String::new(),
                    is_transparent: true,
                    is_playing_audio: false,
                    is_muted: false,
                    pinned: false,
                    hibernated: false,
                    last_active_at: std::time::Instant::now(),
                    zoom_factor: 1.0,
                    webview: None,
                },
            );
        }
        mgr.active_id = Some(1);
        mgr.tile_root = Some(TileNode::leaf(1));

        let area = PhysRect {
            x: 0,
            y: 78,
            width: 1000,
            height: 700,
        };
        let hit = mgr
            .preview_tile_hit(area, 900, 400, Some(1))
            .expect("active tab drag should hit right zone");
        assert_eq!(hit.target_tab_id, 1);
        assert_eq!(hit.zone, DockZone::Right);

        assert!(mgr.attach_tab_to_panel_zone(
            2,
            hit.target_tab_id,
            hit.zone,
            (0.0, 78.0, 1000.0, 700.0)
        ));
        let rects = mgr.visible_tab_rects(area);
        assert_eq!(rects.len(), 2);
        assert_eq!(rects[0].0, 1);
        assert_eq!(rects[1].0, 2);
        assert_eq!(rects[1].1.x - (rects[0].1.x + rects[0].1.width as i32), 6);
    }

    #[test]
    fn drop_tab_onto_itself_is_noop() {
        let mut mgr = TabManager::new();
        for id in [1_u64, 2_u64] {
            mgr.order.push(id);
            mgr.tabs.insert(
                id,
                Tab {
                    id,
                    title: format!("T{id}"),
                    url: format!("https://example.com/{id}"),
                    favicon: String::new(),
                    is_transparent: false,
                    is_playing_audio: false,
                    is_muted: false,
                    pinned: false,
                    hibernated: false,
                    last_active_at: std::time::Instant::now(),
                    zoom_factor: 1.0,
                    webview: None,
                },
            );
        }
        let initial_tree = TileNode::Split {
            id: 50,
            direction: SplitDir::Horizontal,
            ratio: 0.5,
            first: Box::new(TileNode::leaf(1)),
            second: Box::new(TileNode::leaf(2)),
        };
        mgr.tile_root = Some(initial_tree.clone());
        mgr.active_id = Some(1);

        assert!(!mgr.attach_tab_to_panel_zone(1, 1, DockZone::Right, (0.0, 78.0, 1000.0, 700.0)));
        assert!(!mgr.swap_tiled_panes(1, 1, (0.0, 78.0, 1000.0, 700.0)));
        assert_eq!(mgr.tile_root, Some(initial_tree));
        assert_eq!(mgr.active_id(), Some(1));
    }

    #[test]
    fn drop_tab_onto_existing_bsp_pane_has_no_duplicates_or_zero_rects() {
        let mut mgr = TabManager::new();
        for id in 1_u64..=4 {
            mgr.order.push(id);
            mgr.tabs.insert(
                id,
                Tab {
                    id,
                    title: format!("T{id}"),
                    url: format!("https://example.com/{id}"),
                    favicon: String::new(),
                    is_transparent: false,
                    is_playing_audio: false,
                    is_muted: false,
                    pinned: false,
                    hibernated: false,
                    last_active_at: std::time::Instant::now(),
                    zoom_factor: 1.0,
                    webview: None,
                },
            );
        }
        let root = TileNode::Split {
            id: 1,
            direction: SplitDir::Horizontal,
            ratio: 0.5,
            first: Box::new(TileNode::Split {
                id: 2,
                direction: SplitDir::Vertical,
                ratio: 0.5,
                first: Box::new(TileNode::leaf(1)),
                second: Box::new(TileNode::leaf(2)),
            }),
            second: Box::new(TileNode::Split {
                id: 3,
                direction: SplitDir::Vertical,
                ratio: 0.5,
                first: Box::new(TileNode::leaf(3)),
                second: Box::new(TileNode::leaf(4)),
            }),
        };
        mgr.tile_root = Some(root);
        mgr.active_id = Some(3);

        let area = PhysRect {
            x: 0,
            y: 78,
            width: 1200,
            height: 800,
        };
        assert!(mgr.attach_tab_to_panel_zone(3, 1, DockZone::Left, (0.0, 78.0, 1200.0, 800.0)));
        assert!(mgr.attach_tab_to_panel_zone(4, 2, DockZone::Bottom, (0.0, 78.0, 1200.0, 800.0)));

        let tree = mgr.tile_root.as_ref().unwrap();
        assert!(!tree.has_duplicate_tabs());

        let rects = mgr.visible_tab_rects(area);
        assert_eq!(rects.len(), 4);
        let mut ids: Vec<TabId> = rects
            .iter()
            .map(|(id, rect)| {
                assert!(rect.width > 0 && rect.height > 0);
                *id
            })
            .collect();
        ids.sort_unstable();
        assert_eq!(ids, vec![1, 2, 3, 4]);
    }

    #[test]
    fn cross_window_transfer_closes_empty_source_and_merges_without_duplicates() {
        let mut window_a = TabManager::new();
        let tab_a_id = window_a.allocate_id();
        window_a.order.push(tab_a_id);
        window_a.tabs.insert(
            tab_a_id,
            Tab {
                id: tab_a_id,
                title: "Window A Tab".to_string(),
                url: "https://a.example".to_string(),
                favicon: String::new(),
                is_transparent: false,
                is_playing_audio: false,
                is_muted: false,
                pinned: false,
                hibernated: false,
                last_active_at: std::time::Instant::now(),
                zoom_factor: 1.0,
                webview: None,
            },
        );
        window_a.active_id = Some(tab_a_id);
        window_a.tile_root = Some(TileNode::leaf(tab_a_id));

        let mut window_b = TabManager::new();
        let tab_b_id = window_b.allocate_id();
        window_b.order.push(tab_b_id);
        window_b.tabs.insert(
            tab_b_id,
            Tab {
                id: tab_b_id,
                title: "Window B Tab".to_string(),
                url: "https://b.example".to_string(),
                favicon: String::new(),
                is_transparent: false,
                is_playing_audio: false,
                is_muted: false,
                pinned: false,
                hibernated: false,
                last_active_at: std::time::Instant::now(),
                zoom_factor: 1.0,
                webview: None,
            },
        );
        window_b.active_id = Some(tab_b_id);
        window_b.tile_root = Some(TileNode::leaf(tab_b_id));

        let bounds = PhysRect {
            x: 0,
            y: 78,
            width: 1200,
            height: 800,
        }
        .to_wry_rect();

        let outcome =
            transfer_tab_between_managers(&mut window_b, tab_b_id, &mut window_a, Some(1), bounds)
                .expect("transfer should succeed");

        assert!(outcome.close_source_window);
        assert!(window_b.is_empty());
        assert_eq!(window_a.len(), 2);
        assert_eq!(window_a.active_id(), Some(outcome.transferred_tab_id));
        assert_eq!(outcome.target_tab_ids.len(), 2);
        let mut unique = outcome.target_tab_ids.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), 2);
        assert_eq!(
            window_a
                .get(outcome.transferred_tab_id)
                .map(|t| t.url.as_str()),
            Some("https://b.example")
        );
    }

    #[test]
    fn compute_dividers_matches_nested_bsp_gaps() {
        let mut root = TileNode::leaf(1);
        assert!(root.split_leaf_in_zone(1, 2, 10, DockZone::Right, 0.5));
        assert!(root.split_leaf_in_zone(2, 3, 11, DockZone::Bottom, 0.4));

        let mut divs = Vec::new();
        root.compute_dividers(0.0, 78.0, 1200.0, 800.0, 6.0, &mut divs);
        assert_eq!(divs.len(), 2);

        assert_eq!(divs[0].split_id, 10);
        assert!(divs[0].horizontal);
        assert_eq!(divs[0].hit_rect.x, 597);
        assert_eq!(divs[0].hit_rect.width, 6);
        assert_eq!(divs[0].hit_rect.y, 78);
        assert_eq!(divs[0].hit_rect.height, 800);

        assert_eq!(divs[1].split_id, 11);
        assert!(!divs[1].horizontal);
        assert_eq!(divs[1].hit_rect.x, 603);
        assert_eq!(divs[1].hit_rect.width, 597);
        assert_eq!(divs[1].hit_rect.y, 78 + 317);
        assert_eq!(divs[1].hit_rect.height, 6);
    }

    #[test]
    fn web_tabs_use_zero_gap_edge_to_edge_with_invisible_seam_hit() {
        let mut mgr = TabManager::new();
        mgr.set_tile_gap(6.0);
        for (id, transparent) in [(1_u64, false), (2_u64, false)] {
            mgr.order.push(id);
            mgr.tabs.insert(
                id,
                Tab {
                    id,
                    title: format!("Web {id}"),
                    url: "https://example.com".to_string(),
                    favicon: String::new(),
                    is_transparent: transparent,
                    is_playing_audio: false,
                    is_muted: false,
                    pinned: false,
                    hibernated: false,
                    last_active_at: std::time::Instant::now(),
                    zoom_factor: 1.0,
                    webview: None,
                },
            );
        }
        mgr.active_id = Some(1);
        mgr.tile_root = Some(TileNode::Split {
            id: 1,
            direction: SplitDir::Horizontal,
            ratio: 0.5,
            first: Box::new(TileNode::leaf(1)),
            second: Box::new(TileNode::leaf(2)),
        });

        assert_eq!(mgr.effective_tile_gap(), 0.0);
        let area = PhysRect {
            x: 0,
            y: 78,
            width: 1200,
            height: 800,
        };
        let rects = mgr.visible_tab_rects(area);
        assert_eq!(rects.len(), 2);
        assert_eq!(rects[0].1.width, 600);
        assert_eq!(rects[1].1.x, 600);
        assert_eq!(rects[1].1.width, 600);

        let divs = mgr.compute_dividers(area);
        assert_eq!(divs.len(), 1);
        assert_eq!(divs[0].hit_rect.x, 597);
        assert_eq!(divs[0].hit_rect.width, 6);
    }

    #[test]
    fn new_tab_preserves_tiled_workspace_and_switching_back_restores_it() {
        let mut mgr = TabManager::new();
        for id in [1_u64, 2_u64] {
            mgr.order.push(id);
            mgr.tabs.insert(
                id,
                Tab {
                    id,
                    title: format!("T{id}"),
                    url: "https://example.com".to_string(),
                    favicon: String::new(),
                    is_transparent: false,
                    is_playing_audio: false,
                    is_muted: false,
                    pinned: false,
                    hibernated: false,
                    last_active_at: std::time::Instant::now(),
                    zoom_factor: 1.0,
                    webview: None,
                },
            );
        }
        mgr.active_id = Some(1);
        mgr.tile_root = Some(TileNode::Split {
            id: 1,
            direction: SplitDir::Horizontal,
            ratio: 0.25,
            first: Box::new(TileNode::leaf(1)),
            second: Box::new(TileNode::leaf(2)),
        });

        let bounds = Rect {
            position: PhysicalPosition::new(0, 78).into(),
            size: PhysicalSize::new(1000, 700).into(),
        };
        let tab3 = Tab {
            id: 3,
            title: "New".to_string(),
            url: "app://newtab".to_string(),
            favicon: String::new(),
            is_transparent: true,
            is_playing_audio: false,
            is_muted: false,
            pinned: false,
            hibernated: false,
            last_active_at: std::time::Instant::now(),
            zoom_factor: 1.0,
            webview: None,
        };
        mgr.insert_and_activate(tab3, bounds);
        assert_eq!(mgr.active_id(), Some(3));
        assert_eq!(mgr.tile_root, Some(TileNode::leaf(3)));
        assert!(mgr.saved_tile_root.as_ref().unwrap().contains_tab(1));
        assert!(mgr.saved_tile_root.as_ref().unwrap().contains_tab(2));

        mgr.switch_to(1, bounds);
        assert_eq!(mgr.active_id(), Some(1));
        assert!(mgr.saved_tile_root.is_none());
        let rects = mgr.visible_tab_rects(PhysRect {
            x: 0,
            y: 78,
            width: 1000,
            height: 700,
        });
        assert_eq!(rects.len(), 2);
        assert_eq!(rects[0].0, 1);
        assert_eq!(rects[0].1.width, 250);
        assert_eq!(rects[1].0, 2);
        assert_eq!(rects[1].1.width, 750);
    }

    #[test]
    fn swaps_tiled_panes_and_detects_center_vs_edge() {
        let mut mgr = TabManager::new();
        for id in [1_u64, 2_u64] {
            mgr.order.push(id);
            mgr.tabs.insert(
                id,
                Tab {
                    id,
                    title: format!("T{id}"),
                    url: "https://example.com".to_string(),
                    favicon: String::new(),
                    is_transparent: false,
                    is_playing_audio: false,
                    is_muted: false,
                    pinned: false,
                    hibernated: false,
                    last_active_at: std::time::Instant::now(),
                    zoom_factor: 1.0,
                    webview: None,
                },
            );
        }
        mgr.active_id = Some(1);
        mgr.tile_root = Some(TileNode::Split {
            id: 1,
            direction: SplitDir::Horizontal,
            ratio: 0.3,
            first: Box::new(TileNode::leaf(1)),
            second: Box::new(TileNode::leaf(2)),
        });
        let area = PhysRect {
            x: 0,
            y: 78,
            width: 1000,
            height: 700,
        };
        assert!(matches!(
            mgr.preview_pane_drop_hit(area, 650, 400, 1),
            Some(PaneDropHit::Swap {
                target_tab_id: 2,
                ..
            })
        ));
        assert!(matches!(
            mgr.preview_pane_drop_hit(area, 960, 400, 1),
            Some(PaneDropHit::Split {
                target_tab_id: 2,
                zone: DockZone::Right,
                ..
            })
        ));
        assert!(mgr.swap_tiled_panes(1, 2, (0.0, 78.0, 1000.0, 700.0)));
        let rects = mgr.raw_visible_pane_rects(area);
        assert_eq!(rects[0].0, 2);
        assert_eq!(rects[0].1.width, 300);
        assert_eq!(rects[1].0, 1);
        assert_eq!(rects[1].1.width, 700);
    }

    #[test]
    fn rebalances_same_axis_splits_evenly_and_preserves_orthogonal_ratio() {
        let mut root = TileNode::leaf(1);
        assert!(root.split_leaf(1, 2, 1, SplitDir::Horizontal, 0.5));
        assert!(root.split_leaf(2, 3, 2, SplitDir::Horizontal, 0.5));

        let mut rects = Vec::new();
        root.compute_rects(0.0, 0.0, 1200.0, 600.0, 0.0, &mut rects);
        assert_eq!(rects.len(), 3);
        assert_eq!(rects[0].width, 400.0);
        assert_eq!(rects[1].width, 400.0);
        assert_eq!(rects[2].width, 400.0);

        let after_close_mid = root.remove_leaf_rebalanced(2).unwrap();
        let mut rects2 = Vec::new();
        after_close_mid.compute_rects(0.0, 0.0, 1200.0, 600.0, 0.0, &mut rects2);
        assert_eq!(rects2.len(), 2);
        assert_eq!(rects2[0].width, 600.0);
        assert_eq!(rects2[1].width, 600.0);

        let mut mixed = TileNode::Split {
            id: 10,
            direction: SplitDir::Horizontal,
            ratio: 0.3,
            first: Box::new(TileNode::leaf(1)),
            second: Box::new(TileNode::Split {
                id: 11,
                direction: SplitDir::Vertical,
                ratio: 0.5,
                first: Box::new(TileNode::leaf(2)),
                second: Box::new(TileNode::leaf(3)),
            }),
        };
        assert!(mixed.split_leaf(3, 4, 12, SplitDir::Vertical, 0.5));
        let mut mixed_rects = Vec::new();
        mixed.compute_rects(0.0, 0.0, 1000.0, 900.0, 0.0, &mut mixed_rects);
        assert_eq!(mixed_rects[0].width, 300.0);
        assert_eq!(mixed_rects[1].height, 300.0);
        assert_eq!(mixed_rects[2].height, 300.0);
        assert_eq!(mixed_rects[3].height, 300.0);

        let mixed_after = mixed.remove_leaf_rebalanced(2).unwrap();
        let mut mixed_after_rects = Vec::new();
        mixed_after.compute_rects(0.0, 0.0, 1000.0, 900.0, 0.0, &mut mixed_after_rects);
        assert_eq!(mixed_after_rects[0].width, 300.0);
        assert_eq!(mixed_after_rects[1].height, 450.0);
        assert_eq!(mixed_after_rects[2].height, 450.0);
    }

    #[test]
    fn strips_navito_prefix_from_titles() {
        assert_eq!(strip_navito_prefix("NavIto - YouTube"), "YouTube");
        assert_eq!(strip_navito_prefix("navito - Gemini"), "Gemini");
        assert_eq!(strip_navito_prefix("NavIto – Settings"), "Settings");
        assert_eq!(strip_navito_prefix("NavIto — Docs"), "Docs");
        assert_eq!(strip_navito_prefix("NavIto - "), "NavIto -");
        assert_eq!(strip_navito_prefix("NavIto - İİİİİİİİİİ"), "İİİİİİİİİİ");
        assert_eq!(strip_navito_prefix("İ"), "İ");
        assert_eq!(strip_navito_prefix("GitHub"), "GitHub");
    }

    #[test]
    fn enforces_auto_hibernate_exclusions_and_thresholds() {
        assert!(is_tab_hibernate_eligible(
            false,
            false,
            "https://example.com",
            false,
            false,
            true
        ));
        assert!(!is_tab_hibernate_eligible(
            true,
            false,
            "https://example.com",
            false,
            false,
            true
        ));
        assert!(!is_tab_hibernate_eligible(
            false,
            true,
            "https://example.com",
            false,
            false,
            true
        ));
        assert!(!is_tab_hibernate_eligible(
            false,
            false,
            "app://settings",
            false,
            false,
            true
        ));
        assert!(!is_tab_hibernate_eligible(
            false,
            false,
            "http://app.localhost/newtab",
            false,
            false,
            true
        ));
        assert!(!is_tab_hibernate_eligible(
            false,
            false,
            "about:blank",
            false,
            false,
            true
        ));
        assert!(!is_tab_hibernate_eligible(
            false,
            false,
            "https://music.example.com",
            true,
            false,
            true
        ));
        assert!(!is_tab_hibernate_eligible(
            false,
            false,
            "https://example.com",
            false,
            true,
            true
        ));
        assert!(!is_tab_hibernate_eligible(
            false,
            false,
            "https://example.com",
            false,
            false,
            false
        ));

        let now = std::time::Instant::now();
        let four_min_ago = now - std::time::Duration::from_secs(4 * 60);
        let sixteen_min_ago = now - std::time::Duration::from_secs(16 * 60);

        assert!(!is_tab_auto_hibernate_due(four_min_ago, now, false, 15));
        assert!(is_tab_auto_hibernate_due(four_min_ago, now, true, 15));
        assert!(is_tab_auto_hibernate_due(sixteen_min_ago, now, false, 15));
        assert_eq!(
            auto_hibernate_threshold(false, 15),
            std::time::Duration::from_secs(15 * 60)
        );
        assert_eq!(
            auto_hibernate_threshold(true, 15),
            std::time::Duration::from_secs(3 * 60)
        );
    }

    #[test]
    fn workspace_snapshot_roundtrip_and_validation() {
        let mut mgr = TabManager::new();
        for (id, url, title) in [
            (1_u64, "https://rust-lang.org", "Rust"),
            (2_u64, "https://docs.rs", "Docs"),
            (3_u64, "javascript:alert(1)", "Unsafe"),
        ] {
            mgr.order.push(id);
            mgr.tabs.insert(
                id,
                Tab {
                    id,
                    title: title.to_string(),
                    url: url.to_string(),
                    favicon: String::new(),
                    is_transparent: false,
                    is_playing_audio: false,
                    is_muted: false,
                    pinned: false,
                    hibernated: false,
                    last_active_at: std::time::Instant::now(),
                    zoom_factor: 1.0,
                    webview: None,
                },
            );
        }
        mgr.active_id = Some(1);
        mgr.tile_root = Some(TileNode::Split {
            id: 1,
            direction: SplitDir::Horizontal,
            ratio: 0.35,
            first: Box::new(TileNode::leaf(1)),
            second: Box::new(TileNode::Split {
                id: 2,
                direction: SplitDir::Vertical,
                ratio: 0.95,
                first: Box::new(TileNode::leaf(2)),
                second: Box::new(TileNode::leaf(3)),
            }),
        });

        let (snap, count) = mgr.capture_workspace_snapshot().unwrap();
        assert_eq!(count, 3);
        let json = serde_json::to_string(&snap).unwrap();
        let mut decoded: WorkspaceSnapshotNode = serde_json::from_str(&json).unwrap();
        normalize_snapshot_ratios(&mut decoded);
        assert_eq!(validate_snapshot_node(&decoded).unwrap(), 3);

        match decoded {
            WorkspaceSnapshotNode::Split {
                direction,
                ratio,
                first,
                second,
            } => {
                assert_eq!(direction, SplitDir::Horizontal);
                assert!((ratio - 0.35).abs() < 1e-5);
                assert_eq!(
                    *first,
                    WorkspaceSnapshotNode::Leaf {
                        url: "https://rust-lang.org".to_string(),
                        title: "Rust".to_string(),
                    }
                );
                match *second {
                    WorkspaceSnapshotNode::Split {
                        direction: d2,
                        ratio: r2,
                        second: leaf3,
                        ..
                    } => {
                        assert_eq!(d2, SplitDir::Vertical);
                        assert_eq!(r2, MAX_SPLIT_RATIO);
                        assert_eq!(
                            *leaf3,
                            WorkspaceSnapshotNode::Leaf {
                                url: "app://newtab".to_string(),
                                title: "Unsafe".to_string(),
                            }
                        );
                    }
                    _ => panic!("expected nested split"),
                }
            }
            _ => panic!("expected root split"),
        }
    }

    #[test]
    fn workspace_snapshot_clamps_bad_ratios_and_rejects_bad_nodes() {
        let mut nan_node = WorkspaceSnapshotNode::Split {
            direction: SplitDir::Horizontal,
            ratio: f32::NAN,
            first: Box::new(WorkspaceSnapshotNode::Leaf {
                url: "https://example.com".to_string(),
                title: "A".to_string(),
            }),
            second: Box::new(WorkspaceSnapshotNode::Leaf {
                url: "app://settings".to_string(),
                title: "B".to_string(),
            }),
        };
        assert!(validate_snapshot_node(&nan_node).is_err());
        normalize_snapshot_ratios(&mut nan_node);
        assert_eq!(validate_snapshot_node(&nan_node).unwrap(), 2);
        if let WorkspaceSnapshotNode::Split { ratio, .. } = nan_node {
            assert_eq!(ratio, DEFAULT_SPLIT_RATIO);
        }

        let mut inf_node = WorkspaceSnapshotNode::Split {
            direction: SplitDir::Vertical,
            ratio: f32::INFINITY,
            first: Box::new(WorkspaceSnapshotNode::Leaf {
                url: "https://a.example".to_string(),
                title: "A".to_string(),
            }),
            second: Box::new(WorkspaceSnapshotNode::Leaf {
                url: "https://b.example".to_string(),
                title: "B".to_string(),
            }),
        };
        normalize_snapshot_ratios(&mut inf_node);
        if let WorkspaceSnapshotNode::Split { ratio, .. } = inf_node {
            assert_eq!(ratio, DEFAULT_SPLIT_RATIO);
        }

        for bad_url in ["javascript:alert(1)", "file:///C:/secret.txt", "data:text/html,x"] {
            let bad = WorkspaceSnapshotNode::Leaf {
                url: bad_url.to_string(),
                title: "Bad".to_string(),
            };
            assert!(validate_snapshot_node(&bad).is_err());
        }

        let mut tree = WorkspaceSnapshotNode::Leaf {
            url: "https://example.com/0".to_string(),
            title: "0".to_string(),
        };
        for i in 1..=MAX_SNAPSHOT_LEAVES {
            tree = WorkspaceSnapshotNode::Split {
                direction: SplitDir::Horizontal,
                ratio: 0.5,
                first: Box::new(tree),
                second: Box::new(WorkspaceSnapshotNode::Leaf {
                    url: format!("https://example.com/{i}"),
                    title: format!("{i}"),
                }),
            };
        }
        assert!(validate_snapshot_node(&tree).is_err());
    }

    #[test]
    fn replace_tile_root_clears_saved_root_and_sets_active() {
        let mut mgr = TabManager::new();
        for id in [1_u64, 2_u64, 3_u64] {
            mgr.order.push(id);
            mgr.tabs.insert(
                id,
                Tab {
                    id,
                    title: format!("T{id}"),
                    url: "https://example.com".to_string(),
                    favicon: String::new(),
                    is_transparent: false,
                    is_playing_audio: false,
                    is_muted: false,
                    pinned: false,
                    hibernated: false,
                    last_active_at: std::time::Instant::now(),
                    zoom_factor: 1.0,
                    webview: None,
                },
            );
        }
        mgr.saved_tile_root = Some(TileNode::leaf(3));
        mgr.active_id = Some(3);
        let new_root = TileNode::Split {
            id: 42,
            direction: SplitDir::Horizontal,
            ratio: 0.4,
            first: Box::new(TileNode::leaf(1)),
            second: Box::new(TileNode::leaf(2)),
        };
        mgr.replace_tile_root(new_root.clone(), 1, (0.0, 78.0, 1000.0, 700.0));
        assert!(mgr.saved_tile_root.is_none());
        assert_eq!(mgr.active_id(), Some(1));
        assert_eq!(mgr.tile_root, Some(new_root));
    }

    #[test]
    fn closing_new_tab_restores_six_tiled_tabs_in_bsp() {
        let mut mgr = TabManager::new();
        for id in 1_u64..=6 {
            mgr.order.push(id);
            mgr.tabs.insert(
                id,
                Tab {
                    id,
                    title: format!("T{id}"),
                    url: format!("https://example.com/{id}"),
                    favicon: String::new(),
                    is_transparent: false,
                    is_playing_audio: false,
                    is_muted: false,
                    pinned: false,
                    hibernated: false,
                    last_active_at: std::time::Instant::now(),
                    zoom_factor: 1.0,
                    webview: None,
                },
            );
        }
        let original_tree = TileNode::Split {
            id: 100,
            direction: SplitDir::Vertical,
            ratio: 0.45,
            first: Box::new(TileNode::Split {
                id: 101,
                direction: SplitDir::Horizontal,
                ratio: 0.33,
                first: Box::new(TileNode::leaf(1)),
                second: Box::new(TileNode::Split {
                    id: 102,
                    direction: SplitDir::Horizontal,
                    ratio: 0.5,
                    first: Box::new(TileNode::leaf(2)),
                    second: Box::new(TileNode::leaf(3)),
                }),
            }),
            second: Box::new(TileNode::Split {
                id: 103,
                direction: SplitDir::Horizontal,
                ratio: 0.33,
                first: Box::new(TileNode::leaf(4)),
                second: Box::new(TileNode::Split {
                    id: 104,
                    direction: SplitDir::Horizontal,
                    ratio: 0.5,
                    first: Box::new(TileNode::leaf(5)),
                    second: Box::new(TileNode::leaf(6)),
                }),
            }),
        };
        mgr.active_id = Some(1);
        mgr.tile_root = Some(original_tree.clone());

        let area_rect = PhysRect {
            x: 0,
            y: 78,
            width: 1200,
            height: 800,
        };
        let bounds = area_rect.to_wry_rect();
        let new_tab = Tab {
            id: 7,
            title: "New Tab".to_string(),
            url: "app://newtab".to_string(),
            favicon: String::new(),
            is_transparent: true,
            is_playing_audio: false,
            is_muted: false,
            pinned: false,
            hibernated: false,
            last_active_at: std::time::Instant::now(),
            zoom_factor: 1.0,
            webview: None,
        };
        mgr.insert_and_activate(new_tab, bounds);
        assert_eq!(mgr.active_id(), Some(7));
        assert_eq!(mgr.tile_root, Some(TileNode::leaf(7)));

        let next = mgr.close_tab(7, (0.0, 78.0, 1200.0, 800.0));
        assert_eq!(next, Some(Some(6)));
        assert!(mgr.saved_tile_root.is_none());
        assert_eq!(mgr.tile_root, Some(original_tree));

        let restored_rects = mgr.visible_tab_rects(area_rect);
        assert_eq!(restored_rects.len(), 6);
        let ids: Vec<TabId> = restored_rects.into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, vec![1, 2, 3, 4, 5, 6]);

        let after_leaf_close = mgr.close_tab(3, (0.0, 78.0, 1200.0, 800.0));
        assert!(after_leaf_close.is_some());
        let remaining_rects = mgr.visible_tab_rects(area_rect);
        assert_eq!(remaining_rects.len(), 5);
        let remaining_ids: Vec<TabId> = remaining_rects.into_iter().map(|(id, _)| id).collect();
        assert_eq!(remaining_ids, vec![1, 2, 4, 5, 6]);
    }

    #[test]
    fn closing_last_normal_tab_does_not_jump_into_saved_bsp() {
        let mut mgr = TabManager::new();
        for id in 1_u64..=6 {
            mgr.order.push(id);
            mgr.tabs.insert(
                id,
                Tab {
                    id,
                    title: format!("T{id}"),
                    url: format!("https://example.com/{id}"),
                    favicon: String::new(),
                    is_transparent: false,
                    is_playing_audio: false,
                    is_muted: false,
                    pinned: false,
                    hibernated: false,
                    last_active_at: std::time::Instant::now(),
                    zoom_factor: 1.0,
                    webview: None,
                },
            );
        }
        let bsp_pair = TileNode::Split {
            id: 200,
            direction: SplitDir::Horizontal,
            ratio: 0.5,
            first: Box::new(TileNode::leaf(1)),
            second: Box::new(TileNode::leaf(2)),
        };
        mgr.saved_tile_root = Some(bsp_pair.clone());
        mgr.tile_root = Some(TileNode::leaf(6));
        mgr.active_id = Some(6);

        let next = mgr.close_tab(6, (0.0, 78.0, 1200.0, 800.0));
        assert_eq!(next, Some(Some(5)));
        assert_eq!(mgr.active_id(), Some(5));
        assert_eq!(mgr.tile_root, Some(TileNode::leaf(5)));
        assert_eq!(mgr.saved_tile_root, Some(bsp_pair));
    }
}
