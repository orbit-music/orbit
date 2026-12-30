//! Browsers only run JavaScript, so the types have to go.

use std::path::Path;

use oxc::{
    allocator::Allocator,
    codegen::Codegen,
    diagnostics::OxcDiagnostic,
    parser::Parser,
    semantic::SemanticBuilder,
    span::SourceType,
    transformer::{RewriteExtensionsMode, TransformOptions, Transformer},
};

pub fn to_javascript(typescript: &str) -> Result<String, String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, typescript, SourceType::ts()).parse();
    check(&parsed.diagnostics, typescript)?;
    let mut program = parsed.program;

    let checked = SemanticBuilder::new().with_enum_eval(true).build(&program);
    check(&checked.diagnostics, typescript)?;
    let scoping = checked.semantic.into_scoping();

    let mut options = TransformOptions::default();
    options.typescript.rewrite_import_extensions = Some(RewriteExtensionsMode::Rewrite);
    let transformed = Transformer::new(&allocator, Path::new("site.ts"), &options)
        .build_with_scoping(scoping, &mut program);
    check(&transformed.diagnostics, typescript)?;

    Ok(Codegen::new().build(&program).code)
}

fn check<'a>(
    mistakes: impl IntoIterator<Item = &'a OxcDiagnostic>,
    typescript: &str,
) -> Result<(), String> {
    let mistakes = mistakes.into_iter().map(|mistake| {
        let mistake = mistake.clone().with_source_code(typescript.to_owned());
        format!("{mistake:?}")
    });
    let mistakes: Vec<_> = mistakes.collect();
    if mistakes.is_empty() {
        return Ok(());
    }
    Err(mistakes.join("\n"))
}
