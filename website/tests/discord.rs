use orbit_website::discord::code;

#[test]
fn an_invitation_has_a_code() {
    assert_eq!(code("https://discord.gg/abc-1"), Some("abc-1"));
    assert_eq!(code("https://discord.com/invite/abc/"), Some("abc"));
}

#[test]
fn nothing_else_is_an_invitation() {
    for link in [
        "",
        "https://discord.gg/",
        "https://discord.gg/a?b",
        "https://example.com/abc",
    ] {
        assert_eq!(code(link), None, "{link}");
    }
}
