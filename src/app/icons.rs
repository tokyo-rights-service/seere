//! Menu and folder glyphs in 24-unit coordinates, painted at the current DPI.
use eframe::egui::{Color32, Rect, Stroke, StrokeKind, Ui, vec2};

pub(super) fn paint(ui: &Ui, rect: Rect, name: &str, color: Color32) {
    let p = ui.painter();
    let scale = rect.width().min(rect.height()) / 24.;
    let point = |x: i8, y: i8| rect.center() + vec2(x as f32 - 12., y as f32 - 12.) * scale;
    let stroke = Stroke::new(1.85 * scale, color);
    let line = |points: &[(i8, i8)]| {
        let path = points.iter().map(|&(x, y)| point(x, y)).collect::<Vec<_>>();
        // Round the exposed ends, including on high-density displays.
        if path.first() != path.last() {
            p.circle_filled(path[0], stroke.width / 2., color);
            p.circle_filled(path[path.len() - 1], stroke.width / 2., color);
        }
        p.line(path, stroke);
    };
    let panel = || {
        p.rect_stroke(
            Rect::from_two_pos(point(2, 4), point(22, 20)),
            3. * scale,
            stroke,
            StrokeKind::Middle,
        );
    };
    match name {
        "folder-open" => {
            line(&[
                (2, 17),
                (2, 6),
                (3, 4),
                (9, 4),
                (12, 7),
                (20, 7),
                (22, 8),
                (22, 10),
            ]);
            line(&[
                (2, 17),
                (5, 11),
                (22, 11),
                (19, 19),
                (17, 20),
                (4, 20),
                (2, 19),
                (2, 17),
            ]);
        }
        "folder" | "folder-plus" => {
            line(&[
                (2, 6),
                (3, 4),
                (9, 4),
                (12, 7),
                (20, 7),
                (22, 8),
                (22, 18),
                (21, 20),
                (4, 20),
                (2, 19),
                (2, 6),
            ]);
            if name == "folder-plus" {
                line(&[(9, 13), (15, 13)]);
                line(&[(12, 10), (12, 16)]);
            }
        }
        "file-text" => {
            line(&[
                (4, 5),
                (5, 3),
                (7, 2),
                (14, 2),
                (20, 8),
                (20, 19),
                (19, 21),
                (17, 22),
                (7, 22),
                (5, 21),
                (4, 19),
                (4, 5),
            ]);
            line(&[(14, 2), (14, 7), (15, 8), (20, 8)]);
            line(&[(8, 12), (16, 12)]);
            line(&[(8, 16), (14, 16)]);
        }
        "save" => {
            line(&[
                (3, 5),
                (4, 3),
                (16, 3),
                (21, 8),
                (21, 19),
                (20, 21),
                (5, 21),
                (3, 20),
                (3, 5),
            ]);
            line(&[(8, 3), (8, 9), (15, 9), (15, 3)]);
            line(&[(7, 21), (7, 14), (17, 14), (17, 21)]);
        }
        "export" => {
            line(&[(3, 14), (3, 19), (5, 21), (19, 21), (21, 19), (21, 14)]);
            line(&[(6, 9), (12, 3), (18, 9)]);
            line(&[(12, 3), (12, 16)]);
        }
        "copy" | "duplicate" => {
            p.rect_stroke(
                Rect::from_two_pos(point(8, 8), point(21, 21)),
                2. * scale,
                stroke,
                StrokeKind::Middle,
            );
            line(&[(4, 16), (3, 16), (3, 4), (4, 3), (16, 3), (16, 4)]);
            if name == "duplicate" {
                line(&[(12, 14), (17, 14)]);
                line(&[(14, 12), (14, 17)]);
            }
        }
        "search" => {
            p.circle_stroke(point(10, 10), 7. * scale, stroke);
            line(&[(15, 15), (21, 21)]);
        }
        "external-link" => {
            line(&[
                (10, 5),
                (5, 5),
                (3, 6),
                (3, 19),
                (4, 21),
                (17, 21),
                (19, 20),
                (19, 14),
            ]);
            line(&[(14, 3), (21, 3), (21, 10)]);
            line(&[(21, 3), (10, 14)]);
        }
        "ellipsis" => {
            for x in [5, 12, 19] {
                p.circle_filled(point(x, 12), 1.6 * scale, color);
            }
        }
        "settings" => {
            line(&[
                (10, 2),
                (14, 2),
                (15, 5),
                (17, 6),
                (20, 5),
                (22, 9),
                (20, 11),
                (20, 13),
                (22, 15),
                (20, 19),
                (17, 18),
                (15, 19),
                (14, 22),
                (10, 22),
                (9, 19),
                (7, 18),
                (4, 19),
                (2, 15),
                (4, 13),
                (4, 11),
                (2, 9),
                (4, 5),
                (7, 6),
                (9, 5),
                (10, 2),
            ]);
            p.circle_stroke(point(12, 12), 3.5 * scale, stroke);
        }
        "square-terminal" => {
            panel();
            line(&[(6, 9), (9, 12), (6, 15)]);
            line(&[(12, 15), (17, 15)]);
        }
        "table-2" => {
            panel();
            line(&[(2, 9), (22, 9)]);
            line(&[(2, 15), (22, 15)]);
            line(&[(9, 9), (9, 20)]);
            line(&[(15, 9), (15, 20)]);
        }
        "columns-2" => {
            panel();
            line(&[(12, 4), (12, 20)]);
        }
        "panel-left" => {
            panel();
            line(&[(9, 4), (9, 20)]);
            line(&[(5, 8), (6, 8)]);
            line(&[(5, 11), (6, 11)]);
        }
        "app-window" => {
            panel();
            line(&[(2, 9), (22, 9)]);
            line(&[(6, 6), (7, 6)]);
        }
        "detail" => {
            panel();
            line(&[(7, 9), (17, 9)]);
            line(&[(7, 13), (17, 13)]);
            line(&[(7, 17), (11, 17)]);
        }
        "compare" => {
            line(&[(3, 8), (20, 8), (16, 4)]);
            line(&[(21, 16), (4, 16), (8, 20)]);
        }
        "list" => {
            for y in [5, 12, 19] {
                line(&[(3, y), (4, y)]);
                line(&[(9, y), (21, y)]);
            }
        }
        "filter" => line(&[
            (2, 4),
            (22, 4),
            (14, 13),
            (14, 19),
            (10, 21),
            (10, 13),
            (2, 4),
        ]),
        "refresh-cw" => {
            line(&[(21, 4), (21, 10), (15, 10)]);
            line(&[(3, 20), (3, 14), (9, 14)]);
            line(&[(4, 8), (7, 5), (10, 4), (14, 4), (18, 6), (21, 10)]);
            line(&[(3, 14), (6, 18), (10, 20), (14, 20), (17, 19), (20, 16)]);
        }
        "plus" => {
            line(&[(5, 12), (19, 12)]);
            line(&[(12, 5), (12, 19)]);
        }
        "x" => {
            line(&[(6, 6), (18, 18)]);
            line(&[(6, 18), (18, 6)]);
        }
        "chevron-right" => line(&[(9, 6), (15, 12), (9, 18)]),
        "chevron-down" => line(&[(6, 9), (12, 15), (18, 9)]),
        "arrow-up" => {
            line(&[(5, 11), (12, 4), (19, 11)]);
            line(&[(12, 4), (12, 20)]);
        }
        "arrow-down" => {
            line(&[(5, 13), (12, 20), (19, 13)]);
            line(&[(12, 4), (12, 20)]);
        }
        "arrow-left" => {
            line(&[(11, 5), (4, 12), (11, 19)]);
            line(&[(4, 12), (20, 12)]);
        }
        "arrow-right" => {
            line(&[(13, 5), (20, 12), (13, 19)]);
            line(&[(20, 12), (4, 12)]);
        }
        _ => panel(),
    }
}
