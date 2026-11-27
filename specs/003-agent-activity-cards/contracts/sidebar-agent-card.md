# Contract: Agents card appearance

Supersedes the row layout of `specs/001-agents-sidebar-tab/contracts/sidebar-agents-ui.md`. Click, right-click, rename, ordering and the scan lifecycle are unchanged.

## Card

A raised, rounded card with a 1 px outline; cards are separated by a gap.

| Part | Rule |
|------|------|
| Background | `ui_surface_hover` (`ui_surface_active` when selected) with the state tint over it |
| Outline | `ui_border` (the agent's own color when selected (`ui_accent` if it has none)) |
| Left edge | 3 px strip inside the card, opaque state color, clipped to the rounded corners; transparent for idle/unreported |
| Padding | content is inset past the edge so text never shifts between states |
| Overflow | the card keeps its full height (the list scrolls) and clips; a line too long for it is cut at the card edge; nothing is drawn outside the card |

## Lines (top to bottom)

1. **Head**: state dot (state color; orange when unread/needs-input), name (custom name or agent type, in the agent's color), `msg` badge when accepting messages, then the age at the far right.
2. **Status**: agent type, the state word in the state color (`working`, `needs input`, `done`, `idle`, `running`), the short session id when known.
3. **Body** (only when there is text): the live activity while working (level per `agents.activity`), otherwise the last message.
4. **Location**: `workspace / tab`, with ` #N` when the tab has more than one pane.

Rename errors appear under line 1.

## State color

| State | Tint (alpha 0.12) | Edge / state word / dot |
|-------|-------------------|-------------------------|
| working | `ui_accent` | `ui_accent` |
| needs input | `ATTENTION_COLOR` | `ATTENTION_COLOR` |
| done | `ui_success` | `ui_success` |
| idle / unreported | none | none (muted) |

Text on the tinted card keeps its contrast: readable text (4.5:1) stays readable; text already below that gets no more than 10% worse (enforced by a unit test for both shipped themes).

## Subagent row (supersedes: Lines)

Added by `specs/006-subagent-activity-cards/`.

### Lines (top to bottom)

1. **Head** (as above).
2. **Status**: as above, plus the state word `background` when the main turn has replied and subagents still run. Display only; the state color stays that of `working`.
3. **Body**: in the `background` state, `Waiting for N subagents` (`Waiting for 1 subagent` for one), counting unfinished entries; otherwise as above.
4. **Subagent row**: only when the agent has subagents.
5. **Location** (as above).

Rename errors still appear under line 1.

### Marks

7 px, one per subagent in start order, at most 6, then `+N`.

| Status | Mark |
|--------|------|
| running | filled dot, `ui_accent` |
| waiting for permission | hollow ring, `ATTENTION_COLOR` |
| finished | check, `ui_success` |

### Closed

Marks, a muted summary (`1 of 3 done`, `2 running, 1 needs you`, `3 done`) and a chevron.

### Open

The closed line, then two lines per subagent: mark, type, description, age; then the current tool, muted (omitted when there is none). Long text is cut, the type included (at most half the line when there is a description); the mark and the age always show. `agents.activity`: `full` shows all; `tool` hides descriptions and tool targets; `off` shows type and age only.

### Controls

- A left click on the row (closed line or open entries) opens or closes it and does not jump to the pane. A right click opens the card menu, as elsewhere on the card.
- With the sidebar focused on the Agents section, Right opens and Left closes the selected card's row. Right does nothing on a card without subagents.
- Nothing opens by itself and nothing animates. The open choice is kept per pane until the pane's subagent list empties or the pane closes; a new batch always starts closed.
