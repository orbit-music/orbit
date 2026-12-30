//! How many people are on the Discord server.

use serde::Deserialize;

/// Asks Discord, with the invitation. `None` for something that isn't one.
pub fn members(invitation: &str) -> Result<Option<u64>, ureq::Error> {
    #[derive(Deserialize)]
    struct Invitation {
        approximate_member_count: u64,
    }
    let Some(code) = code(invitation) else {
        return Ok(None);
    };
    let address = format!("https://discord.com/api/v10/invites/{code}?with_counts=true");
    let answer: Invitation = ureq::get(address).call()?.into_body().read_json()?;
    Ok(Some(answer.approximate_member_count))
}

/// The end of a link like https://discord.gg/abc or https://discord.com/invite/abc.
pub fn code(invitation: &str) -> Option<&str> {
    let link = invitation.trim_end_matches('/');
    let code = ["https://discord.gg/", "https://discord.com/invite/"]
        .iter()
        .find_map(|start| link.strip_prefix(start))?;
    let valid = |char: char| char.is_ascii_alphanumeric() || char == '-';
    (!code.is_empty() && code.chars().all(valid)).then_some(code)
}
