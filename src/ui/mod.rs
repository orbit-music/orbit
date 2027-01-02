//! Visual pieces shared by more than one feature. Standard controls come from GPUI Kit.

mod avatar;
mod brand;
mod cover;
mod cropper;
mod dropdown;
mod heading;
pub mod icon;
mod icon_button;
mod measure;
mod new_picture;
mod picture;
mod ring;
mod section_title;
mod skeleton;
mod time;
mod warning;
mod window_frame;

pub use avatar::{avatar, avatar_frame};
pub use brand::Brand;
pub use cover::{Cover, cover};
pub use cropper::Cropper;
pub use dropdown::{Dropdown, chevron};
pub use heading::heading;
pub use icon::Glyph;
pub use icon_button::{icon_button, icon_toggle};
pub use measure::track_width;
pub use new_picture::{NewPicture, PictureProblem, choose_picture};
pub use picture::picture;
pub use ring::{loading_ring, progress_ring};
pub use section_title::{folding_title, section_title};
pub use skeleton::{bone, fade_in, pulse, text_bone};
pub use time::timestamp;
pub use warning::{Warning, dim_behind};
pub use window_frame::{TITLE_BAR_HEIGHT, window_frame};
