// The subagent row of an Agents card: one mark per subagent, a summary and, when open, two
// lines per subagent. See `specs/003-agent-activity-cards/contracts/sidebar-agent-card.md`.

use std::rc::Rc;

use gpui::{
    div, prelude::*, px, relative, AnyElement, App, Div, MouseButton, MouseDownEvent, Window,
};

use crate::config::schema::ColorScheme;
use crate::term::agents::{format_age, subagent_summary, AgentRow, SubagentMark, SubagentView};
use crate::term::attention::ATTENTION_COLOR;

use super::super::pane_view::to_rgba;

/// Called with the terminal id of the card whose subagent row was clicked.
pub type AgentToggleCallback = Rc<dyn Fn(&usize, &mut Window, &mut App)>;

/// Marks drawn on the closed row before the rest are only counted.
pub const MAX_MARKS: usize = 6;
const MARK_PX: f32 = 7.0;

/// `+N` for the marks that do not fit.
pub fn overflow_label(count: usize) -> Option<String> {
    (count > MAX_MARKS).then(|| format!("+{}", count - MAX_MARKS))
}

/// Filled dot running, hollow ring waiting for permission, check finished.
fn mark(mark: SubagentMark, colors: &ColorScheme) -> Div {
    let base = div().flex_shrink_0().w(px(MARK_PX)).h(px(MARK_PX));
    match mark {
        SubagentMark::Running => base.rounded_full().bg(to_rgba(colors.ui_accent)),
        SubagentMark::Waiting => base
            .rounded_full()
            .border_1()
            .border_color(to_rgba(ATTENTION_COLOR)),
        SubagentMark::Done => base
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(9.0))
            .text_color(to_rgba(colors.ui_success))
            .child("\u{2713}"),
    }
}

/// A truncated text that takes the width left in its row. It must sit inside a flex row (see
/// the `line` comment in `agents.rs`).
fn fill(text: String) -> Div {
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .child(div().min_w_0().truncate().child(text))
}

/// Mark, type, description and age; then the current tool, muted.
fn entry(view: &SubagentView, colors: &ColorScheme) -> Div {
    // A long type is cut. Next to a description it takes at most half the row.
    let agent_type = div()
        .flex()
        .min_w_0()
        .when(view.description.is_some(), |d| d.max_w(relative(0.5)))
        .child(div().min_w_0().truncate().child(view.agent_type.clone()));
    let head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .min_w_0()
        .child(mark(view.mark, colors))
        .child(agent_type)
        .child(fill(view.description.clone().unwrap_or_default()))
        .child(div().flex_shrink_0().child(format_age(view.age)));
    let tool = view.tool.clone().map(|t| {
        div()
            .flex()
            .min_w_0()
            .pl(px(MARK_PX + 4.0))
            .text_color(to_rgba(colors.ui_muted))
            .child(fill(t))
    });
    div().flex().flex_col().min_w_0().child(head).children(tool)
}

/// `None` when the agent has no subagents. A left click opens or closes the row without
/// opening the card's pane.
pub fn render_subagent_row(
    row: &AgentRow,
    expanded: bool,
    colors: &ColorScheme,
    on_toggle: AgentToggleCallback,
) -> Option<AnyElement> {
    if row.subagents.is_empty() {
        return None;
    }
    let terminal_id = row.terminal_id;
    let chevron = if expanded { "\u{25be}" } else { "\u{25b8}" };
    let summary = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .min_w_0()
        .children(
            row.subagents
                .iter()
                .take(MAX_MARKS)
                .map(|v| mark(v.mark, colors)),
        )
        .children(overflow_label(row.subagents.len()).map(|l| div().flex_shrink_0().child(l)))
        .child(fill(subagent_summary(&row.subagents)).text_color(to_rgba(colors.ui_muted)))
        .child(div().flex_shrink_0().child(chevron));
    let entries: Vec<Div> = if expanded {
        row.subagents.iter().map(|v| entry(v, colors)).collect()
    } else {
        Vec::new()
    };
    Some(
        div()
            .flex()
            .flex_col()
            .gap_0p5()
            .min_w_0()
            .text_size(px(10.0))
            .on_mouse_down(MouseButton::Left, move |_: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                on_toggle(&terminal_id, window, cx)
            })
            .child(summary)
            .children(entries)
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overflow_label_counts_marks_past_the_limit() {
        assert_eq!(overflow_label(0), None);
        assert_eq!(overflow_label(6), None);
        assert_eq!(overflow_label(7).as_deref(), Some("+1"));
        assert_eq!(overflow_label(8).as_deref(), Some("+2"));
        assert_eq!(overflow_label(50).as_deref(), Some("+44"));
    }
}
