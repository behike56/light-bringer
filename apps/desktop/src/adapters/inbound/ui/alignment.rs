use anyhow::Result;
use gpui_kit::{
    component::{
        Disableable, Sizable,
        button::Button,
        menu::{DropdownMenu, PopupMenuItem},
    },
    *,
};
use uuid::Uuid;

use crate::core::alignment::{Alignment, Axis, Placement};

use super::{Editor, canvas::node_half_size};

const GROUPS: [&[(&str, Alignment)]; 3] = [
    &[
        ("左揃え", Alignment(Axis::Horizontal, Placement::Start)),
        ("横中央揃え", Alignment(Axis::Horizontal, Placement::Center)),
        ("右揃え", Alignment(Axis::Horizontal, Placement::End)),
    ],
    &[
        ("上揃え", Alignment(Axis::Vertical, Placement::Start)),
        ("縦中央揃え", Alignment(Axis::Vertical, Placement::Center)),
        ("下揃え", Alignment(Axis::Vertical, Placement::End)),
    ],
    &[
        (
            "横方向に等間隔",
            Alignment(Axis::Horizontal, Placement::Distribute),
        ),
        (
            "縦方向に等間隔",
            Alignment(Axis::Vertical, Placement::Distribute),
        ),
    ],
];

impl Editor {
    fn can_arrange(&self) -> bool {
        self.project.is_some() && !self.busy && !self.viewport.is_dragging()
    }

    pub(super) fn alignment_menu(&self, cx: &Context<Self>) -> impl IntoElement {
        let editor = cx.entity().downgrade();
        Button::new("align-cards")
            .label("整列")
            .small()
            .outline()
            .tooltip("Shiftを押しながらクリック、または空白をドラッグして複数選択")
            .disabled(!self.can_arrange())
            .dropdown_menu(move |mut menu, _, cx| {
                let Some(view) = editor.upgrade() else {
                    return menu;
                };
                let state = view.read(cx);
                let can_arrange = state.can_arrange();
                let count = state.selected_card_count();
                let can_undo = can_arrange && state.alignment_change.is_some();
                for group in GROUPS {
                    for &(label, alignment) in group {
                        let editor = editor.clone();
                        menu = menu.item(
                            PopupMenuItem::new(label)
                                .disabled(!can_arrange || count < alignment.minimum_count())
                                .on_click(move |_, _, cx| {
                                    editor
                                        .update(cx, |editor, cx| editor.align(alignment, cx))
                                        .ok();
                                }),
                        );
                    }
                    menu = menu.separator();
                }
                let editor = editor.clone();
                menu.item(
                    PopupMenuItem::new("整列を取り消す")
                        .disabled(!can_undo)
                        .on_click(move |_, _, cx| {
                            editor
                                .update(cx, |editor, cx| editor.undo_alignment(cx))
                                .ok();
                        }),
                )
            })
    }

    fn align(&mut self, alignment: Alignment, cx: &mut Context<Self>) {
        if !self.can_arrange() || self.selected_card_count() < alignment.minimum_count() {
            return;
        }
        match self.apply_alignment(alignment) {
            Ok(()) => {
                self.error = None;
                cx.notify();
            }
            Err(error) => self.show_error(format!("{error:#}"), cx),
        }
    }

    fn apply_alignment(&mut self, alignment: Alignment) -> Result<()> {
        let half = node_half_size(self.graph.mode());
        let extent = match alignment.0 {
            Axis::Horizontal => 2.0 * half.x,
            Axis::Vertical => 2.0 * half.y,
        };
        let Some(change) = alignment.plan(self.graph.positions(), self.selected_cards(), extent)?
        else {
            return Ok(());
        };
        self.graph.put_positions(&change.after)?;
        self.alignment_change = Some(change);
        self.refresh_positions_dirty();
        self.status = None;
        Ok(())
    }

    fn undo_alignment(&mut self, cx: &mut Context<Self>) {
        if !self.can_arrange() {
            return;
        }
        let Some(change) = &self.alignment_change else {
            return;
        };
        if change
            .after
            .iter()
            .any(|position| self.graph.positions().get(&position.node_id) != Some(position))
        {
            self.alignment_change = None;
            self.show_error("対象のカードの配置が変わったため、整列を取り消せません", cx);
            return;
        }
        if let Err(error) = self.graph.put_positions(&change.before) {
            self.show_error(format!("{error:#}"), cx);
            return;
        }
        self.alignment_change = None;
        self.refresh_positions_dirty();
        self.status = None;
        self.error = None;
        cx.notify();
    }

    pub(super) fn invalidate_alignment(&mut self, id: Uuid) {
        if self
            .alignment_change
            .as_ref()
            .is_some_and(|change| change.after.iter().any(|position| position.node_id == id))
        {
            self.alignment_change = None;
        }
    }
}
