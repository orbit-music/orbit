//! Navigation between the app's pages.

mod account_row;
mod layout;
mod page;
mod row;
mod view;

pub use page::Page;
pub use view::Sidebar;

gpui_kit::actions!(sidebar, [ToggleSidebar]);
