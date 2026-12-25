//! `Deserialize` for [`ColumnType`]. Written by hand because a derived untagged
//! enum answers every typo with "data did not match any variant".

use std::fmt;

use serde::de::value::{MapAccessDeserializer, StrDeserializer};
use serde::de::{Deserialize, Deserializer, Error, MapAccess, Visitor};

use super::column::{ColumnType, ComplexColumnType, SimpleColumnType};

/// Every simple type, in the order the documentation lists them.
const SIMPLE: [SimpleColumnType; 19] = [
    SimpleColumnType::SmallInt,
    SimpleColumnType::Integer,
    SimpleColumnType::BigInt,
    SimpleColumnType::Real,
    SimpleColumnType::DoublePrecision,
    SimpleColumnType::Text,
    SimpleColumnType::Boolean,
    SimpleColumnType::Date,
    SimpleColumnType::Time,
    SimpleColumnType::Timestamp,
    SimpleColumnType::Timestamptz,
    SimpleColumnType::Interval,
    SimpleColumnType::Bytea,
    SimpleColumnType::Uuid,
    SimpleColumnType::Json,
    SimpleColumnType::Inet,
    SimpleColumnType::Cidr,
    SimpleColumnType::Macaddr,
    SimpleColumnType::Xml,
];

impl<'de> Deserialize<'de> for ColumnType {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(ColumnTypeVisitor)
    }
}

struct ColumnTypeVisitor;

impl<'de> Visitor<'de> for ColumnTypeVisitor {
    type Value = ColumnType;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            r#"a type name such as "integer", or an object such as {"kind": "varchar", "length": 255}"#,
        )
    }

    fn visit_str<E: Error>(self, name: &str) -> Result<ColumnType, E> {
        SimpleColumnType::deserialize(StrDeserializer::<E>::new(name))
            .map(ColumnType::Simple)
            .map_err(|_| E::custom(unknown_type(name)))
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<ColumnType, A::Error> {
        ComplexColumnType::deserialize(MapAccessDeserializer::new(map)).map(ColumnType::Complex)
    }
}

/// What to write instead of `name`.
fn unknown_type(name: &str) -> String {
    let plain = |text: &str| text.replace(['_', ' '], "").to_lowercase();
    let wanted = plain(name);
    let alias = match wanted.as_str() {
        "int2" => "small_int",
        "int" | "int4" => "integer",
        "int8" => "big_int",
        "float4" | "float" => "real",
        "float8" | "double" => "double_precision",
        "bool" => "boolean",
        "string" => "text",
        "datetime" => "timestamp",
        "timestampwithtimezone" => "timestamptz",
        "blob" | "binary" => "bytea",
        "jsonb" => "json",
        _ => "",
    };
    let object = match wanted.as_str() {
        "varchar" | "char" => format!(r#"{{"kind": "{wanted}", "length": 255}}"#),
        "numeric" | "decimal" => r#"{"kind": "numeric", "precision": 10, "scale": 2}"#.to_string(),
        "enum" => r#"{"kind": "enum", "name": "status", "values": ["active"]}"#.to_string(),
        _ => String::new(),
    };
    let known = SIMPLE.map(|ty| ty.model_name());
    let close = known.into_iter().find(|known| plain(known) == wanted);
    match close.or((!alias.is_empty()).then_some(alias)) {
        Some(close) => format!("unknown column type `{name}`, did you mean `{close}`?"),
        None if !object.is_empty() => {
            format!("column type `{name}` takes parameters, write it as {object}")
        }
        None => format!(
            "unknown column type `{name}`, expected one of {} or an object with `kind`",
            known.join(", ")
        ),
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn parse(json: &str) -> Result<ColumnType, String> {
        serde_json::from_str(json).map_err(|e| e.to_string())
    }

    #[test]
    fn every_simple_type_reads_back_from_its_own_name() {
        for ty in SIMPLE {
            let json = serde_json::to_string(&ty).unwrap();
            assert_eq!(json, format!("\"{}\"", ty.model_name()));
            assert_eq!(parse(&json), Ok(ColumnType::Simple(ty)));
        }
    }

    #[test]
    fn an_object_is_a_complex_type() {
        assert_eq!(
            parse(r#"{"kind": "varchar", "length": 20}"#),
            Ok(ColumnType::Complex(ComplexColumnType::Varchar {
                length: 20
            }))
        );
    }

    #[rstest]
    #[case::missing_underscore(r#""smallint""#, "did you mean `small_int`?")]
    #[case::sql_spelling(r#""DOUBLE PRECISION""#, "did you mean `double_precision`?")]
    #[case::int2(r#""int2""#, "did you mean `small_int`?")]
    #[case::int(r#""int""#, "did you mean `integer`?")]
    #[case::int8(r#""int8""#, "did you mean `big_int`?")]
    #[case::float(r#""float""#, "did you mean `real`?")]
    #[case::double(r#""double""#, "did you mean `double_precision`?")]
    #[case::bool(r#""bool""#, "did you mean `boolean`?")]
    #[case::string(r#""string""#, "did you mean `text`?")]
    #[case::datetime(r#""datetime""#, "did you mean `timestamp`?")]
    #[case::zoned(r#""timestamp with time zone""#, "did you mean `timestamptz`?")]
    #[case::blob(r#""blob""#, "did you mean `bytea`?")]
    #[case::jsonb(r#""jsonb""#, "did you mean `json`?")]
    #[case::varchar(r#""varchar""#, r#"write it as {"kind": "varchar", "length": 255}"#)]
    #[case::decimal(r#""decimal""#, r#"write it as {"kind": "numeric""#)]
    #[case::enumeration(r#""enum""#, r#"write it as {"kind": "enum""#)]
    #[case::nonsense(r#""colour""#, "expected one of small_int, integer")]
    #[case::missing_field(r#"{"kind": "varchar"}"#, "missing field `length`")]
    #[case::wrong_shape("5", r#"a type name such as "integer""#)]
    fn mistakes_say_what_to_write(#[case] json: &str, #[case] expected: &str) {
        let error = parse(json).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}
