// SoftPresenter: added.

//! Finding a face by its own name.
//!
//! A font file may give a face two families: the one it belongs to, and an old one, for programs
//! that know only a regular, a bold and an italic in a family. Calibri's light face belongs to
//! "Calibri" and has the old family "Calibri Light"; Arial's heaviest belongs to "Arial" and has the
//! old family "Arial Black". Office files name the old family. The collections of Windows and the
//! Mac know a face only by the family it belongs to, so there the old name led nowhere.
//!
//! The names are read once, for all faces ([`super::Collection::learn_face_names`]). Looking one up
//! opens no file, on any thread.

use super::{FamilyId, FamilyInfo, FamilyNameMap, FontInfo, NameId, SourceKind, String, Vec};
use crate::{FontStyle, font::table_data, scan::all_names};
use alloc::string::ToString;
use hashbrown::HashMap;
use read_fonts::{FontData, FontRead as _, FontRef, TableProvider as _, tables::name::Name};

/// The faces that have a name no family has, each such name as a family of its own.
#[derive(Default)]
pub(super) struct Faces {
    pub(super) names: FamilyNameMap,
    pub(super) families: HashMap<FamilyId, FamilyInfo>,
    /// Some names weren't read in time, so what isn't here may be there all the same.
    pub(super) unfinished: bool,
}

/// A face, the family it belongs to, and its own names.
pub(super) struct Face {
    pub(super) family: String,
    pub(super) old_families: Vec<String>,
    pub(super) full_names: Vec<String>,
    pub(super) font: FontInfo,
}

impl Faces {
    /// A name `listed` says is a family's is left to that family; of two families with a face of one
    /// name the first has it; and an old family name goes before a full name. The faces of a family
    /// come one after another.
    pub(super) fn of(mut faces: Vec<Face>, listed: impl Fn(&str) -> bool) -> Self {
        // A variable font is passed over: it is one face for all its weights, and would be drawn in the
        // weight asked for, not in the one named.
        faces.retain(|face| face.font.axes().is_empty());
        let mut found = Self::default();
        let families = || faces.chunk_by(|a, b| a.family == b.family);
        for family in families() {
            // By old family name, in the order they come.
            let mut old: Vec<(&str, Vec<&Face>)> = Vec::new();
            for face in family {
                for name in face.old_families.iter().filter(|name| !listed(name)) {
                    match old.iter_mut().find(|(known, _)| known == name) {
                        Some((_, faces)) => faces.push(face),
                        None => old.push((name, Vec::from([face]))),
                    }
                }
            }
            for (name, faces) in old {
                // (Some makers give each italic an old family of its own.)
                let faces = if let [face] = faces.as_slice() { with_its_italics(face, family) } else { faces };
                found.add(name, &faces);
            }
        }
        for family in families() {
            for face in family {
                for name in face.full_names.iter().filter(|name| !listed(name)) {
                    if found.names.get(name).is_none() {
                        found.add(name, &with_its_italics(face, family));
                    }
                }
            }
        }
        found
    }

    fn add(&mut self, name: &str, faces: &[&Face]) {
        if self.names.get(name).is_none() {
            let name = self.names.get_or_insert(name);
            let fonts = faces.iter().map(|face| face.font.clone());
            self.families.insert(name.id(), FamilyInfo::new(name, fonts));
        }
    }
}

/// An upright face with the slanted ones of its weight and width (where there is both an italic and an
/// oblique, the one asked for is then taken, as in any family); a slanted one alone.
fn with_its_italics<'a>(face: &'a Face, family: &'a [Face]) -> Vec<&'a Face> {
    let mut faces = Vec::from([face]);
    if face.font.style() == FontStyle::Normal {
        faces.extend(family.iter().filter(|other| {
            other.font.style() != FontStyle::Normal
                && other.font.weight() == face.font.weight()
                && other.font.width() == face.font.width()
        }));
    }
    faces
}

/// The faces of a family of the collection, with the names their files give them.
pub(super) fn of_family(family: &FamilyInfo) -> Vec<Face> {
    let face = |font: &FontInfo| {
        let ids = [NameId::FAMILY_NAME, NameId::FULL_NAME];
        let [old_families, full_names] = match font.source().kind() {
            SourceKind::Memory(data) => {
                names(&FontRef::from_index(data.as_ref(), font.index()).ok()?.name().ok()?, ids)
            }
            #[cfg(feature = "std")]
            SourceKind::Path(path) => {
                let data = table_data(&mut std::fs::File::open(&**path).ok()?, font.index(), b"name")?;
                names(&Name::read(FontData::new(&data)).ok()?, ids)
            }
        };
        Some(Face { family: family.name().to_string(), old_families, full_names, font: font.clone() })
    };
    family.fonts().iter().filter_map(face).collect()
}

/// These names of a face, each in every language its file has it in.
pub(super) fn names<const N: usize>(table: &Name<'_>, ids: [NameId; N]) -> [Vec<String>; N] {
    ids.map(|id| {
        let mut found = Vec::new();
        all_names(table, id, &mut Vec::new(), &mut found);
        found
    })
}
