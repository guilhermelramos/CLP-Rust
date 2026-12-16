//! Portuguese messages for the errors of the RON parser, keeping `line:column`.
use ron::error::{Error as RonError, SpannedError};

/// Describe a parse failure in Portuguese; `source` is the text that failed to parse.
pub(crate) fn describe(source: &str, error: &SpannedError) -> String {
    if source.trim().is_empty() {
        return "1:1: o arquivo está vazio".into();
    }
    format!("{}: {}", error.span, translate(&error.code))
}

fn inside(outer: Option<&String>) -> String {
    outer.map_or_else(String::new, |name| format!(" em '{name}'"))
}

fn options(label: &str, names: &[&str]) -> String {
    if names.is_empty() {
        String::new()
    } else {
        format!(" ({label}: {})", names.join(", "))
    }
}

fn count(found: usize) -> String {
    match found {
        0 => "nenhum elemento".into(),
        1 => "1 elemento".into(),
        n => format!("{n} elementos"),
    }
}

fn translate(code: &RonError) -> String {
    match code {
        RonError::MissingStructField { field, outer } => {
            format!("falta o campo '{field}'{}", inside(outer.as_ref()))
        }
        RonError::NoSuchStructField {
            expected,
            found,
            outer,
        } => format!(
            "campo desconhecido '{found}'{}{}",
            inside(outer.as_ref()),
            options("campos aceitos", expected)
        ),
        RonError::DuplicateStructField { field, outer } => {
            format!(
                "o campo '{field}' aparece duas vezes{}",
                inside(outer.as_ref())
            )
        }
        RonError::NoSuchEnumVariant {
            expected,
            found,
            outer,
        } => format!(
            "variante desconhecida '{found}'{}{}",
            inside(outer.as_ref()),
            options("valores aceitos", expected)
        ),
        RonError::Eof => "o arquivo termina antes do fim da estrutura (truncado?)".into(),
        RonError::ExpectedDifferentStructName { expected, found } => {
            format!("era esperada a estrutura '{expected}', mas veio '{found}'")
        }
        RonError::ExpectedNamedStructLike("") => "era esperado '(' para abrir a estrutura".into(),
        RonError::ExpectedNamedStructLike(name) => {
            format!("era esperado '(' para abrir a estrutura '{name}'")
        }
        RonError::ExpectedStructName(name) => {
            format!("falta o nome da estrutura '{name}' antes do '('")
        }
        RonError::ExpectedStructLike => "era esperado '('".into(),
        RonError::ExpectedStructLikeEnd | RonError::ExpectedOptionEnd => {
            "era esperado ')' para fechar a estrutura".into()
        }
        RonError::ExpectedArray => "era esperado '[' para abrir uma lista".into(),
        RonError::ExpectedArrayEnd => "era esperado ']' para fechar a lista".into(),
        RonError::ExpectedMap => "era esperado '{' para abrir um mapa".into(),
        RonError::ExpectedMapEnd => "era esperado '}' para fechar o mapa".into(),
        RonError::ExpectedMapColon => "era esperado ':' entre o nome e o valor".into(),
        RonError::ExpectedComma => "era esperada uma vírgula".into(),
        RonError::ExpectedBoolean => {
            "era esperado um valor verdadeiro/falso (true ou false)".into()
        }
        RonError::ExpectedInteger => "era esperado um número inteiro".into(),
        RonError::ExpectedFloat => "era esperado um número decimal".into(),
        RonError::ExpectedString | RonError::ExpectedStringEnd => {
            "era esperado um texto entre aspas".into()
        }
        RonError::ExpectedChar => "era esperado um único caractere".into(),
        RonError::ExpectedOption => "era esperado 'Some(...)' ou 'None'".into(),
        RonError::ExpectedUnit => "era esperado '()'".into(),
        RonError::ExpectedIdentifier => "era esperado um nome".into(),
        RonError::IntegerOutOfBounds => "o número não cabe no tipo do campo".into(),
        RonError::InvalidIntegerDigit { digit, base } => {
            format!("o dígito '{digit}' não vale numa base {base}")
        }
        RonError::UnexpectedChar(c) => format!("caractere inesperado '{c}'"),
        RonError::TrailingCharacters => "há texto sobrando depois do fim do projeto".into(),
        RonError::UnclosedBlockComment => "comentário /* ... */ sem fechamento".into(),
        RonError::InvalidValueForType { expected, found } => {
            format!("valor do tipo errado: era esperado {expected}, mas veio {found}")
        }
        RonError::ExpectedDifferentLength { expected, found } => {
            format!("era esperado {expected}, mas vieram {}", count(*found))
        }
        RonError::ExceededRecursionLimit => "estrutura aninhada fundo demais".into(),
        RonError::Message(message) => translate_message(message),
        other => format!("sintaxe inválida ({other})"),
    }
}

/// Messages raised by serde itself or by our own deserializers (already in Portuguese).
fn translate_message(message: &str) -> String {
    if let Some(rest) = message.strip_prefix("invalid type: ") {
        return format!("valor do tipo errado: {rest}");
    }
    if let Some(rest) = message.strip_prefix("invalid value: ") {
        return format!("valor inválido: {rest}");
    }
    if let Some(rest) = message.strip_prefix("invalid length ") {
        return format!("tamanho inválido: {rest}");
    }
    if let Some(rest) = message.strip_prefix("unknown variant ") {
        return format!("variante desconhecida: {rest}");
    }
    if let Some(rest) = message.strip_prefix("unknown field ") {
        return format!("campo desconhecido: {rest}");
    }
    if let Some(rest) = message.strip_prefix("missing field ") {
        return format!("falta o campo {rest}");
    }
    if message.is_ascii() && message.contains("expected") {
        return format!("valor inesperado ({message})");
    }
    message.to_string()
}
