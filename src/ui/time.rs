/// A length of time in minutes and seconds.
pub fn timestamp(seconds: f32) -> String {
    let seconds = seconds as u32;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_pad_seconds() {
        assert_eq!(timestamp(0.), "0:00");
        assert_eq!(timestamp(62.9), "1:02");
        assert_eq!(timestamp(600.), "10:00");
    }
}
