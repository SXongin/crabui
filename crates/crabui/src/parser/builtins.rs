//! OpenUI 1.0 built-in array, collection, and math functions.

use std::cmp::Ordering;

use icu_collator::Collator;
use icu_collator::options::CollatorOptions;

use crate::value::Value;

use super::evaluated::Node;
use super::ops;

pub(super) fn is_builtin(name: &str) -> bool {
    matches!(
        name,
        "Count"
            | "First"
            | "Last"
            | "Sum"
            | "Avg"
            | "Min"
            | "Max"
            | "Filter"
            | "Sort"
            | "Round"
            | "Abs"
            | "Floor"
            | "Ceil"
            | "Each"
    )
}

pub(super) fn call(name: &str, args: &[Node], charge: &mut impl FnMut() -> bool) -> Node {
    match name {
        "Count" => count(args),
        "First" => first_or_last(args, false),
        "Last" => first_or_last(args, true),
        "Sum" => aggregate(args, Aggregate::Sum),
        "Avg" => aggregate(args, Aggregate::Average),
        "Min" => aggregate(args, Aggregate::Min),
        "Max" => aggregate(args, Aggregate::Max),
        "Filter" => filter(args, charge),
        "Sort" => sort(args, charge),
        "Round" => round(args),
        "Abs" => ops::number_value(to_number_arg(args, 0).abs()),
        "Floor" => ops::number_value(to_number_arg(args, 0).floor()),
        "Ceil" => ops::number_value(to_number_arg(args, 0).ceil()),
        _ => ops::null_value(),
    }
}

fn to_number_arg(args: &[Node], index: usize) -> f64 {
    args.get(index).map(ops::to_number).unwrap_or(0.0)
}

fn string_arg(args: &[Node], index: usize) -> String {
    args.get(index)
        .map(ops::to_string_coerced)
        .unwrap_or_default()
}

fn count(args: &[Node]) -> Node {
    let length = args
        .first()
        .and_then(ops::array_items)
        .map_or(0, |items| items.len());
    ops::number_value(length as f64)
}

fn first_or_last(args: &[Node], last: bool) -> Node {
    let Some(items) = args.first().and_then(ops::array_items) else {
        return ops::null_value();
    };
    let item = if last { items.last() } else { items.first() };
    item.cloned().unwrap_or_else(ops::null_value)
}

enum Aggregate {
    Sum,
    Average,
    Min,
    Max,
}

fn aggregate(args: &[Node], kind: Aggregate) -> Node {
    let Some(items) = args.first().and_then(ops::array_items) else {
        return ops::number_value(0.0);
    };
    if items.is_empty() {
        return ops::number_value(0.0);
    }
    let first = ops::to_number(&items[0]);
    let mut total = first;
    let mut best = first;
    let charge = || true;
    for item in &items[1..] {
        if !charge() {
            break;
        }
        let value = ops::to_number(item);
        total += value;
        match kind {
            Aggregate::Min => {
                if value < best {
                    best = value;
                }
            }
            Aggregate::Max => {
                if value > best {
                    best = value;
                }
            }
            Aggregate::Sum | Aggregate::Average => {}
        }
    }
    match kind {
        Aggregate::Sum => ops::number_value(total),
        Aggregate::Average => ops::number_value(total / items.len() as f64),
        Aggregate::Min | Aggregate::Max => ops::number_value(best),
    }
}

fn filter(args: &[Node], charge: &mut impl FnMut() -> bool) -> Node {
    let Some(items) = args.first().and_then(ops::array_items) else {
        return Node::Array(Vec::new());
    };
    let field = string_arg(args, 1);
    let null = ops::null_value();
    let (op, value) = if args.len() >= 4 {
        let op = match args.get(2) {
            None | Some(Node::Value(Value::Null)) => "==".to_owned(),
            Some(node) => ops::to_string_coerced(node),
        };
        (op, args.get(3).unwrap_or(&null))
    } else {
        ("==".to_owned(), args.get(2).unwrap_or(&null))
    };
    let mut kept = Vec::new();
    for item in items {
        if !charge() {
            break;
        }
        let field_value = ops::get_path(&item, &field);
        let matches = match op.as_str() {
            "==" => ops::loose_equal(&field_value, value),
            "!=" => !ops::loose_equal(&field_value, value),
            ">" => ops::greater(&field_value, value),
            "<" => ops::less(&field_value, value),
            ">=" => ops::greater_equal(&field_value, value),
            "<=" => ops::less_equal(&field_value, value),
            "contains" => {
                ops::to_string_coerced(&field_value).contains(&ops::to_string_coerced(value))
            }
            _ => false,
        };
        if matches {
            kept.push(item);
        }
    }
    Node::Array(kept)
}

struct SortEntry {
    item: Node,
    numeric: Option<f64>,
    text: String,
}

fn sort(args: &[Node], charge: &mut impl FnMut() -> bool) -> Node {
    let Some(items) = args.first().and_then(ops::array_items) else {
        return args.first().cloned().unwrap_or_else(ops::null_value);
    };
    let field = string_arg(args, 1);
    let descending = matches!(
        args.get(2),
        Some(Node::Value(Value::String(direction))) if direction == "desc"
    );
    let collator = Collator::try_new(Default::default(), CollatorOptions::default()).ok();
    let mut entries = Vec::with_capacity(items.len());
    for item in items {
        if !charge() {
            break;
        }
        let key = ops::get_path(&item, &field);
        entries.push(SortEntry {
            numeric: ops::sort_numeric(&key),
            text: ops::to_string_coerced(&key),
            item,
        });
    }
    entries.sort_by(|left, right| {
        if !charge() {
            return Ordering::Equal;
        }
        let ordering = match (left.numeric, right.numeric) {
            (Some(left), Some(right)) => left.partial_cmp(&right).unwrap_or(Ordering::Equal),
            _ => match &collator {
                Some(collator) => collator.compare(&left.text, &right.text),
                None => left.text.cmp(&right.text),
            },
        };
        if descending {
            ordering.reverse()
        } else {
            ordering
        }
    });
    Node::Array(entries.into_iter().map(|entry| entry.item).collect())
}

fn round(args: &[Node]) -> Node {
    let value = to_number_arg(args, 0);
    let decimals = if args.len() > 1 {
        let decimals = ops::to_number(&args[1]);
        if decimals.is_finite() {
            decimals.trunc()
        } else {
            0.0
        }
    } else {
        0.0
    };
    if !value.is_finite() || decimals == 0.0 {
        return ops::number_value(if value.is_finite() {
            js_round(value)
        } else {
            value
        });
    }
    if decimals > 308.0 {
        return ops::number_value(value);
    }
    if decimals < -308.0 {
        return ops::number_value(0.0);
    }
    if decimals > 0.0 {
        let factor = 10_f64.powf(decimals);
        ops::number_value(js_round(value * factor) / factor)
    } else {
        let factor = 10_f64.powf(-decimals);
        ops::number_value(js_round(value / factor) * factor)
    }
}

fn js_round(value: f64) -> f64 {
    if !value.is_finite() || value == 0.0 {
        return value;
    }
    let floor = value.floor();
    let rounded = if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    };
    if rounded == 0.0 && value < 0.0 {
        -0.0
    } else {
        rounded
    }
}
