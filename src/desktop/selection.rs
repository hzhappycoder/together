//! Extend the focused Slint TextInput's native selection across one message.
//! Keep renderer-specific hit testing here, pinned to the app's Slint version.
use super::{App, Desk};
use i_slint_core::{
    item_tree::{ItemRc, ItemWeak, ParentItemTraversalMode},
    items::{ItemRef, TextInput, TouchArea},
    lengths::{LogicalPoint, LogicalRect},
    window::WindowInner,
};
use slint::ComponentHandle;
use std::{cell::RefCell, ops::ControlFlow, pin::Pin, rc::Rc};

#[derive(Default)]
struct Selection {
    owner: ItemWeak,
    items: Vec<ItemWeak>,
}

fn input(item: &ItemRc) -> Option<Pin<&TextInput>> {
    ItemRef::downcast_pin::<TextInput>(item.borrow())
}

fn bounds(item: &ItemRc) -> LogicalRect {
    let mut rect = item.geometry();
    rect.origin = item.map_to_window(rect.origin);
    rect
}

fn message(item: &ItemRc) -> Option<(ItemRc, LogicalPoint)> {
    let mut parent = item.clone();
    loop {
        parent = parent.parent_item(ParentItemTraversalMode::StopAtPopups)?;
        if let Some(area) = parent.downcast::<TouchArea>() {
            let area = area.as_pin_ref();
            let pointer = bounds(&parent).origin
                + LogicalPoint::new(area.mouse_x().get(), area.mouse_y().get()).to_vector();
            return Some((parent, pointer));
        }
    }
}

// Prefer the row underneath the pointer, then the closest cell within it.
// In a paragraph gap, snap to the nearer end instead of the same x on another line.
fn distance(rect: LogicalRect, pointer: LogicalPoint) -> (f32, f32) {
    let dy = (rect.min_y() - pointer.y)
        .max(pointer.y - rect.max_y())
        .max(0.);
    let dx = (rect.min_x() - pointer.x)
        .max(pointer.x - rect.max_x())
        .max(0.);
    (dy, dx)
}

fn offset(window: &WindowInner, item: &ItemRc, field: Pin<&TextInput>, pos: LogicalPoint) -> i32 {
    if pos.y < 0. {
        0
    } else if pos.y >= field.height().get() {
        field.text().len() as i32
    } else {
        field.byte_offset_for_position(pos, &window.window_adapter(), item) as i32
    }
}

impl Selection {
    fn active(&self) -> bool {
        self.owner
            .upgrade()
            .is_some_and(|item| input(&item).is_some_and(|field| field.has_focus()))
    }

    fn clear(&mut self) {
        for item in self.items.drain(..).filter_map(|i| i.upgrade()) {
            if let Some(field) = input(&item)
                && !field.has_focus()
            {
                field
                    .anchor_position_byte_offset
                    .set(field.cursor_position_byte_offset());
            }
        }
    }

    fn extend(&mut self, window: &WindowInner, all: bool) {
        self.clear();
        let Some(focus) = window.focus_item.borrow().upgrade() else {
            return;
        };
        let Some((body, pointer)) = message(&focus) else {
            return;
        };
        // Slint already handles clicks, native word selection and in-paragraph drags.
        if !all && bounds(&focus).contains(pointer) {
            return;
        }

        // Only the current message is visited. Slint traverses its repeaters
        // in document order, including horizontally scrolled table columns.
        let mut runs = Vec::new();
        body.visit_descendants::<()>(|item| {
            if input(item).is_some_and(|field| field.enabled()) {
                runs.push((item.clone(), bounds(item)));
            }
            ControlFlow::Continue(())
        });
        let Some(start) = runs.iter().position(|(item, _)| item == &focus) else {
            return;
        };
        let end = runs
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                distance(a.1, pointer)
                    .partial_cmp(&distance(b.1, pointer))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map_or(start, |(i, _)| i);
        if !all && start == end {
            return;
        }
        self.owner = focus.downgrade();
        for (i, (item, rect)) in runs.iter().enumerate() {
            if !all && !(start.min(end)..=start.max(end)).contains(&i) {
                continue;
            }
            let Some(field) = input(item) else { continue };
            let len = field.text().len() as i32;
            let (mut anchor, mut cursor) = if all || start < end {
                (0, len)
            } else {
                (len, 0)
            };
            if !all && i == start {
                anchor = field.anchor_position_byte_offset();
            }
            if !all && i == end {
                cursor = offset(window, item, field, (pointer - rect.origin).to_point());
            }
            // Direct updates avoid recursively invoking cursor-position-changed.
            field.anchor_position_byte_offset.set(anchor);
            field.cursor_position_byte_offset.set(cursor);
            self.items.push(item.downgrade());
        }
    }

    fn text(&self) -> Option<String> {
        if !self.active() {
            return None;
        }
        let mut text = String::new();
        let mut previous_bottom = None;
        for weak in &self.items {
            let item = weak.upgrade()?;
            let field = input(&item)?;
            let (a, b) = field.selection_anchor_and_cursor();
            if a == b && !field.text().is_empty() {
                continue;
            }
            let rect = bounds(&item);
            if let Some(bottom) = previous_bottom {
                text.push(if rect.min_y() < bottom { '\t' } else { '\n' });
            }
            text.push_str(&field.text()[a..b]);
            previous_bottom = Some(rect.max_y());
        }
        (!text.is_empty()).then_some(text)
    }
}

pub(super) fn bind(ui: &App) {
    let desk = ui.global::<Desk>();
    let selection = Rc::new(RefCell::new(Selection::default()));
    let state = selection.clone();
    let weak = ui.as_weak();
    desk.on_extend_selection(move |all| {
        if let Some(ui) = weak.upgrade() {
            state
                .borrow_mut()
                .extend(WindowInner::from_pub(ui.window()), all);
        }
    });
    let state = selection.clone();
    desk.on_release_selection(move || {
        let mut selection = state.borrow_mut();
        if !selection.active() {
            selection.clear();
        }
    });
    let state = selection.clone();
    let weak = ui.as_weak();
    desk.on_clear_reader_selection(move || {
        let Some(ui) = weak.upgrade() else { return };
        let window = WindowInner::from_pub(ui.window());
        // The focused field owns the native selection even for a single line.
        // Leave editable fields (in particular the draft) untouched.
        if let Some(item) = window.focus_item.borrow().upgrade()
            && let Some(field) = input(&item)
            && field.read_only()
        {
            field.clear_selection(&window.window_adapter(), &item);
        }
        state.borrow_mut().clear();
    });
    let weak = ui.as_weak();
    desk.on_copy_selection(move || {
        let Some(ui) = weak.upgrade() else {
            return false;
        };
        let Some(text) = selection.borrow().text() else {
            return false;
        };
        ui.global::<Desk>().invoke_copy(text.into());
        true
    });
}
