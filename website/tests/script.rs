use orbit_website::script::to_javascript;

#[test]
fn types_are_gone_and_imports_lead_to_javascript() {
    let typescript = r#"import { detect, type System } from "./system.ts";
        const one: System | undefined = detect("x", 1 as number);"#;
    let javascript = to_javascript(typescript).unwrap();
    assert!(
        javascript.contains(r#"import { detect } from "./system.js""#),
        "{javascript}"
    );
    assert!(
        javascript.contains(r#"const one = detect("x", 1)"#),
        "{javascript}"
    );
}

#[test]
fn mistakes_are_not_published() {
    assert!(to_javascript("const = 1;").is_err());
    assert!(to_javascript("const a = 1; const a = 2;").is_err());
}
