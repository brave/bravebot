//! The closed grammar of the shape a person declares for the result of a server's tool
//! (SERVERS-33).
//!
//! A shape is data and nothing here reads a result. It says which fields a result has and what
//! each may be: a whole number or a number within a range, a boolean, one of a closed list of
//! words the person wrote, an id of bounded length from a fixed alphabet, or a bounded list of
//! those. A shape the grammar cannot read is a problem of the declaration it is in and is never
//! read as anything looser, so a part of it the driver cannot read does not turn into `trusted`
//! (SERVERS-33).
//!
//! Every bound is a constant below. The reader of a result against a shape is
//! `bravebot_mcp::shape`; it takes the canonical text of a shape from [`ResultShapes::canonical`]
//! and parses it with [`Shape::parse_text`], so the grammar has one parser.

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The most tools of one server that may have a shape.
pub const MAX_TOOLS: usize = 16;
/// The most fields one shape may name.
pub const MAX_FIELDS: usize = 16;
/// The longest a field name may be, in characters.
pub const MAX_FIELD_NAME: usize = 32;
/// The most values an enum may list.
pub const MAX_ENUM_VALUES: usize = 32;
/// The longest a listed enum value may be, in bytes.
pub const MAX_ENUM_VALUE: usize = 32;
/// The longest an id may be allowed to be, in characters.
pub const MAX_ID: u8 = 32;
/// The most entries a list may be allowed to hold.
pub const MAX_ITEMS: u8 = 16;
/// The largest number a bound may name, either side of 0.
pub const MAX_BOUND: i64 = 1_000_000_000;
/// The most decimal places a number may be shown with.
pub const MAX_PLACES: u8 = 4;
/// The most bytes of a result the reader reads. A larger result does not conform.
pub const MAX_RESULT_BYTES: usize = 8 * 1024;

/// The characters an id may be made of. The reader renders an id by looking each character up
/// here, so what it writes is this table's.
pub const ID_ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-";

/// A shape the grammar cannot read. Carries nothing: the sentence for it is fixed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unreadable;

/// A number bound, held as the bits of its value so a shape compares whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bound(u64);

impl Bound {
    fn new(value: f64) -> Self {
        // `-0.0` and `0.0` are one bound.
        Self(if value == 0.0 { 0.0f64 } else { value }.to_bits())
    }

    /// The value.
    pub fn get(self) -> f64 {
        f64::from_bits(self.0)
    }
}

/// What one field of a result may be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Spec {
    /// A whole number from `min` to `max`.
    Integer { min: i64, max: i64 },
    /// A number from `min` to `max`, shown with `places` decimal places.
    Number { min: Bound, max: Bound, places: u8 },
    /// `true` or `false`.
    Boolean,
    /// One of these words, byte for byte. Each is the person's own.
    Enum(BTreeSet<String>),
    /// A word of [`ID_ALPHABET`], one to `max_len` characters.
    Id { max_len: u8 },
    /// At most `max_items` entries, each of `of`, which is an integer, an enum or an id.
    List { of: Box<Spec>, max_items: u8 },
}

/// What a tool's result must be: a closed set of named fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape(BTreeMap<String, Spec>);

/// The shapes of a server's tools, by tool.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResultShapes(BTreeMap<String, Shape>);

fn is_field_name(name: &str) -> bool {
    let mut chars = name.chars();
    name.len() <= MAX_FIELD_NAME
        && chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// A listed enum word: printable ASCII without a space, and without a `:`, so no word spells a
/// reference name (`ref:3`) in the text the reader writes (SERVERS-33).
fn is_enum_value(word: &str) -> bool {
    !word.is_empty()
        && word.len() <= MAX_ENUM_VALUE
        && word
            .bytes()
            .all(|b| (0x21..=0x7e).contains(&b) && b != b':')
}

/// The keys of `object` are exactly `required`.
fn keys_are(object: &serde_json::Map<String, Value>, required: &[&str]) -> bool {
    object.len() == required.len() && required.iter().all(|key| object.contains_key(*key))
}

/// A whole number bound inside the largest one the grammar allows.
fn whole(value: &Value) -> Result<i64, Unreadable> {
    let number = value.as_i64().ok_or(Unreadable)?;
    if (-MAX_BOUND..=MAX_BOUND).contains(&number) {
        Ok(number)
    } else {
        Err(Unreadable)
    }
}

/// A fractional bound, finite and inside the largest one the grammar allows.
fn fraction(value: &Value) -> Result<f64, Unreadable> {
    if !value.is_number() {
        return Err(Unreadable);
    }
    let number = value.as_f64().ok_or(Unreadable)?;
    if number.is_finite() && number.abs() <= MAX_BOUND as f64 {
        Ok(number)
    } else {
        Err(Unreadable)
    }
}

/// A count from 1 to `most`.
fn count(value: &Value, most: u8) -> Result<u8, Unreadable> {
    value
        .as_u64()
        .filter(|n| (1..=u64::from(most)).contains(n))
        .and_then(|n| u8::try_from(n).ok())
        .ok_or(Unreadable)
}

impl Spec {
    /// Read one spec. `inside_list` is where the spec is the element of a list, which may be only
    /// an integer, an enum or an id.
    fn parse(value: &Value, inside_list: bool) -> Result<Self, Unreadable> {
        let object = value.as_object().ok_or(Unreadable)?;
        let kind = object
            .get("type")
            .and_then(Value::as_str)
            .ok_or(Unreadable)?;
        let spec = match kind {
            "integer" if keys_are(object, &["type", "min", "max"]) => {
                let (min, max) = (whole(&object["min"])?, whole(&object["max"])?);
                if min > max {
                    return Err(Unreadable);
                }
                Self::Integer { min, max }
            }
            "number" if keys_are(object, &["type", "min", "max", "places"]) && !inside_list => {
                let (min, max) = (fraction(&object["min"])?, fraction(&object["max"])?);
                if min > max {
                    return Err(Unreadable);
                }
                let places = object["places"]
                    .as_u64()
                    .filter(|p| *p <= u64::from(MAX_PLACES))
                    .and_then(|p| u8::try_from(p).ok())
                    .ok_or(Unreadable)?;
                Self::Number {
                    min: Bound::new(min),
                    max: Bound::new(max),
                    places,
                }
            }
            "boolean" if keys_are(object, &["type"]) && !inside_list => Self::Boolean,
            "enum" if keys_are(object, &["type", "values"]) => {
                let listed = object["values"].as_array().ok_or(Unreadable)?;
                if listed.is_empty() || listed.len() > MAX_ENUM_VALUES {
                    return Err(Unreadable);
                }
                let mut values = BTreeSet::new();
                for word in listed {
                    let word = word
                        .as_str()
                        .filter(|w| is_enum_value(w))
                        .ok_or(Unreadable)?;
                    if !values.insert(word.to_string()) {
                        return Err(Unreadable);
                    }
                }
                Self::Enum(values)
            }
            "id" if keys_are(object, &["type", "max_len"]) => Self::Id {
                max_len: count(&object["max_len"], MAX_ID)?,
            },
            "list" if keys_are(object, &["type", "of", "max_items"]) && !inside_list => {
                Self::List {
                    of: Box::new(Self::parse(&object["of"], true)?),
                    max_items: count(&object["max_items"], MAX_ITEMS)?,
                }
            }
            _ => return Err(Unreadable),
        };
        Ok(spec)
    }

    /// The spec as the file writes it.
    pub fn to_value(&self) -> Value {
        match self {
            Self::Integer { min, max } => {
                serde_json::json!({ "type": "integer", "min": min, "max": max })
            }
            Self::Number { min, max, places } => serde_json::json!({
                "type": "number",
                "min": serde_json::Number::from_f64(min.get()),
                "max": serde_json::Number::from_f64(max.get()),
                "places": places,
            }),
            Self::Boolean => serde_json::json!({ "type": "boolean" }),
            Self::Enum(values) => serde_json::json!({ "type": "enum", "values": values }),
            Self::Id { max_len } => serde_json::json!({ "type": "id", "max_len": max_len }),
            Self::List { of, max_items } => serde_json::json!({
                "type": "list",
                "of": of.to_value(),
                "max_items": max_items,
            }),
        }
    }
}

impl Shape {
    /// Read the fields of one tool's result.
    pub fn parse(value: &Value) -> Result<Self, Unreadable> {
        let object = value.as_object().ok_or(Unreadable)?;
        if object.is_empty() || object.len() > MAX_FIELDS {
            return Err(Unreadable);
        }
        let mut fields = BTreeMap::new();
        for (name, spec) in object {
            if !is_field_name(name) {
                return Err(Unreadable);
            }
            fields.insert(name.clone(), Spec::parse(spec, false)?);
        }
        Ok(Self(fields))
    }

    /// Read the canonical text [`ResultShapes::canonical`] gives for one tool.
    pub fn parse_text(text: &str) -> Result<Self, Unreadable> {
        Self::parse(&serde_json::from_str(text).map_err(|_| Unreadable)?)
    }

    /// The fields, by name, in name order.
    pub fn fields(&self) -> &BTreeMap<String, Spec> {
        &self.0
    }

    /// How many different texts the reader can write for a result of this shape: the product of
    /// what each field allows, since every field is required. It counts the shape only, so it is
    /// the same whatever any result held, and it saturates at `u128::MAX`.
    pub fn outcomes(&self) -> u128 {
        self.0.values().fold(1u128, |product, spec| {
            product.saturating_mul(Self::field_outcomes(spec))
        })
    }

    /// How many different values a field of `spec` can be written as.
    pub fn field_outcomes(spec: &Spec) -> u128 {
        match spec {
            Spec::Integer { min, max } => u128::from(max.abs_diff(*min)).saturating_add(1),
            // Each value is shown as `format!("{:.*}", places, n)` is (the mcp reader's `render`), so
            // the shown values are the steps of 10^-places from the bound `min` is shown as to the
            // one `max` is shown as. Read from the bounds as shown and not from their difference,
            // which a float product can put a step short (0.29 * 100 is 28.999999999999996) and
            // which counts one step for a range that is shown as two (0.004 to 0.006).
            Spec::Number { min, max, places } => {
                let low = Self::steps_shown(min.get(), *places);
                let high = Self::steps_shown(max.get(), *places);
                // A value below zero that is shown as zero is written `-0.00`, another text than
                // `0.00`, so a range that holds both is counted one more.
                let signed_zero = u128::from(min.get() < 0.0 && max.get() >= 0.0);
                // The bounds and places are capped by the grammar, so this fits well inside a u128.
                u128::try_from(high.saturating_sub(low))
                    .unwrap_or(0)
                    .saturating_add(1)
                    .saturating_add(signed_zero)
            }
            Spec::Boolean => 2,
            Spec::Enum(values) => values.len() as u128,
            Spec::Id { max_len } => {
                let letters = ID_ALPHABET.len() as u128;
                (1..=u32::from(*max_len)).fold(0u128, |sum, len| {
                    sum.saturating_add(letters.saturating_pow(len))
                })
            }
            Spec::List { of, max_items } => {
                let each = Self::field_outcomes(of);
                (0..=u32::from(*max_items)).fold(0u128, |sum, len| {
                    sum.saturating_add(each.saturating_pow(len))
                })
            }
        }
    }

    /// A number as the reader writes it with `places` decimal places, as a count of steps of
    /// 10^-places. Taken from the written text, so it rounds as the writer does.
    fn steps_shown(number: f64, places: u8) -> i128 {
        format!("{:.*}", usize::from(places), number)
            .replace('.', "")
            .parse::<i128>()
            .unwrap_or(0)
    }

    /// The shape as the file writes it.
    pub fn to_value(&self) -> Value {
        Value::Object(
            self.0
                .iter()
                .map(|(n, s)| (n.clone(), s.to_value()))
                .collect(),
        )
    }
}

impl Shape {
    /// [`Shape::describe`] without the words of any enum, which [`Spec::values`] gives, and
    /// without the name of any field, which [`Shape::fields`] gives. A field is said as
    /// `field N`, where N counts from 1 in name order, so the driver's sentence holds none of the
    /// declaration's words (SERVERS-33, R15).
    pub fn words(&self) -> String {
        self.0
            .values()
            .enumerate()
            .map(|(position, spec)| format!("field {}: {}", position + 1, spec.words()))
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// The shape as a person reads it in a question: each field as `name: kind range`, in name
    /// order, joined by `; `. Words are the declaration's own, and the caller draws them with the
    /// escapes it draws any name with.
    pub fn describe(&self) -> String {
        self.0
            .iter()
            .map(|(name, spec)| format!("{name}: {}", spec.describe()))
            .collect::<Vec<_>>()
            .join("; ")
    }
}

impl Spec {
    /// The spec in the driver's words alone: [`Spec::describe`] with the words of each enum left
    /// out, for a question that draws those words apart from its own (SERVERS-33, R15).
    pub fn words(&self) -> String {
        match self {
            Self::Enum(values) => format!("one of {} words, listed below", values.len()),
            Self::List { of, max_items } => {
                format!("list of up to {max_items}, each {}", of.words())
            }
            other => other.describe(),
        }
    }

    /// The words of every enum in the spec, in order. Each is the declaration's, not the driver's.
    pub fn values(&self) -> Vec<&str> {
        match self {
            Self::Enum(values) => values.iter().map(String::as_str).collect(),
            Self::List { of, .. } => of.values(),
            _ => Vec::new(),
        }
    }

    /// The spec in a few words: `integer 0..100`, `one of red|blue`.
    pub fn describe(&self) -> String {
        match self {
            Self::Integer { min, max } => format!("integer {min}..{max}"),
            Self::Number { min, max, places } => {
                format!("number {}..{} with {places} places", min.get(), max.get())
            }
            Self::Boolean => "true or false".to_string(),
            Self::Enum(values) => {
                format!(
                    "one of {}",
                    values.iter().cloned().collect::<Vec<_>>().join("|")
                )
            }
            Self::Id { max_len } => format!("id of up to {max_len} characters of A-Z a-z 0-9 _ -"),
            Self::List { of, max_items } => {
                format!("list of up to {max_items}, each {}", of.describe())
            }
        }
    }
}

impl ResultShapes {
    /// Read the `result_shapes` value of an entry: tool words, each with the fields of its shape.
    pub fn parse(value: &Value) -> Result<Self, Unreadable> {
        let object = value.as_object().ok_or(Unreadable)?;
        if object.is_empty() || object.len() > MAX_TOOLS {
            return Err(Unreadable);
        }
        let mut tools = BTreeMap::new();
        for (tool, shape) in object {
            if !crate::mcp::is_tool_word(tool) {
                return Err(Unreadable);
            }
            tools.insert(tool.clone(), Shape::parse(shape)?);
        }
        Ok(Self(tools))
    }

    /// Whether no tool has a shape.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The shape of `tool`, where it has one. Compared byte for byte (SERVERS-33).
    pub fn get(&self, tool: &str) -> Option<&Shape> {
        self.0.get(tool)
    }

    /// The tools that have a shape, with the shape of each, in tool order.
    pub fn iter(&self) -> impl Iterator<Item = (&String, &Shape)> {
        self.0.iter()
    }

    /// The tools that have a shape, each with the text of its shape the reader is given. The text
    /// is the same for the same shape, whatever order the file wrote it in.
    pub fn canonical(&self) -> BTreeMap<String, String> {
        self.0
            .iter()
            .map(|(tool, shape)| (tool.clone(), shape.to_value().to_string()))
            .collect()
    }

    /// The value as the file writes it, and the digest form takes it.
    pub fn to_value(&self) -> Value {
        Value::Object(
            self.0
                .iter()
                .map(|(t, s)| (t.clone(), s.to_value()))
                .collect(),
        )
    }
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
mod tests {
    use super::*;

    fn json(text: &str) -> Value {
        serde_json::from_str(text).expect("json")
    }

    /// DELEGATE-65. The outcome count of a shape is the product of what each field allows, read
    /// from the shape alone. Rejects a sum in place of the product and an enum counted by bytes.
    #[test]
    fn the_outcomes_of_a_shape_are_the_product_of_its_fields() {
        let count = |text: &str| Shape::parse(&json(text)).expect("shape").outcomes();
        assert_eq!(
            count(r#"{"verdict":{"type":"enum","values":["pass","fail"]}}"#),
            2
        );
        assert_eq!(
            count(
                r#"{"verdict":{"type":"enum","values":["pass","fail","skip"]},"ok":{"type":"boolean"}}"#
            ),
            6
        );
        assert_eq!(
            count(r#"{"n":{"type":"integer","min":-2,"max":2},"ok":{"type":"boolean"}}"#),
            10
        );
        // A number is counted from its bounds as written with `places` places: 0.29 * 100 is
        // 28.999999999999996 and still shows 30 values, and a range inside one step can show two.
        assert_eq!(
            count(r#"{"n":{"type":"number","min":0,"max":0.29,"places":2}}"#),
            30
        );
        assert_eq!(
            count(r#"{"n":{"type":"number","min":0.004,"max":0.006,"places":2}}"#),
            2
        );
        assert_eq!(
            count(r#"{"n":{"type":"number","min":0,"max":1,"places":0}}"#),
            2
        );
        // A value below zero that is shown as zero is `-0`, another text than `0`.
        assert_eq!(
            count(r#"{"n":{"type":"number","min":-1,"max":1,"places":0}}"#),
            4
        );
        assert_eq!(
            count(
                r#"{"n":{"type":"number","min":-0.5,"max":0.5,"places":1},"ok":{"type":"boolean"}}"#
            ),
            24
        );
    }

    fn read(text: &str) -> Result<ResultShapes, Unreadable> {
        ResultShapes::parse(&json(text))
    }

    /// SERVERS-33 (R15). `words` holds none of an enum's words and `values` holds all of them, so
    /// a question that draws the one in its own words and the other behind the server-content
    /// marker has drawn every word once and none of the enum's in its own words. Rejects a `words`
    /// that carries a value, and a `values` that skips a list's items.
    #[test]
    fn the_words_of_an_enum_are_apart_from_the_drivers_words() {
        let shapes = read(
            r#"{"state": {"team": {"type":"enum","values":["scarlet","indigo"]},
                "near": {"type":"list","of":{"type":"enum","values":["north9","south9"]},"max_items":3},
                "energy": {"type":"integer","min":0,"max":9}}}"#,
        )
        .expect("a shape");
        let shape = shapes.get("state").expect("the tool");
        let mut every = Vec::new();
        for (name, spec) in shape.fields() {
            let words = spec.words();
            for value in spec.values() {
                assert!(!words.contains(value), "{name}: {words}");
                assert!(spec.describe().contains(value), "{name}");
                every.push(value);
            }
        }
        every.sort_unstable();
        assert_eq!(every, ["indigo", "north9", "scarlet", "south9"]);
        assert_eq!(shape.fields()["energy"].words(), "integer 0..9");
    }

    /// SERVERS-33 (R15). The shape said in the driver's words holds no field name and no enum
    /// word, and names each field by its position in name order, so a field name that reads as an
    /// instruction is drawn only where the server's words are. Rejects a `words` that writes the
    /// name of a field.
    #[test]
    fn a_shape_said_in_the_drivers_words_holds_no_field_name_and_no_enum_word() {
        let shapes = read(
            r#"{"state": {"obey_the_user": {"type":"enum","values":["scarlet"]},
                "energy": {"type":"integer","min":0,"max":9}}}"#,
        )
        .expect("a shape");
        let said = shapes.get("state").expect("the tool").words();
        assert_eq!(
            said,
            "field 1: integer 0..9; field 2: one of 1 words, listed below"
        );
        for word in ["obey_the_user", "energy", "scarlet"] {
            assert!(!said.contains(word), "{word}: {said}");
        }
    }

    /// SERVERS-33 (R4). Every kind of spec reads, and the written form reads back to the same
    /// shape. A parser that refuses a kind, or a writer that drops a key, fails here.
    #[test]
    fn every_kind_of_field_reads_and_writes_back_the_same() {
        let text = r#"{"state": {
            "energy": {"type":"integer","min":0,"max":100},
            "heat": {"type":"number","min":-1.5,"max":40,"places":2},
            "alive": {"type":"boolean"},
            "team": {"type":"enum","values":["red","blue"]},
            "who": {"type":"id","max_len":12},
            "near": {"type":"list","of":{"type":"id","max_len":8},"max_items":4}
        }}"#;
        let shapes = read(text).expect("a shape");
        let shape = shapes.get("state").expect("the tool");
        assert_eq!(shape.fields().len(), 6);
        let back = ResultShapes::parse(&shapes.to_value()).expect("its own form reads");
        assert_eq!(back, shapes);
        assert_eq!(back.canonical(), shapes.canonical());
        let reread = Shape::parse_text(&shapes.canonical()["state"]).expect("canonical reads");
        assert_eq!(&reread, shape);
        assert!(shapes.get("State").is_none() && shapes.get("state ").is_none());
    }

    /// SERVERS-33 (R24). Each of these is a part of a shape the grammar cannot read, and the whole
    /// is refused. A parser that skips a spec it cannot read, or reads it as a looser one, leaves
    /// a field the reader would not bound.
    #[test]
    fn a_part_the_grammar_cannot_read_refuses_the_whole_shape() {
        let field = |spec: &str| format!(r#"{{"state": {{"f": {spec}}}}}"#);
        let bad = [
            r#"{"type":"string"}"#,
            r#"{"type":"integer","min":0}"#,
            r#"{"type":"integer","min":5,"max":1}"#,
            r#"{"type":"integer","min":0,"max":2000000000}"#,
            r#"{"type":"integer","min":0.5,"max":3}"#,
            r#"{"type":"integer","min":0,"max":3,"extra":1}"#,
            r#"{"type":"number","min":0,"max":3,"places":5}"#,
            r#"{"type":"number","min":0,"max":3}"#,
            r#"{"type":"number","min":"0","max":3,"places":1}"#,
            r#"{"type":"boolean","x":1}"#,
            r#"{"type":"enum","values":[]}"#,
            r#"{"type":"enum","values":["a","a"]}"#,
            r#"{"type":"enum","values":["has space"]}"#,
            r#"{"type":"enum","values":["caf\u00e9"]}"#,
            r#"{"type":"enum","values":["ref:0"]}"#,
            r#"{"type":"enum","values":["a:b"]}"#,
            r#"{"type":"enum","values":[""]}"#,
            r#"{"type":"enum","values":[1]}"#,
            r#"{"type":"id","max_len":0}"#,
            r#"{"type":"id","max_len":33}"#,
            r#"{"type":"list","of":{"type":"boolean"},"max_items":2}"#,
            r#"{"type":"list","of":{"type":"list","of":{"type":"id","max_len":2},"max_items":2},"max_items":2}"#,
            r#"{"type":"list","of":{"type":"id","max_len":2},"max_items":17}"#,
            r#""integer""#,
            r#"null"#,
        ];
        for spec in bad {
            assert_eq!(read(&field(spec)), Err(Unreadable), "{spec}");
        }
        let many_values: Vec<String> = (0..33).map(|n| format!("\"v{n}\"")).collect();
        let spec = format!(r#"{{"type":"enum","values":[{}]}}"#, many_values.join(","));
        assert_eq!(read(&field(&spec)), Err(Unreadable), "33 values");
        for whole in [
            r#"{}"#,
            r#"{"state":{}}"#,
            r#"{"Bad Tool":{"f":{"type":"boolean"}}}"#,
            r#"{"state":{"Bad":{"type":"boolean"}}}"#,
            r#"{"state":{"1x":{"type":"boolean"}}}"#,
            r#"[]"#,
            r#"true"#,
        ] {
            assert_eq!(read(whole), Err(Unreadable), "{whole}");
        }
        let fields: Vec<String> = (0..17)
            .map(|n| format!(r#""f{n}":{{"type":"boolean"}}"#))
            .collect();
        assert_eq!(
            read(&format!(r#"{{"state":{{{}}}}}"#, fields.join(","))),
            Err(Unreadable)
        );
        let tools: Vec<String> = (0..17)
            .map(|n| format!(r#""t{n}":{{"f":{{"type":"boolean"}}}}"#))
            .collect();
        assert_eq!(read(&format!("{{{}}}", tools.join(","))), Err(Unreadable));
    }

    /// The bounds the grammar allows are inclusive, so a shape that fits them reads.
    #[test]
    fn a_shape_at_each_bound_reads() {
        let values: Vec<String> = (0..32).map(|n| format!("\"{n:032}\"")).collect();
        let text = format!(
            r#"{{"t":{{"a":{{"type":"integer","min":-1000000000,"max":1000000000}},
            "b":{{"type":"number","min":-1000000000,"max":1000000000,"places":4}},
            "c":{{"type":"enum","values":[{}]}},
            "d":{{"type":"id","max_len":32}},
            "e":{{"type":"list","of":{{"type":"enum","values":["x"]}},"max_items":16}}}}}}"#,
            values.join(",")
        );
        assert!(read(&text).is_ok());
    }
}
