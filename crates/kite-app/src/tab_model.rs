//! Where each tab lives and how it was used, without CEF: spaces, pinned
//! tabs (each in its space), folders (nestable; a folder with a colour is a
//! tab group), the most-recently-used order (⌃Tab), the archive of tabs closed
//! for being unused, and split view. tabs.rs owns one and saves it with the
//! session (serde).
use serde::{Deserialize, Serialize};

pub type TabId = u64;
pub type SpaceId = u64;
pub type FolderId = u64;

pub const MAX_SPLIT: usize = 4;
/// A split pane is at least this wide (a fraction of the content).
const MIN_PANE: f64 = 0.1;
const MAX_ARCHIVE: usize = 200;
/// Tab group tints, in turn (tidy_tabs, new groups).
pub const GROUP_COLORS: &[&str] = &["blue", "green", "orange", "purple", "pink", "yellow", "red", "gray"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Space {
    pub id: SpaceId,
    pub name: String,
    pub icon: String,
    pub color: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    pub id: FolderId,
    pub name: String,
    /// 0 only while loading a session saved before folders had a space of their own (it was null: the pinned area).
    #[serde(deserialize_with = "null_as_zero")]
    pub space: SpaceId,
    /// In the space's pinned area.
    #[serde(default)]
    pub pinned: bool,
    pub parent: Option<FolderId>,
    /// Some: a tab group, tinted.
    pub color: Option<String>,
    pub open: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub id: TabId,
    pub space: SpaceId,
    pub pinned: bool,
    pub folder: Option<FolderId>,
    /// Unix seconds the tab was last shown.
    pub used: u64,
    /// A pinned tab's own address: closing it unloads its page, and it opens here again.
    #[serde(default)]
    pub home: Option<String>,
    /// The bookmark it was opened from: the bookmark's row stands for it in the sidebar, not a row of its own.
    #[serde(default)]
    pub bookmark: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Archived {
    pub url: String,
    pub title: String,
    /// Unix seconds it was archived.
    pub closed: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabModel {
    pub spaces: Vec<Space>,
    /// The space shown.
    pub space: SpaceId,
    /// Every tab, in sidebar order.
    pub places: Vec<Place>,
    pub folders: Vec<Folder>,
    /// Most recently used first.
    pub mru: Vec<TabId>,
    /// Newest first.
    pub archive: Vec<Archived>,
    /// Unpinned tabs unused this long are archived; 0: never.
    pub archive_hours: u64,
    /// Tabs side by side (none or 2..=4), and each one's share of the width.
    pub split: Vec<TabId>,
    pub ratios: Vec<f64>,
    next: u64,
}

impl Default for TabModel {
    fn default() -> Self {
        Self {
            spaces: vec![Space { id: 1, name: "Personal".into(), icon: "home".into(), color: "blue".into() }],
            space: 1,
            places: Vec::new(),
            folders: Vec::new(),
            mru: Vec::new(),
            archive: Vec::new(),
            archive_hours: 12,
            split: Vec::new(),
            ratios: Vec::new(),
            next: 2,
        }
    }
}

fn null_as_zero<'de, D: serde::Deserializer<'de>>(d: D) -> Result<SpaceId, D::Error> {
    Ok(Option::<SpaceId>::deserialize(d)?.unwrap_or(0))
}

impl TabModel {
    /// Make a loaded session safe to use: an older build's pinned-area folders get a space, and a damaged file
    /// (no spaces, folders that are each other's parent, split sizes that don't match the split) can't crash or hang.
    pub fn repair(&mut self) {
        if self.spaces.is_empty() {
            self.spaces = Self::default().spaces;
        }
        if !self.spaces.iter().any(|s| s.id == self.space) {
            self.space = self.spaces[0].id;
        }
        let spaces: Vec<SpaceId> = self.spaces.iter().map(|s| s.id).collect();
        let first = spaces[0];
        for p in &mut self.places {
            if !spaces.contains(&p.space) {
                p.space = first;
            }
        }
        for i in 0..self.folders.len() {
            let id = self.folders[i].id;
            if self.folders[i].space == 0 {
                self.folders[i].pinned = true;
                self.folders[i].space = self.places.iter().find(|p| p.folder == Some(id)).map_or(first, |p| p.space);
            }
            if !spaces.contains(&self.folders[i].space) {
                self.folders[i].space = first;
            }
        }
        // A parent chain longer than the folders there are loops: cut it at this folder.
        for i in 0..self.folders.len() {
            let mut parent = self.folders[i].parent;
            let mut steps = 0;
            while let Some(id) = parent {
                steps += 1;
                if steps > self.folders.len() {
                    self.folders[i].parent = None;
                    break;
                }
                parent = self.folders.iter().find(|f| f.id == id).and_then(|f| f.parent);
            }
        }
        // A nested folder lives where its top folder does, and a tab where its folder does.
        for i in 0..self.folders.len() {
            let mut top = i;
            while let Some(parent) = self.folders[top].parent.and_then(|id| self.folders.iter().position(|f| f.id == id)) {
                top = parent;
            }
            (self.folders[i].space, self.folders[i].pinned) = (self.folders[top].space, self.folders[top].pinned);
        }
        for p in &mut self.places {
            match p.folder.and_then(|id| self.folders.iter().find(|f| f.id == id)) {
                Some(f) => (p.space, p.pinned) = (f.space, f.pinned),
                None => p.folder = None,
            }
        }
        self.split.retain(|t| self.places.iter().any(|p| p.id == *t));
        if self.split.len() < 2 || self.split.len() > MAX_SPLIT {
            self.split.clear();
        }
        if self.ratios.len() != self.split.len() {
            self.ratios = vec![1.0 / self.split.len().max(1) as f64; self.split.len()];
        }
        let top = self.spaces.iter().map(|s| s.id).chain(self.folders.iter().map(|f| f.id)).max().unwrap_or(0);
        self.next = self.next.max(top + 1);
    }

    fn next_id(&mut self) -> u64 {
        self.next += 1;
        self.next - 1
    }

    pub fn place(&self, id: TabId) -> Option<&Place> {
        self.places.iter().find(|p| p.id == id)
    }

    /// The tab shown in the current space that was opened from bookmark `bookmark`.
    pub fn bookmark_tab(&self, bookmark: i64) -> Option<TabId> {
        self.places.iter().find(|p| p.bookmark == Some(bookmark) && self.visible(p.id)).map(|p| p.id)
    }

    /// Tab `id` was opened from bookmark `bookmark`.
    pub fn set_bookmark(&mut self, id: TabId, bookmark: i64) {
        if let Some(p) = self.place_mut(id) {
            p.bookmark = Some(bookmark);
        }
    }

    fn place_mut(&mut self, id: TabId) -> Option<&mut Place> {
        self.places.iter_mut().find(|p| p.id == id)
    }

    /// A new tab, at the end of the current space.
    pub fn add(&mut self, id: TabId, now: u64) {
        self.places.push(Place { id, space: self.space, pinned: false, folder: None, used: now, home: None, bookmark: None });
    }

    pub fn remove(&mut self, id: TabId) {
        self.places.retain(|p| p.id != id);
        self.mru.retain(|&t| t != id);
        self.unsplit(id);
    }

    /// The tab was shown: it goes first in the MRU order, and its space is shown.
    pub fn used(&mut self, id: TabId, now: u64) {
        let Some(place) = self.place_mut(id) else { return };
        place.used = now;
        self.space = place.space;
        self.mru.retain(|&t| t != id);
        self.mru.insert(0, id);
    }

    /// Shown in the current space: its own tabs, pinned or not.
    pub fn visible(&self, id: TabId) -> bool {
        self.place(id).is_some_and(|p| p.space == self.space)
    }

    /// The current space's tabs in MRU order (⌃Tab), then the never-used ones.
    pub fn mru_visible(&self) -> Vec<TabId> {
        let mut list: Vec<TabId> = self.mru.iter().copied().filter(|&id| self.visible(id)).collect();
        for p in &self.places {
            if self.visible(p.id) && !list.contains(&p.id) {
                list.push(p.id);
            }
        }
        list
    }

    /// The ⌃Tab switcher's order: mru_visible with a split as one entry (its most recent pane).
    pub fn switcher_order(&self) -> Vec<TabId> {
        let mut seen_split = false;
        let mut list = Vec::new();
        for id in self.mru_visible() {
            if self.split.contains(&id) {
                if seen_split {
                    continue;
                }
                seen_split = true;
            }
            list.push(id);
        }
        list
    }

    // --- Spaces ---

    pub fn new_space(&mut self, name: &str, icon: &str, color: &str) -> SpaceId {
        let id = self.next_id();
        self.spaces.push(Space { id, name: name.into(), icon: icon.into(), color: color.into() });
        id
    }

    /// Change what is given.
    pub fn edit_space(&mut self, id: SpaceId, name: Option<&str>, icon: Option<&str>, color: Option<&str>) {
        let Some(s) = self.spaces.iter_mut().find(|s| s.id == id) else { return };
        if let Some(name) = name {
            s.name = name.into();
        }
        if let Some(icon) = icon {
            s.icon = icon.into();
        }
        if let Some(color) = color {
            s.color = color.into();
        }
    }

    /// Delete a space (never the last one). Returns its unpinned tabs, for the
    /// caller to close; its pinned tabs and their folders go to the first space left, which becomes the current
    /// one if the deleted one was.
    pub fn delete_space(&mut self, id: SpaceId) -> Vec<TabId> {
        if self.spaces.len() < 2 || !self.spaces.iter().any(|s| s.id == id) {
            return Vec::new();
        }
        self.spaces.retain(|s| s.id != id);
        let first = self.spaces[0].id;
        self.folders.retain(|f| f.space != id || f.pinned);
        for f in &mut self.folders {
            if f.space == id {
                f.space = first;
            }
        }
        for p in &mut self.places {
            if p.pinned && p.space == id {
                p.space = first;
            }
        }
        if self.space == id {
            self.space = self.spaces[0].id;
        }
        self.places.iter().filter(|p| p.space == id && !p.pinned).map(|p| p.id).collect()
    }

    /// Show a space. Returns the tab to select: the space's most recent tab,
    /// else the most recent pinned one, else None (the caller opens one).
    pub fn switch_space(&mut self, id: SpaceId) -> Option<TabId> {
        if !self.spaces.iter().any(|s| s.id == id) {
            return None;
        }
        self.space = id;
        let mru = self.mru_visible();
        let own = mru.iter().find(|&&t| self.place(t).is_some_and(|p| !p.pinned)).copied();
        own.or(mru.first().copied())
    }

    /// The space `step` places after (or before) the current one, wrapping.
    pub fn space_by_step(&self, step: i64) -> SpaceId {
        let n = self.spaces.len() as i64;
        let i = self.spaces.iter().position(|s| s.id == self.space).unwrap_or(0) as i64;
        self.spaces[(i + step).rem_euclid(n) as usize].id
    }

    /// A tab into a space, first among its tabs (out of any folder, unpinned).
    pub fn move_to_space(&mut self, tab: TabId, space: SpaceId) {
        if !self.spaces.iter().any(|s| s.id == space) {
            return;
        }
        let Some(from) = self.places.iter().position(|p| p.id == tab) else { return };
        let mut place = self.places.remove(from);
        place.space = space;
        place.pinned = false;
        place.folder = None;
        let at = self.places.iter().position(|p| p.space == space && !p.pinned).unwrap_or(self.places.len());
        self.places.insert(at, place);
    }

    // --- Pins and folders ---

    /// Pinned tabs get their home (`url_of` the tab now) when they have none; unpinned ones lose it.
    pub fn set_homes(&mut self, url_of: impl Fn(TabId) -> Option<String>) {
        for p in &mut self.places {
            if !p.pinned {
                p.home = None;
            } else if p.home.is_none() {
                p.home = url_of(p.id);
            }
        }
    }

    /// Close a pinned tab without losing it (⌘W, its ×): it leaves the split and stays pinned; returns its home,
    /// where it opens again (None: not pinned, close it for real).
    pub fn unload(&mut self, tab: TabId) -> Option<String> {
        let home = self.place(tab).filter(|p| p.pinned).map(|p| p.home.clone().unwrap_or_default())?;
        self.unsplit(tab);
        Some(home)
    }

    /// Pin a tab (last in its space's pinned grid) or unpin it.
    pub fn pin(&mut self, tab: TabId, pinned: bool) {
        let Some(from) = self.places.iter().position(|p| p.id == tab) else { return };
        let mut place = self.places.remove(from);
        place.folder = None;
        let at = if pinned && !place.pinned { self.places.iter().rposition(|p| p.pinned).map_or(0, |i| i + 1) } else { from };
        place.pinned = pinned;
        self.places.insert(at, place);
    }

    /// A folder in the current space, in its pinned area (`pinned`) or among its tabs; with a
    /// colour it is a tab group.
    pub fn new_folder(&mut self, name: &str, pinned: bool, parent: Option<FolderId>, color: Option<&str>) -> FolderId {
        let id = self.next_id();
        let space = self.space;
        let parent = parent.filter(|p| self.folders.iter().any(|f| f.id == *p && f.space == space && f.pinned == pinned));
        self.folders.push(Folder { id, name: name.into(), space, pinned, parent, color: color.map(Into::into), open: true });
        id
    }

    pub fn edit_folder(&mut self, id: FolderId, name: Option<&str>, color: Option<Option<&str>>, open: Option<bool>) {
        let Some(f) = self.folders.iter_mut().find(|f| f.id == id) else { return };
        if let Some(name) = name {
            f.name = name.into();
        }
        if let Some(color) = color {
            f.color = color.map(Into::into);
        }
        if let Some(open) = open {
            f.open = open;
        }
    }

    /// Delete a folder: its tabs and folders go to its parent.
    pub fn delete_folder(&mut self, id: FolderId) {
        let Some(folder) = self.folders.iter().find(|f| f.id == id).cloned() else { return };
        self.folders.retain(|f| f.id != id);
        for f in &mut self.folders {
            if f.parent == Some(id) {
                f.parent = folder.parent;
            }
        }
        for p in &mut self.places {
            if p.folder == Some(id) {
                p.folder = folder.parent;
            }
        }
    }

    /// Put a tab in a folder (None: out of any). A pinned-area folder pins it.
    pub fn move_to_folder(&mut self, tab: TabId, folder: Option<FolderId>) {
        let target = folder.and_then(|id| self.folders.iter().find(|f| f.id == id)).map(|f| (f.space, f.pinned));
        let Some(p) = self.place_mut(tab) else { return };
        match target {
            Some((space, pinned)) => {
                p.folder = folder;
                p.pinned = pinned;
                p.space = space;
            }
            None => p.folder = None,
        }
    }

    /// A tab dropped on tab `dst`: it goes where `dst` is (its space, folder, the pinned grid or not), just before it.
    pub fn move_before(&mut self, tab: TabId, dst: TabId) {
        self.move_next_to(tab, dst, 0);
    }

    /// The same, just after `dst` (a drag let go under the last row).
    pub fn move_after(&mut self, tab: TabId, dst: TabId) {
        self.move_next_to(tab, dst, 1);
    }

    fn move_next_to(&mut self, tab: TabId, dst: TabId, offset: usize) {
        if tab == dst {
            return;
        }
        let Some(to) = self.place(dst).cloned() else { return };
        let Some(from) = self.places.iter().position(|p| p.id == tab) else { return };
        let mut place = self.places.remove(from);
        place.space = to.space;
        place.pinned = to.pinned;
        place.folder = to.folder;
        let at = self.places.iter().position(|p| p.id == dst).map_or(self.places.len(), |i| i + offset);
        self.places.insert(at, place);
    }

    /// A folder (or tab group) dragged onto sibling folder `dst`: it goes just before it, or after it with `after`.
    /// Only among folders of the same space, area (pinned or not) and parent.
    pub fn move_folder(&mut self, folder: FolderId, dst: FolderId, after: bool) {
        let (Some(from), Some(to)) = (self.folders.iter().position(|f| f.id == folder), self.folders.iter().position(|f| f.id == dst)) else { return };
        let (a, b) = (&self.folders[from], &self.folders[to]);
        if folder == dst || a.space != b.space || a.pinned != b.pinned || a.parent != b.parent {
            return;
        }
        let f = self.folders.remove(from);
        let at = self.folders.iter().position(|f| f.id == dst).unwrap() + after as usize;
        self.folders.insert(at, f);
    }

    /// Whether a tab shows in the sidebar: every folder above it is open.
    pub fn unfolded(&self, tab: TabId) -> bool {
        let mut folder = self.place(tab).and_then(|p| p.folder);
        while let Some(id) = folder {
            let Some(f) = self.folders.iter().find(|f| f.id == id) else { return true };
            if !f.open {
                return false;
            }
            folder = f.parent;
        }
        true
    }

    // --- Tidy (tidy_tabs) ---

    /// The current space's tabs in no folder and not pinned.
    pub fn loose(&self) -> Vec<TabId> {
        self.places.iter().filter(|p| p.space == self.space && !p.pinned && p.folder.is_none()).map(|p| p.id).collect()
    }

    /// Make a tab group of each named list of loose tabs (two tabs or more).
    pub fn apply_groups(&mut self, groups: &[(String, Vec<TabId>)]) {
        let loose = self.loose();
        for (name, tabs) in groups {
            let tabs: Vec<TabId> = tabs.iter().copied().filter(|t| loose.contains(t)).collect();
            if tabs.len() < 2 {
                continue;
            }
            let color = GROUP_COLORS[self.folders.len() % GROUP_COLORS.len()];
            let folder = self.new_folder(name, false, None, Some(color));
            for tab in tabs {
                self.move_to_folder(tab, Some(folder));
            }
        }
    }

    // --- Archive ---

    /// Only persistable unpinned tabs unused for `archive_hours`, never the active tab or a split pane.
    pub fn archive_due(&self, now: u64, active: Option<TabId>, allowed: impl Fn(TabId) -> bool) -> Vec<TabId> {
        if self.archive_hours == 0 {
            return Vec::new();
        }
        let after = self.archive_hours * 3600;
        self.places
            .iter()
            .filter(|p| !p.pinned && Some(p.id) != active && !self.split.contains(&p.id))
            .filter(|p| now.saturating_sub(p.used) >= after && allowed(p.id))
            .map(|p| p.id)
            .collect()
    }

    pub fn archived(&mut self, url: String, title: String, now: u64) {
        self.archive.insert(0, Archived { url, title, closed: now });
        self.archive.truncate(MAX_ARCHIVE);
    }

    /// Take an archived tab out of the list (to reopen it).
    pub fn unarchive(&mut self, index: usize) -> Option<Archived> {
        (index < self.archive.len()).then(|| self.archive.remove(index))
    }

    // --- Split view ---

    /// Show these tabs side by side (2..=4, equal widths); fewer than two closes it.
    pub fn set_split(&mut self, tabs: &[TabId]) {
        let mut list: Vec<TabId> = Vec::new();
        for &t in tabs {
            if self.place(t).is_some() && !list.contains(&t) && list.len() < MAX_SPLIT {
                list.push(t);
            }
        }
        if list.len() < 2 {
            self.close_split();
            return;
        }
        self.ratios = vec![1.0 / list.len() as f64; list.len()];
        self.split = list;
    }

    /// Put `tab` beside the split `active` is in (or beside `active` alone), at its left or right end. False:
    /// nothing changed (the tab is `active`, or the split is full).
    pub fn split_beside(&mut self, active: TabId, tab: TabId, left: bool) -> bool {
        if tab == active || self.place(tab).is_none() {
            return false;
        }
        let mut list = if self.split.contains(&active) { self.split.clone() } else { vec![active] };
        list.retain(|&t| t != tab);
        if list.len() >= MAX_SPLIT {
            return false;
        }
        if left {
            list.insert(0, tab);
        } else {
            list.push(tab);
        }
        self.set_split(&list);
        true
    }

    /// Take `tab` out of the split (its pin and place stay); fewer than two left closes the split.
    pub fn unsplit(&mut self, tab: TabId) {
        if self.split.contains(&tab) {
            let rest: Vec<TabId> = self.split.iter().copied().filter(|&t| t != tab).collect();
            self.set_split(&rest);
        }
    }

    /// The split's row dropped on tab `dst`: each of its tabs goes just before it, in split order. Tabs in the
    /// pinned grid stay there.
    pub fn move_split_before(&mut self, dst: TabId) {
        if self.split.contains(&dst) {
            return;
        }
        for t in self.split.clone() {
            if self.place(t).is_some_and(|p| !(p.pinned && p.folder.is_none())) {
                self.move_before(t, dst);
            }
        }
    }

    pub fn close_split(&mut self) {
        self.split.clear();
        self.ratios.clear();
    }

    /// Drag divider `i` (between pane i and i+1) to `at` (0..1 of the width).
    pub fn set_divider(&mut self, i: usize, at: f64) {
        if i + 1 >= self.ratios.len() {
            return;
        }
        let start: f64 = self.ratios[..i].iter().sum();
        let pair = self.ratios[i] + self.ratios[i + 1];
        let left = (at - start).clamp(MIN_PANE.min(pair / 2.0), pair - MIN_PANE.min(pair / 2.0));
        self.ratios[i] = left;
        self.ratios[i + 1] = pair - left;
    }
}

/// The panes' rects (x, width) across `width` points, `gap` between them.
pub fn split_rects(width: f64, ratios: &[f64], gap: f64) -> Vec<(f64, f64)> {
    let n = ratios.len() as f64;
    let room = (width - gap * (n - 1.0)).max(0.0);
    let mut x = 0.0;
    ratios
        .iter()
        .map(|r| {
            let w = room * r;
            let rect = (x, w);
            x += w + gap;
            rect
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(n: u64) -> TabModel {
        let mut m = TabModel::default();
        for id in 1..=n {
            m.add(id, 0);
        }
        m
    }

    #[test]
    fn old_session_pinned_folders_get_a_space() {
        let json = r#"{"spaces":[{"id":1,"name":"P","icon":"home","color":"blue"},{"id":5,"name":"W","icon":"work","color":"red"}],
            "space":5,"places":[{"id":9,"space":5,"pinned":true,"folder":7,"used":0}],
            "folders":[{"id":7,"name":"Pins","space":null,"parent":null,"color":null,"open":true},
                       {"id":8,"name":"Work","space":5,"parent":null,"color":null,"open":true}],
            "mru":[],"archive":[],"archive_hours":12,"split":[],"ratios":[],"next":10}"#;
        let mut m: TabModel = serde_json::from_str(json).unwrap();
        m.repair();
        assert_eq!((m.folders[0].space, m.folders[0].pinned), (5, true));
        assert_eq!((m.folders[1].space, m.folders[1].pinned), (5, false));

        // A pinned folder's tabs in two spaces, and a folder nested in it: all go where the folder does.
        let json = json.replace(r#""places":[{"id":9,"space":5,"pinned":true,"folder":7,"used":0}]"#,
            r#""places":[{"id":9,"space":5,"pinned":true,"folder":7,"used":0},{"id":10,"space":1,"pinned":true,"folder":6,"used":0}]"#)
            .replace(r#""folders":["#, r#""folders":[{"id":6,"name":"Sub","space":null,"parent":7,"color":null,"open":true},"#);
        let mut m: TabModel = serde_json::from_str(&json).unwrap();
        m.repair();
        assert!(m.folders.iter().all(|f| f.space == 5));
        assert!(m.places.iter().all(|p| p.space == 5 && p.pinned));
    }

    #[test]
    fn damaged_session_is_repaired() {
        let mut m = model(3);
        m.spaces.clear();
        m.folders.push(Folder { id: 50, name: "a".into(), space: 1, pinned: false, parent: Some(51), color: None, open: true });
        m.folders.push(Folder { id: 51, name: "b".into(), space: 1, pinned: false, parent: Some(50), color: None, open: true });
        m.places[0].folder = Some(50);
        m.split = vec![1, 2];
        m.ratios = vec![1.0];
        m.repair();
        assert_eq!(m.spaces.len(), 1);
        assert!(m.unfolded(1));
        assert_eq!(m.ratios.len(), 2);
        assert_eq!(m.switch_space(m.spaces[0].id).is_some(), true);
        assert!(m.next > 51);
    }

    #[test]
    fn spaces_have_their_own_tabs() {
        let mut m = model(2);
        let work = m.new_space("Work", "briefcase", "green");
        assert_eq!(m.switch_space(work), None);
        m.add(3, 0);
        m.used(3, 1);
        assert!(m.visible(3) && !m.visible(1));
        m.used(1, 2);
        assert_eq!(m.space, 1, "showing a tab shows its space");
        assert_eq!(m.switch_space(work), Some(3));
        m.move_to_space(3, 1);
        assert!(!m.visible(3));
        assert_eq!(m.space_by_step(1), 1);
        assert_eq!(m.space_by_step(-1), 1);
        m.edit_space(work, Some("Job"), None, None);
        assert_eq!(m.spaces[1].name, "Job");
    }

    #[test]
    fn deleting_a_space_closes_its_tabs_but_keeps_pins() {
        let mut m = model(1);
        let work = m.new_space("Work", "", "");
        m.switch_space(work);
        m.add(2, 0);
        m.add(3, 0);
        m.pin(3, true);
        assert_eq!(m.delete_space(work), vec![2]);
        assert_eq!(m.space, 1);
        assert!(m.visible(3));
        assert!(m.delete_space(1).is_empty(), "the last space stays");
    }

    #[test]
    fn pinned_tabs_and_folders_stay_in_their_space() {
        let mut m = model(2);
        m.pin(1, true);
        let docs = m.new_folder("Docs", true, None, None);
        let work = m.new_space("Work", "", "");
        assert_eq!(m.switch_space(work), None, "a new space has no tab to show");
        assert!(!m.visible(1) && !m.visible(2));
        m.add(3, 0);
        m.pin(3, true);
        assert_eq!(m.place(3).unwrap().space, work);
        m.used(1, 5);
        assert_eq!(m.space, 1, "showing a pinned tab shows its space");
        m.pin(1, false);
        assert_eq!(m.place(1).unwrap().space, 1);
        // Deleting a space keeps its pins and their folders, in the first space left.
        m.delete_space(1);
        assert_eq!(m.folders.iter().find(|f| f.id == docs).unwrap().space, work);
    }

    #[test]
    fn folders_nest_and_fold() {
        let mut m = model(2);
        let outer = m.new_folder("Docs", true, None, None);
        let inner = m.new_folder("Rust", true, Some(outer), None);
        m.move_to_folder(1, Some(inner));
        assert!(m.place(1).unwrap().pinned);
        assert!(m.unfolded(1));
        m.edit_folder(outer, None, None, Some(false));
        assert!(!m.unfolded(1));
        m.delete_folder(inner);
        assert_eq!(m.place(1).unwrap().folder, Some(outer));
        let group = m.new_folder("News", false, None, Some("blue"));
        m.move_to_folder(2, Some(group));
        assert!(!m.place(2).unwrap().pinned);
        assert_eq!(m.loose(), Vec::<TabId>::new());
    }

    #[test]
    fn folders_reorder_among_their_siblings() {
        let mut m = model(0);
        let a = m.new_folder("A", false, None, Some("blue"));
        let b = m.new_folder("B", false, None, Some("green"));
        let c = m.new_folder("C", false, None, None);
        let inner = m.new_folder("Inner", false, Some(a), None);
        let order = |m: &TabModel| m.folders.iter().map(|f| f.id).collect::<Vec<_>>();
        m.move_folder(c, a, false);
        assert_eq!(order(&m), vec![c, a, b, inner]);
        m.move_folder(c, b, true);
        assert_eq!(order(&m), vec![a, b, c, inner]);
        m.move_folder(inner, b, false);
        assert_eq!(order(&m), vec![a, b, c, inner], "not a sibling: stays");
    }

    #[test]
    fn drops_into_groups_and_folders() {
        let mut m = model(4);
        let group = m.new_folder("Reading", false, None, Some("blue"));
        let plain = m.new_folder("Plain", false, None, None);
        let nested = m.new_folder("Inner", false, Some(plain), None);
        // Onto a group's header, a folder's, a nested folder's.
        m.move_to_folder(1, Some(group));
        m.move_to_folder(2, Some(group));
        m.move_to_folder(3, Some(nested));
        assert_eq!(m.place(1).unwrap().folder, Some(group));
        assert_eq!(m.place(3).unwrap().folder, Some(nested));
        // Reorder within the group: 2 onto 1 goes before it.
        m.move_before(2, 1);
        let order: Vec<TabId> = m.places.iter().filter(|p| p.folder == Some(group)).map(|p| p.id).collect();
        assert_eq!(order, vec![2, 1]);
        // Onto a tab in the space's root: out of the group, before that tab.
        m.move_before(1, 4);
        assert_eq!(m.place(1).unwrap().folder, None);
        assert_eq!(m.places.iter().map(|p| p.id).collect::<Vec<_>>(), vec![2, 3, 1, 4]);
        // After the last tab: last, in its folder.
        m.move_after(2, 4);
        assert_eq!(m.places.iter().map(|p| p.id).collect::<Vec<_>>(), vec![3, 1, 4, 2]);
        m.move_before(2, 3);
        // Onto the space's header: out of any folder, first in the space.
        m.move_to_space(2, 1);
        assert_eq!(m.place(2).unwrap().folder, None);
        assert_eq!(m.loose()[0], 2);
        // Onto a tab inside the nested folder: into it.
        m.move_before(4, 3);
        assert_eq!(m.place(4).unwrap().folder, Some(nested));
        // A folded group still takes a drop on its header.
        m.edit_folder(group, None, None, Some(false));
        m.move_to_folder(4, Some(group));
        assert_eq!(m.place(4).unwrap().folder, Some(group));
        assert!(!m.unfolded(4));
    }

    #[test]
    fn pinned_grid_order() {
        let mut m = model(4);
        m.pin(3, true);
        m.pin(1, true);
        let pinned = |m: &TabModel| m.places.iter().filter(|p| p.pinned).map(|p| p.id).collect::<Vec<_>>();
        assert_eq!(pinned(&m), vec![3, 1], "pinned last in the grid");
        // A pinned tile dropped on another goes before it.
        m.move_before(1, 3);
        assert_eq!(pinned(&m), vec![1, 3]);
        // A tab row dropped on a tile is pinned there.
        m.move_before(4, 3);
        assert_eq!(pinned(&m), vec![1, 4, 3]);
        assert!(m.place(4).unwrap().folder.is_none());
        // A tile dropped on a tab row of another space is unpinned there, in that row's space.
        let work = m.new_space("Work", "", "");
        m.switch_space(work);
        m.add(5, 0);
        m.move_before(4, 5);
        assert_eq!(pinned(&m), vec![1, 3]);
        assert_eq!(m.place(4).unwrap().space, work);
        // It survives saving.
        let saved: TabModel = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
        assert_eq!(pinned(&saved), vec![1, 3]);
    }

    #[test]
    fn split_beside_a_drop() {
        let mut m = model(6);
        assert!(!m.split_beside(1, 1, false), "the active tab on its own page");
        assert!(m.split_beside(1, 2, false));
        assert_eq!(m.split, vec![1, 2]);
        assert!(m.split_beside(1, 3, true));
        assert_eq!(m.split, vec![3, 1, 2]);
        assert!(m.split_beside(1, 2, true), "a pane moves to the side it was dropped on");
        assert_eq!(m.split, vec![2, 3, 1]);
        assert!(m.split_beside(1, 4, false));
        assert!(!m.split_beside(1, 5, false), "four panes at most");
        assert_eq!(m.split, vec![2, 3, 1, 4]);
        assert!((m.ratios.iter().sum::<f64>() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn tidy_groups_loose_tabs() {
        let mut m = model(4);
        m.pin(4, true);
        m.apply_groups(&[("Shop".into(), vec![1, 2, 4]), ("One".into(), vec![3])]);
        assert_eq!(m.folders.len(), 1);
        assert_eq!(m.folders[0].color.as_deref(), Some("blue"));
        assert_eq!(m.place(1).unwrap().folder, Some(m.folders[0].id));
        assert_eq!(m.place(4).unwrap().folder, None, "pinned tabs are not loose");
        assert_eq!(m.loose(), vec![3]);
    }

    #[test]
    fn archive_after_hours_unused() {
        let mut m = model(4);
        let h = 3600;
        m.used(1, 0);
        m.used(2, 11 * h);
        m.pin(3, true);
        m.set_split(&[1, 4]);
        assert_eq!(m.archive_due(12 * h, Some(2), |_| true), Vec::<TabId>::new(), "split panes stay");
        m.close_split();
        assert_eq!(m.archive_due(12 * h, Some(2), |_| true), vec![1, 4]);
        assert_eq!(m.archive_due(12 * h, Some(2), |id| id != 1), vec![4], "leave private tabs open");
        assert_eq!(m.archive_due(23 * h, Some(1), |_| true), vec![2, 4]);
        m.archive_hours = 0;
        assert!(m.archive_due(100 * h, None, |_| true).is_empty());
        m.archived("https://a".into(), "A".into(), 1);
        m.archived("https://b".into(), "B".into(), 2);
        assert_eq!(m.unarchive(0).unwrap().title, "B");
        assert!(m.unarchive(5).is_none());
    }

    #[test]
    fn mru_order() {
        let mut m = model(3);
        m.used(1, 1);
        m.used(3, 2);
        m.used(2, 3);
        assert_eq!(m.mru_visible(), vec![2, 3, 1]);
        m.used(3, 4);
        assert_eq!(m.mru_visible(), vec![3, 2, 1]);
        m.remove(2);
        m.add(4, 5);
        assert_eq!(m.mru_visible(), vec![3, 1, 4], "unused tabs come last");
    }

    #[test]
    fn split_layout() {
        let mut m = model(5);
        m.set_split(&[1, 2, 3, 4, 5]);
        assert_eq!(m.split, vec![1, 2, 3, 4]);
        m.set_split(&[1, 1]);
        assert!(m.split.is_empty(), "one tab is no split");
        m.set_split(&[1, 2]);
        assert_eq!(split_rects(1006.0, &m.ratios, 6.0), vec![(0.0, 500.0), (506.0, 500.0)]);
        m.set_divider(0, 0.3);
        assert!((m.ratios[0] - 0.3).abs() < 1e-9 && (m.ratios[1] - 0.7).abs() < 1e-9);
        m.set_divider(0, 0.99);
        assert!((m.ratios[1] - MIN_PANE).abs() < 1e-9, "panes keep a minimum width");
        m.set_split(&[1, 2, 3]);
        m.set_divider(1, 0.5);
        assert!((m.ratios.iter().sum::<f64>() - 1.0).abs() < 1e-9);
        let rects = split_rects(312.0, &m.ratios, 6.0);
        assert_eq!(rects.len(), 3);
        assert!((rects[2].0 + rects[2].1 - 312.0).abs() < 1e-9);
        m.remove(2);
        assert_eq!(m.split, vec![1, 3], "closing a pane leaves the others split");
        m.remove(3);
        assert!(m.split.is_empty(), "one pane left is no split");
    }

    #[test]
    fn unsplit_keeps_the_pin() {
        let mut m = model(3);
        m.pin(1, true);
        m.set_split(&[1, 2, 3]);
        m.unsplit(1);
        assert_eq!(m.split, vec![2, 3]);
        assert!(m.place(1).unwrap().pinned, "out of the split, still pinned");
        m.set_split(&[1, 2]);
        m.close_split();
        assert!(m.place(1).unwrap().pinned && m.split.is_empty());
        m.set_split(&[1, 2]);
        m.unsplit(2);
        assert!(m.split.is_empty() && m.place(1).unwrap().pinned);
    }

    #[test]
    fn moving_a_split_moves_all_its_tabs() {
        let mut m = model(5);
        let group = m.new_folder("G", false, None, Some("blue"));
        m.move_to_folder(5, Some(group));
        m.set_split(&[3, 1]);
        m.move_split_before(5);
        assert_eq!(m.places.iter().map(|p| p.id).collect::<Vec<_>>(), vec![2, 4, 3, 1, 5]);
        assert_eq!(m.place(3).unwrap().folder, Some(group));
        assert_eq!(m.place(1).unwrap().folder, Some(group));
        assert_eq!(m.split, vec![3, 1], "still split");
        // A pinned pane stays in the grid.
        m.pin(2, true);
        m.set_split(&[2, 4]);
        m.move_split_before(3);
        assert!(m.place(2).unwrap().pinned);
        assert_eq!(m.place(4).unwrap().folder, Some(group));
    }

    #[test]
    fn closing_a_pinned_tab_unloads_it() {
        let mut m = model(3);
        m.pin(1, true);
        m.set_homes(|id| Some(format!("https://{id}")));
        assert_eq!(m.place(1).unwrap().home.as_deref(), Some("https://1"));
        assert_eq!(m.place(2).unwrap().home, None, "only pinned tabs have a home");
        // The home stays as the page moves on.
        m.set_homes(|_| Some("https://elsewhere".into()));
        assert_eq!(m.place(1).unwrap().home.as_deref(), Some("https://1"));
        m.set_split(&[1, 2, 3]);
        assert_eq!(m.unload(1).as_deref(), Some("https://1"));
        assert!(m.place(1).unwrap().pinned, "still pinned");
        assert_eq!(m.split, vec![2, 3], "out of the split");
        assert_eq!(m.unload(2), None, "an unpinned tab really closes");
        m.pin(1, false);
        m.set_homes(|_| None);
        assert_eq!(m.place(1).unwrap().home, None, "unpinned, the home goes");
        // A session saved before homes existed still loads.
        let old = r#"{"id":1,"space":1,"pinned":true,"folder":null,"used":0}"#;
        assert_eq!(serde_json::from_str::<Place>(old).unwrap().home, None);
    }

    #[test]
    fn switcher_shows_a_split_once() {
        let mut m = model(4);
        for (t, id) in [1, 2, 3, 4].into_iter().enumerate() {
            m.used(id, t as u64);
        }
        m.set_split(&[2, 3]);
        assert_eq!(m.switcher_order(), vec![4, 3, 1]);
    }
}
