use rspolib::TranslatedEntry;
use std::{collections::HashSet, env, fmt::Write, fs, path::Path, sync::LazyLock};

// Compare argument indices and format specifiers so translations can reorder placeholders.
fn placeholders(text: &str) -> Vec<(usize, &str)> {
    static FIELD: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\{\{|\}\}|\{(\d*)(:[^{}]*)?\}|[{}]").unwrap());
    let mut next = 0;
    let mut result = Vec::new();
    for field in FIELD.captures_iter(text) {
        if matches!(&field[0], "{{" | "}}") {
            continue;
        }
        let Some(index) = field.get(1) else {
            panic!("Invalid placeholder in {text}")
        };
        let position = if index.is_empty() {
            next += 1;
            next - 1
        } else {
            index.as_str().parse().unwrap()
        };
        result.push((position, field.get(2).map_or("", |s| s.as_str())));
    }
    result.sort_unstable();
    result
}

// Slint falls back to English for missing translations. Use its matching parser to check every
// component, including branches that never render.
fn check_ui(dir: &Path, translated: &HashSet<String>) {
    use i_slint_compiler::{
        diagnostics::BuildDiagnostics,
        literals::unescape_string,
        parser::{SyntaxKind::*, parse_file},
    };
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            check_ui(&path, translated);
            continue;
        }
        if path.extension().is_none_or(|ext| ext != "slint") {
            continue;
        }
        let mut diag = BuildDiagnostics::default();
        let doc = parse_file(&path, &mut diag).unwrap();
        for node in doc.descendants() {
            if node.kind() == AtTr
                && let Some(id) = node
                    .child_text(StringLiteral)
                    .and_then(|s| unescape_string(&s))
                && !translated.contains(id.as_str())
            {
                diag.push_error(format!("Missing Chinese translation for {id:?}"), &node);
            }
            if node.kind() == Binding
                && matches!(
                    node.child_text(Identifier).as_deref(),
                    Some(
                        "text"
                            | "title"
                            | "label"
                            | "hint"
                            | "placeholder"
                            | "accessible-label"
                            | "accessible-description"
                    )
                )
                && let Some(value) = node
                    .child_node(BindingExpression)
                    .and_then(|n| n.child_node(Expression))
                    .and_then(|n| n.child_text(StringLiteral))
                    .and_then(|s| unescape_string(&s))
                && value != "Together"
                && value.chars().any(char::is_alphabetic)
            {
                diag.push_error(format!("Use @tr for visible text {value:?}"), &node);
            }
        }
        diag.print_warnings_and_exit_on_error();
    }
}

fn main() {
    // Compiling nested Slint components can exhaust the Windows build script's main stack.
    std::thread::Builder::new()
        .name("compile-ui".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(compile_ui)
        .expect("Could not start the UI compiler")
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
}

fn compile_ui() {
    let path = Path::new("lang/zh/LC_MESSAGES/together.po");
    println!("cargo:rerun-if-changed={}", path.display());
    println!("cargo:rerun-if-changed=ui");
    let cfg = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_default_translation_context(slint_build::DefaultTranslationContext::None)
        .with_bundled_translations("lang");
    slint_build::compile_with_config("ui/app.slint", cfg).unwrap();

    // Share Slint's catalog with Rust. Literal matchers catch missing messages at
    // compile time and format! checks arguments in both languages.
    let mut code = String::from("#[macro_export]\nmacro_rules! tr {\n");
    let mut seen = HashSet::new();
    for entry in rspolib::pofile(path).unwrap().entries {
        assert!(entry.translated(), "Untranslated: {}", entry.msgid);
        let en = entry.msgid;
        let zh = entry.msgstr.unwrap();
        assert!(!zh.trim().is_empty(), "Empty translation: {en}");
        assert_eq!(
            placeholders(&en),
            placeholders(&zh),
            "Translation placeholders differ: {en}"
        );
        assert!(seen.insert(en.clone()), "Duplicate message: {en}");
        // The legacy history reader can recognize either locale's title template.
        writeln!(code, r#"(@all {en:?}) => {{ [{en:?}, {zh:?}] }};"#).unwrap();
        if en.contains('{') {
            writeln!(
                code,
                r#"({en:?}, $($arg:expr),+ $(,)?) => {{
                if $crate::i18n::chinese() {{ format!({zh:?}, $($arg),+) }}
                else {{ format!({en:?}, $($arg),+) }}
            }};"#
            )
            .unwrap();
        } else {
            writeln!(
                code,
                r#"({en:?}) => {{
                if $crate::i18n::chinese() {{ {zh:?} }} else {{ {en:?} }}
            }};"#
            )
            .unwrap();
        }
    }
    check_ui(Path::new("ui"), &seen);
    code.push_str("}\n");
    fs::write(
        Path::new(&env::var_os("OUT_DIR").unwrap()).join("translations.rs"),
        code,
    )
    .unwrap();
}
