//! What later versions of Barrette write into files, and this one does not know.
//!
//! People go back to an earlier version, or have another one on their other computer. So
//! whatever is in a file that this version does not know goes into it again, and the later
//! one finds everything as it was.

use serde::{
    Deserialize, Deserializer, Serialize,
    de::{DeserializeOwned, IgnoredAny},
};
use serde_json::Value;
use std::{collections::BTreeMap, io, mem::discriminant};

/// What a file has that this version does not know.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rest(Option<Part>);

#[derive(Clone, Debug, PartialEq)]
enum Part {
    /// Nothing of it is known.
    All(Value),
    /// These fields have something in them that is not known.
    Fields(BTreeMap<String, Part>),
    Items {
        /// The items that have something in them that is not known, by what marks them.
        inside: Vec<(Value, Part)>,
        /// Those that are not known at all.
        others: Vec<Other>,
    },
}

/// An item of a list that is not known.
#[derive(Clone, Debug, PartialEq)]
struct Other {
    item: Value,
    /// Its place in the list, and the mark of the next item there that is known.
    at: usize,
    next: Option<Value>,
}

impl Rest {
    /// What is in `file`, but not in what was made of it.
    pub fn of(file: Value, known: &Value) -> Self {
        Self(Part::of(file, known))
    }

    /// Whether there is nothing that is not known.
    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    /// Puts it back into what goes into the file.
    pub fn put_back(&self, file: &mut Value) {
        if let Some(part) = &self.0 {
            part.put_back(file);
        }
    }

    /// Leaves only those of the unknown items that `stays` wants.
    pub fn retain_items(&mut self, stays: impl Fn(&Value) -> bool) {
        fn retain(part: &mut Part, stays: &dyn Fn(&Value) -> bool) {
            match part {
                Part::All(_) => {}
                Part::Fields(fields) => fields.values_mut().for_each(|part| retain(part, stays)),
                Part::Items { others, .. } => others.retain(|other| stays(&other.item)),
            }
        }
        if let Some(part) = &mut self.0 {
            retain(part, &stays);
        }
    }

    /// Every text in it, since one of them may be the name of a file.
    pub fn texts(&self) -> Vec<&str> {
        fn of_value<'a>(value: &'a Value, texts: &mut Vec<&'a str>) {
            match value {
                Value::String(text) => texts.push(text),
                Value::Array(items) => items.iter().for_each(|item| of_value(item, texts)),
                Value::Object(fields) => fields.values().for_each(|field| of_value(field, texts)),
                _ => {}
            }
        }
        fn of_part<'a>(part: &'a Part, texts: &mut Vec<&'a str>) {
            match part {
                Part::All(value) => of_value(value, texts),
                Part::Fields(fields) => fields.values().for_each(|part| of_part(part, texts)),
                Part::Items { inside, others } => {
                    inside.iter().for_each(|(_, part)| of_part(part, texts));
                    others.iter().for_each(|other| of_value(&other.item, texts));
                }
            }
        }
        let mut texts = Vec::new();
        if let Some(part) = &self.0 {
            of_part(part, &mut texts);
        }
        texts
    }
}

impl Part {
    fn of(file: Value, known: &Value) -> Option<Self> {
        match (file, known) {
            (Value::Object(file), Value::Object(known)) => {
                let parts = file.into_iter().filter_map(|(name, value)| {
                    let part = match known.get(&name) {
                        Some(known) => Self::of(value, known)?,
                        None => Self::All(value),
                    };
                    Some((name, part))
                });
                let parts: BTreeMap<_, _> = parts.collect();
                (!parts.is_empty()).then_some(Self::Fields(parts))
            }
            (Value::Array(file), Value::Array(known)) => {
                let find = |mark: Option<&Value>| {
                    let mark = mark?;
                    known.iter().find(|item| self::mark(item) == Some(mark))
                };
                // From the end, since what comes next has to be known.
                let mut next = None;
                let (mut inside, mut others) = (Vec::new(), Vec::new());
                for (at, item) in file.into_iter().enumerate().rev() {
                    let mark = mark(&item).cloned();
                    if let Some(known) = find(mark.as_ref()) {
                        let part = Self::of(item, known);
                        inside.extend(mark.clone().zip(part));
                        next = mark;
                    } else if item.is_object() || item.is_string() {
                        let next = next.clone();
                        others.push(Other { item, at, next });
                    }
                }
                inside.reverse();
                others.reverse();
                let is_known = inside.is_empty() && others.is_empty();
                (!is_known).then_some(Self::Items { inside, others })
            }
            // This version has something else to say there.
            _ => None,
        }
    }

    fn put_back(&self, file: &mut Value) {
        match (self, file) {
            (Self::Fields(parts), Value::Object(fields)) => {
                for (name, part) in parts {
                    match (fields.get_mut(name), part) {
                        (Some(field), part) => part.put_back(field),
                        (None, Self::All(value)) => {
                            fields.insert(name.clone(), value.clone());
                        }
                        // What it was in is gone.
                        (None, _) => {}
                    }
                }
            }
            (Self::Items { inside, others }, Value::Array(items)) => {
                for item in items.iter_mut() {
                    let part = inside.iter().find(|(known, _)| Some(known) == mark(item));
                    if let Some((_, part)) = part {
                        part.put_back(item);
                    }
                }
                for Other { item, at, next } in others {
                    let place = match next {
                        Some(next) => items.iter().position(|item| mark(item) == Some(next)),
                        None => Some(items.len()),
                    };
                    let place = place.unwrap_or(*at).min(items.len());
                    items.insert(place, item.clone());
                }
            }
            _ => {}
        }
    }
}

/// What tells an item of a list from the others: its number, or the text that it is.
fn mark(item: &Value) -> Option<&Value> {
    match item {
        Value::Object(fields) => fields.get("id"),
        Value::String(_) => Some(item),
        _ => None,
    }
}

/// Reads a file, and what this version does not know in it. The error says where it makes
/// no sense.
pub fn read<T: DeserializeOwned + Serialize>(text: &str) -> Result<(T, Rest), String> {
    let read = || -> serde_json::Result<_> {
        let read: T = serde_json::from_str(text)?;
        // This is what this version writes, so there is nothing else in it.
        let mut same = Same(text.as_bytes());
        if serde_json::to_writer(&mut same, &read).is_ok() && same.0.is_empty() {
            return Ok((read, Rest::default()));
        }
        let (file, known) = (serde_json::from_str(text)?, serde_json::to_value(&read)?);
        if discriminant(&file) != discriminant(&known) {
            return Err(serde::de::Error::custom("this is something else"));
        }
        Ok((read, Rest::of(file, &known)))
    };
    read().map_err(|error| error.to_string())
}

/// Takes only what is in a text already. This needs no memory, and a file can be large.
struct Same<'a>(&'a [u8]);

impl io::Write for Same<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let rest = self.0.strip_prefix(bytes);
        self.0 = rest.ok_or_else(|| io::Error::other("it differs"))?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// What goes into a file, with what this version did not know in it.
pub fn write(what: &impl Serialize, rest: &Rest) -> serde_json::Result<String> {
    if rest.is_empty() {
        return serde_json::to_string(what);
    }
    let mut file = serde_json::to_value(what)?;
    rest.put_back(&mut file);
    serde_json::to_string(&file)
}

/// Something that is known, or not.
#[derive(Deserialize)]
#[serde(untagged)]
enum Item<T> {
    Known(T),
    Other(IgnoredAny),
}

impl<T> Item<T> {
    fn known(self) -> Option<T> {
        match self {
            Self::Known(item) => Some(item),
            Self::Other(_) => None,
        }
    }
}

/// Reads those items of a list that this version knows.
pub fn items<'de, D, L>(from: D) -> Result<L, D::Error>
where
    D: Deserializer<'de>,
    L: IntoIterator + FromIterator<L::Item>,
    L::Item: Deserialize<'de>,
{
    let items = Vec::<Item<L::Item>>::deserialize(from)?;
    Ok(items.into_iter().filter_map(Item::known).collect())
}

/// Reads those entries of a map that this version knows.
pub fn entries<'de, D, T, M>(from: D) -> Result<M, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
    M: FromIterator<(String, T)>,
{
    let entries = BTreeMap::<String, Item<T>>::deserialize(from)?.into_iter();
    let known = entries.filter_map(|(name, entry)| Some((name, entry.known()?)));
    Ok(known.collect())
}

/// Reads a field that is as if it was not there when this version does not know what is in it.
pub fn known<'de, D, T>(from: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Item::deserialize(from)?.known().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    #[serde(default)]
    struct List {
        #[serde(deserialize_with = "items")]
        items: Vec<Thing>,
        #[serde(deserialize_with = "known")]
        size: u32,
        #[serde(deserialize_with = "items")]
        names: Vec<String>,
        #[serde(deserialize_with = "entries")]
        sizes: BTreeMap<String, u32>,
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Thing {
        id: u32,
        name: String,
    }

    fn thing(id: u32) -> Thing {
        let name = format!("thing {id}");
        Thing { id, name }
    }

    /// What is in a file after somebody has changed what this version knows of it.
    fn changed(file: &Value, change: impl FnOnce(&mut List)) -> Value {
        let (mut list, rest): (List, _) = read(&file.to_string()).unwrap();
        change(&mut list);
        serde_json::from_str(&write(&list, &rest).unwrap()).unwrap()
    }

    #[test]
    fn what_nobody_knows_stays_where_it_was() {
        let file = json!({
            "items": [
                { "id": 9, "shape": "round" },
                { "id": 3, "name": "thing 3", "more": { "deep": [1, 2] } },
                { "id": 8, "name": 5 },
                { "id": 7, "name": ["odd"] },
                { "id": 1, "name": "thing 1" },
                { "no": "number" },
            ],
            "size": 4,
            "names": ["a", { "name": "b" }, "c"],
            "sizes": { "a": 1, "b": [2, "wide"], "c": 3 },
            "new": [true, null],
        });
        assert_eq!(changed(&file, |_| {}), file);
        let after = changed(&file, |list| {
            assert_eq!(list.items, [thing(3), thing(1)]);
            assert_eq!((list.size, list.names.len()), (4, 2));
            list.items.insert(0, thing(12));
            list.items[1].name = "other".into();
            list.names.remove(0);
            list.sizes.remove("a");
        });
        let ids: Vec<_> = (0..7).map(|at| after["items"][at]["id"].clone()).collect();
        assert_eq!(json!(ids), json!([12, 9, 3, 8, 7, 1, null]));
        assert_eq!(after["items"][2]["name"], "other");
        assert_eq!(after["items"][2]["more"], json!({ "deep": [1, 2] }));
        assert_eq!(after["names"], json!([{ "name": "b" }, "c"]));
        assert_eq!(after["sizes"], json!({ "b": [2, "wide"], "c": 3 }));
        assert_eq!(after["new"], json!([true, null]));
    }

    #[test]
    fn what_was_in_something_goes_with_it() {
        let file = json!({ "items": [
            { "id": 1, "name": "thing 1", "secret": "one" },
            { "id": 2, "name": "thing 2", "secret": "two" },
            { "id": 5, "secret": "five", "pinned": true },
            { "id": 6, "secret": "six" },
        ]});
        let after = changed(&file, |list| drop(list.items.remove(0)));
        assert!(!after.to_string().contains("one"), "{after}");
        assert!(after.to_string().contains("two"), "{after}");
        let (_, mut rest): (List, _) = read(&file.to_string()).unwrap();
        assert_eq!(rest.texts(), ["one", "two", "five", "six"]);
        rest.retain_items(|item| item["pinned"] == true);
        let after = write(&List::default(), &rest).unwrap();
        assert!(after.contains("five") && !after.contains("six"), "{after}");
    }

    #[test]
    fn a_field_that_makes_no_sense_costs_only_itself() {
        let (list, _): (List, _) = read(r#"{"size": "large", "names": ["a"]}"#).unwrap();
        assert_eq!((list.size, list.names.len()), (0, 1));
        let error = read::<List>(r#"{"size": 1, "nam"#).unwrap_err();
        assert!(error.contains("line 1 column 16"), "{error}");
        for text in ["", "null", "[]", "3"] {
            assert!(read::<List>(text).is_err(), "{text}");
        }
    }

    #[test]
    fn what_this_version_writes_has_nothing_else_in_it() {
        let list = List {
            items: vec![thing(1)],
            ..List::default()
        };
        let text = write(&list, &Rest::default()).unwrap();
        let (again, rest) = read::<List>(&text).unwrap();
        assert!(again == list && rest.is_empty());
        // Nor has one that only looks different.
        let (again, rest) = read::<List>(&text.replace(',', " , ")).unwrap();
        assert!(again == list && rest.is_empty());
    }
}
