//! The pinned grid in Start. Folder ids survive a rename, a move and changes to shortcuts.
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StartPins(pub Vec<Pin>);

/// An app is still a string, so old lists of ids work as they are.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Pin {
    App(String),
    Folder(Folder),
    /// A heading in the existing ordered list, never an app or a folder.
    Section {
        section: u32,
        name: String,
    },
}

/// A contiguous run of top-level tiles. Zero is the original ungrouped grid.
/// The start index counts tiles only, matching the coordinates used by Drag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub id: u32,
    pub name: String,
    pub start: usize,
    pub len: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    pub id: u32,
    pub name: String,
    pub apps: Vec<String>,
}

/// A drag refers to an item, never to its position in a list that may change under the pointer.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Tile {
    App(String),
    Folder(u32),
}

/// A boundary before the given slot, or the shortcut at that slot in the displayed grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Between(usize),
    Over(usize),
    /// A group and a boundary within it, including an empty group's header.
    Place(u32, usize),
}

impl Zone {
    /// Fractions of the cell width and height. Leave the gutters free for insertion.
    pub fn at(slot: usize, x: f32, y: f32) -> Self {
        if (0.25..=0.75).contains(&x) && (0.1..=0.9).contains(&y) {
            Self::Over(slot)
        } else {
            Self::Between(slot + usize::from(x > 0.5))
        }
    }
}

/// Indices in a target refer to the unmodified grid, even while the neighbours slide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Cancel,
    Insert,
    Wait(usize),
    Group(usize),
    Out,
    Place(u32, usize),
}

pub struct Drag {
    pub folder: Option<u32>,
    pub tiles: Vec<Tile>,
    pub from: usize,
    pub gap: usize,
    pub target: Target,
    sections: Vec<Section>,
}

impl Drag {
    pub fn new(pins: &StartPins, folder: Option<u32>, pin: &Tile) -> Option<Self> {
        let tiles = pins.tiles(folder)?;
        let from = tiles.iter().position(|t| t == pin)?;
        let sections = if folder.is_none() { pins.sections() } else { vec![] };
        Some(Self { folder, tiles, from, gap: from, target: Target::Cancel, sections })
    }

    /// The held tile leaves a hole. All intervening tiles move one place towards its old position.
    pub fn position(&self, i: usize) -> usize {
        if i == self.from {
            return self.gap;
        }
        let compact = i - usize::from(i > self.from);
        compact + usize::from(compact >= self.gap)
    }

    /// The edges of each cell and the space between cells are insertion points.
    /// Keep a potential group under the pointer until it is armed or the pointer leaves.
    pub fn aim(&mut self, zone: Option<Zone>, outside_folder: bool) {
        // In a sectioned grid insertion is shown by a caret. Shifting cells
        // through an intervening heading would suggest changing other groups.
        if self.sections.len() > 1 {
            self.gap = self.from;
            self.target = match zone {
                Some(Zone::Place(id, at)) => Target::Place(id, at),
                Some(Zone::Over(i)) if i < self.tiles.len() && i != self.from => {
                    if matches!(self.tiles[self.from], Tile::Folder(_)) {
                        let Some(s) = self.sections.iter().find(|s| (s.start..s.start + s.len).contains(&i)) else { return };
                        Target::Place(s.id, i - s.start)
                    } else if matches!(self.tiles[i], Tile::Folder(_)) || self.target == Target::Group(i) {
                        Target::Group(i)
                    } else {
                        Target::Wait(i)
                    }
                }
                _ => Target::Cancel,
            };
            return;
        }
        let slot = match zone {
            None | Some(Zone::Place(..)) => {
                self.target = if self.folder.is_some() && outside_folder { Target::Out } else { Target::Cancel };
                self.gap = self.from;
                return;
            }
            Some(Zone::Between(edge)) => edge - usize::from(edge > self.gap),
            Some(Zone::Over(slot)) => {
                if slot != self.gap && slot < self.tiles.len() && self.folder.is_none() && matches!(self.tiles[self.from], Tile::App(_)) {
                    let compact = slot - usize::from(slot > self.gap);
                    let i = compact + usize::from(compact >= self.from);
                    self.target = if matches!(self.tiles[i], Tile::Folder(_)) || self.target == Target::Group(i) { Target::Group(i) } else { Target::Wait(i) };
                    return;
                }
                slot
            }
        };
        self.gap = slot.min(self.tiles.len() - 1);
        self.target = Target::Insert;
    }

    pub fn preview(&self, i: usize) -> Option<&str> {
        match &self.tiles[self.from] {
            Tile::App(id) if self.target == Target::Group(i) => Some(id),
            _ => None,
        }
    }

    pub fn arm(&mut self) {
        if let Target::Wait(i) = self.target {
            self.target = Target::Group(i);
        }
    }

    pub fn finish(self, pins: &mut StartPins, name: &str) -> bool {
        // The app index may have refreshed while the button was down.
        if pins.tiles(self.folder).as_ref() != Some(&self.tiles) || (self.folder.is_none() && pins.sections() != self.sections) {
            return false;
        }
        match self.target {
            Target::Cancel => false,
            Target::Place(id, at) => pins.place(&self.tiles[self.from], id, at),
            Target::Out => match (self.folder, &self.tiles[self.from]) {
                (Some(id), Tile::App(app)) => pins.move_out(id, app),
                _ => false,
            },
            // Whoever lets go at once means the same as one who waits for the preview.
            Target::Group(i) | Target::Wait(i) => pins.group(&self.tiles[self.from], &self.tiles[i], name),
            Target::Insert => pins.shift(self.folder, &self.tiles[self.from], self.gap as isize - self.from as isize),
        }
    }
}

impl Pin {
    fn matches(&self, tile: &Tile) -> bool {
        match (self, tile) {
            (Pin::App(a), Tile::App(b)) => a == b,
            (Pin::Folder(f), Tile::Folder(id)) => f.id == *id,
            _ => false,
        }
    }
}

impl StartPins {
    pub fn sections(&self) -> Vec<Section> {
        let mut groups = vec![];
        let mut current = Section { id: 0, name: String::new(), start: 0, len: 0 };
        for p in &self.0 {
            if let Pin::Section { section, name } = p {
                let start = current.start + current.len;
                groups.push(current);
                current = Section { id: *section, name: name.clone(), start, len: 0 };
            } else {
                current.len += 1;
            }
        }
        groups.push(current);
        groups
    }

    pub fn name_section(&mut self, id: u32, text: &str) -> Option<u32> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        if id == 0 {
            let taken: HashSet<_> = self.sections().iter().map(|s| s.id).collect();
            let section = (1..).find(|n| !taken.contains(n))?;
            self.0.push(Pin::Section { section, name: text.into() });
            return Some(section);
        }
        for p in &mut self.0 {
            if let Pin::Section { section, name } = p {
                if *section == id {
                    *name = text.into();
                    return Some(id);
                }
            }
        }
        None
    }

    pub fn move_section(&mut self, id: u32, by: isize) {
        let groups = self.sections();
        let Some(i) = groups.iter().position(|s| s.id == id && id != 0) else { return };
        let j = i.saturating_add_signed(by);
        if j == 0 || j >= groups.len() || j == i {
            return;
        }
        let heading = |n: usize| groups[n].start + n - 1;
        let start = heading(i);
        let end = start + 1 + groups[i].len;
        if j < i {
            self.0[heading(j)..end].rotate_right(end - start);
        } else {
            self.0[start..heading(j) + 1 + groups[j].len].rotate_left(end - start);
        }
    }

    pub fn remove_section(&mut self, id: u32) {
        if id == 0 {
            return;
        }
        let groups = self.sections();
        let Some((i, s)) = groups.iter().enumerate().find(|(_, s)| s.id == id) else { return };
        // Move the contents back to the end of the ungrouped area.
        let heading = s.start + i - 1;
        self.0.remove(heading);
        self.0[groups[0].len..heading + s.len].rotate_right(s.len);
    }

    pub fn place(&mut self, tile: &Tile, id: u32, offset: usize) -> bool {
        let Some(from) = self.0.iter().position(|p| p.matches(tile)) else { return false };
        let groups = self.sections();
        let Some((i, s)) = groups.iter().enumerate().find(|(_, s)| s.id == id) else { return false };
        let edge = s.start + i + offset.min(s.len);
        let to = edge - usize::from(from < edge);
        crate::layout::move_item(&mut self.0, from, to);
        from != to
    }

    pub fn from_bar(ids: &[String]) -> Self {
        Self(ids.iter().cloned().map(Pin::App).collect())
    }

    pub fn folder(&self, id: u32) -> Option<&Folder> {
        self.folders().find(|f| f.id == id)
    }

    fn folder_mut(&mut self, id: u32) -> Option<&mut Folder> {
        self.0.iter_mut().find_map(|p| match p {
            Pin::Folder(f) if f.id == id => Some(f),
            _ => None,
        })
    }

    pub fn contains(&self, id: &str) -> bool {
        self.0.iter().any(|p| match p {
            Pin::Section { .. } => false,
            Pin::App(a) => a == id,
            Pin::Folder(f) => f.apps.iter().any(|a| a == id),
        })
    }

    pub fn set_pin(&mut self, id: &str, on: bool) {
        if on {
            if !self.contains(id) {
                let end = self.0.iter().position(|p| matches!(p, Pin::Section { .. })).unwrap_or(self.0.len());
                self.0.insert(end, Pin::App(id.into()));
            }
        } else {
            self.0.retain_mut(|p| match p {
                Pin::Section { .. } => true,
                Pin::App(a) => a != id,
                Pin::Folder(f) => {
                    f.apps.retain(|a| a != id);
                    true
                }
            });
            self.dissolve();
        }
    }

    /// Ctrl+Up/Down moves by a visual row, including across short and empty
    /// sections. A heading is not another column of apps.
    pub fn shift_row(&mut self, tile: &Tile, cols: usize, down: bool) -> bool {
        let Some(from) = self.0.iter().position(|p| p.matches(tile)) else { return false };
        let groups = self.sections();
        let Some((i, s)) = groups.iter().enumerate().find(|(i, s)| (s.start + i..s.start + i + s.len).contains(&from)) else { return false };
        let at = from - s.start - i;
        if down && (at / cols + 1) * cols >= s.len && i + 1 < groups.len() {
            return self.place(tile, groups[i + 1].id, at % cols);
        }
        if !down && at < cols && i > 0 {
            let above = &groups[i - 1];
            return self.place(tile, above.id, above.len.saturating_sub(1) / cols * cols + at);
        }
        let dest = if down { (at + cols).min(s.len - 1) } else { at.saturating_sub(cols) };
        crate::layout::move_item(&mut self.0, from, s.start + i + dest);
        at != dest
    }

    /// Move a tile by some places, up to the end of the grid.
    pub fn shift(&mut self, folder: Option<u32>, tile: &Tile, by: isize) -> bool {
        if folder.is_none() {
            let Some(from) = self.0.iter().position(|p| p.matches(tile)) else { return false };
            let to = from.saturating_add_signed(by).min(self.0.len() - 1);
            crate::layout::move_item(&mut self.0, from, to);
            return from != to;
        }
        let (Some(f), Tile::App(id)) = (folder.and_then(|id| self.folder_mut(id)), tile) else { return false };
        let Some(from) = f.apps.iter().position(|a| a == id) else { return false };
        let to = from.saturating_add_signed(by).min(f.apps.len() - 1);
        crate::layout::move_item(&mut f.apps, from, to);
        from != to
    }
    /// The app next to this one in the grid, for a folder of the two.
    pub fn neighbour(&self, id: &str) -> Option<&str> {
        let at = self.0.iter().position(|p| p.matches(&Tile::App(id.into())))?;
        [Some(at + 1), at.checked_sub(1)].into_iter().flatten().find_map(|i| match self.0.get(i)? {
            Pin::App(a) => Some(a.as_str()),
            Pin::Folder(_) | Pin::Section { .. } => None,
        })
    }
    pub fn folders(&self) -> impl Iterator<Item = &Folder> {
        self.0.iter().filter_map(|p| match p {
            Pin::Folder(f) => Some(f),
            Pin::App(_) | Pin::Section { .. } => None,
        })
    }

    /// A folder with a single app in it is only in the way, and one with none even more.
    fn dissolve(&mut self) {
        for p in &mut self.0 {
            if let Pin::Folder(f) = p {
                if f.apps.len() == 1 {
                    *p = Pin::App(f.apps.remove(0));
                }
            }
        }
        self.0.retain(|p| !matches!(p, Pin::Folder(f) if f.apps.is_empty()));
    }

    pub fn tiles(&self, folder: Option<u32>) -> Option<Vec<Tile>> {
        Some(if let Some(id) = folder {
            self.folder(id)?.apps.iter().cloned().map(Tile::App).collect()
        } else {
            self.0
                .iter()
                .filter_map(|p| match p {
                    Pin::App(a) => Some(Tile::App(a.clone())),
                    Pin::Folder(f) => Some(Tile::Folder(f.id)),
                    Pin::Section { .. } => None,
                })
                .collect()
        })
    }

    /// Use the same available name in the preview and on release.
    pub fn folder_name(&self, base: &str) -> String {
        let mut title = base.to_owned();
        let mut suffix = 2;
        while self.folders().any(|f| f.name == title) {
            title = format!("{base} ({suffix})");
            suffix += 1;
        }
        title
    }

    /// Keep the destination's place. The hovered shortcut is the first child.
    pub fn group(&mut self, from: &Tile, to: &Tile, name: &str) -> bool {
        let Tile::App(app) = from else { return false };
        let index = |t| self.0.iter().position(|p| p.matches(t));
        let (Some(i), Some(j)) = (index(from), index(to)) else { return false };
        if i == j {
            return false;
        }
        match &mut self.0[j] {
            Pin::Section { .. } => return false,
            Pin::Folder(f) => f.apps.push(app.clone()),
            Pin::App(other) => {
                let apps = vec![other.clone(), app.clone()];
                let id = (1..).find(|&id| self.folder(id).is_none()).unwrap();
                self.0[j] = Pin::Folder(Folder { id, name: self.folder_name(name), apps });
            }
        }
        self.0.remove(i);
        true
    }

    pub fn rename(&mut self, id: u32, name: &str) {
        if let Some(f) = self.folder_mut(id).filter(|_| !name.trim().is_empty()) {
            f.name = name.trim().into();
        }
    }

    pub fn ungroup(&mut self, id: u32) {
        let Some(i) = self.0.iter().position(|p| p.matches(&Tile::Folder(id))) else { return };
        if let Pin::Folder(f) = self.0.remove(i) {
            self.0.splice(i..i, f.apps.into_iter().map(Pin::App));
        }
    }

    pub fn move_out(&mut self, folder: u32, app: &str) -> bool {
        let Some(i) = self.0.iter().position(|p| p.matches(&Tile::Folder(folder))) else { return false };
        let Pin::Folder(f) = &mut self.0[i] else { return false };
        let Some(j) = f.apps.iter().position(|a| a == app) else { return false };
        let id = f.apps.remove(j);
        self.0.insert(i + 1, Pin::App(id));
        self.dissolve();
        true
    }

    pub fn mend(&mut self, mut resolve: impl FnMut(&str) -> String) {
        for p in &mut self.0 {
            match p {
                Pin::Section { .. } => {}
                Pin::App(a) => *a = resolve(a),
                Pin::Folder(f) => {
                    for a in &mut f.apps {
                        *a = resolve(a);
                    }
                }
            }
        }
        self.repair();
    }

    /// A shortcut and a program can turn out to refer to the same app.
    pub fn repair(&mut self) {
        let mut apps = HashSet::new();
        let mut folders = HashSet::new();
        let mut sections = HashSet::from([0]);
        self.0.retain_mut(|p| match p {
            Pin::Section { section, name } => {
                if name.trim().is_empty() {
                    return false;
                }
                if !sections.insert(*section) {
                    *section = (1..).find(|id| sections.insert(*id)).unwrap();
                }
                true
            }
            Pin::App(a) => apps.insert(a.clone()),
            Pin::Folder(f) => {
                if !folders.insert(f.id) {
                    f.id = (1..).find(|id| folders.insert(*id)).unwrap();
                }
                f.apps.retain(|a| apps.insert(a.clone()));
                true
            }
        });
        self.dissolve();
    }
}

/// A pin in the layout Windows writes: an app by its id, or the file of a shortcut.
#[derive(Clone, Debug, PartialEq)]
pub enum Exported {
    App(String),
    Link(String),
}

/// The pins in what `Export-StartLayout` writes, in their order. It puts the apps of a folder in a row and does not tell
/// that there was one. `None`: this is something else, such as the layout of Windows 10.
pub fn exported(json: &str) -> Option<Vec<Exported>> {
    let root: serde_json::Value = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    let text = |pin: &serde_json::Value, key: &str| pin.get(key)?.as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let pin = |p| text(p, "desktopAppLink").map(Exported::Link).or_else(|| text(p, "packagedAppId").or_else(|| text(p, "desktopAppId")).map(Exported::App));
    Some(root.get("pinnedList")?.as_array()?.iter().filter_map(pin).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn app(s: &str) -> Tile {
        Tile::App(s.into())
    }

    fn pins() -> StartPins {
        StartPins::from_bar(&["a".into(), "b".into(), "c".into()])
    }

    #[test]
    fn moving_between_rows_does_not_arm_a_folder() {
        let mut p = pins();
        let mut d = Drag::new(&p, None, &app("a")).unwrap();
        d.aim(Some(Zone::at(1, 0.5, 0.5)), false);
        assert_eq!(d.target, Target::Wait(1));
        d.aim(Some(Zone::at(1, 0.5, 0.98)), false);
        d.arm();
        assert_eq!(d.target, Target::Insert);
        d.aim(Some(Zone::at(5, 0.5, 0.5)), false);
        assert_eq!(d.gap, 2);
        assert!(d.finish(&mut p, "Folder"));
        assert_eq!(p.tiles(None).unwrap(), ["b", "c", "a"].map(app));
    }

    #[test]
    fn moves_the_gap_in_both_directions_then_inserts() {
        let mut p = pins();
        let mut d = Drag::new(&p, None, &app("a")).unwrap();
        d.aim(Some(Zone::at(1, 0.95, 0.5)), false);
        assert_eq!([0, 1, 2].map(|i| d.position(i)), [1, 0, 2]);
        d.aim(Some(Zone::at(2, 0.05, 0.5)), false);
        assert_eq!(d.gap, 1);
        d.aim(Some(Zone::at(2, 0.95, 0.5)), false);
        assert!(d.finish(&mut p, "Folder"));
        assert_eq!(p.tiles(None).unwrap(), ["b", "c", "a"].map(app));
        let mut d = Drag::new(&p, None, &app("a")).unwrap();
        d.aim(Some(Zone::at(0, 0.0, 0.5)), false);
        assert!(d.finish(&mut p, "Folder"));
        assert_eq!(p, pins());
    }

    #[test]
    fn only_a_sustained_hover_groups_and_a_changed_grid_cancels() {
        let mut p = pins();
        let mut d = Drag::new(&p, None, &app("c")).unwrap();
        d.aim(Some(Zone::at(0, 0.5, 0.5)), false);
        assert_eq!(d.target, Target::Wait(0));
        d.arm();
        d.aim(Some(Zone::at(0, 0.52, 0.5)), false);
        assert_eq!(d.target, Target::Group(0));
        d.aim(Some(Zone::at(1, 0.5, 0.5)), false);
        assert_eq!(d.target, Target::Wait(1));
        d.aim(None, false);
        d.arm();
        assert!(!d.finish(&mut p, "Folder"));
        assert_eq!(p, pins());
        let mut d = Drag::new(&p, None, &app("c")).unwrap();
        d.aim(Some(Zone::at(0, 0.5, 0.5)), false);
        d.arm();
        p.set_pin("a", false);
        assert!(!d.finish(&mut p, "Folder"));
        assert!(p.folder(1).is_none());
    }

    #[test]
    fn hover_on_a_shifted_app_uses_the_visible_target() {
        let mut p = pins();
        let mut d = Drag::new(&p, None, &app("a")).unwrap();
        d.aim(Some(Zone::at(2, 0.98, 0.5)), false);
        d.aim(Some(Zone::at(0, 0.5, 0.5)), false);
        d.arm();
        assert!(d.finish(&mut p, "Tools"));
        assert_eq!(p.folder(1).unwrap().apps, ["b", "a"]);
        let mut d = Drag::new(&p, None, &app("c")).unwrap();
        d.aim(Some(Zone::at(0, 0.5, 0.5)), false);
        assert_eq!(d.target, Target::Group(0));
        assert!(d.finish(&mut p, "Tools"));
        let mut d = Drag::new(&p, Some(1), &app("c")).unwrap();
        d.aim(Some(Zone::at(0, 0.5, 0.5)), false);
        d.arm();
        assert!(d.finish(&mut p, "Tools"));
        assert_eq!(p.folder(1).unwrap().apps, ["c", "b", "a"]);
        let mut d = Drag::new(&p, Some(1), &app("b")).unwrap();
        d.aim(None, true);
        assert!(d.finish(&mut p, "Tools"));
        p.ungroup(1);
        assert_eq!(p.tiles(None).unwrap(), ["c", "a", "b"].map(app));
    }

    #[test]
    fn reads_the_layout_windows_writes() {
        let json = r#"{"pinnedList":[{"desktopAppLink":"%APPDATA%\\Editor.lnk"},{"packagedAppId":"One!App"},{"secondaryTile":{}},{"desktopAppId":" MSEdge "},{"desktopAppId":""},null]}"#;
        let pins = [Exported::Link(r"%APPDATA%\Editor.lnk".into()), Exported::App("One!App".into()), Exported::App("MSEdge".into())];
        assert_eq!(exported(&format!("\u{feff}{json}")), Some(pins.into()));
        assert!(["", "{}", "<LayoutModificationTemplate/>", r#"{"pinnedList":1}"#].iter().all(|s| exported(s).is_none()));
    }
    #[test]
    fn letting_go_over_an_app_makes_a_folder_at_once() {
        let mut p = pins();
        let mut d = Drag::new(&p, None, &app("c")).unwrap();
        d.aim(Some(Zone::Over(0)), false);
        assert!(d.finish(&mut p, "Tools"));
        assert_eq!((p.tiles(None).unwrap(), &p.folder(1).unwrap().apps[..]), (vec![Tile::Folder(1), app("b")], &["a".to_string(), "c".into()][..]));
    }

    #[test]
    fn a_folder_with_one_app_left_is_that_app() {
        let folder = || {
            let mut p = pins();
            assert!(p.group(&app("b"), &app("a"), "Work"));
            p
        };
        let mut p = folder();
        assert!(p.move_out(1, "a"));
        assert_eq!(p.tiles(None).unwrap(), ["b", "a", "c"].map(app));
        let mut p = folder();
        p.set_pin("a", false);
        assert_eq!(p.tiles(None).unwrap(), ["b", "c"].map(app));
        // Both turn out to be one app, or the file was changed by hand.
        let mut p = folder();
        p.mend(|_| "x".into());
        assert_eq!(p.tiles(None).unwrap(), [app("x")]);
        let c = Config::parse("[bar]\nstart_pins = ['a', { id = 1, name = 'Work', apps = [] }, { id = 2, name = 'Play', apps = ['b'] }]");
        assert_eq!(c.bar.start_pins.unwrap().tiles(None).unwrap(), ["a", "b"].map(app));
    }

    #[test]
    fn the_keyboard_can_do_it_too() {
        let mut p = pins();
        assert_eq!([p.neighbour("a"), p.neighbour("c"), p.neighbour("d")], [Some("b"), Some("b"), None]);
        assert!(p.shift(None, &app("a"), 1) && p.shift(None, &app("a"), 6) && !p.shift(None, &app("a"), 1));
        assert_eq!(p.tiles(None).unwrap(), ["b", "c", "a"].map(app));
        assert!(p.shift(None, &app("a"), -6) && !p.shift(None, &app("d"), -1) && !p.shift(Some(3), &app("a"), 1));
        assert_eq!(p, pins());
        p.group(&app("b"), &app("a"), "Work");
        assert!(p.shift(Some(1), &app("b"), -1));
        assert_eq!((&p.folder(1).unwrap().apps[..], p.neighbour("c")), (&["b".to_string(), "a".into()][..], None));
    }

    #[test]
    fn unique_names_and_no_nested_folders() {
        let mut p = pins();
        p.set_pin("d", true);
        assert!(p.group(&app("a"), &app("c"), "Folder"));
        assert!(p.group(&app("d"), &app("b"), "Folder"));
        assert_eq!(p.folder(2).unwrap().name, "Folder (2)");
        assert!(!p.group(&Tile::Folder(2), &Tile::Folder(1), "Folder"));
        let mut d = Drag::new(&p, None, &Tile::Folder(2)).unwrap();
        d.aim(Some(Zone::at(1, 0.5, 0.5)), false);
        d.arm();
        assert!(d.finish(&mut p, "Folder"));
        assert_eq!(p.tiles(None).unwrap(), [Tile::Folder(1), Tile::Folder(2)]);
    }

    #[test]
    fn pins_are_unique_across_folders_and_can_be_removed_from_search() {
        let mut p = pins();
        p.group(&app("a"), &app("b"), "Work");
        p.set_pin("a", true);
        p.mend(|s| if s == "c" { "a".into() } else { s.into() });
        assert_eq!(p.0.len(), 1);
        p.set_pin("a", false);
        assert!(!p.contains("a") && p.contains("b"));
        p.set_pin("b", false);
        assert!(p.0.is_empty());
    }

    #[test]
    fn sections_persist_and_removal_keeps_folder_contents_and_neighbours() {
        let mut p = pins();
        assert_eq!(p.name_section(0, " "), None);
        let work = p.name_section(0, "Work").unwrap();
        let play = p.name_section(0, "Play").unwrap();
        p.name_section(work, "  开发工具  ");
        assert!(p.group(&app("a"), &app("b"), "Tools"));
        assert!(p.place(&Tile::Folder(1), work, 0));
        assert!(p.place(&app("c"), play, 0));
        p.set_pin("d", true);
        p.move_section(play, -1);
        let sections = p.sections();
        assert_eq!(sections.iter().map(|s| (&*s.name, s.start, s.len)).collect::<Vec<_>>(), [("", 0, 1), ("Play", 1, 1), ("开发工具", 2, 1)]);
        let mut cfg = Config::default();
        cfg.bar.start_pins = Some(p.clone());
        let mut restored = Config::parse(&cfg.text().unwrap()).bar.start_pins.unwrap();
        assert_eq!(restored, p);
        restored.remove_section(work);
        assert_eq!(restored.tiles(None).unwrap(), [app("d"), Tile::Folder(1), app("c")]);
        assert_eq!(restored.sections()[1].id, play);
        assert_eq!(restored.sections()[0].len, 2);
        assert_eq!(restored.folder(1).unwrap().apps, ["b", "a"]);
        restored.set_pin("b", false);
        restored.mend(|s| s.to_uppercase());
        assert_eq!(restored.tiles(None).unwrap(), ["D", "A", "C"].map(app));
        restored.remove_section(play);
        assert_eq!(restored, StartPins::from_bar(&["D".into(), "A".into(), "C".into()]));
    }

    #[test]
    fn section_insertions_keep_other_rows_still_and_abort_if_headings_change() {
        let mut p = pins();
        let first = p.name_section(0, "1").unwrap();
        let second = p.name_section(0, "2").unwrap();
        let drag = |p: &StartPins, id: &str, section, at| {
            let mut d = Drag::new(p, None, &app(id)).unwrap();
            d.aim(Some(Zone::Place(section, at)), false);
            assert!((0..3).all(|i| d.position(i) == i));
            d
        };
        for (id, group, at) in [("a", first, 0), ("b", first, 0), ("a", first, 0), ("c", second, 0)] {
            assert!(drag(&p, id, group, at).finish(&mut p, "Folder"));
        }
        assert_eq!(p.tiles(None).unwrap(), ["a", "b", "c"].map(app));
        let stale = drag(&p, "a", second, 0);
        p.shift(None, &app("b"), 1);
        assert!(!stale.finish(&mut p, "Folder"));
        assert_eq!(p.sections()[2].len, 2);
        p.move_section(first, 1);
        assert_eq!(p.tiles(None).unwrap(), ["b", "c", "a"].map(app));
        assert!(drag(&p, "c", 0, 0).finish(&mut p, "Folder"));
        assert_eq!(p.sections()[0].len, 1);
    }
    #[test]
    fn vertical_moves_enter_the_next_group_without_skipping_short_rows() {
        let mut p = pins();
        let one = p.name_section(0, "One").unwrap();
        p.name_section(0, "Two").unwrap();
        assert!(p.shift_row(&app("c"), 6, true));
        assert_eq!(p.sections()[1].len, 1);
        assert!(p.shift_row(&app("c"), 6, true));
        assert_eq!(p.sections()[2].len, 1);
        assert!(p.shift_row(&app("c"), 6, false));
        assert_eq!(p.sections()[1].id, one);
        assert_eq!(p.sections()[1].len, 1);
        assert!(!p.shift_row(&app("a"), 6, false));
    }
    #[test]
    fn old_lists_and_folders_round_trip_in_toml() {
        let mut cfg = Config::parse(
            r#"[bar]
start_pins = ["a", "b", "c"]"#,
        );
        assert_eq!(cfg.bar.start_pins, Some(pins()));
        let p = cfg.bar.start_pins.as_mut().unwrap();
        p.group(&app("a"), &app("b"), "Work");
        p.rename(1, "  Работа  ");
        p.rename(1, " ");
        assert_eq!(p.folder(1).unwrap().name, "Работа");
        assert_eq!(Config::parse(&toml::to_string_pretty(&cfg).unwrap()), cfg);
        let p = cfg.bar.start_pins.as_mut().unwrap();
        p.group(&app("c"), &Tile::Folder(1), "Work");
        assert_eq!(Config::parse(&toml::to_string_pretty(&cfg).unwrap()), cfg);
        cfg.bar.start_pins.as_mut().unwrap().ungroup(1);
        assert_eq!(Config::parse(&toml::to_string_pretty(&cfg).unwrap()), cfg);
    }
}
