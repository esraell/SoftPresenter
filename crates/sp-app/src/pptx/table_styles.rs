//! The table styles PowerPoint has built in. A file names one by its id alone and need not say what
//! it looks like, so that is worked out here from its family and its accent.
//!
//! What each family looks like is as PowerPoint itself writes it into a file that does hold the style.
//! The list of ids was taken from LibreOffice (`oox/source/drawingml/table/predefined-table-styles.cxx`
//! at commit 24b34dde1), whose notice is:
//!
//! This file is part of the LibreOffice project.
//!
//! This Source Code Form is subject to the terms of the Mozilla Public
//! License, v. 2.0. If a copy of the MPL was not distributed with this
//! file, You can obtain one at <http://mozilla.org/MPL/2.0/>.

/// Plain lines around every cell: also what a table that names no style, or one nobody knows, has.
pub(super) const GRID: &str = "{5940675A-B579-460E-94D1-54222C63F5DA}";

#[derive(Clone, Copy, PartialEq)]
enum Family {
    Themed1,
    Themed2,
    Light1,
    Light2,
    Light3,
    Medium1,
    Medium2,
    Medium3,
    Medium4,
    Dark1,
    Dark2,
}

/// The ids of each family: with no accent, then with accents 1 to 6.
const IDS: [(Family, [&str; 7]); 11] = [
    (
        Family::Themed1,
        [
            "2D5ABB26-0587-4C30-8999-92F81FD0307C",
            "3C2FFA5D-87B4-456A-9821-1D502468CF0F",
            "284E427A-3D55-4303-BF80-6455036E1DE7",
            "69C7853C-536D-4A76-A0AE-DD22124D55A5",
            "775DCB02-9BB8-47FD-8907-85C794F793BA",
            "35758FB7-9AC5-4552-8A53-C91805E547FA",
            "08FB837D-C827-4EFA-A057-4D05807E0F7C",
        ],
    ),
    (
        Family::Themed2,
        [
            "5940675A-B579-460E-94D1-54222C63F5DA",
            "D113A9D2-9D6B-4929-AA2D-F23B5EE8CBE7",
            "18603FDC-E32A-4AB5-989C-0864C3EAD2B8",
            "306799F8-075E-4A3A-A7F6-7FBC6576F1A4",
            "E269D01E-BC32-4049-B463-5C60D7B0CCD2",
            "327F97BB-C833-4FB7-BDE5-3F7075034690",
            "638B1855-1B75-4FBE-930C-398BA8C253C6",
        ],
    ),
    (
        Family::Light1,
        [
            "9D7B26C5-4107-4FEC-AEDC-1716B250A1EF",
            "3B4B98B0-60AC-42C2-AFA5-B58CD77FA1E5",
            "0E3FDE45-AF77-4B5C-9715-49D594BDF05E",
            "C083E6E3-FA7D-4D7B-A595-EF9225AFEA82",
            "D27102A9-8310-4765-A935-A1911B00CA55",
            "5FD0F851-EC5A-4D38-B0AD-8093EC10F338",
            "68D230F3-CF80-4859-8CE7-A43EE81993B5",
        ],
    ),
    (
        Family::Light2,
        [
            "7E9639D4-E3E2-4D34-9284-5A2195B3D0D7",
            "69012ECD-51FC-41F1-AA8D-1B2483CD663E",
            "72833802-FEF1-4C79-8D5D-14CF1EAF98D9",
            "F2DE63D5-997A-4646-A377-4702673A728D",
            "17292A2E-F333-43FB-9621-5CBBE7FDCDCB",
            "5A111915-BE36-4E01-A7E5-04B1672EAD32",
            "912C8C85-51F0-491E-9774-3900AFEF0FD7",
        ],
    ),
    (
        Family::Light3,
        [
            "616DA210-FB5B-4158-B5E0-FEB733F419BA",
            "BC89EF96-8CEA-46FF-86C4-4CE0E7609802",
            "5DA37D80-6434-44D0-A028-1B22A696006F",
            "8799B23B-EC83-4686-B30A-512413B5E67A",
            "ED083AE6-46FA-4A59-8FB0-9F97EB10719F",
            "BDBED569-4797-4DF1-A0F4-6AAB3CD982D8",
            "E8B1032C-EA38-4F05-BA0D-38AFFFC7BED3",
        ],
    ),
    (
        Family::Medium1,
        [
            "793D81CF-94F2-401A-BA57-92F5A7B2D0C5",
            "B301B821-A1FF-4177-AEE7-76D212191A09",
            "9DCAF9ED-07DC-4A11-8D7F-57B35C25682E",
            "1FECB4D8-DB02-4DC6-A0A2-4F2EBAE1DC90",
            "1E171933-4619-4E11-9A3F-F7608DF75F80",
            "FABFCF23-3B69-468F-B69F-88F6DE6A72F2",
            "10A1B5D5-9B99-4C35-A422-299274C87663",
        ],
    ),
    (
        Family::Medium2,
        [
            "073A0DAA-6AF3-43AB-8588-CEC1D06C72B9",
            "5C22544A-7EE6-4342-B048-85BDC9FD1C3A",
            "21E4AEA4-8DFA-4A89-87EB-49C32662AFE0",
            "F5AB1C69-6EDB-4FF4-983F-18BD219EF322",
            "00A15C55-8517-42AA-B614-E9B94910E393",
            "7DF18680-E054-41AD-8BC1-D1AEF772440D",
            "93296810-A885-4BE3-A3E7-6D5BEEA58F35",
        ],
    ),
    (
        Family::Medium3,
        [
            "8EC20E35-A176-4012-BC5E-935CFFF8708E",
            "6E25E649-3F16-4E02-A733-19D2CDBF48F0",
            "85BE263C-DBD7-4A20-BB59-AAB30ACAA65A",
            "EB344D84-9AFB-497E-A393-DC336BA19D2E",
            "EB9631B5-78F2-41C9-869B-9F39066F8104",
            "74C1A8A3-306A-4EB7-A6B1-4F7E0EB9C5D6",
            "2A488322-F2BA-4B5B-9748-0D474271808F",
        ],
    ),
    (
        Family::Medium4,
        [
            "D7AC3CCA-C797-4891-BE02-D94E43425B78",
            "69CF1AB2-1976-4502-BF36-3FF5EA218861",
            "8A107856-5554-42FB-B03E-39F5DBC370BA",
            "0505E3EF-67EA-436B-97B2-0124C06EBD24",
            "C4B1156A-380E-4F78-BDF5-A606A8083BF9",
            "22838BEF-8BB2-4498-84A7-C5851F593DF1",
            "16D9F66E-5EB9-4882-86FB-DCBF35E3C3E4",
        ],
    ),
    (
        Family::Dark1,
        [
            "E8034E78-7F5D-4C2E-B375-FC64B27BC917",
            "125E5076-3810-47DD-B79F-674D7AD40C01",
            "37CE84F3-28C3-443E-9E96-99CF82512B78",
            "D03447BB-5D67-496B-8E87-E561075AD55C",
            "E929F9F4-4A8F-4326-A1B4-22849713DDAB",
            "8FD4443E-F989-4FC4-A0C8-D5A2AF1F390B",
            "AF606853-7671-496A-8E4F-DF71F8EC918B",
        ],
    ),
    // (This one comes with every other accent only.)
    (
        Family::Dark2,
        [
            "5202B0CA-FC54-4496-8BCA-5EF66A818D29",
            "0660B408-B3CF-4A94-85FC-2B1E0A45F4A2",
            "",
            "91EBBBCC-DAD2-459C-BE2E-F6DE35CF9A28",
            "",
            "46F890A9-2807-4EBB-B81D-B2AA78EC7F39",
            "",
        ],
    ),
];

/// A colour of the theme, and what is done to it.
fn scheme(name: &str, change: &str) -> String {
    let change = match change.split_once(' ') {
        Some((what, percent)) => format!("<{what} val=\"{percent}000\"/>"),
        None => String::new(),
    };
    format!("<schemeClr val=\"{name}\">{change}</schemeClr>")
}

fn solid(name: &str, change: &str) -> String {
    format!("<fill><solidFill>{}</solidFill></fill>", scheme(name, change))
}

/// One part of a style: its words' look, its lines by side, and its fill.
fn part(name: &str, bold: bool, words: &str, lines: &[(&str, &str)], fill: &str) -> String {
    let words = if words.is_empty() { String::new() } else { scheme(words, "") };
    let lines: String = lines.iter().map(|(side, line)| format!("<{side}>{line}</{side}>")).collect();
    let bold = if bold { " b=\"on\"" } else { "" };
    format!("<{name}><tcTxStyle{bold}>{words}</tcTxStyle><tcStyle><tcBdr>{lines}</tcBdr>{fill}</tcStyle></{name}>")
}

/// The family and accent of a built-in style, and its id as it is written here.
fn find(id: &str) -> Option<(Family, usize, &'static str)> {
    let id = id.trim().trim_matches(['{', '}']);
    IDS.iter().find_map(|(family, ids)| {
        let accent = ids.iter().position(|at| !at.is_empty() && at.eq_ignore_ascii_case(id))?;
        Some((*family, accent, ids[accent]))
    })
}

/// The id of a built-in style as it is written here, if there is one with this id.
pub(super) fn known(id: &str) -> Option<&'static str> {
    find(id).map(|(.., id)| id)
}

/// A built-in style, written as a file that holds it would.
pub(super) fn built_in(id: &str) -> Option<String> {
    let (family, accent, _) = find(id)?;
    let light = matches!(family, Family::Light1 | Family::Light2 | Family::Light3 | Family::Themed1 | Family::Themed2);
    let main = match accent {
        0 if light => "tx1".to_owned(),
        0 => "dk1".to_owned(),
        n => format!("accent{n}"),
    };
    let main = main.as_str();
    let line = |points: u32, name: &str| {
        format!("<ln w=\"{}\"><solidFill>{}</solidFill></ln>", points * 12_700, scheme(name, ""))
    };
    // One of the theme's own lines.
    let themed = |nth: u32, name: &str, change: &str| format!("<lnRef idx=\"{nth}\">{}</lnRef>", scheme(name, change));
    let none = "<ln><noFill/></ln>";
    let clear = "<fill><noFill/></fill>";
    let bold = |name: &str| part(name, true, "", &[], "");
    let both = |name: [&str; 2], lines: &[(&str, &str)], fill: &str| {
        name.map(|name| part(name, false, "", lines, fill)).concat()
    };
    let bands = |fill: &str| both(["band1H", "band1V"], &[], fill);
    let around = |line: &str| ["left", "right", "top", "bottom"].map(|side| (side, line.to_owned()));
    let all = |line: &str| ["left", "right", "top", "bottom", "insideH", "insideV"].map(|side| (side, line.to_owned()));
    let whole = |words: &str, lines: &[(&str, String)], fill: &str| {
        let lines: Vec<(&str, &str)> = lines.iter().map(|(side, line)| (*side, line.as_str())).collect();
        part("wholeTbl", false, words, &lines, fill)
    };
    let columns = || bold("lastCol") + &bold("firstCol");
    let parts = match family {
        Family::Themed1 if accent == 0 => whole("tx1", &[], clear),
        Family::Themed2 if accent == 0 => whole("tx1", &all(&line(1, "tx1")), clear),
        Family::Themed1 => {
            let (thin, thick, under) = (themed(1, main, ""), themed(2, main, ""), themed(2, "lt1", ""));
            let (thin, thick) = (thin.as_str(), thick.as_str());
            let tinted = solid(main, "alpha 40");
            let column = |name, left, right| {
                let lines = [("left", left), ("right", right), ("top", thin), ("bottom", thin), ("insideH", thin)];
                part(name, true, "", &lines, "")
            };
            let row = |name, words, top, bottom, fill: &str| {
                let lines = [
                    ("left", thin),
                    ("right", thin),
                    ("top", top),
                    ("bottom", bottom),
                    ("insideH", none),
                    ("insideV", none),
                ];
                part(name, true, words, &lines, fill)
            };
            [
                format!("<tblBg><fillRef idx=\"2\">{}</fillRef></tblBg>", scheme(main, "")),
                whole("dk1", &all(thin), clear),
                part("band1H", false, "", &[], &tinted),
                part("band1V", false, "", &[("top", thin), ("bottom", thin)], &tinted),
                column("lastCol", thick, thin),
                column("firstCol", thin, thick),
                row("lastRow", "", thick, thick, clear),
                row("firstRow", "lt1", thin, &under, &solid(main, "")),
            ]
            .concat()
        }
        Family::Themed2 => {
            let white = |nth| themed(nth, "lt1", "");
            [
                format!("<tblBg><fillRef idx=\"3\">{}</fillRef></tblBg>", scheme(main, "")),
                whole("lt1", &around(&themed(1, main, "tint 50")), clear),
                bands(&solid("lt1", "alpha 20")),
                part("lastCol", true, "", &[("left", &white(2))], ""),
                part("firstCol", true, "", &[("right", &white(2))], ""),
                part("lastRow", true, "", &[("top", &white(2))], clear),
                part("seCell", false, "", &[("left", none), ("top", none)], ""),
                part("swCell", false, "", &[("right", none), ("top", none)], ""),
                part("firstRow", true, "", &[("bottom", &white(3))], clear),
                part("neCell", false, "", &[("bottom", none)], ""),
            ]
            .concat()
        }
        Family::Light1 => {
            let line = line(1, main);
            [
                whole("tx1", &[("top", line.clone()), ("bottom", line.clone())], clear),
                bands(&solid(main, "alpha 20")),
                columns(),
                part("lastRow", true, "", &[("top", &line)], clear),
                part("firstRow", true, "", &[("bottom", &line)], clear),
            ]
            .concat()
        }
        Family::Light2 => {
            let thin = themed(1, main, "");
            [
                whole("tx1", &around(&thin), clear),
                part("band1H", false, "", &[("top", &thin), ("bottom", &thin)], ""),
                both(["band1V", "band2V"], &[("left", &thin), ("right", &thin)], ""),
                columns(),
                part("lastRow", true, "", &[("top", &line(4, main))], ""),
                part("firstRow", true, "bg1", &[], &format!("<fillRef idx=\"1\">{}</fillRef>", scheme(main, ""))),
            ]
            .concat()
        }
        Family::Light3 => [
            whole("tx1", &all(&line(1, main)), clear),
            bands(&solid(main, "alpha 20")),
            columns(),
            part("lastRow", true, "", &[("top", &line(4, main))], clear),
            part("firstRow", true, "", &[("bottom", &line(2, main))], clear),
        ]
        .concat(),
        Family::Medium1 => {
            let thin = line(1, main);
            let mut lines = around(&thin).to_vec();
            lines.push(("insideH", thin.clone()));
            [
                whole("dk1", &lines, &solid("lt1", "")),
                bands(&solid(main, "tint 20")),
                columns(),
                part("lastRow", true, "", &[("top", &line(3, main))], &solid("lt1", "")),
                part("firstRow", true, "lt1", &[("bottom", &line(3, main))], &solid(main, "")),
            ]
            .concat()
        }
        Family::Medium2 => {
            let (full, thick) = (solid(main, ""), line(3, "lt1"));
            [
                whole("dk1", &all(&line(1, "lt1")), &solid(main, "tint 20")),
                bands(&solid(main, "tint 40")),
                part("lastCol", true, "lt1", &[], &full),
                part("firstCol", true, "lt1", &[], &full),
                part("lastRow", true, "lt1", &[("top", &thick)], &full),
                part("firstRow", true, "lt1", &[("bottom", &thick)], &full),
            ]
            .concat()
        }
        Family::Medium3 => {
            let (full, thick) = (solid(main, ""), line(2, "dk1"));
            [
                whole("dk1", &[("top", thick.clone()), ("bottom", thick.clone())], &solid("lt1", "")),
                bands(&solid("dk1", "tint 20")),
                part("lastCol", true, "lt1", &[], &full),
                part("firstCol", true, "lt1", &[], &full),
                part("lastRow", true, "", &[("top", &line(4, "dk1"))], &solid("lt1", "")),
                part("seCell", true, "dk1", &[], ""),
                part("swCell", true, "dk1", &[], ""),
                part("firstRow", true, "lt1", &[("bottom", &thick)], &full),
            ]
            .concat()
        }
        Family::Medium4 => [
            whole("dk1", &all(&line(1, main)), &solid(main, "tint 20")),
            bands(&solid(main, "tint 40")),
            columns(),
            part("lastRow", true, "", &[("top", &line(2, main))], &solid(main, "tint 20")),
            part("firstRow", true, "", &[], &solid(main, "tint 20")),
        ]
        .concat(),
        Family::Dark1 => {
            let white = line(2, "lt1");
            // An accent is darkened where black is made lighter.
            let [body, band, column, last] = match accent {
                0 => ["tint 20", "tint 40", "tint 60", "tint 60"],
                _ => ["", "shade 60", "shade 60", "shade 40"],
            }
            .map(|change| solid(main, change));
            [
                whole("lt1", &[], &body),
                bands(&band),
                part("lastCol", true, "", &[("left", &white)], &column),
                part("firstCol", true, "", &[("right", &white)], &column),
                part("lastRow", true, "", &[("top", &white)], &last),
                part("seCell", false, "", &[("left", none)], ""),
                part("swCell", false, "", &[("right", none)], ""),
                part("firstRow", true, "", &[("bottom", &white)], &solid("dk1", "")),
                part("neCell", false, "", &[("left", none)], ""),
                part("nwCell", false, "", &[("right", none)], ""),
            ]
            .concat()
        }
        Family::Dark2 => {
            let head = if accent == 0 { "dk1".to_owned() } else { format!("accent{}", accent + 1) };
            [
                whole("dk1", &[], &solid(main, "tint 20")),
                bands(&solid(main, "tint 40")),
                columns(),
                part("lastRow", true, "", &[("top", &line(4, "dk1"))], &solid(main, "tint 20")),
                part("firstRow", true, "lt1", &[], &solid(&head, "")),
            ]
            .concat()
        }
    };
    Some(format!("<tblStyle>{parts}</tblStyle>"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_style_is_one_of_its_own_and_can_be_read() {
        let ids: Vec<&str> = IDS.iter().flat_map(|(_, ids)| ids).copied().filter(|id| !id.is_empty()).collect();
        assert_eq!(ids.len(), 74);
        let mut styles: Vec<String> = ids.iter().map(|id| built_in(&format!("{{{id}}}")).unwrap()).collect();
        for style in &styles {
            assert!(super::super::parse(style).is_some(), "{style}");
        }
        styles.sort();
        styles.dedup();
        assert_eq!(styles.len(), 74);
        assert!(built_in(GRID).is_some() && known(GRID).is_some_and(|id| built_in(id) == built_in(GRID)));
        assert!(built_in("").is_none() && built_in("{}").is_none() && built_in("Table Grid").is_none());
    }
}
