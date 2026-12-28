//! Charts: what they come in as, that nothing in one is lost unsaid, and how much work a file can
//! make of them.

use super::*;

const C: &str = "xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" \
    xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
    xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";

const CATEGORY_AXIS: &str =
    "<c:catAx><c:axId val=\"1\"/><c:delete val=\"0\"/><c:axPos val=\"b\"/><c:crossAx val=\"2\"/></c:catAx>";
const VALUE_AXIS: &str = "<c:valAx><c:axId val=\"2\"/><c:delete val=\"0\"/><c:axPos val=\"l\"/><c:majorGridlines/><c:crossAx val=\"1\"/><c:crossBetween val=\"between\"/></c:valAx>";
const LEGEND: &str = "<c:legend><c:legendPos val=\"b\"/></c:legend>";

fn points(values: &[&str]) -> String {
    let all: String =
        values.iter().enumerate().map(|(n, v)| format!("<c:pt idx=\"{n}\"><c:v>{v}</c:v></c:pt>")).collect();
    format!("<c:ptCount val=\"{}\"/>{all}", values.len())
}

/// A series: its name, the names under its numbers, and the numbers.
fn series(n: usize, name: &str, names: &[&str], values: &[&str], more: &str) -> String {
    format!(
        "<c:ser><c:idx val=\"{n}\"/><c:order val=\"{n}\"/><c:tx><c:strRef><c:strCache>{}</c:strCache></c:strRef></c:tx>{more}\
         <c:cat><c:strRef><c:strCache>{}</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache>{}</c:numCache></c:numRef></c:val></c:ser>",
        points(&[name]),
        points(names),
        points(values)
    )
}

fn bars(grouping: &str, series: &str) -> String {
    format!(
        "<c:barChart><c:barDir val=\"col\"/><c:grouping val=\"{grouping}\"/><c:varyColors val=\"0\"/>{series}\
         <c:gapWidth val=\"100\"/><c:axId val=\"1\"/><c:axId val=\"2\"/></c:barChart>"
    )
}

/// A chart's part, from what its plot holds and what comes before and after that.
fn space(before: &str, plot: &str, after: &str) -> String {
    format!(
        "<c:chartSpace {C}><c:chart>{before}<c:plotArea><c:layout/>{plot}</c:plotArea>{after}</c:chart></c:chartSpace>"
    )
}

fn graphic(link: &str) -> String {
    format!(
        "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"5\" name=\"Chart 4\"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>\
         <p:xfrm><a:off x=\"500000\" y=\"500000\"/><a:ext cx=\"8000000\" cy=\"4000000\"/></p:xfrm>\
         <a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart {C} r:id=\"{link}\"/></a:graphicData></a:graphic></p:graphicFrame>"
    )
}

fn chart_deck(frames: usize, parts: Vec<(String, Vec<u8>)>) -> Vec<u8> {
    let shapes = graphic("rId9").repeat(frames);
    frame(&[(String::new(), slide("", "", &shapes), vec![("rId9", "chart", "../charts/chart1.xml")])], parts)
}

fn deck_of(chart: &str) -> Vec<u8> {
    chart_deck(1, vec![part("ppt/charts/chart1.xml", chart)])
}

/// The slide of a chart, and what it says is to be checked.
fn drawn(chart: &str) -> (Slide, Vec<String>) {
    let mut read = read(&deck_of(chart), "Deck.pptx", 300, &mut numbered_saver(), &on).unwrap();
    (read.slides.remove(0), read.check.pop().map(|(_, why)| why).unwrap_or_default())
}

fn named<'a>(slide: &'a Slide, start: &str) -> Vec<(&'a str, SlideRect, &'a Object)> {
    let all = slide.objects.iter().filter(|o| o.name.starts_with(start) && !matches!(o.kind, ObjectKind::Text { .. }));
    all.map(|o| (o.name.as_str(), o.frame.unwrap(), o)).collect()
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

#[test]
fn a_column_chart_comes_in_as_bars_as_high_as_its_numbers_with_all_its_words() {
    let two = series(0, "Giving", &["January", "February", "March"], &["100", "50", "25"], "")
        + &series(1, "Budget", &["January", "February", "March"], &["80", "80", "80"], "");
    let title = "<c:title><c:tx><c:rich><a:p><a:r><a:t>Giving 2025</a:t></a:r></a:p></c:rich></c:tx></c:title>";
    let (slide, check) = drawn(&space(title, &(bars("clustered", &two) + CATEGORY_AXIS + VALUE_AXIS), LEGEND));
    assert!(check.is_empty(), "{check:?}");
    let words = words_on(&slide);
    for word in ["Giving 2025", "Giving", "Budget", "January", "February", "March", "0", "120"] {
        assert!(words.contains(&word), "{word} in {words:?}");
    }
    let giving = named(&slide, "Chart, Giving, ");
    assert_eq!(
        giving.iter().map(|(name, ..)| *name).collect::<Vec<_>>(),
        ["Chart, Giving, January", "Chart, Giving, February", "Chart, Giving, March"]
    );
    let high: Vec<f32> = giving.iter().map(|(_, at, _)| at.h).collect();
    assert!(close(high[0], high[1] * 2.0) && close(high[1], high[2] * 2.0), "{high:?}");
    assert!(giving.windows(2).all(|two| close(two[0].1.y + two[0].1.h, two[1].1.y + two[1].1.h)), "one foot");
    // Two bars and as much room as one between the months.
    let budget = named(&slide, "Chart, Budget, ");
    assert!(close(budget[0].1.x, giving[0].1.x + giving[0].1.w), "side by side");
    assert!(close(giving[1].1.x - giving[0].1.x, giving[0].1.w * 3.0), "room between");
    // The first colour is the theme's; the second has none there, and is another.
    assert_eq!(giving[0].2.fill, Some(Rgba::rgb(0x4F, 0x81, 0xBD)));
    assert_ne!(budget[0].2.fill, giving[0].2.fill);
    for object in &slide.objects[1..] {
        let at = object.frame.unwrap();
        assert!(at.x > 100.0 && at.x + at.w < 1800.0 && at.y > 100.0 && at.y + at.h < 950.0, "{}: {at:?}", object.name);
    }
}

#[test]
fn stacked_bars_stand_on_each_other_and_those_below_zero_hang() {
    let names = ["A", "B"];
    let three = series(0, "One", &names, &["10", "-10"], "")
        + &series(1, "Two", &names, &["30", "20"], "")
        + &series(2, "Three", &names, &["60", "-30"], "");
    let plot = |grouping| drawn(&space("", &(bars(grouping, &three) + CATEGORY_AXIS + VALUE_AXIS), LEGEND)).0;
    let slide = plot("stacked");
    let at = |name: &str| named(&slide, name)[0].1;
    let (one, two, three_a) = (at("Chart, One, A"), at("Chart, Two, A"), at("Chart, Three, A"));
    assert!(close(two.y + two.h, one.y) && close(three_a.y + three_a.h, two.y), "on each other");
    assert!(close(two.h, one.h * 3.0) && close(one.x, two.x) && close(one.w, three_a.w));
    let (below, over, under) = (at("Chart, One, B"), at("Chart, Two, B"), at("Chart, Three, B"));
    assert!(close(below.y, one.y + one.h) && close(over.y + over.h, below.y) && close(under.y, below.y + below.h));

    let slide = plot("percentStacked");
    let at = |name: &str| named(&slide, name)[0].1;
    let whole = at("Chart, One, A").h + at("Chart, Two, A").h + at("Chart, Three, A").h;
    assert!(close(at("Chart, Three, A").h, whole * 0.6));
    assert!(words_on(&slide).contains(&"100%"), "{:?}", words_on(&slide));
}

#[test]
fn lying_bars_run_to_the_right_with_the_first_at_the_bottom() {
    let plot =
        bars("clustered", &series(0, "Sales", &["First", "Second"], &["10", "5"], "")).replace("\"col\"", "\"bar\"");
    let (slide, check) = drawn(&space("", &(plot + CATEGORY_AXIS + VALUE_AXIS), ""));
    assert!(check.is_empty(), "{check:?}");
    let all = named(&slide, "Chart, Sales, ");
    assert!(close(all[0].1.w, all[1].1.w * 2.0) && close(all[0].1.x, all[1].1.x) && all[0].1.y > all[1].1.y);
}

fn line_plot(series: &str) -> String {
    format!(
        "<c:lineChart><c:grouping val=\"standard\"/>{series}<c:marker val=\"1\"/><c:axId val=\"1\"/><c:axId val=\"2\"/></c:lineChart>{CATEGORY_AXIS}{VALUE_AXIS}"
    )
}

#[test]
fn a_line_chart_comes_in_as_lines_that_join_with_a_gap_where_a_number_is_missing() {
    let circles = "<c:marker><c:symbol val=\"circle\"/></c:marker>";
    let one = series(0, "Visits", &["a", "b", "c", "d", "e"], &["1", "2", "", "4", ""], circles);
    let (slide, check) = drawn(&space("", &line_plot(&one), ""));
    assert!(check.is_empty(), "{check:?}");
    let all = named(&slide, "Chart, Visits");
    let pieces = all.iter().filter(|(.., o)| matches!(o.kind, ObjectKind::Shape { shape: Shape::RoundedRect, .. }));
    assert_eq!(pieces.count(), 1, "from a to b only");
    let marks: Vec<_> =
        all.iter().filter(|(.., o)| matches!(o.kind, ObjectKind::Shape { shape: Shape::Ellipse, .. })).collect();
    assert_eq!(
        marks.iter().map(|(name, ..)| *name).collect::<Vec<_>>(),
        ["Chart, Visits, a", "Chart, Visits, b", "Chart, Visits, d"]
    );
    let three = series(0, "Visits", &["a", "b", "c"], &["1", "3", "2"], "");
    let (slide, _) = drawn(&space("", &line_plot(&three), ""));
    let all = named(&slide, "Chart, Visits");
    let ends = |(_, at, o): &(&str, SlideRect, &Object)| {
        let (sin, cos) = o.rotation.to_radians().sin_cos();
        let (x, y, half) = (at.x + at.w / 2.0, at.y + at.h / 2.0, (at.w - at.h) / 2.0);
        [(x - cos * half, y - sin * half), (x + cos * half, y + sin * half)]
    };
    let lines: Vec<_> =
        all.iter().filter(|(.., o)| matches!(o.kind, ObjectKind::Shape { shape: Shape::RoundedRect, .. })).collect();
    assert_eq!(lines.len(), 2);
    let (first, second) = (ends(lines[0]), ends(lines[1]));
    assert!(close(first[1].0, second[0].0) && close(first[1].1, second[0].1), "{first:?} {second:?}");
    assert!(first[1].1 < first[0].1, "up");
}

#[test]
fn columns_and_a_line_on_an_axis_of_its_own_share_a_plot() {
    let names = ["Jan", "Feb"];
    let line = format!(
        "<c:lineChart><c:grouping val=\"standard\"/>{}<c:axId val=\"3\"/><c:axId val=\"4\"/></c:lineChart>",
        series(1, "People", &names, &["1000", "2000"], "")
    );
    let axes = "<c:catAx><c:axId val=\"3\"/><c:delete val=\"1\"/><c:axPos val=\"b\"/><c:crossAx val=\"4\"/></c:catAx>\
        <c:valAx><c:axId val=\"4\"/><c:delete val=\"0\"/><c:axPos val=\"r\"/><c:crossAx val=\"3\"/><c:crosses val=\"max\"/></c:valAx>";
    let plot =
        bars("clustered", &series(0, "Giving", &names, &["5", "9"], "")) + &line + CATEGORY_AXIS + VALUE_AXIS + axes;
    let (slide, check) = drawn(&space("", &plot, LEGEND));
    assert!(check.is_empty(), "{check:?}");
    let word =
        |word: &str| slide.objects.iter().find(|o| matches!(&o.kind, ObjectKind::Text { text, .. } if text == word));
    let (left, right) = (word("8").unwrap().frame.unwrap(), word("2000").unwrap().frame.unwrap());
    let bar = named(&slide, "Chart, Giving, Feb")[0].1;
    assert!(left.x + left.w < bar.x && right.x > bar.x + bar.w, "each on its side");
    assert_eq!(slide.objects.iter().filter(|o| o.name == "Chart, axis, Jan").count(), 1);
}

/// These columns in 3-D, with `more` where the shape of all of them is said.
fn in_3d(columns: &str, more: &str) -> String {
    columns
        .replace("barChart>", "bar3DChart>")
        .replace("<c:gapWidth val=\"100\"/>", &format!("<c:gapWidth val=\"100\"/>{more}"))
}

/// What is on a chart's slide, without what is made anew each time.
fn all_on(slide: &Slide) -> Vec<String> {
    let one = |o: &Object| format!("{} {:?} {:?} {:?}", o.name, o.frame, o.fill, words_of(o));
    slide.objects.iter().map(one).collect()
}

#[test]
fn columns_and_bars_in_3d_side_by_side_or_stacked_come_in_flat_with_their_own_numbers() {
    let names = ["A", "B"];
    let box_too = VALUES.to_owned() + "<c:shape val=\"box\"/>";
    let two = series(0, "One", &names, &["10", "20"], &box_too) + &series(1, "Two", &names, &["30", "20"], VALUES);
    let axes = CATEGORY_AXIS.to_owned() + VALUE_AXIS;
    for grouping in ["clustered", "stacked", "percentStacked"] {
        for lying in ["col", "bar"] {
            let flat = bars(grouping, &two).replace("\"col\"", &format!("\"{lying}\""));
            let (expected, _) = drawn(&space("", &(flat.clone() + &axes), LEGEND));
            for shape in ["", "<c:shape/>", "<c:shape val=\"box\"/>"] {
                let (slide, check) = drawn(&space("", &(in_3d(&flat, shape) + &axes), LEGEND));
                assert!(check.is_empty(), "{grouping} {lying}: {check:?}");
                assert_eq!(all_on(&slide), all_on(&expected), "{grouping} {lying}");
                let long = |name: &str| {
                    let at = named(&slide, name)[0].1;
                    if lying == "col" { at.h } else { at.w }
                };
                // (In shares of the whole, One is a quarter of A and half of B.)
                assert!(close(long("Chart, Two, A"), long("Chart, One, A") * 3.0), "{grouping} {lying}");
                let (a, b) = (long("Chart, One, A"), long("Chart, One, B"));
                assert!(close(b, a * 2.0), "{grouping} {lying}: {a} {b}");
                assert!(has(&slide, "10") && has(&slide, "20") && has(&slide, "30"), "{:?}", words_on(&slide));
            }
        }
    }
    // With no grouping said they stand side by side.
    let side = bars("clustered", &two);
    let (expected, _) = drawn(&space("", &(side.clone() + &axes), LEGEND));
    for unsaid in ["", "<c:grouping/>"] {
        let bare = in_3d(&side, "").replace("<c:grouping val=\"clustered\"/>", unsaid);
        let (slide, check) = drawn(&space("", &(bare + &axes), LEGEND));
        assert!(check.is_empty(), "{check:?}");
        assert_eq!(all_on(&slide), all_on(&expected));
    }
}

#[test]
fn a_3d_chart_that_would_say_something_else_flat_is_left_out() {
    let names = ["A", "B"];
    let plot = |grouping: &str, shape: &str, own: &str| {
        let two = series(0, "One", &names, &["10", "20"], "") + &series(1, "Two", &names, &["30", "20"], own);
        in_3d(&bars(grouping, &two), shape) + CATEGORY_AXIS + VALUE_AXIS
    };
    for lying in ["col", "bar"] {
        let out = |plot: String| left_out(&space("", &plot.replace("\"col\"", &format!("\"{lying}\"")), LEGEND));
        // In rows one behind the other.
        out(plot("standard", "", ""));
        for shape in ["cone", "coneToMax", "pyramid", "pyramidToMax", "cylinder"] {
            let shape = format!("<c:shape val=\"{shape}\"/>");
            for grouping in ["clustered", "stacked", "percentStacked"] {
                out(plot(grouping, &shape, ""));
                out(plot(grouping, "<c:shape val=\"box\"/>", &shape));
            }
        }
    }
    let one = series(0, "One", &names, &["10", "20"], "");
    left_out(&space("", &line_plot(&one).replace("lineChart>", "line3DChart>"), LEGEND));
    // (And the same with nothing odd in it is drawn.)
    let (slide, _) = drawn(&space("", &plot("clustered", "", ""), LEGEND));
    assert_eq!(named(&slide, "Chart, One, ").len(), 2);
}

#[test]
fn of_mixed_charts_only_columns_with_a_line_or_points_are_drawn() {
    let names = ["Jan", "Feb"];
    let columns = bars("clustered", &series(0, "Giving", &names, &["5", "10"], ""));
    let with = |columns: &str, more: &str| space("", &(columns.to_owned() + more + CATEGORY_AXIS + VALUE_AXIS), LEGEND);
    let line = "<c:lineChart><c:grouping val=\"standard\"/>".to_owned()
        + &series(1, "Goal", &names, &["10", "5"], "")
        + "<c:axId val=\"1\"/><c:axId val=\"2\"/></c:lineChart>";
    let (slide, check) = drawn(&with(&columns, &line));
    assert!(check.is_empty(), "{check:?}");
    let bars = named(&slide, "Chart, Giving, ");
    assert!(close(bars[1].1.h, bars[0].1.h * 2.0), "their own numbers");
    let goal = named(&slide, "Chart, Goal")[0].1;
    // It falls from the height of the second column to that of the first.
    assert!(close(goal.y + goal.h / 2.0, (bars[0].1.y + bars[1].1.y) / 2.0), "{goal:?} {bars:?}");

    let lying = columns.replace("\"col\"", "\"bar\"");
    left_out(&with(&lying, &line));
    left_out(&with(&in_3d(&lying, ""), &line));
    left_out(&with(&line, &lying));
    left_out(&with(&lying, &columns.replace("Giving", "Goal")));
    // Points stand on the columns whose places they say, whichever the file has first.
    let points_at = |across: &[&str]| {
        let ser = numbered("xVal", across, "General") + &numbered("yVal", &["10", "5"], "General");
        scatter(&ser, "").replace(VALUE_AXIS, "")
    };
    let points = points_at(&["1", "2"]);
    let on_columns = |chart: &str| {
        let (slide, check) = drawn(chart);
        assert!(check.is_empty(), "{check:?}");
        let (bars, marks) = (named(&slide, "Chart, Giving, "), named(&slide, "Chart, Series 1"));
        assert_eq!((bars.len(), marks.len()), (2, 2));
        for ((_, bar, _), (_, mark, _)) in bars.iter().zip(&marks) {
            assert!(close(bar.x + bar.w / 2.0, mark.x + mark.w / 2.0), "{bar:?} {mark:?}");
        }
        // The first is as high as the second column.
        assert!(close(marks[0].1.y + marks[0].1.h / 2.0, bars[1].1.y), "{bars:?} {marks:?}");
    };
    on_columns(&with(&columns, &points));
    on_columns(&with(&points, &columns));
    left_out(&with(&lying, &points));
    left_out(&with(&(columns.clone() + &line), &points));
    left_out(&with(&line, &points));
    // One past the last column would be missing, and a date isn't a count.
    left_out(&with(&columns, &points_at(&["1", "3"])));
    left_out(&with(&columns, &points_at(&["0", "1"])));
    let (before, after) = columns.split_once("<c:cat>").unwrap();
    let days = numbered("cat", &["45292", "45293"], "m/d/yyyy");
    let dated = format!("{before}{days}{}", after.split_once("</c:cat>").unwrap().1);
    let dates = CATEGORY_AXIS.replace("catAx", "dateAx");
    assert!(drawn(&space("", &(dated.clone() + &dates + VALUE_AXIS), "")).1.is_empty());
    left_out(&space("", &(dated + &points + &dates + VALUE_AXIS), ""));
}

/// Points over columns with axes of numbers of their own stand where those say.
#[test]
fn points_over_columns_can_have_axes_of_their_own() {
    let names = ["a", "b", "c"];
    let columns = bars("clustered", &series(0, "Us", &names, &["5", "10", "5"], ""));
    let ser = numbered("xVal", &["0", "50", "100"], "General") + &numbered("yVal", &["0", "500", "1000"], "General");
    let points = scatter(&ser, "").replace(VALUE_AXIS, "");
    let points = points.replace("axId val=\"1\"", "axId val=\"3\"").replace("axId val=\"2\"", "axId val=\"4\"");
    let axis = |id: u8, other: u8, place: &str, most: u16| {
        format!(
            "<c:valAx><c:axId val=\"{id}\"/><c:scaling><c:max val=\"{most}\"/><c:min val=\"0\"/></c:scaling><c:delete val=\"0\"/>\
             <c:axPos val=\"{place}\"/><c:crossAx val=\"{other}\"/><c:crosses val=\"max\"/></c:valAx>"
        )
    };
    let own = axis(3, 4, "t", 100) + &axis(4, 3, "r", 1000);
    let (slide, check) = drawn(&space("", &(columns + &points + CATEGORY_AXIS + VALUE_AXIS + &own), ""));
    assert!(check.is_empty(), "{check:?}");
    let marks: Vec<(f64, f64)> = named(&slide, "Chart, Series 1")
        .iter()
        .map(|(_, at, _)| (f64::from(at.x + at.w / 2.0), f64::from(at.y + at.h / 2.0)))
        .collect();
    let bars = named(&slide, "Chart, Us, ");
    assert_eq!((marks.len(), bars.len()), (3, 3));
    // From one side of the plot to the other: the middle column has the middle point, the others
    // are half a column's room further in than the first and the last point.
    let middle = |nth: usize| f64::from(bars[nth].1.x + bars[nth].1.w / 2.0);
    let near = |a: f64, b: f64| (a - b).abs() < 0.5;
    assert!(near(middle(1), marks[1].0), "{marks:?} {bars:?}");
    assert!(near((middle(1) - middle(0)) * 1.5, marks[1].0 - marks[0].0), "{marks:?} {bars:?}");
    // On their own scale the first is at the bottom, and the last at twice the height of the second.
    assert!(near(marks[0].1, f64::from(bars[0].1.y + bars[0].1.h)), "{marks:?} {bars:?}");
    assert!(near(marks[0].1 - marks[2].1, (marks[0].1 - marks[1].1) * 2.0), "{marks:?}");
    assert!(has(&slide, "1000") && has(&slide, "100"), "{:?}", words_on(&slide));
}

#[test]
fn a_scatter_chart_puts_its_marks_where_both_numbers_say() {
    let numbers = |name: &str, values: &[&str]| {
        format!("<c:{name}><c:numRef><c:numCache>{}</c:numCache></c:numRef></c:{name}>", points(values))
    };
    let plot = format!(
        "<c:scatterChart><c:scatterStyle val=\"marker\"/><c:ser><c:idx val=\"0\"/><c:order val=\"0\"/><c:marker><c:symbol val=\"square\"/></c:marker>{}{}</c:ser>\
         <c:axId val=\"1\"/><c:axId val=\"2\"/></c:scatterChart><c:valAx><c:axId val=\"1\"/><c:axPos val=\"b\"/><c:crossAx val=\"2\"/></c:valAx>{VALUE_AXIS}",
        numbers("xVal", &["0", "10", "40"]),
        numbers("yVal", &["0", "10", "10"])
    );
    let (slide, check) = drawn(&space("", &plot, ""));
    assert!(check.is_empty(), "{check:?}");
    let all: Vec<SlideRect> = named(&slide, "Chart, Series 1").iter().map(|(_, at, _)| *at).collect();
    assert_eq!(all.len(), 3);
    assert!(close((all[2].x - all[0].x) / 4.0, all[1].x - all[0].x) && close(all[1].y, all[2].y));
    assert!(all[0].y > all[1].y);
}

#[test]
fn labels_say_the_number_the_way_its_format_does_and_words_typed_in_one_come_too() {
    let labels = "<c:dLbls><c:dLbl><c:idx val=\"1\"/><c:tx><c:rich><a:p><a:fld type=\"VALUE\"><a:t>[VALUE]</a:t></a:fld><a:r><a:t> gifts</a:t></a:r></a:p></c:rich></c:tx><c:showVal val=\"1\"/></c:dLbl>\
        <c:dLbl><c:idx val=\"2\"/><c:delete val=\"1\"/></c:dLbl><c:numFmt formatCode=\"&quot;$&quot;#,##0\" sourceLinked=\"0\"/><c:showVal val=\"1\"/></c:dLbls>";
    let one = series(0, "Giving", &["a", "b", "c"], &["1234.5", "2000", "3000"], labels);
    let (slide, check) = drawn(&space("", &(bars("clustered", &one) + CATEGORY_AXIS + VALUE_AXIS), ""));
    assert!(check.is_empty(), "{check:?}");
    let words = words_on(&slide);
    assert!(words.contains(&"$1,235") && words.contains(&"$2,000 gifts"), "{words:?}");
    assert!(!words.contains(&"$3,000"), "{words:?}");
    // It stands on its bar.
    let label = slide.objects.iter().find(|o| words_of(o) == Some("$1,235")).unwrap().frame.unwrap();
    let bar = named(&slide, "Chart, Giving, a")[0].1;
    assert!(label.y + label.h <= bar.y + 0.5 && close(label.x + label.w / 2.0, bar.x + bar.w / 2.0));
}

fn words_of(object: &Object) -> Option<&str> {
    if let ObjectKind::Text { text, .. } = &object.kind { Some(text) } else { None }
}

#[test]
fn a_charts_looks_are_its_own_then_the_themes_in_turn() {
    let red = "<c:spPr><a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill></c:spPr>";
    let blue =
        "<c:dPt><c:idx val=\"1\"/><c:spPr><a:solidFill><a:srgbClr val=\"0000FF\"/></a:solidFill></c:spPr></c:dPt>";
    let none = "<c:spPr><a:noFill/></c:spPr>";
    let names = ["a", "b"];
    let all = series(0, "Red", &names, &["1", "2"], &(red.to_owned() + blue))
        + &series(1, "Unseen", &names, &["1", "2"], none)
        + &series(6, "Seventh", &names, &["1", "2"], "");
    let words = "<c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz=\"2000\" b=\"1\"><a:solidFill><a:srgbClr val=\"00FF00\"/></a:solidFill></a:defRPr></a:pPr></a:p></c:txPr>";
    let axis = CATEGORY_AXIS.replace("<c:crossAx", &format!("{words}<c:crossAx"));
    let (slide, _) = drawn(&space("", &(bars("clustered", &all) + &axis + VALUE_AXIS), LEGEND));
    let fills = |name: &str| named(&slide, name).iter().map(|(.., o)| o.fill.unwrap()).collect::<Vec<_>>();
    assert_eq!(fills("Chart, Red, "), [Rgba::rgb(255, 0, 0), Rgba::rgb(0, 0, 255)]);
    assert!(named(&slide, "Chart, Unseen, ").is_empty(), "bars with no fill hold others up");
    let seventh = fills("Chart, Seventh, ")[0];
    assert!(seventh.b < 0xBD && seventh.b > seventh.r, "a darker first colour: {seventh:?}");
    let a = slide.objects.iter().find(|o| words_of(o) == Some("a")).unwrap();
    let (_, style) = text_of(a);
    assert_eq!((style.fill, style.weight), (Some(Rgba::rgb(0, 255, 0)), Some(700)));
    // (20 points are 1/36 of this slide's width.)
    assert!(close(style.size.unwrap(), 20.0 * 12_700.0 * 1920.0 / 9_144_000.0), "{:?}", style.size);
}

#[test]
fn a_single_series_names_the_chart_unless_the_file_says_not() {
    let plot = bars("clustered", &series(0, "Attendance", &["a"], &["1"], "")) + CATEGORY_AXIS + VALUE_AXIS;
    let title = |before: &str| words_on(&drawn(&space(before, &plot, "")).0).contains(&"Attendance");
    assert!(title("<c:title/><c:autoTitleDeleted val=\"0\"/>"));
    assert!(title("<c:autoTitleDeleted val=\"0\"/>"));
    assert!(!title("<c:autoTitleDeleted val=\"1\"/>"));
}

#[test]
fn a_chart_of_a_kind_not_drawn_leaves_nothing_half_done_and_says_so() {
    let pie = format!("<c:ofPieChart>{}</c:ofPieChart>", series(0, "Budget", &["Missions", "Rent"], &["3", "1"], ""));
    let radar = format!("<c:radarChart>{}</c:radarChart>", series(0, "Budget", &["Missions"], &["3"], ""));
    for plot in [pie, radar] {
        let (slide, check) = drawn(&space("", &plot, LEGEND));
        assert_eq!(slide.objects.len(), 1, "only the background: {:?}", slide.objects);
        assert_eq!(check, NOT_IN);
    }
}

/// What a slide says of a chart that isn't on it.
const NOT_IN: [&str; 1] = ["a chart couldn't come in"];

/// Nothing of a chart is on its slide, and the slide says so once.
fn left_out(chart: &str) {
    let (slide, check) = drawn(chart);
    assert_eq!((slide.objects.len(), check), (1, NOT_IN.map(str::to_owned).to_vec()), "{chart}");
}

/// The corners of an object's outline on the slide, each curve as many short lines: one list for
/// each piece of it.
fn corners(object: &Object) -> Vec<Vec<(f64, f64)>> {
    use sp_model::OutlineStep::{Close, Curve, Line, Move};
    let at = object.frame.unwrap();
    let on = |[x, y]: [f32; 2]| (f64::from(at.x + x * at.w), f64::from(at.y + y * at.h));
    let mut pieces: Vec<Vec<(f64, f64)>> = Vec::new();
    for step in object.outline.iter().flat_map(|outline| outline.paths()).flat_map(|path| &path.steps) {
        match *step {
            Move(to) => pieces.push(vec![on(to)]),
            Line(to) => pieces.last_mut().unwrap().push(on(to)),
            Curve(a, b, to) => {
                let piece = pieces.last_mut().unwrap();
                let (from, a, b, to) = (*piece.last().unwrap(), on(a), on(b), on(to));
                piece.extend((1..=64).map(|n| {
                    let (t, u) = (f64::from(n) / 64.0, 1.0 - f64::from(n) / 64.0);
                    let mix = |p: f64, q: f64, r: f64, s: f64| {
                        u * u * u * p + 3.0 * u * u * t * q + 3.0 * u * t * t * r + t * t * t * s
                    };
                    (mix(from.0, a.0, b.0, to.0), mix(from.1, a.1, b.1, to.1))
                }));
            }
            Close => {}
        }
    }
    pieces
}

/// How large what is inside an outline is, less its holes, and the middle of it.
fn inside(object: &Object) -> (f64, (f64, f64)) {
    let (mut size, mut x, mut y) = (0.0, 0.0, 0.0);
    for piece in corners(object) {
        for (at, a) in piece.iter().enumerate() {
            let b = piece[(at + 1) % piece.len()];
            let two = a.0 * b.1 - b.0 * a.1;
            (size, x, y) = (size + two / 2.0, x + (a.0 + b.0) * two / 6.0, y + (a.1 + b.1) * two / 6.0);
        }
    }
    (size.abs(), (x / size, y / size))
}

const COMPARE: &str = "a chart was drawn from the file's numbers; compare it with the original";

/// What `drawn` gives for a chart, without the words that say to compare it, which one test looks at.
fn rounded(chart: &str) -> (Slide, Vec<String>) {
    let (slide, mut check) = drawn(chart);
    check.retain(|why| why != COMPARE);
    (slide, check)
}

/// A pie, or a ring, of these series, with what is said of it.
fn round(kind: &str, series: &str, more: &str) -> String {
    format!("<c:{kind}><c:varyColors val=\"1\"/>{series}{more}</c:{kind}>")
}

/// The slices of a chart, its middle and its radius.
fn slices<'a>(slide: &'a Slide, start: &str) -> (Vec<&'a Object>, (f64, f64), f64) {
    let all: Vec<&Object> = named(slide, start).into_iter().map(|(.., o)| o).filter(|o| o.outline.is_some()).collect();
    let points: Vec<(f64, f64)> = all.iter().flat_map(|o| corners(o)).flatten().collect();
    let reach = |of: fn(&(f64, f64)) -> f64| {
        let all = points.iter().map(of);
        (all.clone().fold(f64::INFINITY, f64::min), all.fold(f64::NEG_INFINITY, f64::max))
    };
    let (across, down) = (reach(|p| p.0), reach(|p| p.1));
    (all, ((across.0 + across.1) / 2.0, (down.0 + down.1) / 2.0), (across.1 - across.0) / 2.0)
}

fn about(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.5 + b.abs() * 0.005
}

const NAMES_AND_SHARES: &str =
    "<c:dLbls><c:showCatName val=\"1\"/><c:showPercent val=\"1\"/><c:separator>: </c:separator></c:dLbls>";

#[test]
fn a_pies_slices_are_its_shares_with_their_names_and_percents() {
    for kind in ["pieChart", "pie3DChart", "doughnutChart"] {
        let one = series(0, "Budget", &["Missions", "Rent"], &["3", "1"], NAMES_AND_SHARES);
        let (slide, check) = rounded(&space("", &round(kind, &one, ""), LEGEND));
        assert!(check.is_empty(), "{kind}: {check:?}");
        let words = words_on(&slide);
        assert!(words.contains(&"Missions: 75%") && words.contains(&"Rent: 25%"), "{words:?}");
        assert!(words.contains(&"Missions") && words.contains(&"Rent"), "the legend: {words:?}");
        let start = if kind == "doughnutChart" { "Chart, Budget, " } else { "Chart, " };
        let of = |name: &str| {
            let all = named(&slide, &format!("{start}{name}"));
            assert_eq!(all.len(), 1, "one object for a slice of a {kind}");
            (inside(all[0].2).0, all[0].2.fill.unwrap())
        };
        let ((three, first), (one, second)) = (of("Missions"), of("Rent"));
        assert!(about(three, one * 3.0), "{kind}: {three} {one}");
        assert!(first != second, "each has a colour of its own");
        // The legend has the same ones.
        assert_eq!(named(&slide, "Chart, legend, Rent")[0].2.fill, Some(second));
    }
}

/// Four slices of the same size, with the first beginning at an angle.
fn quarters(kind: &str, before: &str, more: &str) -> Vec<(f64, f64)> {
    let one = series(0, "Us", &["a", "b", "c", "d"], &["2", "2", "2", "2"], "");
    let (slide, check) = rounded(&space(before, &round(kind, &one, more), ""));
    assert!(check.is_empty(), "{check:?}");
    let (all, middle, _) = slices(&slide, "Chart, ");
    all.iter().map(|o| inside(o).1).map(|(x, y)| ((x - middle.0).signum(), (y - middle.1).signum())).collect()
}

#[test]
fn slices_go_round_with_the_clock_from_the_top_or_from_the_angle_the_file_says() {
    let from_the_top = [(1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)];
    let from_the_right = [from_the_top[1], from_the_top[2], from_the_top[3], from_the_top[0]];
    for kind in ["pieChart", "doughnutChart"] {
        assert_eq!(quarters(kind, "", ""), from_the_top);
        assert_eq!(quarters(kind, "", "<c:firstSliceAng val=\"90\"/>"), from_the_right);
    }
    // One in 3-D is turned by where it is looked at from.
    let view = "<c:view3D><c:rotX val=\"30\"/><c:rotY val=\"90\"/></c:view3D>";
    assert_eq!(quarters("pie3DChart", view, ""), from_the_right);
    assert_eq!(quarters("pie3DChart", "", ""), from_the_top);
}

#[test]
fn a_ring_has_its_hole_and_each_series_round_the_one_before() {
    let two = series(0, "In", &["a", "b"], &["1", "1"], "") + &series(1, "Out", &["a", "b"], &["1", "3"], "");
    for (hole, more) in [(0.5, ""), (0.2, "<c:holeSize val=\"20\"/>"), (0.8, "<c:holeSize val=\"80\"/>")] {
        let (slide, check) = rounded(&space("", &round("doughnutChart", &two, more), LEGEND));
        assert!(check.is_empty(), "{check:?}");
        let (_, middle, radius) = slices(&slide, "Chart, Out, ");
        let far = |name: &str| {
            let all: Vec<f64> = slices(&slide, name)
                .0
                .iter()
                .flat_map(|o| corners(o))
                .flatten()
                .map(|(x, y)| (x - middle.0).hypot(y - middle.1))
                .collect();
            (all.iter().copied().fold(f64::INFINITY, f64::min), all.iter().copied().fold(0.0, f64::max))
        };
        let (inner, outer) = (far("Chart, In, "), far("Chart, Out, "));
        assert!(about(outer.1, radius) && about(inner.0, radius * hole), "{hole}: {inner:?} {outer:?}");
        assert!(about(inner.1, outer.0) && about(inner.1, radius * (1.0 + hole) / 2.0), "{hole}: {inner:?} {outer:?}");
    }
}

#[test]
fn a_whole_circle_a_sliver_and_a_nothing_are_what_they_are() {
    for (kind, start) in [("pieChart", "Chart, "), ("doughnutChart", "Chart, Us, ")] {
        // The whole of it, without a line to its middle, and with the hole left open.
        let one = series(0, "Us", &["a", "b", "c"], &["0", "7", ""], VALUES);
        let (slide, check) = rounded(&space("", &round(kind, &one, ""), ""));
        assert!(check.is_empty(), "{check:?}");
        let (all, middle, radius) = slices(&slide, start);
        assert_eq!(all.len(), 1, "nothing to see of a share of nothing");
        let hole = if kind == "pieChart" { 0.0 } else { 0.25 };
        assert!(about(inside(all[0]).0, std::f64::consts::PI * radius * radius * (1.0 - hole)));
        let nearest = corners(all[0]).into_iter().flatten().map(|(x, y)| (x - middle.0).hypot(y - middle.1));
        assert!(nearest.fold(f64::INFINITY, f64::min) > radius * 0.49);
        // It still says its nothing; one that isn't there says none.
        assert!(has(&slide, "0") && has(&slide, "7") && words_on(&slide).len() == 2, "{:?}", words_on(&slide));

        let one = series(0, "Us", &["a", "b"], &["0.000001", "1000000"], "");
        let (slide, check) = rounded(&space("", &round(kind, &one, ""), ""));
        assert!(check.is_empty() && slices(&slide, start).0.len() == 2, "{check:?}");
    }
}

#[test]
fn numbers_that_are_no_shares_leave_a_pie_out() {
    let of = |kind: &str, values: &[&str]| {
        space("", &round(kind, &series(0, "Us", &["a", "b"], values, NAMES_AND_SHARES), ""), LEGEND)
    };
    for kind in ["pieChart", "pie3DChart", "doughnutChart"] {
        assert!(rounded(&of(kind, &["3", "1"])).1.is_empty());
        for values in [["0", "0"], ["3", "-1"], ["3", "one"], ["3", "#N/A"], ["", ""]] {
            left_out(&of(kind, &values));
        }
        left_out(&of(kind, &["3", "1"]).replace("numCache", "was"));
    }
    // Nor is a ring drawn without one of its rings.
    let two = series(0, "In", &["a", "b"], &["1", "1"], "") + &series(1, "Out", &["a", "b"], &["0", "0"], "");
    left_out(&space("", &round("doughnutChart", &two, ""), LEGEND));
}

#[test]
fn what_a_pie_says_and_is_not_known_leaves_it_out() {
    let one = series(0, "Us", &["a", "b"], &["3", "1"], "");
    let two = one.clone() + &series(1, "Them", &["a", "b"], &["1", "3"], "");
    let away = |series: &str| series.replacen("<c:cat>", "<c:explosion val=\"20\"/><c:cat>", 1);
    let with = |kind: &str, series: &str, more: &str| space("", &round(kind, series, more), LEGEND);
    for (kind, more) in [
        ("pieChart", "<c:firstSliceAng val=\"far\"/>"),
        ("pieChart", "<c:firstSliceAng val=\"400\"/>"),
        ("doughnutChart", "<c:holeSize val=\"100\"/>"),
        ("doughnutChart", "<c:holeSize val=\"wide\"/>"),
    ] {
        left_out(&with(kind, &one, more));
    }
    left_out(&with("pieChart", &one.replace("<c:cat>", "<c:explosion val=\"much\"/><c:cat>"), ""));
    left_out(&with("doughnutChart", &away(&two), ""));
    left_out(&with("ofPieChart", &one, ""));
    // One over the other, and a legend of slices that are all alike.
    left_out(&space("", &(round("pieChart", &one, "") + &round("doughnutChart", &two, "")), LEGEND));
    left_out(&space("", &round("pieChart", &one, "").repeat(2), LEGEND));
    let alike = |legend: &str| {
        space("", &round("pieChart", &one, "").replace("val=\"1\"/><c:ser>", "val=\"0\"/><c:ser>"), legend)
    };
    left_out(&alike(LEGEND));
    let (slide, check) = rounded(&alike(""));
    let fills: Vec<_> = slices(&slide, "Chart, ").0.iter().map(|o| o.fill.unwrap()).collect();
    assert!(check.is_empty() && fills.len() == 2 && fills[0] == fills[1], "{check:?} {fills:?}");
    // Without a word on it the slices each have their colour.
    let unsaid = space("", &round("pieChart", &one, "").replace("<c:varyColors val=\"1\"/>", ""), LEGEND);
    let (slide, check) = rounded(&unsaid);
    let fills: Vec<_> = slices(&slide, "Chart, ").0.iter().map(|o| o.fill.unwrap()).collect();
    assert!(check.is_empty() && fills.len() == 2 && fills[0] != fills[1], "{check:?} {fills:?}");
}

#[test]
fn a_slice_without_a_fill_is_its_edge_or_nothing_as_the_file_says() {
    let line =
        "<a:ln w=\"19050\"><a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill><a:prstDash val=\"dash\"/></a:ln>";
    let look = |of: &str| format!("<c:dPt><c:idx val=\"0\"/><c:spPr><a:noFill/>{of}</c:spPr></c:dPt>");
    for kind in ["pieChart", "doughnutChart"] {
        let with = |of: &str| {
            let one = series(0, "Us", &["a", "b"], &["3", "1"], &look(of));
            let (slide, check) = rounded(&space("", &round(kind, &one, ""), LEGEND));
            assert!(check.is_empty() && has(&slide, "a") && has(&slide, "b"), "{check:?}");
            slide
        };
        let start = if kind == "pieChart" { "Chart, a" } else { "Chart, Us, a" };
        assert!(named(&with(""), start).is_empty(), "neither fill nor edge");
        let slide = with(line);
        let all = named(&slide, start);
        assert_eq!(all.len(), 1, "one object, round all of it");
        let (object, outline) = (all[0].2, all[0].2.outline.as_ref().unwrap());
        assert_eq!((object.fill, object.stroke.unwrap().color), (None, Rgba::rgb(255, 0, 0)));
        assert!(outline.paths()[0].line && !outline.look().unwrap().dashes.is_empty());
        assert_eq!(corners(object).len(), 1);
    }
}

#[test]
fn slices_moved_out_stand_as_far_from_the_middle_as_the_file_says() {
    let pie = |more: &str| {
        let one = series(0, "Us", &["a", "b", "c", "d"], &["2", "2", "2", "2"], more);
        let (slide, check) = rounded(&space("", &round("pieChart", &one, ""), ""));
        assert!(check.is_empty(), "{check:?}");
        // The point of each slice, which is the corner before it closes, and its radius.
        let all = slices(&slide, "Chart, ").0.into_iter();
        let found = all.map(|o| {
            let points = corners(o).remove(0);
            let tip = *points.last().unwrap();
            (tip, (points[0].0 - tip.0).hypot(points[0].1 - tip.1))
        });
        found.collect::<Vec<_>>()
    };
    let still = pie("");
    let one = pie("<c:dPt><c:idx val=\"0\"/><c:explosion val=\"50\"/></c:dPt>");
    let (middle, radius) = (one[1].0, one[1].1);
    assert!(still.iter().all(|(tip, _)| about(tip.0, still[0].0.0) && about(tip.1, still[0].0.1)));
    // One slice moved out leaves the others as they are; all of them moved out are smaller by that.
    assert!(about(radius, still[0].1), "{radius}");
    let by = std::f64::consts::FRAC_1_SQRT_2 * radius * 0.5;
    assert!(about(one[0].0.0 - middle.0, by) && about(middle.1 - one[0].0.1, by), "{one:?}");
    assert!(one[1..].iter().all(|(tip, _)| about(tip.0, middle.0) && about(tip.1, middle.1)));
    // All of them, but for the one that says it isn't.
    let all = pie("<c:explosion val=\"50\"/><c:dPt><c:idx val=\"0\"/><c:explosion val=\"0\"/></c:dPt>");
    assert!(about(all[1].1 * 1.5, still[0].1), "so that they have the room: {all:?}");
    let by = by / 1.5;
    assert!(about(all[1].0.0 - all[0].0.0, by) && about(all[1].0.1 - all[0].0.1, by), "{all:?}");
}

#[test]
fn the_labels_of_a_pie_are_in_its_slices_or_beside_them() {
    let of = |values: &[&str], place: &str, more: &str| {
        let place = if place.is_empty() { String::new() } else { format!("<c:dLblPos val=\"{place}\"/>") };
        let labels = format!("<c:dLbls>{more}{place}<c:showVal val=\"1\"/><c:showLeaderLines val=\"1\"/></c:dLbls>");
        let names = &["a", "b", "c", "d"][..values.len()];
        let chart = space("", &round("pieChart", &series(0, "Us", names, values, &labels), ""), LEGEND);
        let (slide, check) = rounded(&chart);
        assert!(check.is_empty(), "{check:?}");
        let (_, middle, radius) = slices(&slide, "Chart, ");
        let of_values = slide.objects.iter().filter(|o| words_of(o).is_some_and(|words| values.contains(&words)));
        let label = |o: &Object| {
            let at = o.frame.unwrap();
            let (x, y) = (f64::from(at.x + at.w / 2.0) - middle.0, f64::from(at.y + at.h / 2.0) - middle.1);
            (x.hypot(y) / radius, x.atan2(-y).rem_euclid(std::f64::consts::TAU), at)
        };
        let labels: Vec<(f64, f64, SlideRect)> = of_values.map(label).collect();
        assert_eq!(labels.len(), values.len());
        let lines = named(&slide, "Chart label line").len();
        (labels, lines, radius, slide)
    };
    let even = ["11", "12", "13", "14"];
    let far = |place: &str| of(&even, place, "").0.iter().map(|label| label.0).collect::<Vec<_>>();
    assert!(far("ctr").iter().all(|far| (far - 0.5).abs() < 0.01), "{:?}", far("ctr"));
    assert!(far("inEnd").iter().all(|far| *far > 0.6 && *far < 1.0), "{:?}", far("inEnd"));
    assert!(far("outEnd").iter().all(|far| *far > 1.0), "{:?}", far("outEnd"));
    // Both are as near the edge as all of the label is still in the pie, which is smaller when labels
    // may be beside it: the corner that is the furthest out is on its edge.
    for place in ["inEnd", "bestFit"] {
        let (labels, _, radius, slide) = of(&even, place, "");
        let (_, middle, _) = slices(&slide, "Chart, ");
        for (.., at) in labels {
            let (x, y) = (f64::from(at.x + at.w / 2.0) - middle.0, f64::from(at.y + at.h / 2.0) - middle.1);
            let corner = (x.abs() + f64::from(at.w) / 2.0).hypot(y.abs() + f64::from(at.h) / 2.0);
            assert!((corner / radius - 1.0).abs() < 0.01, "{place}: {corner} {radius}");
        }
    }
    assert_eq!(far(""), far("bestFit"));
    // Each at the middle of its own slice.
    let (labels, lines, ..) = of(&even, "ctr", "");
    let mut before = 0.0;
    for (label, value) in labels.iter().zip([11.0, 12.0, 13.0, 14.0]) {
        let share = value / 50.0 * std::f64::consts::TAU;
        assert!((label.1 - (before + share / 2.0)).abs() < 0.02, "{labels:?}");
        before += share;
    }
    assert_eq!(lines, 0, "none of them was moved away");
    // One too small for its label has it beside it, and all of them are on the chart.
    let (labels, _, radius, slide) = of(&["1", "99"], "", "");
    assert!(labels[0].0 > 1.0 && labels[1].0 < 1.0, "{labels:?}");
    let on_slide = |at: &SlideRect| at.y >= 0.0 && at.x >= 0.0 && at.x + at.w <= 1920.0 && at.y + at.h <= 1080.0;
    assert!(labels.iter().all(|(.., at)| on_slide(at)) && radius > 50.0, "{:?}", slide.objects);
    // Somebody moved one away: it has a line to its slice, in the look the file gives such lines.
    let moved = "<c:dLbl><c:idx val=\"0\"/><c:layout><c:manualLayout><c:x val=\"0.3\"/><c:y val=\"0\"/></c:manualLayout></c:layout><c:dLblPos val=\"outEnd\"/><c:showVal val=\"1\"/></c:dLbl>";
    let (labels, lines, ..) = of(&even, "outEnd", moved);
    assert_eq!((lines, labels[0].0 > 1.5), (1, true), "{labels:?}");
    // From beside its slice, also one that would be in it had nobody moved it. (In PowerPoint's own
    // pictures of four charts; counted from in the slice, one was on another slice.)
    let place = |place: &str| {
        let own = moved.replace("<c:dLblPos val=\"outEnd\"/>", place).replace("\"0.3\"", "\"0.02\"");
        let (labels, _, radius, _) = of(&even, "outEnd", &own);
        (labels[0].0 * radius, labels[0].1)
    };
    let beside = place("<c:dLblPos val=\"outEnd\"/>");
    assert_eq!(place("<c:dLblPos val=\"bestFit\"/>"), beside);
    assert!(place("<c:dLblPos val=\"ctr\"/>").0 < beside.0 * 0.8);
    // Those beside their slices have none as long as nobody moved them.
    assert_eq!(of(&even, "outEnd", "").1, 0);
}

/// Small slices one after the other: the labels go along the edge until each can be read, with a line
/// back, and the slide is named.
#[test]
fn labels_beside_small_slices_make_way_for_each_other() {
    let of = |lines: &str| {
        let labels = format!(
            "<c:dLbls><c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz=\"1800\"/></a:pPr></a:p></c:txPr><c:dLblPos val=\"bestFit\"/><c:showCatName val=\"1\"/>{lines}</c:dLbls>"
        );
        let names = ["One of them", "Two of them", "Three of them", "Four of them", "All the others"];
        let one = series(0, "Us", &names, &["1", "1", "1", "1", "96"], &labels);
        let turned = "<c:firstSliceAng val=\"80\"/>";
        drawn(&space("", &round("pieChart", &one, turned), ""))
    };
    let (slide, check) = of("<c:showLeaderLines val=\"1\"/>");
    assert_eq!(check, [COMPARE]);
    assert!(!named(&slide, "Chart label line").is_empty());
    let mut high: Vec<(f32, f32)> = slide
        .objects
        .iter()
        .filter(|o| words_of(o).is_some_and(|words| words.ends_with("of them")))
        .map(|o| (o.frame.unwrap().y, o.frame.unwrap().h))
        .collect();
    high.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(high.len(), 4);
    assert!(high.windows(2).all(|two| two[0].0 + two[0].1 * 0.8 < two[1].0), "{high:?}");
}

/// What a label of a pie or a ring says, and how large PowerPoint draws one that has some.
#[test]
fn a_slices_number_has_its_own_format_and_its_share_is_rounded_as_powerpoint_does() {
    let of = |labels: &str, values: &[&str]| {
        let labels = format!("<c:dLbls>{labels}<c:showLeaderLines val=\"1\"/></c:dLbls>");
        let one = series(0, "Us", &["a", "b", "c", "d", "e"][..values.len()], values, &labels);
        rounded(&space("", &round("doughnutChart", &one, ""), "")).0
    };
    let code = "<c:numFmt formatCode=\"0%\" sourceLinked=\"0\"/>";
    let slide = of(&format!("{code}<c:showVal val=\"1\"/><c:showPercent val=\"0\"/>"), &["0.41", "0.59"]);
    assert!(has(&slide, "41%") && has(&slide, "59%"), "{:?}", words_on(&slide));
    // With the share beside it the format is the share's.
    let slide = of(&format!("{code}<c:showVal val=\"1\"/><c:showPercent val=\"1\"/>"), &["2", "6"]);
    assert!(has(&slide, "2, 25%") && has(&slide, "6, 75%"), "{:?}", words_on(&slide));
    // As in a picture it kept of such a ring.
    let slide = of("<c:showPercent val=\"1\"/>", &["0.3375", "0.225", "0.175", "0.1375", "0.125"]);
    for share in ["34%", "22%", "17%", "14%", "13%"] {
        assert!(has(&slide, share), "{share}: {:?}", words_on(&slide));
    }
}

#[test]
fn a_pie_is_no_smaller_for_labels_that_are_a_little_over_the_edge() {
    let labels = "<c:dLbls><c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz=\"2400\"/></a:pPr></a:p></c:txPr><c:dLblPos val=\"outEnd\"/><c:showVal val=\"1\"/></c:dLbls>";
    let of = |kind: &str, values: &[&str], labels: &str| {
        let one = series(0, "Us", &["a", "b", "c", "d"], values, labels);
        let plot = seen(&space("", &round(kind, &one, ""), ""));
        let slide = rounded(&plot).0;
        // What is behind the plot is as large as the pie.
        let (_, middle, radius) = slices(&slide, "Chart, ");
        let square = named(&slide, "Chart plot background")[0].1;
        assert!(about(f64::from(square.w), 2.0 * radius) && about(f64::from(square.h), 2.0 * radius), "{square:?}");
        assert!(about(f64::from(square.x + square.w / 2.0), middle.0), "{square:?}");
        radius
    };
    let (even, none) = (["20", "20", "20", "20"], "");
    let whole = of("pieChart", &even, none);
    // (One label is at the foot, a little higher than the room there.)
    let turned = ["10", "20", "20", "30"];
    assert!(about(of("pieChart", &turned, labels), whole * 0.866));
    // A ring has its labels in it, however large they are.
    let large = labels.replace("2400", "6000");
    assert!(about(of("doughnutChart", &even, &large), whole * 0.866));
    // So is a pie of four quarters: its labels are beside its corners, where there is room for them.
    assert!(about(of("pieChart", &even, &large), whole * 0.866));
    // One far over the edge at its foot makes it smaller.
    assert!(of("pieChart", &turned, &labels.replace("2400", "9000")) < whole * 0.8);
}

/// A chart of areas on names and numbers, with a scale from 0 to 10.
fn areas(kind: &str, grouping: &str, series: &str) -> String {
    let scale = VALUE_AXIS
        .replace("<c:delete", "<c:scaling><c:max val=\"10\"/><c:min val=\"0\"/></c:scaling><c:delete")
        .replace("\"between\"", "\"midCat\"");
    format!(
        "<c:{kind}><c:grouping val=\"{grouping}\"/>{series}<c:axId val=\"1\"/><c:axId val=\"2\"/></c:{kind}>{CATEGORY_AXIS}{scale}"
    )
}

/// The one area of a series: its corners as shares of the plot, from its left and from its foot.
fn area_of(slide: &Slide, name: &str) -> Vec<(f64, f64)> {
    let plot = named(slide, "Chart plot background")[0].1;
    let all = named(slide, &format!("Chart, {name}"));
    assert_eq!(all.len(), 1, "one object for {name}");
    let share = |(x, y): (f64, f64)| {
        ((x - f64::from(plot.x)) / f64::from(plot.w), 1.0 - (y - f64::from(plot.y)) / f64::from(plot.h))
    };
    let mut corners = corners(all[0].2);
    assert_eq!(corners.len(), 1);
    corners.remove(0).into_iter().map(share).collect()
}

/// Whether an area has all these corners and no others. (One on the way between its neighbours is none.)
fn has_corners(found: &[(f64, f64)], wanted: &[(f64, f64)]) {
    let mut found = found.to_vec();
    let mut at = 0;
    while at < found.len() {
        let (before, next) = (found[(at + found.len() - 1) % found.len()], found[(at + 1) % found.len()]);
        let long = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
        if long(before, found[at]) + long(found[at], next) - long(before, next) < 1e-6 {
            found.remove(at);
        } else {
            at += 1;
        }
    }
    let found = &found[..];
    let near = |a: &(f64, f64), b: &(f64, f64)| (a.0 - b.0).abs() < 0.002 && (a.1 - b.1).abs() < 0.002;
    let all = |of: &[(f64, f64)], on: &[(f64, f64)]| of.iter().all(|a| on.iter().any(|b| near(a, b)));
    assert!(all(found, wanted) && all(wanted, found), "{found:.3?} for {wanted:?}");
}

/// A plot with a look of its own, so that where it is can be seen.
fn seen(chart: &str) -> String {
    let look = "<c:spPr><a:solidFill><a:srgbClr val=\"EEEEEE\"/></a:solidFill></c:spPr></c:plotArea>";
    chart.replace("</c:plotArea>", look)
}

#[test]
fn areas_reach_from_their_foot_to_their_numbers_and_on_each_other_when_stacked() {
    let names = ["a", "b", "c"];
    let two = series(0, "In", &names, &["2", "6", "4"], "") + &series(1, "Out", &names, &["1", "2", "4"], "");
    let of = |kind: &str, grouping: &str| {
        let (slide, check) = rounded(&seen(&space("", &areas(kind, grouping, &two), LEGEND)));
        assert!(check.is_empty(), "{check:?}");
        assert!(has(&slide, "In") && has(&slide, "Out"), "the legend");
        slide
    };
    // Side by side each stands on the axis, the later ones before the earlier.
    let slide = of("areaChart", "standard");
    has_corners(&area_of(&slide, "In"), &[(0.0, 0.0), (0.0, 0.2), (0.5, 0.6), (1.0, 0.4), (1.0, 0.0)]);
    has_corners(&area_of(&slide, "Out"), &[(0.0, 0.0), (0.0, 0.1), (0.5, 0.2), (1.0, 0.4), (1.0, 0.0)]);
    let at = |name: &str| slide.objects.iter().position(|o| o.name.starts_with(&format!("Chart, {name}"))).unwrap();
    assert!(at("In") < at("Out"));
    assert!(area(&slide, "In").fill.is_some() && area(&slide, "In").fill != area(&slide, "Out").fill);
    for kind in ["areaChart", "area3DChart"] {
        let slide = of(kind, "stacked");
        has_corners(&area_of(&slide, "In"), &[(0.0, 0.0), (0.0, 0.2), (0.5, 0.6), (1.0, 0.4), (1.0, 0.0)]);
        has_corners(&area_of(&slide, "Out"), &[(0.0, 0.2), (0.0, 0.3), (0.5, 0.8), (1.0, 0.8), (1.0, 0.4), (0.5, 0.6)]);
    }
    // From where the names' axis crosses, and with the names of a stack in its order.
    let crossed = areas("areaChart", "standard", &two).replace("</c:catAx>", "<c:crossesAt val=\"3\"/></c:catAx>");
    let slide = rounded(&seen(&space("", &crossed, LEGEND))).0;
    has_corners(&area_of(&slide, "In"), &[(0.0, 0.3), (0.0, 0.2), (0.5, 0.6), (1.0, 0.4), (1.0, 0.3)]);
    let beside = LEGEND.replace("\"b\"", "\"r\"");
    for (grouping, turned) in [("standard", false), ("stacked", true)] {
        let slide = rounded(&space("", &areas("areaChart", grouping, &two), &beside)).0;
        let high = |name: &str| named(&slide, &format!("Chart, legend, {name}"))[0].1.y;
        assert_eq!(high("In") > high("Out"), turned);
    }
    // As shares of all, on an axis that ends at one.
    let shares = areas("areaChart", "percentStacked", &two).replace("<c:max val=\"10\"/>", "<c:max val=\"1\"/>");
    let (slide, check) = rounded(&seen(&space("", &shares, LEGEND)));
    assert!(check.is_empty() && has(&slide, "100%"), "{check:?}");
    let (first, second) = (2.0 / 3.0, 0.75);
    has_corners(&area_of(&slide, "In"), &[(0.0, 0.0), (0.0, first), (0.5, second), (1.0, 0.5), (1.0, 0.0)]);
    has_corners(
        &area_of(&slide, "Out"),
        // (All shares together are the whole, so its upper side is one straight line.)
        &[(0.0, first), (0.0, 1.0), (1.0, 1.0), (1.0, 0.5), (0.5, second)],
    );
}

fn area<'a>(slide: &'a Slide, name: &str) -> &'a Object {
    named(slide, &format!("Chart, {name}"))[0].2
}

#[test]
fn an_area_comes_down_where_a_number_is_missing_and_ends_with_its_axis() {
    let names = ["a", "b", "c"];
    let one = |values: &[&str]| {
        seen(&space("", &areas("areaChart", "standard", &series(0, "Us", &names, values, VALUES)), ""))
    };
    for blanks in ["", "<c:dispBlanksAs val=\"gap\"/>", "<c:dispBlanksAs val=\"zero\"/>"] {
        let (slide, check) = rounded(&one(&["5", "", "5"]).replace("</c:chart>", &format!("{blanks}</c:chart>")));
        assert!(check.is_empty(), "{check:?}");
        has_corners(&area_of(&slide, "Us"), &[(0.0, 0.0), (0.0, 0.5), (0.5, 0.0), (1.0, 0.5), (1.0, 0.0)]);
        assert_eq!(words_on(&slide).iter().filter(|words| **words == "0").count(), 1, "only the axis says a nothing");
    }
    // How a line would go on over it isn't known for an area. With all numbers there it is no matter.
    let over = |values: &[&str]| one(values).replace("</c:chart>", "<c:dispBlanksAs val=\"span\"/></c:chart>");
    left_out(&over(&["5", "", "5"]));
    assert!(rounded(&over(&["5", "5", "5"])).1.is_empty());
    // Past the end of the axis it is cut where it crosses that, not bent.
    let (slide, _) = rounded(&one(&["0", "20", "0"]));
    has_corners(&area_of(&slide, "Us"), &[(0.0, 0.0), (0.25, 1.0), (0.75, 1.0), (1.0, 0.0)]);
}

#[test]
fn an_area_on_dates_stands_at_each_of_them() {
    // Out of order, and the last one four days after the second.
    let list =
        numbered("cat", &["45294", "45292", "45297"], "m/d/yyyy") + &numbered("val", &["4", "2", "6"], "General");
    let one = format!("<c:ser><c:idx val=\"0\"/><c:order val=\"0\"/>{list}</c:ser>");
    let dates = areas("areaChart", "standard", &one).replace("c:catAx", "c:dateAx");
    let (slide, check) = rounded(&seen(&space("", &dates, "")));
    assert!(check.is_empty(), "{check:?}");
    has_corners(&area_of(&slide, "Series 1"), &[(0.0, 0.0), (0.0, 0.2), (0.4, 0.4), (1.0, 0.6), (1.0, 0.0)]);
}

#[test]
fn an_areas_numbers_stand_in_the_middle_of_it() {
    let names = ["a", "b", "c"];
    let two = series(0, "In", &names, &["2", "6", "4"], "") + &series(1, "Out", &names, &["1", "3", "1"], VALUES);
    let (slide, check) = rounded(&seen(&space("", &areas("areaChart", "stacked", &two), "")));
    assert!(check.is_empty(), "{check:?}");
    let plot = named(&slide, "Chart plot background")[0].1;
    let label =
        slide.objects.iter().find(|o| o.name.contains("Out") && words_of(o) == Some("3")).unwrap().frame.unwrap();
    assert!(close(label.x + label.w / 2.0, plot.x + plot.w / 2.0));
    assert!(close(label.y + label.h / 2.0, plot.y + plot.h * 0.25), "from 6 to 9: {label:?} {plot:?}");
}

#[test]
fn an_area_with_a_line_is_drawn_and_with_columns_it_is_not() {
    let names = ["a", "b"];
    let area = areas("areaChart", "standard", &series(0, "In", &names, &["2", "6"], ""));
    let other = |kind: &str, more: &str| {
        let ser = series(1, "Out", &names, &["3", "4"], "");
        format!("<c:{kind}>{more}{ser}<c:axId val=\"1\"/><c:axId val=\"2\"/></c:{kind}><c:catAx>")
    };
    let with = |more: String| space("", &area.replacen("<c:catAx>", &more, 1), LEGEND);
    let (slide, check) = rounded(&with(other("lineChart", "<c:grouping val=\"standard\"/>")));
    assert!(check.is_empty(), "{check:?}");
    let at = |name: &str| slide.objects.iter().position(|o| o.name.starts_with(name)).unwrap();
    assert!(at("Chart, In") < at("Chart, Out"), "the line is over the area");
    left_out(&with(other("barChart", "<c:barDir val=\"col\"/>")));
}

#[test]
fn what_an_area_says_and_is_not_known_leaves_it_out() {
    let names = ["a", "b"];
    let of = |kind: &str, grouping: &str, values: &[&str], more: &str| {
        space("", &areas(kind, grouping, &series(0, "Us", &names[..values.len()], values, more)), LEGEND)
    };
    assert!(rounded(&of("areaChart", "standard", &["3", "1"], "")).1.is_empty());
    // One behind the other, in 3-D.
    left_out(&of("area3DChart", "standard", &["3", "1"], ""));
    left_out(&of("area3DChart", "standard", &["3", "1"], "").replace("<c:grouping val=\"standard\"/>", ""));
    left_out(&of("areaChart", "standard", &["3"], ""));
    left_out(&of("areaChart", "standard", &["3", "one"], ""));
    left_out(&of("areaChart", "standard", &["3", "#N/A"], ""));
    left_out(&of("areaChart", "percentStacked", &["3", "-1"], "").replace("<c:max val=\"10\"/><c:min val=\"0\"/>", ""));
    left_out(&of("areaChart", "standard", &["3", "1"], "<c:dLbls><c:showSerName val=\"1\"/></c:dLbls>"));
    left_out(&of("areaChart", "standard", &["3", "1"], "<c:dropLines/>"));
    let piece =
        "<c:dPt><c:idx val=\"1\"/><c:spPr><a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill></c:spPr></c:dPt>";
    left_out(&of("areaChart", "standard", &["3", "1"], piece));
    let powers = of("areaChart", "standard", &["3", "1"], "")
        .replace("<c:max val=\"10\"/><c:min val=\"0\"/>", "<c:logBase val=\"10\"/>");
    left_out(&powers);
}

/// What was not seen beside an original of the same kind is named.
#[test]
fn a_slide_with_an_area_or_an_unusual_pie_or_ring_is_to_be_compared_with_the_original() {
    let of = |kind: &str, many: usize, more: &str| {
        let names: Vec<String> = (0..many).map(|at| format!("n{at}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        drawn(&space("", &round(kind, &series(0, "Us", &names, &vec!["3"; many], more), ""), LEGEND)).1
    };
    let out = "<c:explosion val=\"20\"/>";
    let moved = "<c:dLbls><c:dLbl><c:idx val=\"0\"/><c:layout><c:manualLayout><c:x val=\"0.1\"/></c:manualLayout></c:layout><c:showVal val=\"1\"/></c:dLbl></c:dLbls>";
    for more in ["", out, moved, VALUES] {
        assert!(of("pieChart", 4, more).is_empty(), "{more}");
        assert_eq!(of("pie3DChart", 4, more), [COMPARE], "{more}");
        assert_eq!(of("doughnutChart", 4, more).is_empty(), more != out && more != moved, "{more}");
    }
    // The colours past a theme's six are the program's own.
    assert!(of("pieChart", 6, "").is_empty());
    assert_eq!(of("pieChart", 7, ""), [COMPARE]);
    let one = series(0, "Us", &["a", "b"], &["3", "1"], "");
    for grouping in ["standard", "stacked"] {
        assert_eq!(drawn(&space("", &areas("areaChart", grouping, &one), LEGEND)).1, [COMPARE]);
    }
    let columns = bars("clustered", &one) + CATEGORY_AXIS + VALUE_AXIS;
    assert!(drawn(&space("", &columns, LEGEND)).1.is_empty());
    // One that is left out has nothing to compare, and two on a slide say it once.
    left_out(&space("", &round("ofPieChart", &one, ""), LEGEND));
    left_out(&space("", &round("pieChart", &series(0, "Us", &["a", "b"], &["3", "-1"], ""), ""), LEGEND));
    let deck = chart_deck(2, vec![part("ppt/charts/chart1.xml", &space("", &round("pie3DChart", &one, ""), LEGEND))]);
    let said = read(&deck, "Deck.pptx", 9, &mut numbered_saver(), &on).unwrap().check.remove(0).1;
    assert_eq!(said.iter().filter(|said| **said == COMPARE).count(), 1);
    assert_eq!(said.len(), 2, "and that the second lies on the first: {said:?}");
}

/// The circle in PowerPoint's own pictures of some whose file has no place for it: the frame, then
/// its middle and its radius from the frame's corner, in points.
#[test]
fn a_pie_the_file_has_no_place_for_is_where_powerpoint_has_it() {
    let look = |size: u32| {
        format!(
            "<c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz=\"{size}\"><a:latin typeface=\"Calibri\"/></a:defRPr></a:pPr></a:p></c:txPr>"
        )
    };
    let legend = |place: &str, size: u32| {
        format!("<c:legend><c:legendPos val=\"{place}\"/><c:overlay val=\"0\"/>{}</c:legend>", look(size))
    };
    let title = |size: u32| {
        format!(
            "<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:rPr sz=\"{size}\"/><a:t>Sales</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title>"
        )
    };
    let moved = |of: String, to: &str| {
        let place = format!(
            "<c:layout><c:manualLayout><c:xMode val=\"edge\"/><c:yMode val=\"edge\"/>{to}</c:manualLayout></c:layout><c:overlay"
        );
        of.replace("<c:overlay", &place)
    };
    let labels =
        |place: &str| format!("<c:dLbls>{}<c:dLblPos val=\"{place}\"/><c:showVal val=\"1\"/></c:dLbls>", look(1197));
    let none = "<c:autoTitleDeleted val=\"1\"/>".to_owned();
    let names = ["1st Qtr", "2nd Qtr", "3rd Qtr", "4th Qtr"];
    let long = ["kozepesen hosszu szoveg", "aranylag hosszu", "qa", "es"];
    let far = "<c:x val=\"0.07\"/><c:y val=\"0.035\"/>";
    let charts = [
        ("alone", (640.0, 426.7), none.clone(), names, String::new(), String::new(), [320.0, 213.7, 203.2]),
        ("alone, and high", (278.6, 306.2), none.clone(), names, String::new(), String::new(), [139.4, 153.1, 128.6]),
        (
            "with a legend beside it",
            (480.0, 320.0),
            title(2160),
            names,
            String::new(),
            legend("r", 1800),
            [197.1, 177.8, 131.5],
        ),
        (
            "with a legend under it",
            (353.4, 216.7),
            title(1862),
            names,
            String::new(),
            legend("b", 1197),
            [176.6, 110.7, 68.2],
        ),
        ("labels in it", (640.0, 426.7), none, names, labels("ctr"), legend("b", 1197), [320.0, 200.1, 189.5]),
        (
            "labels beside it",
            (640.0, 426.7),
            title(1862),
            names,
            labels("outEnd"),
            legend("b", 1197),
            [320.0, 215.9, 150.0],
        ),
        (
            "both moved",
            (848.5, 555.0),
            moved(title(3200), far),
            long,
            labels("bestFit"),
            moved(legend("l", 1400), "<c:x val=\"0.135\"/><c:y val=\"0.46\"/>"),
            [509.8, 301.5, 210.5],
        ),
    ];
    for (what, (w, h), title, names, labels, legend, theirs) in charts {
        let one = series(0, "Sales", &names, &["8.2", "3.2", "1.4", "1.2"], &labels);
        let emu = |points: f64| (points * 12_700.0) as i64;
        let place = format!("<a:off x=\"0\" y=\"0\"/><a:ext cx=\"{}\" cy=\"{}\"/>", emu(w), emu(h));
        let frame_of =
            graphic("rId9").replace("<a:off x=\"500000\" y=\"500000\"/><a:ext cx=\"8000000\" cy=\"4000000\"/>", &place);
        let links = vec![("rId9", "chart", "../charts/chart1.xml")];
        let chart = part("ppt/charts/chart1.xml", &space(&title, &round("pieChart", &one, ""), &legend));
        let deck = frame(&[(String::new(), slide("", "", &frame_of), links)], vec![chart]);
        let read = read(&deck, "Deck.pptx", 9, &mut numbered_saver(), &on).unwrap();
        assert!(read.check.is_empty(), "{what}: {:?}", read.check);
        let (_, middle, radius) = slices(&read.slides[0], "Chart, ");
        let unit = 12_700.0 * 1920.0 / 9_144_000.0;
        let ours = [middle.0, middle.1, radius].map(|v| v / unit);
        assert!(
            ours.iter().zip(theirs).all(|(ours, theirs)| (ours - theirs).abs() < 1.5),
            "{what}: {ours:.1?} for {theirs:?}"
        );
    }
}

/// Slices count towards what a slide may have in outlines, arcs and all: a chart past it is left out
/// whole.
#[test]
fn slices_count_towards_the_most_steps_a_slide_may_have() {
    let many = vec!["1"; 600];
    let names = vec!["a"; 600];
    let ring = space("", &round("doughnutChart", &series(0, "Us", &names, &many, ""), ""), "");
    let of = |frames: usize| read_counted(&chart_deck(frames, vec![part("ppt/charts/chart1.xml", &ring)]), MOST, &on);
    let one = of(1);
    // (To its start, an arc, a line, an arc back, the end, and what a path counts as besides.)
    assert_eq!(one.1.steps, 600 * (5 + 3));
    assert_eq!(one.0.unwrap().check[0].1, [COMPARE]);
    let two = of(2);
    let why = two.0.unwrap().check.remove(0).1;
    assert!(why.len() == 2 && NOT_IN.iter().all(|not_in| why.iter().any(|w| w == not_in)), "{why:?}");
    assert_eq!(two.1.steps, one.1.steps);
}

/// Where the plot is in charts of PowerPoint's own whose file has no place for it, measured in the
/// pictures it kept of them, in points from the chart's corner (left, top, right, bottom).
#[test]
fn a_plot_the_file_has_no_place_for_is_where_powerpoint_has_it() {
    let look = |size: f64, bold: u8| {
        let size = (size * 100.0).round();
        format!(
            "<c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz=\"{size}\" b=\"{bold}\"><a:latin typeface=\"Calibri\"/></a:defRPr></a:pPr></a:p></c:txPr>"
        )
    };
    let title = |words: &[&str], size: f64| {
        let size = (size * 100.0).round();
        let all: String = words
            .iter()
            .map(|words| format!("<a:p><a:r><a:rPr sz=\"{size}\"/><a:t>{words}</a:t></a:r></a:p>"))
            .collect();
        format!("<c:title><c:tx><c:rich><a:bodyPr/>{all}</c:rich></c:tx><c:overlay val=\"0\"/></c:title>")
    };
    let axes = |names: &str, numbers: &str, code: &str| {
        let numbers = format!("<c:numFmt formatCode=\"{code}\" sourceLinked=\"0\"/>{numbers}<c:crossAx");
        CATEGORY_AXIS.replace("<c:crossAx", &format!("{names}<c:crossAx")) + &VALUE_AXIS.replace("<c:crossAx", &numbers)
    };
    let legend = |place: &str, size: f64| {
        format!("<c:legend><c:legendPos val=\"{place}\"/><c:overlay val=\"0\"/>{}</c:legend>", look(size, 0))
    };
    let four = ["Category 1", "Category 2", "Category 3", "Category 4"];
    let small = look(11.97, 0);
    let three = series(0, "Series 1", &four, &["4.3", "2.5", "3.5", "4.5"], "")
        + &series(1, "Series 2", &four, &["2.4", "4.4", "1.8", "2.8"], "")
        + &series(2, "Series 3", &four, &["2", "2", "3", "5"], "");
    let letters = series(0, "DATA", &["A", "B", "C", "D"], &["90", "70", "40", "10"], "");
    let years = ["2016", "2017", "2018", "2019"];
    let stores = series(0, "Object Storage", &years, &["117", "133", "155", "184"], "")
        + &series(1, "Hyperconverged", &years, &["741", "895", "1039", "1210"], "");
    let quarters = series(0, "Sales", &["1st Qtr", "2nd Qtr", "3rd Qtr", "4th Qtr"], &["8.2", "3.2", "1.4", "1.2"], "");
    let large = look(18.0, 0);
    let flat = |axes: String| {
        axes.replace("axPos val=\"b\"", "axPos val=\"x\"")
            .replace("axPos val=\"l\"", "axPos val=\"b\"")
            .replace("axPos val=\"x\"", "axPos val=\"l\"")
    };
    let line = format!(
        "<c:lineChart><c:grouping val=\"standard\"/>{quarters}<c:axId val=\"1\"/><c:axId val=\"2\"/></c:lineChart>"
    );
    let accounts = "_-* #,##0_-;\\-* #,##0_-";
    let sales = format!(
        "<c:tx><c:strRef><c:strCache><c:ptCount val=\"1\"/><c:pt idx=\"0\"><c:v>Sales</c:v></c:pt></c:strCache></c:strRef></c:tx>{}{}",
        numbered("xVal", &["1", "2", "3", "4"], "General"),
        numbered("yVal", &["8.2", "3.2", "1.4", "1.2"], "General")
    );
    let points = scatter(&sales, ACROSS).replace("<c:crossAx", &format!("{large}<c:crossAx"));
    let charts = [
        (
            "a legend under it",
            (640.0, 426.7),
            title(&["Chart Title"], 18.62),
            bars("clustered", &three) + &axes(&small, &small, "General"),
            legend("b", 11.97),
            [22.5, 44.4, 628.4, 371.1],
        ),
        (
            "no legend",
            (640.0, 426.7),
            title(&["DATA"], 18.62),
            bars("clustered", &letters) + &axes(&small, &small, "General"),
            String::new(),
            [35.9, 43.7, 629.0, 398.0],
        ),
        (
            "a small one",
            (360.0, 216.0),
            title(&["Chart Title"], 14.0),
            bars("clustered", &series(0, "Us", &["a", "b", "c"], &["1", "2", "3"], ""))
                + &axes(&look(9.0, 0), &look(9.0, 0), "General"),
            String::new(),
            [26.1, 36.9, 349.0, 193.0],
        ),
        (
            "a legend beside it",
            (552.1, 270.6),
            title(&["Market Opportunity for Storage", "2016-2019 (with Growth)"], 14.0),
            bars("stacked", &stores) + &axes(&look(12.0, 1), &look(9.0, 0), accounts),
            legend("r", 9.0),
            [39.4, 54.6, 459.0, 241.2],
        ),
        (
            "lying bars",
            (480.0, 320.0),
            title(&["Sales"], 21.6),
            bars("clustered", &quarters).replace("\"col\"", "\"bar\"") + &flat(axes(&large, &large, "General")),
            legend("r", 18.0),
            [80.2, 50.3, 385.0, 279.0],
        ),
        (
            "a line",
            (480.0, 320.0),
            title(&["Sales"], 21.6),
            line + &axes(&large, &large, "General"),
            legend("r", 18.0),
            [33.0, 52.0, 389.0, 279.2],
        ),
        ("points", (480.0, 320.0), title(&["Sales"], 21.6), points, legend("r", 18.0), [33.0, 52.0, 389.0, 279.2]),
    ];
    for (what, (w, h), title, plot, legend, theirs) in charts {
        let shown = "<c:spPr><a:solidFill><a:srgbClr val=\"EEEEEE\"/></a:solidFill></c:spPr></c:plotArea>";
        let chart = space(&title, &plot, &legend).replace("</c:plotArea>", shown);
        let emu = |points: f64| (points * 12_700.0) as i64;
        let place = format!("<a:off x=\"0\" y=\"0\"/><a:ext cx=\"{}\" cy=\"{}\"/>", emu(w), emu(h));
        let frame_of =
            graphic("rId9").replace("<a:off x=\"500000\" y=\"500000\"/><a:ext cx=\"8000000\" cy=\"4000000\"/>", &place);
        let links = vec![("rId9", "chart", "../charts/chart1.xml")];
        let deck =
            frame(&[(String::new(), slide("", "", &frame_of), links)], vec![part("ppt/charts/chart1.xml", &chart)]);
        let read = read(&deck, "Deck.pptx", 9, &mut numbered_saver(), &on).unwrap();
        assert!(read.check.is_empty(), "{what}: {:?}", read.check);
        let at = named(&read.slides[0], "Chart plot background")[0].1;
        // (A point is so long on this slide.)
        let unit = 12_700.0 * 1920.0 / 9_144_000.0;
        let ours = [at.x, at.y, at.x + at.w, at.y + at.h].map(|v| f64::from(v) / unit);
        // A pixel of those pictures is 3.75 points wide.
        let near = ours.iter().zip(theirs).all(|(ours, theirs)| (ours - theirs).abs() < 3.0);
        assert!(near, "{what}: {ours:.1?} for {theirs:?}");
        // The names beside lying bars stay in one line in a typeface a quarter wider than Calibri.
        if what == "lying bars" {
            let name = read.slides[0].objects.iter().find(|o| words_of(o) == Some("2nd Qtr")).unwrap();
            let wide = f64::from(name.frame.unwrap().w) / unit;
            assert!(wide > 58.6 * 1.2, "{wide}");
        }
        if what == "points" {
            assert!(has(&read.slides[0], "5") && !has(&read.slides[0], "0.5"), "{:?}", words_on(&read.slides[0]));
        }
    }
}

/// What lies on a plot says what its place on it says. Where the file leaves that place to the
/// program, ours may be a little beside it, and the slide says so.
#[test]
fn what_lies_on_a_plot_the_file_has_no_place_for_is_to_be_checked() {
    const MAYBE: [&str; 1] = ["what lies on a chart may be a little beside its place"];
    let plain = space(
        "",
        &(bars("clustered", &series(0, "Us", &["a", "b"], &["5", "10"], "")) + CATEGORY_AXIS + VALUE_AXIS),
        LEGEND,
    );
    let place = "<c:layout><c:manualLayout><c:layoutTarget val=\"inner\"/><c:xMode val=\"edge\"/><c:yMode val=\"edge\"/>\
        <c:x val=\"0.2\"/><c:y val=\"0.2\"/><c:w val=\"0.6\"/><c:h val=\"0.6\"/></c:manualLayout></c:layout>";
    let placed = plain.replacen("<c:layout/>", place, 1);
    let unsaid = plain.replacen("<c:layout/>", "", 1);
    // One of the slide's own at a share of the chart, whose frame is that of `graphic`.
    let frame_of = [500_000, 500_000, 8_000_000, 4_000_000];
    let shape = |x: f64, y: f64, w: f64, h: f64, turn: i64| {
        let of = |from: i64, long: i64, share: f64| from + (long as f64 * share) as i64;
        format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"9\" name=\"Here\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>\
             <a:xfrm rot=\"{}\"><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm>\
             <a:prstGeom prst=\"rect\"/><a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill></p:spPr></p:sp>",
            turn * 60_000,
            of(frame_of[0], frame_of[2], x),
            of(frame_of[1], frame_of[3], y),
            of(0, frame_of[2], w),
            of(0, frame_of[3], h)
        )
    };
    let check = |chart: &str, before: &str, after: &str| {
        let shapes = format!("{before}{}{after}", graphic("rId9"));
        let links = vec![("rId9", "chart", "../charts/chart1.xml")];
        let deck = frame(&[(String::new(), slide("", "", &shapes), links)], vec![part("ppt/charts/chart1.xml", chart)]);
        let mut read = read(&deck, "Deck.pptx", 9, &mut numbered_saver(), &on).unwrap();
        assert!(!named(&read.slides[0], "Chart, Us, ").is_empty(), "it stays drawn");
        read.check.pop().map(|(_, why)| why).unwrap_or_default()
    };
    let on_plot = shape(0.45, 0.4, 0.1, 0.1, 0);
    assert_eq!(check(&plain, "", &on_plot), MAYBE);
    assert_eq!(check(&unsaid, "", &on_plot), MAYBE);
    assert!(check(&placed, "", &on_plot).is_empty(), "its place is the file's");
    // Only a corner, or no height: how large it is is ours.
    let corner = placed.replace("<c:w val=\"0.6\"/><c:h val=\"0.6\"/>", "");
    let no_height = placed.replace("<c:h val=\"0.6\"/>", "");
    assert!(corner != placed && no_height != placed);
    assert_eq!(check(&corner, "", &on_plot), MAYBE);
    assert_eq!(check(&no_height, "", &on_plot), MAYBE);
    assert!(check(&plain, &on_plot, "").is_empty(), "behind the chart");
    assert!(check(&plain, "", &shape(1.1, 0.4, 0.1, 0.1, 0)).is_empty(), "beside the chart");
    assert!(check(&plain, "", &shape(0.0, 0.4, 0.004, 0.2, 0)).is_empty(), "on the edge of the chart, beside its plot");
    // A long thin one across that edge meets the plot only once it is turned.
    assert!(check(&plain, "", &shape(-0.3, 0.1, 0.302, 0.01, 0)).is_empty());
    assert_eq!(check(&plain, "", &shape(-0.1, 0.1, 0.004, 0.9, 90)), MAYBE);

    // In a group that is turned or mirrored the plot goes with the chart. (The group is as wide as
    // three charts, with this one at its left.)
    let grouped = |attributes: &str, on_it: &str| {
        let [x, y, w, h] = frame_of;
        let place = format!("<a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{}\" cy=\"{h}\"/>", w * 3);
        let inner = place.replace("a:off", "a:chOff").replace("a:ext", "a:chExt");
        let group = format!(
            "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"8\" name=\"G\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>\
             <p:grpSpPr><a:xfrm{attributes}>{place}{inner}</a:xfrm></p:grpSpPr>{}</p:grpSp>",
            graphic("rId9")
        );
        let links = vec![("rId9", "chart", "../charts/chart1.xml")];
        let shapes = slide("", "", &(group + on_it));
        let deck = frame(&[(String::new(), shapes, links)], vec![part("ppt/charts/chart1.xml", &plain)]);
        read(&deck, "Deck.pptx", 9, &mut numbered_saver(), &on)
            .unwrap()
            .check
            .pop()
            .map(|(_, why)| why)
            .unwrap_or_default()
    };
    let at_the_right = shape(2.45, 0.4, 0.1, 0.1, 0);
    assert_eq!(grouped("", &on_plot), MAYBE);
    assert!(grouped("", &at_the_right).is_empty());
    for turned in [" flipH=\"1\"", " rot=\"10800000\""] {
        assert!(grouped(turned, &on_plot).is_empty(), "{turned}");
        assert_eq!(grouped(turned, &at_the_right), MAYBE, "{turned}");
    }

    // One of the chart's own drawing.
    let upon = |chart: &str, x: f64| {
        let chart = chart.replacen("</c:chartSpace>", "<c:userShapes r:id=\"rId1\"/></c:chartSpace>", 1);
        let drawing = format!(
            "<c:userShapes {C} xmlns:cdr=\"http://schemas.openxmlformats.org/drawingml/2006/chartDrawing\"><cdr:relSizeAnchor>\
             <cdr:from><cdr:x>{x}</cdr:x><cdr:y>0.4</cdr:y></cdr:from><cdr:to><cdr:x>{}</cdr:x><cdr:y>0.5</cdr:y></cdr:to>\
             <cdr:sp><cdr:nvSpPr><cdr:cNvPr id=\"2\" name=\"Oval\"/><cdr:cNvSpPr/></cdr:nvSpPr><cdr:spPr>\
             <a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"900\" cy=\"900\"/></a:xfrm><a:prstGeom prst=\"ellipse\"/>\
             <a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill></cdr:spPr></cdr:sp></cdr:relSizeAnchor></c:userShapes>",
            x + 0.004
        );
        let parts = vec![
            part("ppt/charts/chart1.xml", &chart),
            rels("ppt/charts/chart1.xml", &[("rId1", "chartUserShapes", "../drawings/drawing1.xml")]),
            part("ppt/drawings/drawing1.xml", &drawing),
        ];
        let read = read(&chart_deck(1, parts), "Deck.pptx", 9, &mut numbered_saver(), &on).unwrap();
        assert_eq!(read.slides[0].objects.iter().filter(|o| o.name == "Oval").count(), 1);
        read.check.into_iter().flat_map(|(_, why)| why).collect::<Vec<_>>()
    };
    assert_eq!(upon(&plain, 0.5), MAYBE);
    assert!(upon(&plain, 0.0).is_empty());
    assert!(upon(&placed, 0.5).is_empty());
}

/// Only so many charts of a slide are held against all that is on it.
#[test]
fn a_slide_of_many_charts_is_to_be_checked_without_looking_at_each() {
    let gone = |axis: &str| axis.replace("delete val=\"0\"", "delete val=\"1\"");
    let small = bars("clustered", &series(0, "Us", &["a"], &["5"], "")) + &gone(CATEGORY_AXIS) + &gone(VALUE_AXIS);
    let small = part("ppt/charts/chart1.xml", &space("", &small, ""));
    let of = |many: usize| {
        let place = |n: usize| {
            let own = format!(
                "<a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"800000\" cy=\"600000\"/>",
                n % 10 * 900_000,
                n / 10 * 700_000
            );
            graphic("rId9").replace("<a:off x=\"500000\" y=\"500000\"/><a:ext cx=\"8000000\" cy=\"4000000\"/>", &own)
        };
        let shapes: String = (0..many).map(place).collect();
        let links = vec![("rId9", "chart", "../charts/chart1.xml")];
        let deck = frame(&[(String::new(), slide("", "", &shapes), links)], vec![small.clone()]);
        let read = read_counted(&deck, MOST, &on).0.unwrap();
        assert_eq!(named(&read.slides[0], "Chart, Us, ").len(), many);
        read.check
    };
    assert!(of(64).is_empty(), "side by side");
    assert_eq!(of(65)[0].1, ["what lies on a chart may be a little beside its place"]);
}

#[test]
fn a_chart_is_drawn_sooner_than_taken_as_the_picture_kept_of_it() {
    let picture = "<p:pic><p:nvPicPr><p:cNvPr id=\"6\" name=\"Kept\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId3\"/></p:blipFill>\
        <p:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"100\" cy=\"100\"/></a:xfrm></p:spPr></p:pic>";
    let shapes = format!(
        "<mc:AlternateContent><mc:Choice Requires=\"c14\">{}</mc:Choice><mc:Fallback>{picture}</mc:Fallback></mc:AlternateContent>",
        graphic("rId9")
    );
    let read_with = |chart: &str| {
        let links = vec![("rId9", "chart", "../charts/chart1.xml"), ("rId3", "image", "../media/a.png")];
        let parts = vec![part("ppt/charts/chart1.xml", chart), ("ppt/media/a.png".to_owned(), picture_bytes())];
        read(
            &frame(&[(String::new(), slide("", "", &shapes), links)], parts),
            "Deck.pptx",
            9,
            &mut numbered_saver(),
            &on,
        )
        .unwrap()
    };
    let known = read_with(&space(
        "",
        &(bars("clustered", &series(0, "Us", &["a"], &["1"], "")) + CATEGORY_AXIS + VALUE_AXIS),
        "",
    ));
    assert!(known.check.is_empty() && !named(&known.slides[0], "Chart, Us, a").is_empty(), "{:?}", known.check);
    let too_many: Vec<&str> = vec!["7"; 700];
    let many = bars("clustered", &series(0, "Us", &["a"], &too_many, "")) + CATEGORY_AXIS + VALUE_AXIS;
    let many = read_with(&space("", &many, ""));
    assert_eq!(many.check, [(1, vec!["a chart came in as its picture".to_owned()])]);
    assert_eq!(many.slides[0].objects.len(), 2, "the background and the picture");
}

#[test]
fn a_chart_with_more_in_it_than_is_drawn_is_left_out() {
    let one = series(0, "Us", &["a", "b"], &["1", "2"], "");
    let table = "<c:dTable><c:showKeys val=\"1\"/></c:dTable>";
    left_out(&space("", &(bars("clustered", &one) + CATEGORY_AXIS + VALUE_AXIS + table), ""));
    let more = |of: &str| {
        let one = series(0, "Us", &["a", "b"], &["1", "2"], of);
        left_out(&space("", &(bars("clustered", &one) + CATEGORY_AXIS + VALUE_AXIS), ""));
        left_out(&space("", &line_plot(&one), ""));
    };
    more("<c:trendline><c:trendlineType val=\"linear\"/></c:trendline>");
    more("<c:errBars><c:errBarType val=\"both\"/></c:errBars>");
    for lines in ["hiLowLines", "dropLines", "upDownBars"] {
        left_out(&space("", &line_plot(&one).replace("<c:marker", &format!("<c:{lines}/><c:marker")), ""));
    }
    let stacked = bars("stacked", &one).replace("<c:gapWidth", "<c:serLines/><c:gapWidth");
    left_out(&space("", &(stacked + CATEGORY_AXIS + VALUE_AXIS), ""));
    // A name longer than any would be cut.
    let long = "Q".repeat(1_000);
    let long = series(0, "Us", &[&long], &["1"], "");
    left_out(&space("", &(bars("clustered", &long) + CATEGORY_AXIS + VALUE_AXIS), ""));
}

#[test]
fn many_names_are_turned_and_made_smaller_before_any_is_left_out() {
    let names: Vec<String> = (1..=40).map(|n| format!("Sunday number {n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let values: Vec<&str> = vec!["5"; 40];
    let (slide, check) =
        drawn(&space("", &(bars("clustered", &series(0, "Us", &names, &values, "")) + CATEGORY_AXIS + VALUE_AXIS), ""));
    assert!(check.is_empty(), "{check:?}");
    let shown: Vec<&Object> = slide.objects.iter().filter(|o| o.name.starts_with("Chart, axis, Sunday")).collect();
    assert_eq!(shown.len(), 40);
    assert!(shown.iter().all(|o| o.rotation < 0.0));
    let names: Vec<String> = (1..=400).map(|n| format!("Day {n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let values: Vec<&str> = vec!["5"; 400];
    let (slide, check) =
        drawn(&space("", &(bars("clustered", &series(0, "Us", &names, &values, "")) + CATEGORY_AXIS + VALUE_AXIS), ""));
    assert!(check.is_empty(), "as the chart itself has no room for them: {check:?}");
    let shown = slide.objects.iter().filter(|o| o.name.starts_with("Chart, axis, Day")).count();
    assert!((40..200).contains(&shown), "{shown}");
}

#[test]
fn turned_names_stay_in_the_room_the_file_leaves_under_the_plot() {
    let names = ["Attendance at the first service", "Attendance at the second", "Attendance in the evening"];
    let names: Vec<&str> = names.into_iter().cycle().take(12).collect();
    let values: Vec<&str> = vec!["5"; 12];
    let layout = "<c:layout><c:manualLayout><c:layoutTarget val=\"inner\"/><c:xMode val=\"edge\"/><c:yMode val=\"edge\"/>\
        <c:x val=\"0.1\"/><c:y val=\"0.1\"/><c:w val=\"0.8\"/><c:h val=\"0.7\"/></c:manualLayout></c:layout>";
    let chart = space("", &(bars("clustered", &series(0, "Us", &names, &values, "")) + CATEGORY_AXIS + VALUE_AXIS), "");
    let (slide, check) = drawn(&chart.replace("<c:layout/>", layout));
    assert!(check.is_empty(), "{check:?}");
    let unit = 1920.0 / 9_144_000.0;
    let (top, high) = (500_000.0 * unit, 4_000_000.0 * unit);
    let turned: Vec<&Object> = slide.objects.iter().filter(|o| o.name.starts_with("Chart, axis, Att")).collect();
    assert!(turned.len() == 12 && turned.iter().all(|o| o.rotation < 0.0));
    for object in turned {
        let (at, (sin, cos)) = (object.frame.unwrap(), object.rotation.to_radians().sin_cos());
        let lowest = at.y + at.h / 2.0 + (at.w * sin.abs() + at.h * cos.abs()) / 2.0;
        // (Below the chart itself by a line at most.)
        assert!(lowest < top + high + at.h, "{lowest}");
    }
    let bar = named(&slide, "Chart, Us, ")[0].1;
    assert!(close(bar.y + bar.h, top + high * 0.8), "the plot is where the file says");
}

#[test]
fn a_legend_with_no_place_of_its_own_stands_under_the_plot_where_there_is_room() {
    let gone = |axis: &str| axis.replace("<c:delete val=\"0\"/>", "<c:delete val=\"1\"/>");
    let plot = bars("clustered", &series(0, "Us", &["a", "b"], &["1", "2"], ""));
    let chart = space("", &(plot + &gone(CATEGORY_AXIS) + &gone(VALUE_AXIS)), LEGEND);
    let under = |high: f32| {
        let layout = format!(
            "<c:layout><c:manualLayout><c:layoutTarget val=\"inner\"/><c:xMode val=\"edge\"/><c:yMode val=\"edge\"/>\
             <c:x val=\"0.1\"/><c:y val=\"0.1\"/><c:w val=\"0.8\"/><c:h val=\"{high}\"/></c:manualLayout></c:layout>"
        );
        let (slide, check) = drawn(&chart.replace("<c:layout/>", &layout));
        assert!(check.is_empty(), "{check:?}");
        let bar = named(&slide, "Chart, Us, b")[0].1;
        let words = slide.objects.iter().find(|o| o.name == "Chart, legend, Us" && words_of(o).is_some());
        let words = words.unwrap().frame.unwrap();
        (bar.y + bar.h, words.y, words.y + words.h)
    };
    let bottom = 4_500_000.0 * 1920.0 / 9_144_000.0;
    let (bar, top, end) = under(0.84);
    assert!(bar <= top && end <= bottom, "{bar} {top} {end} {bottom}");
    // It stays where it was over a plot that ends higher, and with no room under it.
    let (high, low) = (under(0.6), under(0.89));
    assert!(close(high.1, low.1) && high.1 < top, "{high:?} {low:?} {top}");
}

/// A chart ten times under a name, with the names turned so far (or as it fits), and the plot so far
/// from the chart's sides and half as high.
fn turned_names(name: &str, rot: &str, plot: Option<&str>) -> (Slide, Vec<String>) {
    let rot = if rot.is_empty() { String::new() } else { format!(" rot=\"{rot}\"") };
    let axis =
        CATEGORY_AXIS.replace("<c:crossAx", &format!("<c:txPr><a:bodyPr{rot}/><a:lstStyle/><a:p/></c:txPr><c:crossAx"));
    let all = bars("clustered", &series(0, "Us", &[name; 10], &["5"; 10], ""));
    let chart = space("", &(all + &axis + VALUE_AXIS), "");
    let manual = |x: &str| {
        format!(
            "<c:layout><c:manualLayout><c:layoutTarget val=\"inner\"/><c:xMode val=\"edge\"/><c:yMode val=\"edge\"/>\
             <c:x val=\"{x}\"/><c:y val=\"0.05\"/><c:w val=\"0.8\"/><c:h val=\"0.4\"/></c:manualLayout></c:layout>"
        )
    };
    drawn(&plot.map_or(chart.clone(), |x| chart.replace("<c:layout/>", &manual(x))))
}

#[test]
fn turned_names_stay_inside_the_chart_at_its_sides() {
    let name = "Money given for the building of the new church hall";
    let unit = 1920.0 / 9_144_000.0;
    let (left, right) = (500_000.0 * unit, 8_500_000.0 * unit);
    for (rot, plot) in [
        ("", None),
        ("", Some("0.05")),
        ("-2700000", None),
        ("-2700000", Some("0.1")),
        ("-3600000", Some("0.05")),
        ("2700000", Some("0.1")),
        ("-5400000", None),
    ] {
        let (slide, check) = turned_names(name, rot, plot);
        assert!(check.is_empty(), "{rot} {plot:?}: {check:?}");
        let turned: Vec<&Object> = slide.objects.iter().filter(|o| o.name.starts_with("Chart, axis, Money")).collect();
        assert_eq!(turned.len(), 10);
        for object in turned {
            let (at, (sin, cos)) = (object.frame.unwrap(), object.rotation.to_radians().sin_cos());
            assert!(sin != 0.0, "{rot} {plot:?}");
            let (middle, half) = (at.x + at.w / 2.0, (at.w * cos.abs() + at.h * sin.abs()) / 2.0);
            assert!(middle - half > left - 1.0 && middle + half < right + 1.0, "{rot} {plot:?}: {at:?}");
            // As large as can be read, and with room for all of the words at that size.
            let size = text_of(object).1.size.unwrap();
            assert!(size > 15.9, "{size}");
            let lines = (at.h / size).floor();
            assert!(at.w * lines > name.len() as f32 * size * 0.45, "{rot} {plot:?}: {at:?} at {size}");
        }
    }
}

#[test]
fn a_chart_whose_turned_names_have_no_room_at_its_side_is_not_drawn_wrong() {
    // One word can't be broken, and the file says how it is turned.
    let name = "Kindergottesdienstvorbereitungsgruppenleiterinnenversammlung";
    let (slide, check) = turned_names(name, "-2700000", Some("0.05"));
    assert_eq!(check[0], "a chart couldn't come in", "{check:?}");
    assert!(!slide.objects.iter().any(|o| o.name.starts_with("Chart")));
    // Where the file leaves it open they stand upright.
    let (slide, check) = turned_names(name, "", Some("0.05"));
    assert!(check.is_empty(), "{check:?}");
    assert!(slide.objects.iter().filter(|o| o.name.starts_with("Chart, axis, Kind")).all(|o| o.rotation == -90.0));
}

/// Shadows that stay, words down a side, words that don't break and a fill from behind are known
/// by their object's place, and a chart's objects come after those already on the slide.
#[test]
fn shapes_drawn_on_a_chart_in_a_mirrored_group_look_as_they_do_beside_one() {
    const RED: &str = "<a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill>";
    let cast = "<a:effectLst><a:outerShdw dist=\"25400\" dir=\"2700000\" rotWithShape=\"0\"><a:srgbClr val=\"000000\"/></a:outerShdw></a:effectLst>";
    let place = xfrm(4_500_000, 2_500_000, 2_000_000, 1_000_000);
    let look = |more: &str| format!("{place}<a:prstGeom prst=\"rect\"/>{more}");
    let said = |words: &str| format!("<a:p><a:r><a:t>{words}</a:t></a:r></a:p>");
    let long = "Everybody who gave something for the new hall this year, with thanks";
    let shapes = [
        text_shape("Turning", "", &look(&format!("{RED}{}", cast.replace(" rotWithShape=\"0\"", ""))), "<a:p/>"),
        text_shape("Staying", "", &look(&format!("{RED}{cast}")), "<a:p/>"),
        text_shape("Down", "", &look(&format!("{RED}{cast}")), &said("Down"))
            .replace("<a:bodyPr/>", "<a:bodyPr vert=\"vert\"/>"),
        text_shape("Long", "", &look(""), &said(long)).replace("<a:bodyPr/>", "<a:bodyPr wrap=\"none\"/>"),
        text_shape("Behind", "", &look(""), "<a:p/>").replace("<p:sp>", "<p:sp useBgFill=\"1\">"),
    ];
    let whole = "x=\"0\" y=\"0\"/><a:ext cx=\"9144000\" cy=\"5143500\"/>";
    let in_group = |inside: &str| {
        let before = text_shape("Before", "", &format!("{}{RED}", xfrm(0, 0, 100_000, 100_000)), "<a:p/>");
        format!(
            "{before}<p:grpSp><p:nvGrpSpPr/><p:grpSpPr><a:xfrm flipH=\"1\"><a:off {whole}<a:chOff x=\"0\" y=\"0\"/>\
             <a:chExt cx=\"9144000\" cy=\"5143500\"/></a:xfrm></p:grpSpPr>{inside}</p:grpSp>"
        )
    };
    let behind = "<p:bg><p:bgPr><a:gradFill><a:gsLst><a:gs pos=\"0\"><a:srgbClr val=\"000000\"/></a:gs><a:gs pos=\"100000\"><a:srgbClr val=\"C80000\"/></a:gs></a:gsLst><a:lin ang=\"5400000\"/></a:gradFill><a:effectLst/></p:bgPr></p:bg>";
    let of = |inside: &str, parts: Vec<(String, Vec<u8>)>| {
        let shapes = slide("", behind, &in_group(inside));
        let deck = frame(&[(String::new(), shapes, vec![("rId9", "chart", "../charts/chart1.xml")])], parts);
        read(&deck, "Deck.pptx", 9, &mut numbered_saver(), &on).unwrap().slides.remove(0)
    };
    let chart = space("", &(bars("clustered", &series(0, "Us", &["a"], &["1"], "")) + CATEGORY_AXIS + VALUE_AXIS), "")
        .replace("</c:chartSpace>", "<c:userShapes r:id=\"rId1\"/></c:chartSpace>");
    let anchors: String = shapes
        .iter()
        .map(|shape| format!("<d:relSizeAnchor><d:from><d:x>0.5</d:x><d:y>0.5</d:y></d:from><d:to><d:x>0.75</d:x><d:y>0.75</d:y></d:to>{shape}</d:relSizeAnchor>"))
        .collect();
    let upon = format!(
        "<c:userShapes xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" {NS} xmlns:d=\"d\">{anchors}</c:userShapes>"
    );
    let on_chart = of(
        &graphic("rId9"),
        vec![
            part("ppt/charts/chart1.xml", &chart),
            rels("ppt/charts/chart1.xml", &[("rId1", "chartUserShapes", "../drawings/drawing1.xml")]),
            part("ppt/drawings/drawing1.xml", &upon),
        ],
    );
    let beside = of(&shapes.concat(), Vec::new());
    assert!(named(&on_chart, "Chart, Us, a").len() == 1);
    let get = |slide: &Slide, name: &str| slide.objects.iter().rfind(|o| o.name == name).cloned().expect(name);
    let all = |slide: &Slide| -> Vec<Object> {
        let of_shape = |o: &&Object| ["Turning", "Staying", "Down", "Long", "Behind"].contains(&o.name.as_str());
        slide.objects.iter().filter(of_shape).cloned().collect()
    };
    // (Words down a side in a box are two objects.)
    let (all_on, all_by) = (all(&on_chart), all(&beside));
    assert_eq!((all_on.len(), all_by.len()), (6, 6));
    for (on, by) in all_on.into_iter().zip(all_by) {
        let name = on.name.clone();
        assert_eq!(name, by.name);
        assert_eq!((on.rotation, on.flip_h, on.flip_v), (by.rotation, by.flip_h, by.flip_v), "{name}");
        assert_eq!(on.shadow.map(|s| s.angle.round()), by.shadow.map(|s| s.angle.round()), "{name}");
        assert_eq!((on.fill, on.gradient.map(|g| g.to)), (by.fill, by.gradient.map(|g| g.to)), "{name}");
        let (on, by) = (on.frame.unwrap(), by.frame.unwrap());
        assert!(close(on.x, by.x) && close(on.y, by.y) && close(on.w, by.w), "{name}: {on:?} {by:?}");
    }
    // And that is no accident: each of them needs what is known of it.
    let angle = |name| get(&on_chart, name).shadow.unwrap().angle.round();
    assert_ne!(angle("Turning"), angle("Staying"));
    assert_eq!(get(&on_chart, "Down").rotation, 90.0);
    assert!(get(&on_chart, "Long").frame.unwrap().w > 500.0);
    assert!(get(&on_chart, "Behind").gradient.is_some());
}

// ---- a value is never shown as another ------------------------------------------------------

fn numbered(name: &str, values: &[&str], code: &str) -> String {
    format!(
        "<c:{name}><c:numRef><c:numCache><c:formatCode>{code}</c:formatCode>{}</c:numCache></c:numRef></c:{name}>",
        points(values)
    )
}

fn has(slide: &Slide, words: &str) -> bool {
    words_on(slide).contains(&words)
}

const VALUES: &str = "<c:dLbls><c:showVal val=\"1\"/></c:dLbls>";

fn columns(all: &str, category: &str, value: &str) -> (Slide, Vec<String>) {
    drawn(&space("", &(bars("clustered", all) + category + value), LEGEND))
}

#[test]
fn an_axis_that_counts_in_thousands_says_its_numbers_in_them() {
    let one = series(0, "Giving", &["a", "b"], &["12000", "30000"], VALUES);
    let axis = |units: &str| VALUE_AXIS.replace("</c:valAx>", &format!("<c:dispUnits>{units}</c:dispUnits></c:valAx>"));
    let (slide, check) = columns(
        &one,
        CATEGORY_AXIS,
        &axis("<c:builtInUnit val=\"thousands\"/><c:dispUnitsLbl><c:layout/></c:dispUnitsLbl>"),
    );
    assert!(check.is_empty(), "{check:?}");
    for word in ["Thousands", "12", "30", "0"] {
        assert!(has(&slide, word), "{word}: {:?}", words_on(&slide));
    }
    assert!(!words_on(&slide).iter().any(|word| word.contains("000")), "{:?}", words_on(&slide));
    let unit = slide.objects.iter().find(|o| words_of(o) == Some("Thousands")).unwrap();
    let first = named(&slide, "Chart, Giving, a")[0].1;
    assert!(unit.rotation == -90.0 && unit.frame.unwrap().x + unit.frame.unwrap().w / 2.0 < first.x);
    // Words of its own, counted like all others, and a unit of its own.
    let own = "<c:custUnit val=\"500\"/><c:dispUnitsLbl><c:tx><c:rich><a:p><a:r><a:t>Half thousands</a:t></a:r></a:p></c:rich></c:tx></c:dispUnitsLbl>";
    let (slide, check) = columns(&one, CATEGORY_AXIS, &axis(own));
    assert!(check.is_empty() && has(&slide, "Half thousands") && has(&slide, "24"), "{check:?} {:?}", words_on(&slide));
    // One with no words of its own says how many, and a chart of points counts so across too.
    let units = "<c:dispUnits><c:custUnit val=\"500\"/><c:dispUnitsLbl/></c:dispUnits></c:valAx>";
    let labels = "<c:dLbls><c:showVal val=\"1\"/><c:showCatName val=\"1\"/></c:dLbls>";
    let ser = format!(
        "{labels}{}{}",
        numbered("xVal", &["1000", "2000"], "General"),
        numbered("yVal", &["3", "7"], "General")
    );
    let (slide, check) = drawn(&space("", &scatter(&ser, &ACROSS.replace("</c:valAx>", units)), ""));
    assert!(check.is_empty(), "{check:?}");
    assert!(has(&slide, "x 500") && has(&slide, "4, 7") && !has(&slide, "2000"), "{:?}", words_on(&slide));
}

#[test]
fn shares_of_a_whole_below_zero_hang_under_it() {
    let names = ["a", "b"];
    let two = series(0, "In", &names, &["70", "50"], "") + &series(1, "Out", &names, &["-30", "50"], "");
    let (slide, _) = drawn(&space("", &(bars("percentStacked", &two) + CATEGORY_AXIS + VALUE_AXIS), ""));
    let at = |name: &str| named(&slide, name).first().expect("a bar").1;
    let (over, under, whole) = (at("Chart, In, a"), at("Chart, Out, a"), at("Chart, In, b").h + at("Chart, Out, b").h);
    assert!(close(under.y, over.y + over.h) && close(over.h, whole * 0.7) && close(under.h, whole * 0.3));
    assert!(words_on(&slide).iter().any(|word| word.starts_with('-') && word.ends_with('%')), "{:?}", words_on(&slide));
}

#[test]
fn a_chart_whose_numbers_were_not_kept_is_not_drawn_empty() {
    let kept_as = |n: usize| series(n, "Us", &["a", "b"], &["1", "2"], "");
    let kept = kept_as(0);
    let lost = |n: usize| {
        let one = series(n, "Lost", &["a", "b"], &["1", "2"], "");
        let (before, after) = one.split_once("<c:val>").unwrap();
        assert!(after.ends_with("</c:val></c:ser>"));
        format!("{before}<c:val><c:numRef><c:f>S!$B$2</c:f></c:numRef></c:val></c:ser>")
    };
    // Without one of them what stands on it would come down, and the shares would change.
    let third = series(2, "Third", &["a", "b"], &["1", "2"], "");
    for all in [lost(0), kept.clone() + &lost(1), kept.clone() + &lost(1) + &third] {
        for grouping in ["clustered", "stacked", "percentStacked"] {
            left_out(&space("", &(bars(grouping, &all) + CATEGORY_AXIS + VALUE_AXIS), LEGEND));
        }
        left_out(&space("", &line_plot(&all), LEGEND));
    }
    // One that was never filled in is as empty there.
    let empty = series(1, "Next year", &["a", "b"], &[], "");
    let (_, check) = columns(&(kept + &empty), CATEGORY_AXIS, VALUE_AXIS);
    assert!(check.is_empty(), "{check:?}");
    // One series' names are enough for all.
    let unnamed = kept_as(1).replace(
        &format!("<c:strCache>{}</c:strCache></c:strRef></c:cat>", points(&["a", "b"])),
        "</c:strRef></c:cat>",
    );
    let (slide, check) = columns(&(kept_as(0) + &unnamed), CATEGORY_AXIS, VALUE_AXIS);
    assert!(check.is_empty() && has(&slide, "a"), "{check:?}");
    // Names that weren't kept.
    let nameless =
        series(0, "Us", &["a"], &["1"], "").replace(&format!("<c:strCache>{}</c:strCache>", points(&["a"])), "");
    left_out(&space("", &(bars("clustered", &nameless) + CATEGORY_AXIS + VALUE_AXIS), LEGEND));
}

#[test]
fn ends_and_steps_that_make_no_sense_leave_a_chart_or_a_mark() {
    let one = series(0, "Us", &["a", "b"], &["-10", "-6"], "");
    let end = |scaling: &str, more: &str| {
        VALUE_AXIS
            .replace("<c:delete", &format!("<c:scaling>{scaling}</c:scaling><c:delete"))
            .replace("</c:valAx>", &format!("{more}</c:valAx>"))
    };
    columns(&one, CATEGORY_AXIS, &end("<c:max val=\"-5\"/>", "<c:majorUnit val=\"1000000000000\"/>"));
    let two = series(0, "Us", &["a"], &["1"], "") + &series(1, "Them", &["a"], &["1"], "");
    let shares = bars("percentStacked", &two) + CATEGORY_AXIS + &end("<c:min val=\"1.02\"/>", "");
    drawn(&space("", &shares, ""));
}

#[test]
fn the_names_are_those_of_the_first_series_that_has_them_all() {
    let two = series(1, "Second", &["c", "d"], &["3", "4"], "") + &series(0, "First", &["a", "b"], &["1", "2"], "");
    let (slide, check) = columns(&two, CATEGORY_AXIS, VALUE_AXIS);
    assert!(check.is_empty(), "{check:?}");
    assert!(has(&slide, "a") && has(&slide, "b") && !has(&slide, "c"), "{:?}", words_on(&slide));
    // Drawn in their order, whatever comes first in the file, each in the colour of its own number.
    let (first, second) = (named(&slide, "Chart, First, a")[0], named(&slide, "Chart, Second, a")[0]);
    assert!(first.1.x < second.1.x);
    let swapped =
        two.replace("<c:order val=\"1\"/>", "<c:order val=\"9\"/>").replace("<c:idx val=\"0\"/>", "<c:idx val=\"1\"/>");
    let swapped = swapped.replacen("<c:idx val=\"1\"/>", "<c:idx val=\"0\"/>", 1);
    let (slide, _) = columns(&swapped, CATEGORY_AXIS, VALUE_AXIS);
    assert_eq!(named(&slide, "Chart, Second, a")[0].2.fill, first.2.fill, "its colour goes by its index");
    assert!(named(&slide, "Chart, First, a")[0].1.x < named(&slide, "Chart, Second, a")[0].1.x);
}

fn scatter(ser: &str, first_axis: &str) -> String {
    format!(
        "<c:scatterChart><c:scatterStyle val=\"marker\"/><c:ser><c:idx val=\"0\"/><c:order val=\"0\"/><c:marker><c:symbol val=\"square\"/></c:marker>{ser}</c:ser>\
         <c:axId val=\"1\"/><c:axId val=\"2\"/></c:scatterChart>{first_axis}{VALUE_AXIS}"
    )
}

const ACROSS: &str = "<c:valAx><c:axId val=\"1\"/><c:axPos val=\"b\"/><c:crossAx val=\"2\"/></c:valAx>";

#[test]
fn the_labels_of_points_say_both_numbers() {
    let labels = "<c:dLbls><c:dLbl><c:idx val=\"0\"/><c:tx><c:rich><a:p><a:fld type=\"XVALUE\"><a:t>[X]</a:t></a:fld><a:r><a:t> to </a:t></a:r><a:fld type=\"YVALUE\"><a:t>[Y]</a:t></a:fld></a:p></c:rich></c:tx><c:showVal val=\"1\"/></c:dLbl><c:showVal val=\"1\"/><c:showCatName val=\"1\"/></c:dLbls>";
    let ser = format!("{labels}{}{}", numbered("xVal", &["10", "40"], "0.0"), numbered("yVal", &["3", "7"], "General"));
    let (slide, check) = drawn(&space("", &scatter(&ser, ACROSS), ""));
    assert!(check.is_empty(), "{check:?}");
    assert!(has(&slide, "10.0 to 3") && has(&slide, "40.0, 7"), "{:?}", words_on(&slide));
}

#[test]
fn points_without_numbers_across_count_from_one_on_any_axis() {
    let ser = numbered("yVal", &["5", "5", "5"], "General");
    let (slide, check) = drawn(&space("", &scatter(&ser, ACROSS), ""));
    assert!(check.is_empty(), "{check:?}");
    let marks = named(&slide, "Chart, Series 1");
    let gap = marks[1].1.x - marks[0].1.x;
    assert!(marks.len() == 3 && gap > 10.0 && close(marks[2].1.x - marks[1].1.x, gap));
    // With names on the axis, from the first of them.
    let with_bars = bars("clustered", &series(1, "Bars", &["a", "b", "c"], &["5", "5", "5"], ""));
    let plot = with_bars + &scatter(&ser, CATEGORY_AXIS);
    let (slide, check) = drawn(&space("", &plot, ""));
    assert!(check.is_empty(), "{check:?}");
    let (marks, bars) = (named(&slide, "Chart, Series 1"), named(&slide, "Chart, Bars, "));
    assert_eq!((marks.len(), bars.len()), (3, 3));
    for (mark, bar) in marks.iter().zip(&bars) {
        assert!(close(mark.1.x + mark.1.w / 2.0, bar.1.x + bar.1.w / 2.0), "{mark:?} {bar:?}");
    }
    // One with no place across would be missing.
    let some = format!("{}{}", numbered("xVal", &["1", "", "3"], "General"), numbered("yVal", &["5", "5", "5"], "0"));
    left_out(&space("", &scatter(&some, ACROSS), ""));
    // A row left empty in both isn't.
    let some = format!("{}{}", numbered("xVal", &["1", "", "3"], "General"), numbered("yVal", &["5", "", "5"], "0"));
    let (slide, check) = drawn(&space("", &scatter(&some, ACROSS), ""));
    assert_eq!((named(&slide, "Chart, Series 1").len(), check.len()), (2, 0), "{check:?}");
    let odd = format!("{}{}", numbered("xVal", &["one", "two"], "General"), numbered("yVal", &["5", "5"], "0"));
    left_out(&space("", &scatter(&odd, ACROSS), ""));
    // Places across that weren't kept would be anywhere.
    let lost = format!("<c:xVal><c:numRef><c:f>S!A1</c:f></c:numRef></c:xVal>{ser}");
    assert_eq!(drawn(&space("", &scatter(&lost, ACROSS), "")).1[0], "a chart couldn't come in");
}

#[test]
fn a_point_of_no_said_size_is_as_large_as_powerpoint_draws_it() {
    let ser = numbered("xVal", &["1", "2"], "General") + &numbered("yVal", &["5", "5"], "General");
    let plain = scatter(&ser, ACROSS);
    let square = "<c:marker><c:symbol val=\"square\"/></c:marker>";
    assert!(plain.contains(square));
    for (said, points) in [
        (String::new(), 7.0),
        (square.to_owned(), 7.0),
        (square.replace("</c:marker>", "<c:size val=\"10\"/></c:marker>"), 10.0),
    ] {
        let (slide, check) = drawn(&space("", &plain.replace(square, &said), LEGEND));
        assert!(check.is_empty(), "{check:?}");
        for start in ["Chart, Series 1", "Chart, legend, Series 1"] {
            let mark = named(&slide, start)[0].1;
            assert!(close(mark.w, points * 12_700.0 * 1920.0 / 9_144_000.0) && close(mark.w, mark.h), "{mark:?}");
        }
    }
}

#[test]
fn a_name_taken_out_of_the_legend_is_the_one_that_goes() {
    let names = ["a"];
    let three = series(0, "One", &names, &["1"], "")
        + &series(1, "Two", &names, &["1"], "")
        + &series(2, "Three", &names, &["1"], "");
    let legend = "<c:legend><c:legendPos val=\"r\"/><c:legendEntry><c:idx val=\"0\"/><c:delete val=\"1\"/></c:legendEntry></c:legend>";
    for grouping in ["clustered", "stacked"] {
        let (slide, check) = drawn(&space("", &(bars(grouping, &three) + CATEGORY_AXIS + VALUE_AXIS), legend));
        assert!(check.is_empty(), "{grouping}: {check:?}");
        assert!(
            !has(&slide, "One") && has(&slide, "Two") && has(&slide, "Three"),
            "{grouping}: {:?}",
            words_on(&slide)
        );
    }
}

#[test]
fn a_gap_in_stacked_lines_drawn_as_nothing_stays_on_the_line_under_it() {
    let names = ["a", "b", "c"];
    let circles = "<c:marker><c:symbol val=\"circle\"/></c:marker>";
    let two = series(0, "Under", &names, &["10", "10", "10"], circles)
        + &series(1, "Over", &names, &["10", "", "10"], circles);
    let chart = space("", &line_plot(&two).replace("standard", "stacked"), "");
    let chart = chart.replace("</c:chart>", "<c:dispBlanksAs val=\"zero\"/></c:chart>");
    let (slide, check) = drawn(&chart);
    assert!(check.is_empty(), "{check:?}");
    let middle = |name: &str| named(&slide, name)[0].1;
    let (under, over) = (middle("Chart, Under, b"), middle("Chart, Over, b"));
    assert!(close(under.y, over.y), "{under:?} {over:?}");
}

#[test]
fn a_date_axis_has_its_numbers_in_the_order_of_the_dates_and_as_far_apart() {
    let axis =
        |more: &str| CATEGORY_AXIS.replace("catAx", "dateAx").replace("</c:dateAx>", &format!("{more}</c:dateAx>"));
    let dated = |days: &[&str], values: &[&str]| {
        let one = series(0, "Us", &["x"], values, "<c:marker><c:symbol val=\"circle\"/></c:marker>");
        let (before, after) = one.split_once("<c:cat>").unwrap();
        let after = after.split_once("</c:cat>").unwrap().1;
        format!("{before}{}{after}", numbered("cat", days, "m/d/yyyy"))
    };
    let plot = |days: &[&str], values: &[&str], more: &str| {
        let line = line_plot(&dated(days, values)).replace(CATEGORY_AXIS, &axis(more));
        drawn(&space("", &line, ""))
    };
    // 1, 2 and 5 January 2025, the last of them first.
    let (slide, check) = plot(&["45662", "45658", "45659"], &["3", "1", "2"], "");
    assert!(check.is_empty(), "{check:?}");
    let at = |name: &str| named(&slide, name)[0].1;
    let (first, second, last) = (at("Chart, Us, 1/1/2025"), at("Chart, Us, 1/2/2025"), at("Chart, Us, 1/5/2025"));
    assert!(close(last.x - first.x, (second.x - first.x) * 4.0) && second.x > first.x, "{first:?} {second:?} {last:?}");
    assert!(has(&slide, "1/3/2025"), "a day with no number has its place: {:?}", words_on(&slide));
    // The line goes from the first to the last: every piece upwards.
    let lines: Vec<&Object> = slide
        .objects
        .iter()
        .filter(|o| o.name == "Chart, Us" && matches!(o.kind, ObjectKind::Shape { shape: Shape::RoundedRect, .. }))
        .collect();
    assert!(lines.len() == 2 && lines.iter().all(|line| line.rotation < 0.0));
    // In months the days don't matter, and years of days stay few words.
    let (slide, check) = plot(&["45658", "45716", "45717"], &["1", "2", "3"], "<c:baseTimeUnit val=\"months\"/>");
    assert!(check.is_empty(), "{check:?}");
    let marks = named(&slide, "Chart, Us, ");
    let gap = marks[1].1.x - marks[0].1.x;
    assert!(close(marks[2].1.x - marks[1].1.x, gap), "January, February, March");
    let (slide, check) = plot(&["36526", "45658", "45659"], &["1", "2", "3"], "<c:baseTimeUnit val=\"days\"/>");
    assert!(check.is_empty(), "{check:?}");
    let along = slide.objects.iter().filter(|o| o.name.starts_with("Chart, axis, ") && o.name.contains('/')).count();
    assert!((2..=12).contains(&along), "{along}");
    // With nothing said it counts in what the nearest two are apart: months, and years.
    for days in [["45658", "45689", "45717"], ["45658", "46023", "46388"]] {
        let (slide, check) = plot(&days, &["1", "2", "3"], "");
        assert!(check.is_empty(), "{check:?}");
        let marks = named(&slide, "Chart, Us, ");
        assert!(close(marks[2].1.x - marks[1].1.x, marks[1].1.x - marks[0].1.x), "{days:?}");
        assert_eq!(
            slide
                .objects
                .iter()
                .filter(|o| o.name.starts_with("Chart, axis, 1")
                    || o.name.starts_with("Chart, axis, 2")
                    || o.name.starts_with("Chart, axis, 3"))
                .filter(|o| o.name.contains('/'))
                .count(),
            3
        );
    }
    // But not when two would share a month.
    let (slide, _) = plot(&["45658", "45687"], &["1", "2"], "");
    let marks = named(&slide, "Chart, Us, ");
    assert!(marks[1].1.x > marks[0].1.x + 100.0, "1 and 30 January");
    // From where to where, and in what steps, as the file says; past its end nothing is drawn.
    let ends = "<c:baseTimeUnit val=\"days\"/><c:majorUnit val=\"2\"/><c:majorTimeUnit val=\"days\"/>";
    let line = line_plot(&dated(&["45658", "45660", "45670"], &["1", "2", "3"])).replace(
        CATEGORY_AXIS,
        &axis(ends)
            .replace("<c:delete", "<c:scaling><c:max val=\"45664\"/><c:min val=\"45656\"/></c:scaling><c:delete"),
    );
    let (slide, _) = drawn(&space("", &line, ""));
    for word in ["12/30/2024", "1/1/2025", "1/3/2025", "1/5/2025", "1/7/2025"] {
        assert!(has(&slide, word), "{word}: {:?}", words_on(&slide));
    }
    assert!(!has(&slide, "1/2/2025") && !has(&slide, "1/9/2025"));
    let markers = |slide: &Slide| named(slide, "Chart, Us, ").len();
    assert_eq!(markers(&slide), 2, "the third is past the end");
    for end in ["\"4e13\"", "\"3000000\""] {
        left_out(&space("", &line.replace("\"45664\"", end), ""));
    }
    // What is no date has no place.
    for days in [["-5", "45658"], ["", "45658"], ["soon", "45658"]] {
        left_out(&space("", &line_plot(&dated(&days, &["1", "2"])).replace(CATEGORY_AXIS, &axis("")), ""));
    }
    // Rows left empty at the end of the sheet need none.
    for blanks in ["gap", "zero"] {
        let line = line_plot(&dated(&["45658", "45659", "", ""], &["1", "2", "", ""]));
        let line = space("", &line.replace(CATEGORY_AXIS, &axis("")), "");
        let line = line.replace("</c:chart>", &format!("<c:dispBlanksAs val=\"{blanks}\"/></c:chart>"));
        let (slide, check) = drawn(&line);
        assert_eq!((markers(&slide), check.len()), (2, 0), "{check:?}");
        assert!(slide.objects.iter().all(|o| o.frame.is_none_or(|at| at.x.is_finite() && at.w.is_finite())));
    }
}

#[test]
fn bars_on_dates_stand_at_their_dates_and_the_year_1904_counts() {
    let axis = CATEGORY_AXIS.replace("catAx", "dateAx");
    let one = series(0, "Us", &["x"], &["1", "2"], "");
    let (before, after) = one.split_once("<c:cat>").unwrap();
    let one = format!(
        "{before}{}{}",
        numbered("cat", &["44196", "44199"], "m/d/yyyy"),
        after.split_once("</c:cat>").unwrap().1
    );
    let chart = space("", &(bars("clustered", &one) + &axis + VALUE_AXIS), "");
    let chart = chart.replacen("<c:chart>", "<c:date1904 val=\"1\"/><c:chart>", 1);
    let (slide, check) = drawn(&chart);
    assert!(check.is_empty(), "{check:?}");
    let all = named(&slide, "Chart, Us, ");
    assert_eq!(all.iter().map(|(name, ..)| *name).collect::<Vec<_>>(), ["Chart, Us, 1/1/2025", "Chart, Us, 1/4/2025"]);
    // Four days, each with a bar and as much room as one between (a gap of 100).
    assert!(close(all[1].1.x - all[0].1.x, all[0].1.w * 6.0), "{all:?}");
    let word = slide.objects.iter().find(|o| words_of(o) == Some("1/4/2025")).unwrap().frame.unwrap();
    assert!(close(word.x + word.w / 2.0, all[1].1.x + all[1].1.w / 2.0));
}

#[test]
fn a_series_with_no_name_is_called_so_in_the_apps_language() {
    use crate::i18n::{Language, with_language};
    let nameless = series(1, "Us", &["a"], &["1"], "");
    let (before, after) = nameless.split_once("<c:tx>").unwrap();
    let nameless = format!("{before}{}", after.split_once("</c:tx>").unwrap().1);
    let plot = bars("clustered", &nameless) + CATEGORY_AXIS + VALUE_AXIS;
    for (language, name) in [(Language::English, "Series 2"), (Language::German, "Reihe 2")] {
        let (slide, _) = with_language(language, || drawn(&space("", &plot, LEGEND)));
        assert!(has(&slide, name), "{:?}", words_on(&slide));
    }
}

#[test]
fn dashed_lines_keep_their_dashes() {
    let dash = |name: &str| {
        format!(
            "<c:spPr><a:ln w=\"28575\"><a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill><a:prstDash val=\"{name}\"/></a:ln></c:spPr>"
        )
    };
    let one = series(0, "Goal", &["a", "b", "c"], &["1", "3", "2"], &dash("dash"));
    let grid = format!("<c:majorGridlines>{}</c:majorGridlines>", dash("sysDot"));
    let chart =
        space("", &line_plot(&one).replace("<c:majorGridlines/>", &grid), "").replace("<c:marker val=\"1\"/>", "");
    let (slide, check) = drawn(&chart);
    assert!(check.is_empty(), "{check:?}");
    let line = named(&slide, "Chart, Goal");
    let outline = line[0].2.outline.as_ref().expect("an outline");
    assert_eq!((line.len(), outline.paths()[0].steps.len()), (1, 3), "one line, round its corner");
    assert_eq!(outline.look().unwrap().dashes, [4.0, 3.0]);
    assert_eq!(line[0].2.stroke.unwrap().color, Rgba::rgb(255, 0, 0));
    let lines = named(&slide, "Chart grid line");
    assert!(
        lines
            .iter()
            .all(|(.., o)| o.outline.as_ref().is_some_and(|o| o.look().is_some_and(|look| look.dashes == [1.0, 1.0])))
    );
    assert!(lines.iter().all(|(_, at, o)| at.h == 0.0 && o.rotation == 0.0));
    // The way to the last but one has a look of its own, as what is only expected often has.
    let expected = format!("<c:dPt><c:idx val=\"2\"/>{}</c:dPt>", dash("dash"));
    for smooth in ["", "<c:smooth val=\"1\"/>"] {
        let one = series(0, "Goal", &["a", "b", "c", "d"], &["1", "3", "2", "2"], &(expected.clone() + smooth));
        let (slide, check) = drawn(&space("", &line_plot(&one), "").replace("<c:marker val=\"1\"/>", ""));
        assert!(check.is_empty(), "{check:?}");
        let line = named(&slide, "Chart, Goal");
        assert_eq!(line.iter().filter(|(.., o)| o.outline.is_some()).count(), 1);
        assert!(line.len() > 2, "the way before it and the one after are plain");
    }
}

#[test]
fn dashed_edges_count_towards_the_most_steps_a_slide_may_have() {
    let edge = "<c:spPr><a:ln w=\"12700\"><a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill><a:prstDash val=\"dash\"/></a:ln></c:spPr>";
    let few = columns(&series(0, "Us", &["a"], &["1"], edge), CATEGORY_AXIS, VALUE_AXIS).0;
    let bar = named(&few, "Chart, Us, a")[0].2;
    assert_eq!(bar.outline.as_ref().unwrap().look().unwrap().dashes, [4.0, 3.0]);
    let many = bars("clustered", &series(0, "Us", &["a"], &vec!["1"; 500], edge)) + CATEGORY_AXIS + VALUE_AXIS;
    let many = space("", &many, "");
    let of = |frames: usize| read_counted(&chart_deck(frames, vec![part("ppt/charts/chart1.xml", &many)]), MOST, &on);
    let (one, two) = (of(1), of(2));
    assert!(one.0.unwrap().check.is_empty() && one.1.steps >= 500 * 8, "{:?}", one.1);
    let read = two.0.unwrap();
    assert!(read.check[0].1.contains(&"a chart couldn't come in".to_owned()), "{:?}", read.check);
    assert_eq!(two.1.steps, one.1.steps);
}

#[test]
fn labels_that_would_read_as_one_number_are_made_smaller_or_said() {
    let of = |value: &str, of: usize| {
        let names: Vec<String> = (0..of).map(|n| format!("n{n}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let (slide, check) = columns(&series(0, "Us", &names, &vec![value; of], VALUES), CATEGORY_AXIS, VALUE_AXIS);
        let sizes: Vec<f32> = slide
            .objects
            .iter()
            .filter(|o| o.name.starts_with("Chart, label"))
            .map(|o| text_of(o).1.size.unwrap())
            .collect();
        assert_eq!(sizes.len(), of);
        // In one line there is as much room between two numbers as between two words.
        let places: Vec<SlideRect> =
            slide.objects.iter().filter(|o| o.name.starts_with("Chart, label")).map(|o| o.frame.unwrap()).collect();
        assert_eq!(places.len(), of);
        for (two, size) in places.windows(2).zip(&sizes).filter(|_| check.is_empty()) {
            let words = ((two[0].w + two[1].w) / 2.0 - size * 0.5) / 1.1;
            let gap = (two[1].x + two[1].w / 2.0) - (two[0].x + two[0].w / 2.0) - words;
            assert!(gap > size * 0.25, "{of}: {gap} beside {size}");
        }
        assert!(sizes.iter().all(|size| *size == sizes[0]), "all as large");
        (sizes.into_iter().fold(f32::INFINITY, f32::min), check)
    };
    let many = |count: usize| of("12345", count);
    let (large, check) = many(8);
    assert!(check.is_empty(), "{check:?}");
    let (small, check) = many(22);
    assert!(small < large && check.is_empty(), "{small} {large} {check:?}");
    assert_eq!(many(60).1, ["numbers in a chart run into each other"]);
    for value in ["123", "1234", "12345", "123456"] {
        for count in 9..32 {
            of(value, count);
        }
    }
}

#[test]
fn an_axis_the_other_way_round_starts_at_the_other_end() {
    let one = series(0, "Us", &["a", "b", "c"], &["1", "2", "4"], "");
    let round =
        |axis: &str| axis.replace("<c:delete", "<c:scaling><c:orientation val=\"maxMin\"/></c:scaling><c:delete");
    let (plain, _) = columns(&one, CATEGORY_AXIS, VALUE_AXIS);
    let (slide, check) = columns(&one, &round(CATEGORY_AXIS), VALUE_AXIS);
    assert!(check.is_empty(), "{check:?}");
    let all = named(&slide, "Chart, Us, ");
    assert!(all[0].1.x > all[1].1.x && all[1].1.x > all[2].1.x && all[2].1.h > all[1].1.h);
    let word = |slide: &Slide, word: &str| {
        let at = slide.objects.iter().find(|o| words_of(o) == Some(word)).unwrap().frame.unwrap();
        (at.x + at.w / 2.0, at.y + at.h / 2.0)
    };
    assert!(close(word(&slide, "a").0, all[0].1.x + all[0].1.w / 2.0), "each over its name");
    let (slide, _) = columns(&one, CATEGORY_AXIS, &round(VALUE_AXIS));
    let (hanging, standing) = (named(&slide, "Chart, Us, "), named(&plain, "Chart, Us, "));
    assert!(close(hanging[0].1.y, hanging[2].1.y) && hanging[2].1.h > hanging[0].1.h, "from the top down");
    assert!(close(standing[0].1.y + standing[0].1.h, standing[2].1.y + standing[2].1.h));
    assert!(word(&slide, "0").1 < word(&slide, "4").1);
}

#[test]
fn an_axis_in_powers_of_ten_has_equal_steps_between_them() {
    let one = series(0, "Us", &["a", "b", "c"], &["10", "100", "1000"], "");
    let axis = VALUE_AXIS.replace("<c:delete", "<c:scaling><c:logBase val=\"10\"/></c:scaling><c:delete");
    let (slide, check) = columns(&one, CATEGORY_AXIS, &axis);
    assert!(check.is_empty(), "{check:?}");
    let all = named(&slide, "Chart, Us, ");
    assert!(close(all[1].1.h - all[0].1.h, all[2].1.h - all[1].1.h) && all[1].1.h > all[0].1.h + 5.0, "{all:?}");
    assert!(
        has(&slide, "1") && has(&slide, "10") && has(&slide, "100") && !has(&slide, "200"),
        "{:?}",
        words_on(&slide)
    );
}

#[test]
fn bars_stand_on_the_axis_where_it_crosses() {
    let one = series(0, "Us", &["a", "b"], &["2", "8"], "");
    let axis = CATEGORY_AXIS.replace("</c:catAx>", "<c:crossesAt val=\"5\"/></c:catAx>");
    let (slide, check) = columns(&one, &axis, VALUE_AXIS);
    assert!(check.is_empty(), "{check:?}");
    let all = named(&slide, "Chart, Us, ");
    assert!(close(all[0].1.y, all[1].1.y + all[1].1.h) && close(all[0].1.h, all[1].1.h), "3 under 5 and 3 over it");
}

#[test]
fn a_line_past_the_end_of_an_axis_is_cut_off_there() {
    let one = series(0, "Us", &["a", "b", "c"], &["2", "20", "2"], "");
    let axis = "<c:scaling><c:max val=\"10\"/><c:min val=\"0\"/></c:scaling><c:delete";
    let chart = space("", &line_plot(&one).replace(VALUE_AXIS, &VALUE_AXIS.replace("<c:delete", axis)), "");
    let (slide, check) = drawn(&chart.replace("<c:marker val=\"1\"/>", ""));
    assert!(check.is_empty(), "{check:?}");
    let top = named(&slide, "Chart grid line").iter().map(|(_, at, _)| at.y).fold(f32::INFINITY, f32::min);
    let lines = named(&slide, "Chart, Us");
    assert_eq!(lines.len(), 2);
    for (_, at, object) in lines {
        let up = (at.w - at.h) / 2.0 * object.rotation.to_radians().sin().abs();
        let highest = at.y + at.h / 2.0 - up;
        assert!((highest - top).abs() < 3.0, "{highest} {top}");
    }
}

#[test]
fn a_chart_that_can_not_all_be_drawn_is_taken_as_its_picture() {
    let picture = "<p:pic><p:nvPicPr><p:cNvPr id=\"6\" name=\"Kept\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId3\"/></p:blipFill>\
        <p:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"100\" cy=\"100\"/></a:xfrm></p:spPr></p:pic>";
    let shapes = format!(
        "<mc:AlternateContent><mc:Choice Requires=\"c14\">{}</mc:Choice><mc:Fallback>{picture}</mc:Fallback></mc:AlternateContent>",
        graphic("rId9")
    );
    let trend = "<c:trendline><c:trendlineType val=\"linear\"/></c:trendline>";
    let one = |more: &str| bars("clustered", &series(0, "Us", &["a", "b"], &["1", "2"], more));
    let lines = one("").replace("<c:gapWidth", "<c:serLines/><c:gapWidth");
    let table = "<c:dTable><c:showKeys val=\"1\"/></c:dTable>";
    // Numbers at bars that run into each other are easier to read in the picture.
    let names: Vec<String> = (0..60).map(|n| format!("n{n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let crowded = bars("clustered", &series(0, "Us", &names, &["12345"; 60], VALUES));
    for (plot, more) in [(one(trend), ""), (lines, ""), (one(""), table), (crowded, "")] {
        let chart = space("", &(plot + CATEGORY_AXIS + VALUE_AXIS + more), "");
        let links = vec![("rId9", "chart", "../charts/chart1.xml"), ("rId3", "image", "../media/a.png")];
        let parts = vec![part("ppt/charts/chart1.xml", &chart), ("ppt/media/a.png".to_owned(), picture_bytes())];
        let deck = frame(&[(String::new(), slide("", "", &shapes), links)], parts);
        let read = read(&deck, "Deck.pptx", 9, &mut numbered_saver(), &on).unwrap();
        assert_eq!(read.check, [(1, vec!["a chart came in as its picture".to_owned()])]);
        assert!(read.slides[0].objects.iter().any(|o| matches!(o.kind, ObjectKind::Image { .. })));
        assert!(!read.slides[0].objects.iter().any(|o| o.name.starts_with("Chart")));
        // Without a picture there is nothing of it: never a part.
        if !chart.contains("12345") {
            left_out(&chart);
        }
    }
}

#[test]
fn a_number_that_can_not_be_read_leaves_the_chart_out_and_an_error_in_bars_a_gap() {
    let plot = |bar: bool, value: &str| {
        let two = series(0, "Us", &["a", "b", "c"], &["1", value, "3"], "")
            + &series(1, "Them", &["a", "b", "c"], &["2", "2", "2"], "");
        let bars = bars("stacked", &two) + CATEGORY_AXIS + VALUE_AXIS;
        space("", &if bar { bars } else { line_plot(&two) }, "")
    };
    for value in ["1,5", "abc", "NaN", "inf", "1e100"] {
        left_out(&plot(true, value));
        left_out(&plot(false, value));
    }
    for value in ["#N/A", "#DIV/0!"] {
        let (slide, check) = drawn(&plot(true, value));
        assert!(check.is_empty(), "{check:?}");
        assert_eq!((named(&slide, "Chart, Us, ").len(), named(&slide, "Chart, Them, ").len()), (2, 3));
        // Whether a line goes on past it can't be known.
        left_out(&plot(false, value));
        let ser = numbered("xVal", &["1", "2"], "0") + &numbered("yVal", &["5", value], "0");
        left_out(&space("", &scatter(&ser, ACROSS), ""));
    }
    // An empty cell is no fault.
    for bar in [true, false] {
        assert!(drawn(&plot(bar, " ")).1.is_empty());
    }
}

#[test]
fn a_gap_drawn_as_nothing_is_on_the_axis() {
    let circles = "<c:marker><c:symbol val=\"circle\"/></c:marker>";
    let one = series(0, "Us", &["a", "b", "c"], &["90", "", "100"], circles);
    let chart = space("", &line_plot(&one), "").replace("</c:chart>", "<c:dispBlanksAs val=\"zero\"/></c:chart>");
    let (slide, check) = drawn(&chart);
    assert!(check.is_empty() && has(&slide, "0"), "{check:?} {:?}", words_on(&slide));
    let at = |name: &str| {
        let at = named(&slide, name)[0].1;
        at.y + at.h / 2.0
    };
    let nothing = slide.objects.iter().find(|o| words_of(o) == Some("0")).unwrap().frame.unwrap();
    assert!((at("Chart, Us, b") - nothing.y - nothing.h / 2.0).abs() < 2.0);
    let (high, low) = (at("Chart, Us, b") - at("Chart, Us, c"), at("Chart, Us, b") - at("Chart, Us, a"));
    assert!((low / high - 0.9).abs() < 0.01, "{low} {high}");
}

#[test]
fn a_label_linked_to_a_cell_says_what_the_cell_does() {
    let plot = |tx: &str| {
        let labels = format!(
            "<c:dLbls><c:dLbl><c:idx val=\"1\"/><c:tx>{tx}</c:tx><c:showVal val=\"1\"/></c:dLbl><c:showVal val=\"1\"/></c:dLbls>"
        );
        let one = series(0, "Us", &["a", "b"], &["512", "731"], &labels);
        space("", &(bars("clustered", &one) + CATEGORY_AXIS + VALUE_AXIS), "")
    };
    let (slide, check) = drawn(&plot(&format!(
        "<c:strRef><c:f>S!$C$2</c:f><c:strCache>{}</c:strCache></c:strRef>",
        points(&["Goal reached"])
    )));
    assert!(check.is_empty(), "{check:?}");
    assert!(has(&slide, "Goal reached") && has(&slide, "512") && !has(&slide, "731"), "{:?}", words_on(&slide));
    // Its words weren't kept, or only what stands for them.
    left_out(&plot("<c:strRef><c:f>S!$C$2</c:f></c:strRef>"));
    left_out(&plot("<c:rich><a:p><a:fld type=\"CELLREF\"><a:t>[CELLREF]</a:t></a:fld></a:p></c:rich>"));
}

#[test]
fn a_label_typed_for_a_number_that_is_gone_is_not_missed() {
    let typed = "<c:rich><a:p><a:r><a:t>Goal reached</a:t></a:r></a:p></c:rich>";
    let of_cell = "<c:strRef><c:f>S!$C$2</c:f></c:strRef>";
    let label = |at: usize, tx: &str| {
        format!("<c:dLbls><c:dLbl><c:idx val=\"{at}\"/><c:tx>{tx}</c:tx><c:showVal val=\"1\"/></c:dLbl></c:dLbls>")
    };
    let ends = "<c:scaling><c:max val=\"50\"/><c:min val=\"0\"/></c:scaling><c:delete";
    let to_fifty = VALUE_AXIS.replace("<c:delete", ends);
    // Past the end of the list, for a cell left empty, and over the end of the axis.
    for tx in [typed, of_cell] {
        for (at, values, axis) in
            [(5, ["1", "2", "3"], VALUE_AXIS), (1, ["1", "", "3"], VALUE_AXIS), (1, ["1", "90", "3"], &to_fifty)]
        {
            let one = series(0, "Us", &["a", "b", "c"], &values, &label(at, tx));
            let (slide, check) = drawn(&space("", &line_plot(&one).replace(VALUE_AXIS, axis), ""));
            assert!(check.is_empty(), "{at} {values:?}: {check:?}");
            assert!(has(&slide, "a") && !has(&slide, "Goal reached"), "{:?}", words_on(&slide));
        }
    }
    let three = series(0, "Us", &["a", "b", "c"], &["1", "2", "3"], &label(5, typed));
    let (slide, check) = columns(&three, CATEGORY_AXIS, VALUE_AXIS);
    assert!(check.is_empty() && named(&slide, "Chart, Us, ").len() == 3, "{check:?}");
}

#[test]
fn an_axis_starts_where_the_file_says_even_above_all_the_numbers() {
    let one = series(0, "Us", &["a", "b"], &["60", "90"], "");
    let axis = |ends: &str| VALUE_AXIS.replace("<c:delete", &format!("<c:scaling>{ends}</c:scaling><c:delete"));
    let (slide, check) = columns(&one, CATEGORY_AXIS, &axis("<c:max val=\"200\"/><c:min val=\"100\"/>"));
    assert!(check.is_empty(), "{check:?}");
    assert!(has(&slide, "100") && has(&slide, "200") && !has(&slide, "0"), "{:?}", words_on(&slide));
    assert!(named(&slide, "Chart, Us, ").is_empty(), "both are under it");
    // Where it would end isn't said.
    left_out(&space("", &(bars("clustered", &one) + CATEGORY_AXIS + &axis("<c:min val=\"100\"/>")), ""));
    // Nor are ends and powers that can't be read passed over.
    for end in ["<c:max val=\"40000000000000\"/>", "<c:min val=\"low\"/>", "<c:logBase val=\"1e13\"/>"] {
        left_out(&space("", &(bars("clustered", &one) + CATEGORY_AXIS + &axis(end)), ""));
    }
    // Nothing has no place among powers of ten.
    let none = series(0, "Us", &["a", "b"], &["0", "90"], "");
    left_out(&space("", &(bars("clustered", &none) + CATEGORY_AXIS + &axis("<c:logBase val=\"10\"/>")), ""));
}

#[test]
fn an_empty_title_over_a_series_with_no_name_says_so() {
    let nameless = |name: &str| {
        let one = series(0, "Us", &["a"], &["1"], "");
        let (before, after) = one.split_once("<c:tx>").unwrap();
        let after = after.split_once("</c:tx>").unwrap().1;
        let plot = bars("clustered", &(before.to_owned() + name + after)) + CATEGORY_AXIS + VALUE_AXIS;
        drawn(&space("<c:title/><c:autoTitleDeleted val=\"0\"/>", &plot, ""))
    };
    let (slide, check) = nameless("");
    assert!(check.is_empty() && has(&slide, "Chart Title"), "{check:?} {:?}", words_on(&slide));
    let (slide, _) = nameless("<c:tx><c:v>Giving</c:v></c:tx>");
    assert!(has(&slide, "Giving") && !has(&slide, "Chart Title"));
}

#[test]
fn an_axis_crosses_through_a_name_where_they_run_from_end_to_end() {
    let one = series(0, "Us", &["a", "b", "c"], &["1", "2", "3"], "");
    let axis = VALUE_AXIS
        .replace("\"between\"", "\"midCat\"")
        .replace("<c:crossBetween", "<c:crossesAt val=\"2\"/><c:crossBetween");
    let (slide, check) = drawn(&space("", &line_plot(&one).replace(VALUE_AXIS, &axis), ""));
    assert!(check.is_empty(), "{check:?}");
    let upright = named(&slide, "Chart axis")
        .into_iter()
        .find(|(name, at, o)| *name == "Chart axis" && (at.h > at.w || o.rotation.abs() > 45.0));
    let (_, axis, _) = upright.unwrap();
    let b = slide.objects.iter().find(|o| words_of(o) == Some("b")).unwrap().frame.unwrap();
    assert!((axis.x + axis.w / 2.0 - b.x - b.w / 2.0).abs() < 2.0, "{axis:?} {b:?}");
}

#[test]
fn a_label_outside_a_bar_is_outside_where_the_axis_crosses_too() {
    let one = series(0, "Us", &["a", "b"], &["30", "80"], VALUES);
    let axis = CATEGORY_AXIS.replace("</c:catAx>", "<c:crossesAt val=\"50\"/></c:catAx>");
    let (slide, check) = columns(&one, &axis, VALUE_AXIS);
    assert!(check.is_empty(), "{check:?}");
    let label = |name: &str| {
        slide.objects.iter().find(|o| o.name == format!("Chart, label, Us, {name}")).unwrap().frame.unwrap()
    };
    let (low, high) = (named(&slide, "Chart, Us, a")[0].1, named(&slide, "Chart, Us, b")[0].1);
    assert!(label("a").y >= low.y + low.h - 0.5, "{:?} {low:?}", label("a"));
    assert!(label("b").y + label("b").h <= high.y + 0.5);
}

#[test]
fn a_chart_linked_to_a_spreadsheet_elsewhere_is_drawn_from_what_the_file_keeps() {
    let one = bars("clustered", &series(0, "Us", &["a"], &["7"], "")) + CATEGORY_AXIS + VALUE_AXIS;
    let chart = space("", &one, "").replace("</c:chartSpace>", "<c:externalData r:id=\"rId1\"/></c:chartSpace>");
    let link = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" \
        Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/oleObject\" Target=\"file:///C:\\Giving.xlsx\" TargetMode=\"External\"/></Relationships>";
    let deck =
        chart_deck(1, vec![part("ppt/charts/chart1.xml", &chart), part("ppt/charts/_rels/chart1.xml.rels", link)]);
    let read = read(&deck, "Deck.pptx", 9, &mut numbered_saver(), &on).unwrap();
    assert!(read.check.is_empty() && named(&read.slides[0], "Chart, Us, a").len() == 1, "{:?}", read.check);
}

// ---- files made to do harm ---------------------------------------------------------------

#[test]
fn numbers_no_chart_has_make_no_work_and_no_harm() {
    let of = |cache: &str| {
        let one = series(0, "Us", &["a", "b"], &["1", "2"], "");
        let own = format!("<c:numCache>{}</c:numCache>", points(&["1", "2"]));
        assert!(one.contains(&own));
        space(
            "",
            &(bars("clustered", &one.replace(&own, &format!("<c:numCache>{cache}</c:numCache>")))
                + CATEGORY_AXIS
                + VALUE_AXIS),
            "",
        )
    };
    let pt = |at: &str, v: &str| format!("<c:pt idx=\"{at}\"><c:v>{v}</c:v></c:pt>");
    let count = |n: &str| format!("<c:ptCount val=\"{n}\"/>");
    // So many that they aren't drawn, or none at all.
    for cache in [
        count("1000000000") + &pt("0", "1"),
        count("18446744073709551616") + &pt("0", "1") + &pt("18446744073709551615", "1"),
        pt("4000000000", "1"),
        pt("18446744073709551615", "1"),
    ] {
        let (_, now) = read_counted(&deck_of(&of(&cache)), MOST, &on);
        assert!(now.objects < 100, "{cache}: {now:?}");
    }
    // At a place the list doesn't have, or none at all.
    for cache in [
        count("2") + &pt("4000000000", "1") + &pt("0", "3"),
        count("-5") + &pt("0", "7") + &pt("-1", "7") + &pt("0", "8"),
    ] {
        left_out(&of(&cache));
    }
    // Drawn, with nothing in it past the chart's own box.
    for cache in [
        count("2") + &pt("0", "1e99") + &pt("1", "-1e99"),
        count("2") + &pt("0", "0") + &pt("1", "0"),
        count("2") + &pt("0", "1e-320") + &pt("1", "1e-320"),
        count("-5") + &pt("0", "7") + &pt("0", "8"),
    ] {
        let (slide, check) = drawn(&of(&cache));
        assert!(slide.objects.len() > 5, "{cache}: {check:?}");
        for object in &slide.objects[1..] {
            let at = object.frame.unwrap();
            assert!([at.x, at.y, at.w, at.h].iter().all(|v| v.is_finite()), "{cache}: {at:?}");
            assert!(
                at.x > 0.0 && at.x + at.w < 1920.0 && at.y > 0.0 && at.y + at.h < 1080.0,
                "{cache}: {} {at:?}",
                object.name
            );
        }
    }
}

#[test]
fn a_chart_with_no_number_in_it_is_left_as_it_was() {
    for values in [vec![], vec!["", ""], vec!["NaN", "inf"], vec!["1e999", "-1e308"]] {
        let (slide, check) = columns(&series(0, "Us", &["a", "b"], &values, ""), CATEGORY_AXIS, VALUE_AXIS);
        assert_eq!((slide.objects.len(), check[0].as_str()), (1, "a chart couldn't come in"), "{values:?}");
    }
}

#[test]
fn thousands_of_series_or_of_things_beside_them_are_not_drawn() {
    let few = |plot: &str| {
        let (_, now) = read_counted(&deck_of(&space("", plot, "")), MOST, &on);
        assert!(now.objects <= 2 && now.runs <= 2 && now.text < 100_000, "{now:?}");
    };
    let one = series(0, "Us", &["a"], &["1"], "");
    few(&(bars("clustered", &one.repeat(2_000)) + CATEGORY_AXIS + VALUE_AXIS));
    few(&(bars("clustered", &one).repeat(2_000) + CATEGORY_AXIS + VALUE_AXIS));
    few(&(bars("clustered", &one) + &CATEGORY_AXIS.repeat(5_000) + VALUE_AXIS));
    // Each number is looked for among its series' own.
    let values: Vec<&str> = vec!["1"; 500];
    let beside = "<c:dPt/>".repeat(50_000);
    few(&(bars("clustered", &series(0, "Us", &["a"], &values, &beside)) + CATEGORY_AXIS + VALUE_AXIS));
}

#[test]
fn an_axis_asked_for_a_billion_steps_has_a_few() {
    for asked in ["<c:majorUnit val=\"0.000000001\"/>", "<c:majorUnit val=\"-1\"/>", "<c:majorUnit val=\"NaN\"/>"] {
        let axis = VALUE_AXIS.replace("<c:crossAx", &format!("{asked}<c:crossAx"));
        let one = series(0, "Us", &["a", "b"], &["1", "50"], "");
        let (slide, _) = drawn(&space("", &(bars("clustered", &one) + CATEGORY_AXIS + &axis), ""));
        assert!((8..60).contains(&slide.objects.len()), "{asked}: {}", slide.objects.len());
    }
    // An axis that can't be made as asked is none.
    for asked in [
        "<c:min val=\"40\"/><c:max val=\"20\"/>",
        "<c:logBase val=\"1.0000001\"/>",
        "<c:min val=\"1e90\"/><c:max val=\"-1e90\"/>",
        "<c:logBase val=\"2\"/><c:max val=\"1e90\"/>",
    ] {
        let axis = VALUE_AXIS.replace("<c:crossAx", &format!("<c:scaling>{asked}</c:scaling><c:crossAx"));
        let one = series(0, "Us", &["a", "b"], &["1", "50"], "");
        left_out(&space("", &(bars("clustered", &one) + CATEGORY_AXIS + &axis), ""));
    }
}

#[test]
fn letters_of_no_size_leave_everything_in_its_place() {
    for size in ["NaN", "inf", "-1e300", "1e300", "0"] {
        let look = format!("<a:pPr><a:defRPr sz=\"{size}\"/></a:pPr>");
        let words = format!("<c:txPr><a:bodyPr/><a:p>{look}</a:p></c:txPr>");
        let title = format!(
            "<c:title><c:tx><c:rich><a:p>{look}<a:r><a:rPr sz=\"{size}\"/><a:t>Giving</a:t></a:r></a:p></c:rich></c:tx></c:title>"
        );
        let labels = format!("<c:dLbls>{words}<c:showVal val=\"1\"/></c:dLbls>");
        let one = series(0, "Us", &["a", "b"], &["1", "2"], &labels);
        let axes = (CATEGORY_AXIS.to_owned() + VALUE_AXIS).replace("<c:crossAx", &format!("{words}<c:crossAx"));
        let legend = LEGEND.replace("</c:legend>", &format!("{words}</c:legend>"));
        let (slide, _) = drawn(&space(&title, &(bars("clustered", &one) + &axes), &legend));
        assert!(slide.objects.len() > 10, "{size}");
        for object in &slide.objects {
            let at = object.frame.unwrap();
            assert!([at.x, at.y, at.w, at.h].iter().all(|v| v.is_finite()), "{size}: {} {at:?}", object.name);
        }
    }
}

#[test]
fn a_chart_on_many_frames_is_counted_on_each() {
    let chart = space(
        "",
        &(bars("clustered", &series(0, "Us", &["a", "b"], &["1", "2"], "")) + CATEGORY_AXIS + VALUE_AXIS),
        "",
    );
    let of = |frames| chart_deck(frames, vec![part("ppt/charts/chart1.xml", &chart)]);
    let amounts = |frames| read_counted(&of(frames), MOST, &on).1;
    let (none, one, ten) = (amounts(0), amounts(1), amounts(10));
    assert!(one.bytes - none.bytes > chart.len());
    for amount in [|a: &Amounts| a.objects, |a: &Amounts| a.runs, |a: &Amounts| a.text] {
        assert_eq!(amount(&ten) - amount(&none), 10 * (amount(&one) - amount(&none)), "{none:?} {one:?} {ten:?}");
    }
    assert!(ten.bytes - none.bytes > 10 * chart.len());
    // Past what any deck holds, it is refused whole.
    let most = Amounts { objects: ten.objects - 1, ..MOST };
    assert!(read_counted(&of(10), most, &on).0.is_err());
    let most = Amounts { bytes: ten.bytes - 1, ..MOST };
    assert!(read_counted(&of(10), most, &on).0.is_err());
}

#[test]
fn a_chart_drawn_upon_with_itself_is_read_once() {
    let chart = space("", &(bars("clustered", &series(0, "Us", &["a"], &["1"], "")) + CATEGORY_AXIS + VALUE_AXIS), "")
        .replace("</c:chartSpace>", "<c:userShapes r:id=\"rId1\"/></c:chartSpace>");
    let words = text_shape("Note", "", &xfrm(0, 0, 100, 100), "<a:p><a:r><a:t>Typed on it</a:t></a:r></a:p>");
    let upon = format!(
        "<c:userShapes {C} {NS} xmlns:d=\"d\"><d:relSizeAnchor><d:from><d:x>0.5</d:x><d:y>0.5</d:y></d:from><d:to><d:x>0.75</d:x><d:y>0.75</d:y></d:to>{words}</d:relSizeAnchor>\
         <d:relSizeAnchor><d:from><d:x>0</d:x><d:y>0</d:y></d:from><d:to><d:x>1</d:x><d:y>1</d:y></d:to><p:grpSp><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"9\" cy=\"9\"/></a:xfrm></p:grpSpPr>{}</p:grpSp></d:relSizeAnchor></c:userShapes>",
        graphic("rId2")
    )
    .replacen("xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"", "", 1)
    .replacen("xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"", "", 1);
    let deck = chart_deck(
        1,
        vec![
            part("ppt/charts/chart1.xml", &chart),
            rels("ppt/charts/chart1.xml", &[("rId1", "chartUserShapes", "../drawings/drawing1.xml")]),
            part("ppt/drawings/drawing1.xml", &upon),
            rels("ppt/drawings/drawing1.xml", &[("rId2", "chart", "../charts/chart1.xml")]),
        ],
    );
    let read = read(&deck, "Deck.pptx", 9, &mut numbered_saver(), &on).unwrap();
    let slide = &read.slides[0];
    assert_eq!(named(slide, "Chart, Us, a").len(), 1);
    let note = slide.objects.iter().find(|o| words_of(o) == Some("Typed on it")).unwrap().frame.unwrap();
    // Half way over the chart, and a quarter of it wide.
    let unit = 1920.0 / 9_144_000.0;
    assert!(close(note.x, 4_500_000.0 * unit) && close(note.w, 2_000_000.0 * unit), "{note:?}");
}

#[test]
fn charts_past_what_a_deck_has_room_for_are_marked_and_the_deck_still_comes_in() {
    // As much to look through for each number as there may be: 600 bars of no height, each with a
    // look of its own.
    let own: String = (0..600).map(|n| format!("<c:dPt><c:idx val=\"{n}\"/></c:dPt>")).collect();
    let names: Vec<&str> = vec!["a"; 600];
    let costly = bars("clustered", &series(0, "Us", &names, &vec!["0"; 600], &own)) + CATEGORY_AXIS + VALUE_AXIS;
    let costly = space("", &costly, "");
    let of = |frames: usize| chart_deck(frames, vec![part("ppt/charts/chart1.xml", &costly)]);
    let (one, most) = (read_counted(&of(1), MOST, &on).1, 3);
    assert!(one.charts > 600 * 600, "{one:?}");
    let least = Amounts { charts: one.charts * most, ..MOST };
    let (read, now) = read_counted(&of(10), least, &on);
    let read = read.unwrap();
    assert!(read.check[0].1.contains(&"a chart couldn't come in".to_owned()), "{:?}", read.check);
    let drawn = |read: &Read| read.slides[0].objects.iter().filter(|o| o.name == "Chart axis").count();
    let all = drawn(&read_counted(&of(10), MOST, &on).0.unwrap());
    assert_eq!((drawn(&read), all), (2 * most, 20));
    // Past it they aren't even opened.
    assert!(now.charts < one.charts * (most + 1) + 1, "{now:?}");
}
