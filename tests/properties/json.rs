//! JSON of any depth converts, keeping every value in order and growing at most sixteenfold
//! when laid out (#64).

use proptest::prelude::*;
use stophy_parser::Format;

use super::{as_format, in_order, markdown, parsed};

#[derive(Clone, Debug)]
enum Value {
    Number(u32),
    Text(String),
    List(Vec<Value>),
    Object(Vec<(String, Value)>),
}

impl Value {
    fn write(&self, out: &mut String, scalars: &mut Vec<String>) {
        match self {
            Self::Number(number) => {
                out.push_str(&number.to_string());
                scalars.push(number.to_string());
            }
            Self::Text(text) => {
                out.push_str(&format!("\"{text}\""));
                scalars.push(format!("\"{text}\""));
            }
            Self::List(items) => {
                out.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    item.write(out, scalars);
                }
                out.push(']');
            }
            Self::Object(fields) => {
                out.push('{');
                for (index, (key, value)) in fields.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    out.push_str(&format!("\"{key}\":"));
                    scalars.push(format!("\"{key}\""));
                    value.write(out, scalars);
                }
                out.push('}');
            }
        }
    }
}

fn value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        any::<u32>().prop_map(Value::Number),
        "[a-zA-Z0-9 ]{0,12}".prop_map(Value::Text),
    ];
    leaf.prop_recursive(6, 64, 6, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..6).prop_map(Value::List),
            prop::collection::vec(("[a-z]{1,8}", inner), 0..6).prop_map(Value::Object),
        ]
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn json_of_any_depth_keeps_every_value_in_order(
        inner in value(),
        depth in prop_oneof![0..50usize, 1_000..60_000usize],
    ) {
        let mut body = String::new();
        let mut scalars = Vec::new();
        inner.write(&mut body, &mut scalars);
        let json = format!("{}{body}{}", "[".repeat(depth), "]".repeat(depth));
        let page = markdown(&parsed(json.as_bytes(), as_format(Format::Json)));
        prop_assert!(page.starts_with("```json\n") && page.ends_with("\n```"), "{page}");
        prop_assert!(in_order(&page, &scalars), "{page}");
        let framing = "```json\n\n```".len();
        prop_assert!(page.len() <= 16 * json.len() + framing, "{} from {}", page.len(), json.len());
    }
}
