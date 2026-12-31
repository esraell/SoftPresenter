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
                found.add(name, &with_its_family(&faces, family));
            }
        }
        for family in families() {
            for face in family {
                for name in face.full_names.iter().filter(|name| !listed(name)) {
                    if found.names.get(name).is_none() {
                        found.add(name, &with_its_family(&[face], family));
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

/// The faces that have a name, and what their family has for bold and italic words in it, as nothing here
/// draws a face heavier or slanted: "Calibri Light" has no bold of its own, and Calibri's is the one
/// for it. All of the width of the first.
fn with_its_family<'a>(named: &[&'a Face], family: &'a [Face]) -> Vec<&'a Face> {
    let slanted = |face: &Face| face.font.style() != FontStyle::Normal;
    let weight = |face: &Face| face.font.weight().value();
    let mut faces = named.to_vec();
    let Some(&first) = named.iter().find(|face| !slanted(face)).or(named.first()) else { return faces };
    let own = || family.iter().filter(|face| face.font.width() == first.font.width());
    // Named in one weight only: its family's heavier faces from semi-bold on, of which the query takes
    // the one it takes in the family itself. (Regular words still get the face named.)
    let like_first = |face: &Face| slanted(face) == slanted(first);
    if named.iter().filter(|face| like_first(face)).all(|face| weight(face) == weight(first)) {
        faces.extend(own().filter(|face| like_first(face) && weight(face) >= 600.0 && weight(face) > weight(first)));
    }
    if !slanted(first) {
        let missing: Vec<f32> = faces
            .iter()
            .filter(|face| !slanted(face))
            .map(|face| weight(face))
            .filter(|heavy| !faces.iter().any(|face| slanted(face) && weight(face) == *heavy))
            .collect();
        // (Where there is both an italic and an oblique, the one asked for is then taken, as in any family.)
        faces.extend(own().filter(|face| slanted(face) && missing.contains(&weight(face))));
        // A face with no italic of its weight ("Arial Black"): the nearest its family has.
        if !faces.iter().any(|face| slanted(face) && weight(face) == weight(first)) {
            let far = |face: &&Face| (weight(face) - weight(first)).abs();
            let nearest = own().filter(|face| slanted(face)).min_by(|a, b| far(a).total_cmp(&far(b)));
            faces.extend(nearest.filter(|nearest| !faces.iter().any(|face| core::ptr::eq(*face, *nearest))));
        }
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
