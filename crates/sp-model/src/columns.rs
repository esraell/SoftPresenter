//! Words in columns, side by side in their box: the first is filled to the box's foot, then the next.
//! They come in with a file; the editor keeps them and has no keys for them.

use std::num::NonZeroU8;

use serde::{Deserialize, Deserializer, Serialize};

/// The columns of a text box. (Small, as every object has room for it.)
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Columns {
    count: NonZeroU8,
    /// Between one and the next, in whole slide units.
    #[serde(default)]
    pub gap: u16,
}

impl Columns {
    /// As many as a slide's box can have in the files read.
    pub const MOST: u8 = 16;

    /// This many columns this far apart, or none where a box can't have that.
    pub fn new(count: u8, gap: f32) -> Option<Columns> {
        let sound = (2..=Columns::MOST).contains(&count) && (0.0..=crate::SLIDE_WIDTH).contains(&gap);
        Some(Columns { count: NonZeroU8::new(count).filter(|_| sound)?, gap: gap.round() as u16 })
    }

    /// How many: at least 2, at most [`Columns::MOST`].
    pub fn count(self) -> u8 {
        self.count.get()
    }

    /// How wide each is in a box this wide inside its margins.
    pub fn width(self, whole: f32) -> f32 {
        let count = f32::from(self.count());
        ((whole - f32::from(self.gap) * (count - 1.0)) / count).max(1.0)
    }

    /// Reads them from a file: ones no box can have are none.
    pub(crate) fn lenient<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Columns>, D::Error> {
        let read = serde_json::from_value::<Columns>(serde_json::Value::deserialize(from)?);
        Ok(read.ok().and_then(|columns| Columns::new(columns.count(), f32::from(columns.gap))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextStyle;

    #[test]
    fn columns_are_saved_only_where_set_and_unsound_ones_are_none() {
        assert_eq!(serde_json::to_string(&TextStyle::default()).unwrap(), "{}");
        let style = TextStyle { columns: Columns::new(3, 24.0), ..Default::default() };
        let saved = serde_json::to_string(&style).unwrap();
        assert_eq!(saved, r#"{"columns":{"count":3,"gap":24}}"#);
        assert_eq!(serde_json::from_str::<TextStyle>(&saved).unwrap(), style);
        for unsound in ["1", r#"{"count":1}"#, r#"{"count":200,"gap":1}"#, r#"{"count":2,"gap":-3}"#, "null", "[]"] {
            let read: TextStyle = serde_json::from_str(&format!(r#"{{"size":40,"columns":{unsound}}}"#)).unwrap();
            assert_eq!((read.size, read.columns), (Some(40.0), None), "{unsound}");
        }
        assert_eq!(Columns::new(3, 30.0).unwrap().width(960.0), 300.0);
        assert_eq!(Columns::new(16, 1000.0).unwrap().width(100.0), 1.0);
    }

    #[test]
    fn a_boxs_columns_stay_when_its_look_is_changed() {
        let base = crate::Theme::builtin().text_style(None, &TextStyle::default()).unwrap();
        let own = TextStyle { columns: Columns::new(2, 10.0), ..Default::default() };
        let mut look = own.over(&base);
        look.size += 10.0;
        let changed = TextStyle::between(&base, &look);
        assert_eq!((changed.columns, changed.size), (own.columns, Some(look.size)));
        assert!(!serde_json::to_string(&look).unwrap().contains("columns"), "no box of a theme has them");
    }
}
