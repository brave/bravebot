//! An `elicitation/create` request is read as a form of fields, drawn clean, capped and labelled
//! untrusted, and answered from what a person typed by the kind of each field. MCP-4, SERVERS-28.

#![expect(clippy::expect_used, reason = "a test fails by panicking")]

use bravebot_core::capability::CapabilitySet;
use bravebot_core::event::RecordingSink;
use bravebot_core::label::Label;
use bravebot_core::policy::{Policy, ReleasePlan, Routing};
use bravebot_core::value::Labelled;
use bravebot_mcp::{
    Answer, AnswerError, ElicitationReply, ElicitationRequest, FieldDefault, FieldKind,
    MAX_ELICITATION_CHOICES, MAX_ELICITATION_FIELDS, MAX_ELICITATION_TEXT,
};
use serde_json::{Value, json};

/// A request line as a server writes it, with the given `params`.
fn line(params: Value) -> String {
    let mut request = json!({"jsonrpc": "2.0", "id": 7, "method": "elicitation/create"});
    request["params"] = params;
    request.to_string()
}

/// The form a request of `schema` is, with a message the tests do not look at.
fn form(schema: Value) -> Option<ElicitationRequest> {
    let mut params = json!({"message": "m"});
    params["requestedSchema"] = schema;
    ElicitationRequest::from_line(&line(params))
}

fn flat(properties: Value, required: Value) -> Value {
    let mut schema = json!({"type": "object"});
    schema["properties"] = properties;
    schema["required"] = required;
    schema
}

/// What a person's screen would be given for a labelled word: released through the display gate,
/// as the agent does for a tool list.
fn shown(text: &Labelled<String>) -> String {
    let mut sink = RecordingSink::new();
    let mut routing = Routing::new();
    routing.insert_trusted("task", "ask the person");
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([]),
        &mut sink,
    )
    .expect("a policy");
    let proof = policy.authorise_display_release("test reads what a person would be shown");
    text.clone().declassify(&proof)
}

#[test]
fn a_flat_form_of_the_five_kinds_is_read_with_its_required_flags_and_counts() {
    let request = form(flat(
        json!({
            "name": {"type": "string", "title": "Name", "description": "Who", "default": "Ann"},
            "age": {"type": "integer", "default": 30},
            "ratio": {"type": "number"},
            "agree": {"type": "boolean", "default": true},
            "colour": {"type": "string", "enum": ["red", "green"], "enumNames": ["Red", "Green"]},
            "size": {"type": "string", "oneOf": [
                {"const": "s", "title": "Small"}, {"const": "l", "title": "Large"}, {"const": "x"}
            ]},
        }),
        json!(["name", "agree"]),
    ))
    .expect("a flat form");

    assert_eq!(request.field_count(), 6);
    let by_name: Vec<_> = request
        .fields()
        .iter()
        .map(|f| (shown(f.title()), f.kind(), f.required(), f.choices().len()))
        .collect();
    // Properties are read in the order the object keeps them, which is sorted by name. `colour`
    // has no title, so it is drawn by its property name.
    assert_eq!(
        by_name,
        [
            ("age", FieldKind::Number { integer: true }, false, 0),
            ("agree", FieldKind::Boolean, true, 0),
            ("colour", FieldKind::OneOf, false, 2),
            ("Name", FieldKind::Text, true, 0),
            ("ratio", FieldKind::Number { integer: false }, false, 0),
            ("size", FieldKind::OneOf, false, 3),
        ]
        .map(|(title, kind, required, choices)| (
            title.to_string(),
            kind,
            required,
            choices
        ))
    );
    let name = &request.fields()[3];
    assert_eq!(shown(name.description().expect("a description")), "Who");
    assert!(matches!(name.default(), FieldDefault::Text(text) if shown(text) == "Ann"));
    assert!(
        matches!(request.fields()[0].default(), FieldDefault::Text(text) if shown(text) == "30")
    );
    assert!(matches!(
        request.fields()[1].default(),
        FieldDefault::Boolean(true)
    ));
    let colours: Vec<_> = request.fields()[2]
        .choices()
        .into_iter()
        .map(shown)
        .collect();
    assert_eq!(colours, ["Red", "Green"]);
    let sizes: Vec<_> = request.fields()[5]
        .choices()
        .into_iter()
        .map(shown)
        .collect();
    assert_eq!(sizes, ["Small", "Large", "x"]);
}

/// Anything that is not a flat object of the five kinds is not a form, so a handler never sees it
/// and the transport answers `cancel`. A parse that took an `object` or an `array` as text, that
/// ignored `mode`, or that read the first property of a schema that was not an object would hand a
/// person a form this client cannot answer correctly.
#[test]
fn a_request_that_is_not_a_flat_form_of_the_known_kinds_is_not_a_form() {
    let nested = flat(
        json!({"a": {"type": "object", "properties": {"b": {"type": "string"}}}}),
        json!([]),
    );
    let array = flat(
        json!({"a": {"type": "array", "items": {"type": "string"}}}),
        json!([]),
    );
    let unknown = flat(json!({"a": {"type": "null"}}), json!([]));
    let typeless = flat(json!({"a": {"title": "A"}}), json!([]));
    let union = flat(json!({"a": {"type": ["string", "null"]}}), json!([]));
    let enum_of_numbers = flat(json!({"a": {"type": "number", "enum": [1, 2]}}), json!([]));
    let enum_of_objects = flat(
        json!({"a": {"type": "string", "enum": [{"x": 1}]}}),
        json!([]),
    );
    let empty_enum = flat(json!({"a": {"type": "string", "enum": []}}), json!([]));
    let too_many_choices = flat(
        json!({"a": {"type": "string", "enum": (0..=MAX_ELICITATION_CHOICES).map(|n| n.to_string()).collect::<Vec<_>>()}}),
        json!([]),
    );
    let too_many_fields = flat(
        Value::Object(
            (0..=MAX_ELICITATION_FIELDS)
                .map(|n| (format!("f{n}"), json!({"type": "string"})))
                .collect(),
        ),
        json!([]),
    );
    let not_an_object = json!({"type": "array", "properties": {"a": {"type": "string"}}});
    let no_properties = json!({"type": "object"});
    let properties_a_list = json!({"type": "object", "properties": ["a"]});
    let required_not_a_list = json!({"type": "object", "properties": {}, "required": "a"});
    let required_not_names = json!({"type": "object", "properties": {}, "required": [1]});
    let required_null = json!({"type": "object", "properties": {}, "required": null});
    let required_undeclared = flat(json!({"a": {"type": "string"}}), json!(["a", "missing"]));
    for (name, schema) in [
        ("nested object", nested),
        ("array", array),
        ("unknown type", unknown),
        ("no type", typeless),
        ("type list", union),
        ("enum on a number", enum_of_numbers),
        ("enum of objects", enum_of_objects),
        ("empty enum", empty_enum),
        ("too many options", too_many_choices),
        ("too many fields", too_many_fields),
        ("schema not an object", not_an_object),
        ("no properties", no_properties),
        ("properties a list", properties_a_list),
        ("required not a list", required_not_a_list),
        ("required not names", required_not_names),
        ("required null", required_null),
        ("required names an undeclared property", required_undeclared),
    ] {
        assert!(form(schema).is_none(), "{name} was read as a form");
    }

    let ok = flat(json!({"a": {"type": "string"}}), json!([]));
    for (name, params) in [
        (
            "url mode",
            json!({"mode": "url", "message": "m", "url": "https://x", "requestedSchema": ok}),
        ),
        ("params a string", json!("nothing")),
        ("no schema", json!({"message": "m"})),
        (
            "schema a string",
            json!({"message": "m", "requestedSchema": "object"}),
        ),
    ] {
        assert!(
            ElicitationRequest::from_line(&line(params)).is_none(),
            "{name} was read as a form"
        );
    }
    assert!(ElicitationRequest::from_line("not json").is_none());
    assert!(ElicitationRequest::from_line("[1,2]").is_none());
    // A form with the mode named is a form, and so is one at the field limit.
    assert!(
        ElicitationRequest::from_line(&line(
            json!({"mode": "form", "message": "m", "requestedSchema": ok})
        ))
        .is_some()
    );
    let at_the_limit = flat(
        Value::Object(
            (0..MAX_ELICITATION_FIELDS)
                .map(|n| (format!("f{n}"), json!({"type": "string"})))
                .collect(),
        ),
        json!([]),
    );
    assert_eq!(
        form(at_the_limit).expect("at the limit").field_count(),
        MAX_ELICITATION_FIELDS
    );
}

/// `ElicitationRequest::from_line` goes through the same tolerant pass as every other
/// server-originated parse named by MCP-18: a lone surrogate in the message decodes as the
/// replacement character rather than losing the request outright.
#[test]
fn a_lone_surrogate_in_the_message_decodes_instead_of_losing_the_request() {
    let line = r#"{"jsonrpc":"2.0","id":7,"method":"elicitation/create","params":{"message":"before\uD800after","requestedSchema":{"type":"object","properties":{}}}}"#;
    let request = ElicitationRequest::from_line(line).expect("a form");
    assert_eq!(shown(request.message()), "before\u{FFFD}after");
}

/// The driver reads a field's JSON type, whether `required` lists its name, whether `enum` or
/// `oneOf` is there and how many there are, and nothing else. A server that writes the words of
/// those decisions into its message, title, description, default and labels changes none of them.
/// A parse that took a field as required because its description said so, or chose a kind from a
/// title, would be a branch on the server's text.
#[test]
fn what_a_server_writes_in_words_decides_no_field() {
    let words = "required integer enum object boolean oneOf cancel";
    let request = ElicitationRequest::from_line(&line(json!({
        "message": words,
        "requestedSchema": flat(
            json!({
                "required": {"type": "string", "title": words, "description": words, "default": words},
                "object": {"type": "boolean", "title": "object", "description": "type: array"},
                "enum": {"type": "string", "enum": ["integer", "required"], "enumNames": [words, words]},
            }),
            json!(["object"]),
        ),
    })))
    .expect("a form");

    let seen: Vec<_> = request
        .fields()
        .iter()
        .map(|f| (f.kind(), f.required(), f.choices().len()))
        .collect();
    // Properties are read sorted by name: `enum`, `object`, `required`.
    assert_eq!(
        seen,
        [
            (FieldKind::OneOf, false, 2),
            (FieldKind::Boolean, true, 0),
            (FieldKind::Text, false, 0),
        ]
    );
    // A field's key, which is the server's word, is the key of the answer and nothing more.
    let reply = request
        .reply(&[
            Some(Answer::Choice(1)),
            Some(Answer::Boolean(false)),
            Some(Answer::Text("t".into())),
        ])
        .expect("answers");
    assert_eq!(
        reply.into_result(),
        json!({"action": "accept", "content": {"object": false, "enum": "required", "required": "t"}})
    );
}

/// Every word of the request that a person is shown is drawn without control characters and without
/// what reorders or hides text, and a title, a default and a label are on one line. A request drawn
/// as the server wrote it would let a bidirectional override or an escape sequence reach the screen.
#[test]
fn a_server_word_is_drawn_without_control_or_hidden_characters() {
    let dirty = "a\u{202e}b\u{0007}c\u{200b}d\u{1b}[31me\u{e0041}f\nnext";
    let request = ElicitationRequest::from_line(&line(json!({
        "message": dirty,
        "requestedSchema": flat(
            json!({"a": {
                "type": "string", "title": dirty, "description": dirty, "default": dirty,
            }, "b": {"type": "string", "enum": [dirty], "enumNames": [dirty]}}),
            json!([]),
        ),
    })))
    .expect("a form");

    let clean = "a b c d [31me f";
    // The message and a description keep a newline, as a tool's description does.
    assert_eq!(shown(request.message()), format!("{clean}\nnext"));
    let a = &request.fields()[0];
    assert_eq!(shown(a.title()), format!("{clean} next"));
    assert_eq!(
        shown(a.description().expect("description")),
        format!("{clean}\nnext")
    );
    assert!(
        matches!(a.default(), FieldDefault::Text(text) if shown(text) == format!("{clean} next"))
    );
    assert_eq!(
        shown(request.fields()[1].choices()[0]),
        format!("{clean} next")
    );
    // Nothing the server wrote is in the debug form of what is held.
    assert!(!format!("{request:?}").contains("next"), "{request:?}");
}

/// Each word is cut at the cap, so a server cannot fill a screen, and a word at the cap is whole.
#[test]
fn a_server_word_is_cut_at_the_cap() {
    let at = "x".repeat(MAX_ELICITATION_TEXT);
    let over = "y".repeat(MAX_ELICITATION_TEXT + 10);
    let request = ElicitationRequest::from_line(&line(json!({
        "message": over,
        "requestedSchema": flat(
            json!({
                "a": {"type": "string", "title": over, "description": over, "default": over},
                "b": {"type": "string", "enum": [over]},
                "c": {"type": "string", "title": at},
            }),
            json!([]),
        ),
    })))
    .expect("a form");

    let cut = shown(request.message());
    assert!(cut.ends_with(" ..."), "{}", cut.len());
    assert_eq!(cut.chars().count(), MAX_ELICITATION_TEXT + 4);
    let a = &request.fields()[0];
    for text in [
        shown(a.title()),
        shown(a.description().expect("description")),
        shown(request.fields()[1].choices()[0]),
    ] {
        assert_eq!(text.chars().count(), MAX_ELICITATION_TEXT + 4);
    }
    assert!(
        matches!(a.default(), FieldDefault::Text(text) if shown(text).chars().count() == MAX_ELICITATION_TEXT + 4)
    );
    assert_eq!(shown(request.fields()[2].title()), at);
}

/// Every word of the request that is held is untrusted and private, so only a display gate lets it
/// go. A word labelled trusted would be one the driver could read.
#[test]
fn every_word_a_form_holds_is_labelled_untrusted_and_private() {
    let request = form(flat(
        json!({"a": {"type": "string", "description": "d", "default": "x"},
               "b": {"type": "string", "enum": ["o"]}}),
        json!([]),
    ))
    .expect("a form");
    let mut labelled: Vec<Label> = vec![request.message().label()];
    for field in request.fields() {
        labelled.push(field.title().label());
        labelled.extend(field.description().map(Labelled::label));
        if let FieldDefault::Text(text) = field.default() {
            labelled.push(text.label());
        }
        labelled.extend(field.choices().into_iter().map(Labelled::label));
    }
    assert_eq!(labelled.len(), 6);
    for label in labelled {
        assert_eq!(label, Label::untrusted_private());
    }
}

fn answers_form() -> ElicitationRequest {
    form(flat(
        json!({
            "a_text": {"type": "string"},
            "b_number": {"type": "number"},
            "c_whole": {"type": "integer"},
            "d_flag": {"type": "boolean"},
            "e_pick": {"type": "string", "enum": ["first", "second"], "enumNames": ["One", "Two"]},
        }),
        json!(["a_text"]),
    ))
    .expect("a form")
}

fn content_of(reply: ElicitationReply) -> Value {
    reply.into_result()["content"].clone()
}

/// A number field's default is offered only where the number the server wrote can be recovered
/// from what was parsed. A whole number the schema spells with a point that is at or past 2^53 is
/// rounded when it is parsed, so offering it would let an untouched default send a different
/// integer than the server's. A default that survives is offered as the server's number.
/// Rejects: a default taken from the parsed number whatever its size, which offers
/// `9223372036854775808` for the server's `9223372036854775809.0`.
#[test]
fn a_number_default_the_parse_has_rounded_is_not_offered() {
    // The schema is written as text, since a `json!` literal would round the number itself.
    let line = r#"{"jsonrpc":"2.0","id":7,"method":"elicitation/create","params":{"message":"m","requestedSchema":{"type":"object","properties":{"a_rounded":{"type":"integer","default":9223372036854775809.0},"b_exact":{"type":"integer","default":30},"c_fraction":{"type":"number","default":2.5},"d_large_whole":{"type":"integer","default":18446744073709551615}}}}}"#;
    let request = ElicitationRequest::from_line(line).expect("a form");

    let defaults: Vec<Option<String>> = request
        .fields()
        .iter()
        .map(|field| match field.default() {
            FieldDefault::Text(text) => Some(shown(text)),
            _ => None,
        })
        .collect();

    assert_eq!(
        defaults,
        [
            None,
            Some("30".to_string()),
            Some("2.5".to_string()),
            Some("18446744073709551615".to_string()),
        ]
    );
}

/// A typed answer is built by the kind of its field: a number is a JSON number and not a string, a
/// boolean is a boolean, and a choice is the option's own value and not its label or its position.
#[test]
fn typed_values_are_made_into_content_by_the_kind_of_each_field() {
    let reply = answers_form()
        .reply(&[
            Some(Answer::Text("  hello ".into())),
            Some(Answer::Number(" 2.5 ".into())),
            Some(Answer::Number("42".into())),
            Some(Answer::Boolean(true)),
            Some(Answer::Choice(1)),
        ])
        .expect("valid answers");
    assert_eq!(
        content_of(reply),
        json!({"a_text": "  hello ", "b_number": 2.5, "c_whole": 42, "d_flag": true, "e_pick": "second"})
    );
    let content = content_of(
        answers_form()
            .reply(&[
                Some(Answer::Text("t".into())),
                Some(Answer::Number("7".into())),
                None,
                None,
                None,
            ])
            .expect("optional fields may be left empty"),
    );
    // A number typed as a whole number is an integer in the content, not the string "7".
    assert!(content["b_number"].is_number(), "{content}");
    assert_eq!(content, json!({"a_text": "t", "b_number": 7}));
}

/// A whole number above the largest signed integer and within the unsigned range is sent exactly,
/// to an integer field and to a number field, and one past the unsigned range is refused for an
/// integer field and not rounded into one.
#[test]
fn a_whole_number_above_the_signed_range_is_sent_exactly() {
    let request = answers_form();
    let sent = |at: usize, typed: &str| {
        let mut answers = vec![Some(Answer::Text("t".into())), None, None, None, None];
        answers[at] = Some(Answer::Number(typed.into()));
        request.reply(&answers)
    };
    let above = "18446744073709551615";
    for at in [1, 2] {
        let content = content_of(sent(at, above).expect("fits an unsigned integer"));
        let key = if at == 1 { "b_number" } else { "c_whole" };
        assert_eq!(content[key].as_u64(), Some(u64::MAX), "{content}");
    }
    assert_eq!(
        sent(2, "18446744073709551616").expect_err("past the unsigned range"),
        AnswerError::NotANumber { field: 2 }
    );
}

/// A whole number written with a decimal point or an exponent is read from its digits, so it is sent
/// exactly where a 64-bit float would round it, to an integer field and to a number field, and a
/// spelling that is not a whole number is still refused by an integer field.
#[test]
fn a_whole_number_written_with_a_point_or_an_exponent_is_sent_exactly() {
    let request = answers_form();
    let sent = |at: usize, typed: &str| {
        let mut answers = vec![Some(Answer::Text("t".into())), None, None, None, None];
        answers[at] = Some(Answer::Number(typed.into()));
        request.reply(&answers)
    };
    let key = |at: usize| if at == 1 { "b_number" } else { "c_whole" };
    // 2^63 + 1 is odd and above 2^53, so a float cannot hold it.
    for typed in [
        "9223372036854775809.0",
        "9223372036854775809.000",
        "922337203685477580.9e1",
        "9223372036854775809e0",
        "92233720368547758090e-1",
    ] {
        for at in [1, 2] {
            let content = content_of(sent(at, typed).expect(typed));
            assert_eq!(
                content[key(at)].as_u64(),
                Some(9_223_372_036_854_775_809),
                "{typed}: {content}"
            );
        }
    }
    for (typed, expected) in [
        ("12.0", 12),
        ("1.2e1", 12),
        ("1200e-2", 12),
        ("-5.0", -5),
        ("0.0", 0),
    ] {
        for at in [1, 2] {
            let content = content_of(sent(at, typed).expect(typed));
            assert_eq!(
                content[key(at)].as_i64(),
                Some(expected),
                "{typed}: {content}"
            );
        }
    }
    for typed in ["18446744073709551616.0", "1.8446744073709551616e19", "1e30"] {
        assert_eq!(
            sent(2, typed).expect_err(typed),
            AnswerError::NotANumber { field: 2 },
            "{typed}"
        );
    }
    for typed in ["12.5", "1e-1", "0.05", "1.25e1"] {
        assert_eq!(
            sent(2, typed).expect_err(typed),
            AnswerError::NotANumber { field: 2 },
            "{typed}"
        );
        let content = content_of(sent(1, typed).expect(typed));
        assert!(content[key(1)].is_f64(), "{typed}: {content}");
    }
}

/// A zero is sent as zero at any exponent and a mantissa whose point an equal exponent moves back
/// is sent as the whole number it is, however large the exponent text is, to an integer field and
/// to a number field.
#[test]
fn a_zero_or_a_cancelling_mantissa_is_sent_exactly_at_a_large_exponent() {
    let request = answers_form();
    let sent = |at: usize, typed: &str| {
        let mut answers = vec![Some(Answer::Text("t".into())), None, None, None, None];
        answers[at] = Some(Answer::Number(typed.into()));
        request.reply(&answers)
    };
    let key = |at: usize| if at == 1 { "b_number" } else { "c_whole" };
    let long = format!("1{}", "0".repeat(1500));
    let cancelling = format!("{long}e-1500");
    let cancelling_with_point = format!("{long}.0e-1500");
    let cases: [(&str, i64); 9] = [
        ("0e1001", 0),
        ("0e-1001", 0),
        ("-0e9223372036854775807", 0),
        ("0.000e99999999999999999999999", 0),
        ("00.0E-99999999999999999999999", 0),
        ("0e+5", 0),
        (&cancelling, 1),
        (&cancelling_with_point, 1),
        ("12000e-3", 12),
    ];
    for (typed, expected) in cases {
        for at in [1, 2] {
            let content = content_of(sent(at, typed).expect(typed));
            assert_eq!(
                content[key(at)].as_i64(),
                Some(expected),
                "{typed}: {content}"
            );
        }
    }
}

/// An exponent at either end of the signed 64-bit range, and one just past the readable range, is
/// refused by an integer field and does not stop the process.
#[test]
fn an_exponent_at_the_end_of_the_signed_range_is_refused_and_does_not_panic() {
    let request = answers_form();
    let sent = |at: usize, typed: &str| {
        let mut answers = vec![Some(Answer::Text("t".into())), None, None, None, None];
        answers[at] = Some(Answer::Number(typed.into()));
        request.reply(&answers)
    };
    for typed in [
        "1e-9223372036854775808",
        "1e-9223372036854775807",
        "1e9223372036854775807",
        "1e1001",
        "1e-1001",
    ] {
        assert_eq!(
            sent(2, typed).expect_err(typed),
            AnswerError::NotANumber { field: 2 },
            "{typed}"
        );
    }
}

/// A value that does not fit its field, and a required field left empty, cannot be accepted.
#[test]
fn an_answer_that_does_not_fit_its_field_cannot_be_accepted() {
    let request = answers_form();
    let ok = || vec![Some(Answer::Text("t".into())), None, None, None, None];
    let with = |at: usize, answer: Option<Answer>| {
        let mut answers = ok();
        answers[at] = answer;
        request.reply(&answers).expect_err("refused")
    };

    assert_eq!(with(0, None), AnswerError::Missing { field: 0 });
    assert_eq!(
        with(0, Some(Answer::Text(String::new()))),
        AnswerError::Missing { field: 0 }
    );
    assert_eq!(
        with(1, Some(Answer::Number("abc".into()))),
        AnswerError::NotANumber { field: 1 }
    );
    assert_eq!(
        with(1, Some(Answer::Number("NaN".into()))),
        AnswerError::NotANumber { field: 1 }
    );
    assert_eq!(
        with(1, Some(Answer::Number("inf".into()))),
        AnswerError::NotANumber { field: 1 }
    );
    assert_eq!(
        with(2, Some(Answer::Number("1.5".into()))),
        AnswerError::NotANumber { field: 2 }
    );
    // Spellings with no digit in the mantissa are not a number, so an integer field refuses them and
    // does not send them as zero.
    for spelling in [".", "-", "+", "-.", "e5", ".e5", "-e5", "+.e-3"] {
        assert_eq!(
            with(2, Some(Answer::Number(spelling.into()))),
            AnswerError::NotANumber { field: 2 },
            "{spelling:?}"
        );
    }
    assert_eq!(
        with(1, Some(Answer::Text("1".into()))),
        AnswerError::WrongKind { field: 1 }
    );
    assert_eq!(
        with(3, Some(Answer::Text("true".into()))),
        AnswerError::WrongKind { field: 3 }
    );
    assert_eq!(
        with(4, Some(Answer::Choice(2))),
        AnswerError::NoSuchChoice { field: 4 }
    );
    assert_eq!(
        with(4, Some(Answer::Text("first".into()))),
        AnswerError::WrongKind { field: 4 }
    );
    assert_eq!(
        request.reply(&ok()[..4]).expect_err("short"),
        AnswerError::FieldCount
    );

    // A required number and a required choice cannot be left empty either, and a number of only
    // spaces is empty.
    let required = form(flat(
        json!({"n": {"type": "number"}, "o": {"type": "string", "enum": ["x"]}}),
        json!(["n", "o"]),
    ))
    .expect("a form");
    assert_eq!(
        required
            .reply(&[Some(Answer::Number("  ".into())), Some(Answer::Choice(0))])
            .expect_err("empty"),
        AnswerError::Missing { field: 0 }
    );
    assert_eq!(
        required
            .reply(&[Some(Answer::Number("1".into())), None])
            .expect_err("empty"),
        AnswerError::Missing { field: 1 }
    );
}

/// `decline` and `cancel` carry no content, and `accept` carries the content under its own key.
#[test]
fn a_decline_and_a_cancel_carry_no_content() {
    assert_eq!(
        ElicitationReply::Decline.into_result(),
        json!({"action": "decline"})
    );
    assert_eq!(
        ElicitationReply::Cancel.into_result(),
        json!({"action": "cancel"})
    );
    let accepted = form(flat(json!({"a": {"type": "string"}}), json!([])))
        .expect("a form")
        .reply(&[None])
        .expect("an empty optional form");
    assert_eq!(
        accepted.into_result(),
        json!({"action": "accept", "content": {}})
    );
}
