//! OpenUI 1.0 built-in array, collection, and math functions.

use std::cmp::Ordering;

use icu_collator::Collator;
use icu_collator::options::CollatorOptions;

use crate::value::Value;

use super::evaluated::Node;
use super::ops;

/// Built-in function names in spec order.
pub(super) const BUILTIN_NAMES: [&str; 14] = [
    "Count", "First", "Last", "Sum", "Avg", "Min", "Max", "Filter", "Sort", "Round", "Abs",
    "Floor", "Ceil", "Each",
];

pub(super) fn is_builtin(name: &str) -> bool {
    BUILTIN_NAMES.contains(&name)
}

pub(super) fn call(name: &str, args: &[Node], charge: &mut dyn FnMut() -> bool) -> Node {
    match name {
        "Count" => count(args),
        "First" => first_or_last(args, false),
        "Last" => first_or_last(args, true),
        "Sum" => aggregate(args, Aggregate::Sum, charge),
        "Avg" => aggregate(args, Aggregate::Average, charge),
        "Min" => aggregate(args, Aggregate::Min, charge),
        "Max" => aggregate(args, Aggregate::Max, charge),
        "Filter" => filter(args, &mut *charge),
        "Sort" => sort(args, &mut *charge),
        "Round" => round(args, charge),
        "Abs" => elementwise(args.first(), charge, |value| value.abs()),
        "Floor" => elementwise(args.first(), charge, |value| value.floor()),
        "Ceil" => elementwise(args.first(), charge, |value| value.ceil()),
        _ => ops::null_value(),
    }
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

fn aggregate(args: &[Node], kind: Aggregate, charge: &mut dyn FnMut() -> bool) -> Node {
    let Some(items) = args.first().and_then(ops::array_items) else {
        return ops::number_value(0.0);
    };
    if items.is_empty() {
        return ops::number_value(0.0);
    }
    let first = ops::to_number(&items[0]);
    let mut total = first;
    let mut best = first;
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

fn filter(args: &[Node], charge: &mut dyn FnMut() -> bool) -> Node {
    let Some(items) = args.first().and_then(ops::array_items) else {
        return Node::Array(Vec::new());
    };
    let field = string_arg(args, 1);
    let null = ops::null_value();
    let op = match args.get(2) {
        None | Some(Node::Value(Value::Null)) => "==".to_owned(),
        Some(node) => ops::to_string_coerced(node),
    };
    let value = args.get(3).unwrap_or(&null);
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

fn sort(args: &[Node], charge: &mut dyn FnMut() -> bool) -> Node {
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
    let mut compare = |left: &SortEntry, right: &SortEntry| {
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
    };
    let entries = merge_sort_entries(entries, &mut compare);
    Node::Array(entries.into_iter().map(|entry| entry.item).collect())
}

fn merge_sort_entries<F>(mut entries: Vec<SortEntry>, compare: &mut F) -> Vec<SortEntry>
where
    F: FnMut(&SortEntry, &SortEntry) -> Ordering,
{
    if entries.len() <= 1 {
        return entries;
    }
    let right = entries.split_off(entries.len() / 2);
    let left = merge_sort_entries(entries, compare);
    let right = merge_sort_entries(right, compare);
    let capacity = left.len() + right.len();
    let mut left = left.into_iter().peekable();
    let mut right = right.into_iter().peekable();
    let mut merged = Vec::with_capacity(capacity);
    while let (Some(left_entry), Some(right_entry)) = (left.peek(), right.peek()) {
        let ordering = compare(left_entry, right_entry);
        let item = if ordering == Ordering::Greater {
            right.next()
        } else {
            left.next()
        };
        if let Some(item) = item {
            merged.push(item);
        }
    }
    merged.extend(left);
    merged.extend(right);
    merged
}

fn round(args: &[Node], charge: &mut dyn FnMut() -> bool) -> Node {
    let decimals = match args.get(1) {
        None | Some(Node::Value(Value::Null)) => 0.0,
        Some(node) => ops::to_number(node),
    };
    if decimals.is_finite() && decimals > 308.0 {
        return elementwise(args.first(), charge, |value| value);
    }
    if decimals.is_finite() && decimals < -308.0 {
        return elementwise(args.first(), charge, |_| 0.0);
    }
    let factor = if decimals.is_finite() {
        10_f64.powf(decimals)
    } else {
        1.0
    };
    if !factor.is_finite() || factor == 0.0 {
        return elementwise(args.first(), charge, |value| value);
    }
    elementwise(args.first(), charge, |value| {
        js_round(value * factor) / factor
    })
}

enum ElementRef<'a> {
    Node(&'a Node),
    Value(&'a Value),
}

enum ElementwiseTask<'a> {
    Element(ElementRef<'a>),
    Charge(ElementRef<'a>),
    BuildArray(usize),
}

fn elementwise(
    node: Option<&Node>,
    charge: &mut dyn FnMut() -> bool,
    map: impl Fn(f64) -> f64 + Copy,
) -> Node {
    let Some(node) = node else {
        return ops::number_value(map(0.0));
    };
    let mut tasks = vec![ElementwiseTask::Element(ElementRef::Node(node))];
    let mut results: Vec<Node> = Vec::new();
    while let Some(task) = tasks.pop() {
        match task {
            ElementwiseTask::Charge(element) => {
                if !charge() {
                    return ops::null_value();
                }
                tasks.push(ElementwiseTask::Element(element));
            }
            ElementwiseTask::BuildArray(len) => {
                let start = results.len() - len;
                let mapped = results.split_off(start);
                results.push(Node::Array(mapped));
            }
            ElementwiseTask::Element(ElementRef::Node(Node::Value(value))) => {
                tasks.push(ElementwiseTask::Element(ElementRef::Value(value)));
            }
            ElementwiseTask::Element(ElementRef::Node(Node::Array(items))) => {
                tasks.push(ElementwiseTask::BuildArray(items.len()));
                for item in items.iter().rev() {
                    tasks.push(ElementwiseTask::Charge(ElementRef::Node(item)));
                }
            }
            ElementwiseTask::Element(ElementRef::Value(Value::Array(items))) => {
                tasks.push(ElementwiseTask::BuildArray(items.len()));
                for item in items.iter().rev() {
                    tasks.push(ElementwiseTask::Charge(ElementRef::Value(item)));
                }
            }
            ElementwiseTask::Element(ElementRef::Node(node)) => {
                results.push(ops::number_value(map(ops::to_number(node))));
            }
            ElementwiseTask::Element(ElementRef::Value(value)) => {
                results.push(ops::number_value(map(ops::to_number_value(value))));
            }
        }
    }
    results.pop().unwrap_or_else(ops::null_value)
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
