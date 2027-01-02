//! A bar that shows what the saved songs take up of the room there is for them.

use gpui_kit::{
    App, Div, Hsla, Pixels,
    component::{ActiveTheme, h_flex, v_flex},
    div,
    prelude::*,
    px, relative,
};

use crate::{
    language::Language,
    theme::{self, Gradient},
};

const BAR_HEIGHT: Pixels = px(8.);
const GIGABYTE: u64 = 1024 * 1024 * 1024;

/// How many bytes are used by what.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    pub liked: u64,
    pub other: u64,
    pub limit: u64,
}

impl Usage {
    pub fn new(liked: u64, other: u64, limit_gb: u32) -> Self {
        Self {
            liked,
            other,
            limit: u64::from(limit_gb.max(1)) * GIGABYTE,
        }
    }

    pub fn used(self) -> u64 {
        self.liked + self.other
    }

    fn free(self) -> u64 {
        self.limit.saturating_sub(self.used())
    }

    /// How much of the bar the liked and the other songs fill, from 0 to 1.
    pub fn shares(self) -> [f32; 2] {
        // While the limit goes down, there can be more than fits.
        let all = self.limit.max(self.used()).max(1) as f32;
        [self.liked, self.other].map(|bytes| bytes as f32 / all)
    }
}

/// `shares` is what the bar shows, which follows the usage a little later.
pub fn storage_bar(usage: Usage, shares: [f32; 2], cx: &App) -> Div {
    let theme = cx.theme();
    let liked = theme::liked();
    let other = beside_red(&theme::active(cx).seek_bar);
    let free = theme.secondary_active;
    let part = |color: Hsla| div().h_full().rounded_full().bg(color);
    let filled = |share: f32, color: Hsla| {
        // A dot is the least there can be, however little it stands for.
        (share > 0.).then(|| part(color).min_w(BAR_HEIGHT).w(relative(share)))
    };
    let is_full = shares[0] + shares[1] > 0.99;
    let bar = h_flex()
        .w_full()
        .h(BAR_HEIGHT)
        .gap(px(2.))
        .children(filled(shares[0], liked))
        .children(filled(shares[1], other))
        .when(!is_full, |bar| bar.child(part(free).flex_1()));
    let entry = |label: &'static str, bytes: u64, color: Hsla| {
        h_flex()
            .gap(px(6.))
            .child(div().size(px(8.)).rounded_full().bg(color))
            .child(label)
            .child(div().text_color(theme.muted_foreground).child(size(bytes)))
    };
    v_flex().gap_2().child(bar).child(
        h_flex()
            .gap_4()
            .text_xs()
            .child(entry(t!("Liked songs"), usage.liked, liked))
            .child(entry(t!("Other songs"), usage.other, other))
            .child(entry(t!("Free"), usage.free(), free)),
    )
}

/// The color the seek bar starts with, or ends with if the start is too close to red.
fn beside_red(seek_bar: &Gradient) -> Hsla {
    let [start, end] = [0., 1.].map(|place| Hsla::from(seek_bar.at(place)));
    // The hue goes around from 0 to 1, with red on both ends.
    let is_red = start.h < 0.08 || start.h > 0.92;
    if is_red { end } else { start }
}

pub fn size(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1024. / 1024.;
    if megabytes < 1000. {
        return format!("{} MB", megabytes.ceil());
    }
    let gigabytes = format!("{:.1}", megabytes / 1024.);
    let gigabytes = gigabytes.trim_end_matches(".0");
    match Language::current() {
        Language::English => format!("{gigabytes} GB"),
        _ => format!("{} GB", gigabytes.replace('.', ",")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_easy_to_read() {
        assert_eq!(size(0), "0 MB");
        assert_eq!(size(1), "1 MB");
        assert_eq!(size(140 * 1024 * 1024), "140 MB");
        assert_eq!(size(GIGABYTE), "1 GB");
        assert_eq!(size(10 * GIGABYTE), "10 GB");
        assert_eq!(size(GIGABYTE * 3 / 2), "1.5 GB");
    }

    #[test]
    fn other_songs_never_look_like_liked_ones() {
        for (name, palette) in theme::built_in() {
            let hue = beside_red(&palette.seek_bar).h;
            assert!((0.08..0.92).contains(&hue), "{name}");
        }
    }

    #[test]
    fn the_bar_never_overflows() {
        let usage = Usage::new(GIGABYTE / 4, GIGABYTE / 2, 1);
        assert_eq!(usage.shares(), [0.25, 0.5]);
        assert_eq!(usage.free(), GIGABYTE / 4);
        let too_much = Usage::new(GIGABYTE, GIGABYTE, 1);
        assert_eq!(too_much.shares(), [0.5, 0.5]);
        assert_eq!(too_much.free(), 0);
    }
}
