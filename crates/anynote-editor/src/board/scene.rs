use std::{collections::BTreeSet, fmt, sync::Arc};

use serde_json::{Map, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardError(pub(crate) String);
impl fmt::Display for BoardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for BoardError {}
impl From<serde_json::Error> for BoardError {
    fn from(error: serde_json::Error) -> Self {
        Self(error.to_string())
    }
}
pub(crate) fn invalid(message: impl Into<String>) -> BoardError {
    BoardError(message.into())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementKind {
    Rectangle,
    Diamond,
    Ellipse,
    Text,
    Line,
    Arrow,
    Freedraw,
    Image,
    Frame,
    MagicFrame,
    Iframe,
    Embeddable,
    Unknown,
}
impl ElementKind {
    fn from_name(name: &str) -> Self {
        match name {
            "rectangle" => Self::Rectangle,
            "diamond" => Self::Diamond,
            "ellipse" => Self::Ellipse,
            "text" => Self::Text,
            "line" => Self::Line,
            "arrow" => Self::Arrow,
            "freedraw" => Self::Freedraw,
            "image" => Self::Image,
            "frame" => Self::Frame,
            "magicframe" => Self::MagicFrame,
            "iframe" => Self::Iframe,
            "embeddable" => Self::Embeddable,
            _ => Self::Unknown,
        }
    }
}

/// A lossless JSON record with typed readers; the record is the only authority.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    fields: Map<String, Value>,
}
impl Element {
    pub fn from_json(value: Value) -> Result<Self, BoardError> {
        let Value::Object(fields) = value else {
            return Err(invalid("element must be an object"));
        };
        let element = Self { fields };
        if element.id().is_empty() || element.type_name().is_empty() {
            return Err(invalid("element requires nonempty id and type"));
        }
        if element.kind() != ElementKind::Unknown {
            for name in ["x", "y", "width", "height", "angle"] {
                let number = element
                    .field(name)
                    .and_then(Value::as_f64)
                    .ok_or_else(|| invalid(format!("invalid geometry field: {name}")))?;
                if !number.is_finite() || (matches!(name, "width" | "height") && number < 0.0) {
                    return Err(invalid("invalid element geometry"));
                }
            }
        }
        Ok(element)
    }
    pub fn id(&self) -> &str {
        self.fields.get("id").and_then(Value::as_str).unwrap_or("")
    }
    pub fn type_name(&self) -> &str {
        self.fields
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
    }
    pub fn kind(&self) -> ElementKind {
        ElementKind::from_name(self.type_name())
    }
    pub fn field(&self, name: &str) -> Option<&Value> {
        self.fields.get(name)
    }
    pub fn to_json(&self) -> Value {
        Value::Object(self.fields.clone())
    }
    pub fn is_deleted(&self) -> bool {
        self.field("isDeleted")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }
}

/// Scene metadata and element fields are preserved without reinterpretation.
#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    elements: Vec<Arc<Element>>,
    fields: Arc<Map<String, Value>>,
}
impl Scene {
    pub fn parse(source: &str) -> Result<Self, BoardError> {
        Self::from_json(serde_json::from_str(source)?)
    }
    pub fn from_json(value: Value) -> Result<Self, BoardError> {
        let Value::Object(mut fields) = value else {
            return Err(invalid("scene must be an object"));
        };
        let values = fields
            .remove("elements")
            .ok_or_else(|| invalid("missing elements"))?;
        let Value::Array(values) = values else {
            return Err(invalid("elements must be an array"));
        };
        for name in ["files", "appState"] {
            if fields.get(name).is_some_and(|value| !value.is_object()) {
                return Err(invalid(format!("{name} must be an object")));
            }
        }
        let mut ids = BTreeSet::new();
        let mut elements = Vec::with_capacity(values.len());
        for value in values {
            let element = Element::from_json(value)?;
            if !ids.insert(element.id().to_owned()) {
                return Err(invalid("duplicate element id"));
            }
            elements.push(Arc::new(element));
        }
        Ok(Self {
            elements,
            fields: Arc::new(fields),
        })
    }
    pub fn elements(&self) -> impl ExactSizeIterator<Item = &Element> {
        self.elements.iter().map(AsRef::as_ref)
    }
    pub fn element(&self, id: &str) -> Option<&Element> {
        self.elements().find(|element| element.id() == id)
    }
    pub fn field(&self, name: &str) -> Option<&Value> {
        self.fields.get(name)
    }
    pub fn to_json(&self) -> Value {
        let mut fields = self.fields.as_ref().clone();
        fields.insert(
            "elements".into(),
            Value::Array(self.elements().map(Element::to_json).collect()),
        );
        Value::Object(fields)
    }
}
