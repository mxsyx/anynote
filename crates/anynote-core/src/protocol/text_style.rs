//! The editable subset of inline CSS in Markdown. Arbitrary HTML stays opaque.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextStyle {
    properties: Vec<StyleProperty>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StyleProperty {
    Underline,
    Font(String),
    /// Font size in CSS pixels, before interface zoom.
    Size(u8),
    Color(u32),
    Highlight(u32),
    Align(String),
    LineHeight(u16),
    Indent(u8),
}

impl StyleProperty {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Underline => "text-decoration",
            Self::Font(_) => "font-family",
            Self::Size(_) => "font-size",
            Self::Color(_) => "color",
            Self::Highlight(_) => "background-color",
            Self::Align(_) => "text-align",
            Self::LineHeight(_) => "line-height",
            Self::Indent(_) => "margin-left",
        }
    }

    pub fn is_paragraph(&self) -> bool {
        matches!(self, Self::Align(_) | Self::LineHeight(_) | Self::Indent(_))
    }

    fn css(&self) -> String {
        match self {
            Self::Underline => "underline".into(),
            Self::Font(value) | Self::Align(value) => value.clone(),
            Self::Size(value) => format!("{value}px"),
            Self::Color(value) | Self::Highlight(value) => format!("#{value:06x}"),
            Self::LineHeight(value) => format!("{}.{:02}", value / 100, value % 100),
            Self::Indent(value) => format!("{}em", u16::from(*value) * 2),
        }
    }

    pub fn parse(name: &str, value: &str) -> Option<Self> {
        Some(match name {
            "text-decoration" if value == "underline" => Self::Underline,
            "font-family"
                if matches!(
                    value,
                    "Inter" | "JetBrains Mono" | "Noto Sans CJK SC" | "Noto Serif CJK SC"
                ) =>
            {
                Self::Font(value.into())
            }
            "font-size" => Self::Size(
                value
                    .strip_suffix("px")?
                    .parse::<u8>()
                    .ok()
                    .filter(|size| (8..=96).contains(size))?,
            ),
            "color" | "background-color" => {
                let hex = value.strip_prefix('#')?;
                if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return None;
                }
                let color = u32::from_str_radix(hex, 16).ok()?;
                if name == "color" {
                    Self::Color(color)
                } else {
                    Self::Highlight(color)
                }
            }
            "text-align" if matches!(value, "left" | "center" | "right") => {
                Self::Align(value.into())
            }
            "line-height" => {
                let value = value.parse::<f32>().ok()?;
                if !value.is_finite() || !(1.0..=3.0).contains(&value) {
                    return None;
                }
                Self::LineHeight((value * 100.).round() as u16)
            }
            "margin-left" => {
                let em = value.strip_suffix("em")?.parse::<u8>().ok()?;
                if em > 16 || em % 2 != 0 {
                    return None;
                }
                Self::Indent(em / 2)
            }
            _ => return None,
        })
    }
}

impl TextStyle {
    pub fn properties(&self) -> &[StyleProperty] {
        &self.properties
    }

    pub fn get(&self, name: &str) -> Option<&StyleProperty> {
        self.properties
            .iter()
            .find(|property| property.name() == name)
    }

    pub fn set(&mut self, name: &str, property: Option<StyleProperty>) {
        self.properties.retain(|p| p.name() != name);
        if let Some(property) = property.filter(|p| {
            p.name() == name && StyleProperty::parse(name, &p.css()).as_ref() == Some(p)
        }) {
            self.properties.push(property);
            self.properties.sort_by_key(StyleProperty::name);
        }
    }

    pub fn clear_inline(&mut self) {
        self.properties.retain(StyleProperty::is_paragraph);
    }

    pub fn merge(&mut self, other: &Self) {
        for property in &other.properties {
            self.set(property.name(), Some(property.clone()));
        }
    }

    pub fn opening_tag(&self) -> Option<String> {
        if self.properties.is_empty() {
            return None;
        }
        Some(format!(
            "<span style=\"{}\">",
            self.properties
                .iter()
                .map(|p| format!("{}:{}", p.name(), p.css()))
                .collect::<Vec<_>>()
                .join(";")
        ))
    }

    pub fn from_opening_tag(tag: &str) -> Option<Self> {
        let css = tag.strip_prefix("<span style=\"")?.strip_suffix("\">")?;
        let mut result = Self::default();
        for declaration in css.split(';') {
            let (name, value) = declaration.split_once(':')?;
            let property = StyleProperty::parse(name.trim(), value.trim())?;
            if result.get(property.name()).is_some() {
                return None;
            }
            result.set(property.name(), Some(property.clone()));
        }
        (!result.properties.is_empty()).then_some(result)
    }
}
