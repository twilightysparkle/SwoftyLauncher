//! Shared UI components. Pages build on these instead of keeping their own copies
//! of the header, empty state, callout, progress bar, overlay, card and pill.
//! Sizes go through [`crate::ui::scale::px`], colours come from [`crate::ui::theme::Palette`].

mod atoms;
mod back;
mod callout;
mod card;
mod chip;
pub(crate) mod colour_picker;
pub(crate) mod discord;
mod empty;
pub(crate) mod facet;
pub mod form;
pub(crate) mod format;
mod header;
mod lock;
pub(crate) mod memory_image;
mod overlay;
mod pill;
mod progress;
mod row;
pub(crate) mod scale;
pub(crate) mod scroll;
mod section;
mod segmented;
mod side_scroll;
mod step;
pub(crate) mod theme;
pub mod tokens;

pub(crate) use atoms::*;
pub(crate) use back::{back_button, back_row};
pub(crate) use callout::Callout;
pub(crate) use card::Card;
pub(crate) use chip::Chip;
pub(crate) use empty::EmptyState;
pub(crate) use header::PageHeader;
pub(crate) use lock::LockPanel;
pub(crate) use overlay::{Overlay, takeover, title_bar};
pub(crate) use pill::Pill;
pub(crate) use progress::ProgressBar;
pub(crate) use row::{Toggle, row, row_head, selectable_row};
pub(crate) use section::{Field, SectionHead};
pub(crate) use segmented::Segmented;
pub(crate) use side_scroll::{side_scroll, side_scroll_on};
pub(crate) use step::numbered_step;
