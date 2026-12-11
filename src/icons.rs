use std::f32::consts::PI;

use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2, pos2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Hamburger,
    Search,
    User,
    Group,
    Megaphone,
    Contacts,
    Phone,
    Bookmark,
    ArchiveBox,
    Envelope,
    Gear,
    Moon,
    Ghost,
    Star,
    Bell,
    Lock,
    ChatBubble,
    Folder,
    Sliders,
    Speaker,
    Battery,
    Language,
    Eye,
    Close,
    Back,
    Pencil,
    Qr,
    DotsVertical,
    DoubleCheck,
    Pin,
    Send,
    Link,
    Calendar,
    ChevronUp,
    ChevronDown,
    Sort,
    Trash,
    Question,
    Paperclip,
    MutualArrows,
    Emoji,
    Document,
    Download,
    ShieldStar,
    ClipboardHistory,
    SidebarRight,
    WindowMin,
    WindowMax,
    WindowRestore,
    WindowClose,
}

pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let stroke = Stroke::new((s * 0.095).clamp(1.25, 2.0), color);
    let thin = Stroke::new((s * 0.08).clamp(1.1, 1.7), color);

    match icon {
        Icon::Hamburger => {
            let hw = s * 0.36;
            for dy in [-s * 0.24, 0.0, s * 0.24] {
                painter.line_segment([pos2(c.x - hw, c.y + dy), pos2(c.x + hw, c.y + dy)], stroke);
            }
        }
        Icon::Search => {
            let rc = pos2(c.x - s * 0.08, c.y - s * 0.08);
            let r = s * 0.27;
            painter.circle_stroke(rc, r, stroke);
            let start = pos2(rc.x + r * 0.72, rc.y + r * 0.72);
            let end = pos2(c.x + s * 0.36, c.y + s * 0.36);
            painter.line_segment([start, end], stroke);
        }
        Icon::User => {
            painter.circle_stroke(pos2(c.x, c.y - s * 0.16), s * 0.17, stroke);
            let pts: Vec<Pos2> = (0..=8)
                .map(|i| {
                    let t = PI + (i as f32 / 8.0) * PI;
                    pos2(c.x + t.cos() * s * 0.31, c.y + s * 0.32 + t.sin() * s * 0.22)
                })
                .collect();
            painter.add(egui::Shape::line(pts, stroke));
        }
        Icon::Group => {
            painter.circle_stroke(pos2(c.x - s * 0.12, c.y - s * 0.15), s * 0.14, thin);
            painter.circle_stroke(pos2(c.x + s * 0.16, c.y - s * 0.12), s * 0.11, thin);
            let pts1: Vec<Pos2> = (0..=8)
                .map(|i| {
                    let t = PI + (i as f32 / 8.0) * PI;
                    pos2(
                        c.x - s * 0.12 + t.cos() * s * 0.24,
                        c.y + s * 0.30 + t.sin() * s * 0.18,
                    )
                })
                .collect();
            painter.add(egui::Shape::line(pts1, thin));
            let pts2: Vec<Pos2> = (0..=6)
                .map(|i| {
                    let t = PI * 1.35 + (i as f32 / 6.0) * (PI * 0.65);
                    pos2(
                        c.x + s * 0.16 + t.cos() * s * 0.20,
                        c.y + s * 0.28 + t.sin() * s * 0.15,
                    )
                })
                .collect();
            painter.add(egui::Shape::line(pts2, thin));
        }
        Icon::Megaphone => {
            let poly = vec![
                pos2(c.x - s * 0.32, c.y - s * 0.08),
                pos2(c.x + s * 0.26, c.y - s * 0.28),
                pos2(c.x + s * 0.26, c.y + s * 0.18),
                pos2(c.x - s * 0.32, c.y + s * 0.06),
            ];
            painter.add(egui::Shape::closed_line(poly, thin));
            painter.line_segment(
                [
                    pos2(c.x - s * 0.18, c.y + s * 0.09),
                    pos2(c.x - s * 0.10, c.y + s * 0.30),
                ],
                thin,
            );
        }
        Icon::Contacts => {
            painter.circle_stroke(pos2(c.x, c.y - s * 0.17), s * 0.16, stroke);
            let pts: Vec<Pos2> = (0..=8)
                .map(|i| {
                    let t = PI + (i as f32 / 8.0) * PI;
                    pos2(c.x + t.cos() * s * 0.29, c.y + s * 0.31 + t.sin() * s * 0.21)
                })
                .collect();
            painter.add(egui::Shape::line(pts, stroke));
        }
        Icon::Phone => {
            let pts = vec![
                pos2(c.x - s * 0.24, c.y - s * 0.28),
                pos2(c.x - s * 0.10, c.y - s * 0.14),
                pos2(c.x - s * 0.16, c.y - s * 0.02),
                pos2(c.x + s * 0.02, c.y + s * 0.16),
                pos2(c.x + s * 0.14, c.y + s * 0.10),
                pos2(c.x + s * 0.28, c.y + s * 0.24),
                pos2(c.x + s * 0.18, c.y + s * 0.32),
                pos2(c.x - s * 0.12, c.y + s * 0.18),
                pos2(c.x - s * 0.32, c.y - s * 0.16),
            ];
            painter.add(egui::Shape::closed_line(pts, thin));
        }
        Icon::Bookmark => {
            let poly = vec![
                pos2(c.x - s * 0.22, c.y - s * 0.32),
                pos2(c.x + s * 0.22, c.y - s * 0.32),
                pos2(c.x + s * 0.22, c.y + s * 0.32),
                pos2(c.x, c.y + s * 0.16),
                pos2(c.x - s * 0.22, c.y + s * 0.32),
            ];
            painter.add(egui::Shape::closed_line(poly, stroke));
        }
        Icon::ArchiveBox => {
            let top = Rect::from_min_max(
                pos2(c.x - s * 0.34, c.y - s * 0.30),
                pos2(c.x + s * 0.34, c.y - s * 0.12),
            );
            let body = Rect::from_min_max(
                pos2(c.x - s * 0.28, c.y - s * 0.12),
                pos2(c.x + s * 0.28, c.y + s * 0.30),
            );
            painter.rect_stroke(top, CornerRadius::same(2), stroke, egui::StrokeKind::Inside);
            painter.rect_stroke(body, CornerRadius::same(2), stroke, egui::StrokeKind::Inside);
            painter.line_segment(
                [pos2(c.x, c.y - s * 0.02), pos2(c.x, c.y + s * 0.18)],
                thin,
            );
            painter.line_segment(
                [
                    pos2(c.x - s * 0.10, c.y + s * 0.09),
                    pos2(c.x, c.y + s * 0.19),
                ],
                thin,
            );
            painter.line_segment(
                [
                    pos2(c.x + s * 0.10, c.y + s * 0.09),
                    pos2(c.x, c.y + s * 0.19),
                ],
                thin,
            );
        }
        Icon::Envelope => {
            let r = Rect::from_center_size(c, Vec2::new(s * 0.66, s * 0.48));
            painter.rect_stroke(r, CornerRadius::same(2), stroke, egui::StrokeKind::Inside);
            painter.line_segment([r.left_top(), pos2(c.x, c.y + s * 0.04)], thin);
            painter.line_segment([r.right_top(), pos2(c.x, c.y + s * 0.04)], thin);
        }
        Icon::Gear => {
            painter.circle_stroke(c, s * 0.14, stroke);
            painter.circle_stroke(c, s * 0.27, thin);
            for i in 0..8 {
                let a = (i as f32) * PI / 4.0;
                let p1 = pos2(c.x + a.cos() * s * 0.26, c.y + a.sin() * s * 0.26);
                let p2 = pos2(c.x + a.cos() * s * 0.36, c.y + a.sin() * s * 0.36);
                painter.line_segment([p1, p2], stroke);
            }
        }
        Icon::Moon => {
            let pts: Vec<Pos2> = (0..=14)
                .map(|i| {
                    let a = 0.55 + (i as f32 / 14.0) * (1.55 * PI);
                    pos2(c.x + a.cos() * s * 0.31, c.y + a.sin() * s * 0.31)
                })
                .collect();
            painter.add(egui::Shape::line(pts, stroke));
            let inner: Vec<Pos2> = (0..=10)
                .map(|i| {
                    let a = 1.9 + (i as f32 / 10.0) * (0.95 * PI);
                    pos2(
                        c.x + s * 0.14 + a.cos() * s * 0.24,
                        c.y - s * 0.08 + a.sin() * s * 0.24,
                    )
                })
                .collect();
            painter.add(egui::Shape::line(inner, stroke));
        }
        Icon::Ghost => {
            let mut pts = Vec::new();
            for i in 0..=10 {
                let a = PI + (i as f32 / 10.0) * PI;
                pts.push(pos2(
                    c.x + a.cos() * s * 0.28,
                    c.y - s * 0.04 + a.sin() * s * 0.28,
                ));
            }
            pts.push(pos2(c.x + s * 0.28, c.y + s * 0.30));
            pts.push(pos2(c.x + s * 0.14, c.y + s * 0.21));
            pts.push(pos2(c.x, c.y + s * 0.30));
            pts.push(pos2(c.x - s * 0.14, c.y + s * 0.21));
            pts.push(pos2(c.x - s * 0.28, c.y + s * 0.30));
            painter.add(egui::Shape::closed_line(pts, thin));
            painter.circle_filled(pos2(c.x - s * 0.09, c.y - s * 0.05), s * 0.05, color);
            painter.circle_filled(pos2(c.x + s * 0.09, c.y - s * 0.05), s * 0.05, color);
        }
        Icon::Star => {
            let mut pts = Vec::with_capacity(10);
            for i in 0..10 {
                let a = -PI / 2.0 + (i as f32) * PI / 5.0;
                let r = if i % 2 == 0 { s * 0.35 } else { s * 0.15 };
                pts.push(pos2(c.x + a.cos() * r, c.y + a.sin() * r));
            }
            painter.add(egui::Shape::closed_line(pts, thin));
        }
        Icon::Bell => {
            let mut pts = Vec::new();
            for i in 0..=8 {
                let a = PI + (i as f32 / 8.0) * PI;
                pts.push(pos2(
                    c.x + a.cos() * s * 0.24,
                    c.y - s * 0.05 + a.sin() * s * 0.24,
                ));
            }
            pts.push(pos2(c.x + s * 0.30, c.y + s * 0.20));
            pts.push(pos2(c.x - s * 0.30, c.y + s * 0.20));
            painter.add(egui::Shape::closed_line(pts, thin));
            painter.circle_filled(pos2(c.x, c.y + s * 0.30), s * 0.06, color);
        }
        Icon::Lock => {
            let body = Rect::from_min_max(
                pos2(c.x - s * 0.25, c.y - s * 0.04),
                pos2(c.x + s * 0.25, c.y + s * 0.32),
            );
            painter.rect_stroke(body, CornerRadius::same(3), stroke, egui::StrokeKind::Inside);
            let shackle: Vec<Pos2> = (0..=8)
                .map(|i| {
                    let a = PI + (i as f32 / 8.0) * PI;
                    pos2(c.x + a.cos() * s * 0.15, c.y - s * 0.04 + a.sin() * s * 0.24)
                })
                .collect();
            painter.add(egui::Shape::line(shackle, stroke));
        }
        Icon::ChatBubble => {
            painter.circle_stroke(pos2(c.x, c.y - s * 0.03), s * 0.29, stroke);
            painter.line_segment(
                [
                    pos2(c.x - s * 0.18, c.y + s * 0.22),
                    pos2(c.x - s * 0.30, c.y + s * 0.32),
                ],
                stroke,
            );
        }
        Icon::Folder => {
            let pts = vec![
                pos2(c.x - s * 0.32, c.y - s * 0.26),
                pos2(c.x - s * 0.06, c.y - s * 0.26),
                pos2(c.x + s * 0.02, c.y - s * 0.16),
                pos2(c.x + s * 0.32, c.y - s * 0.16),
                pos2(c.x + s * 0.32, c.y + s * 0.26),
                pos2(c.x - s * 0.32, c.y + s * 0.26),
            ];
            painter.add(egui::Shape::closed_line(pts, thin));
        }
        Icon::Sliders => {
            for (dy, kx) in [(-s * 0.22, -s * 0.10), (0.0, s * 0.14), (s * 0.22, -s * 0.04)] {
                painter.line_segment(
                    [pos2(c.x - s * 0.34, c.y + dy), pos2(c.x + s * 0.34, c.y + dy)],
                    thin,
                );
                painter.circle_filled(pos2(c.x + kx, c.y + dy), s * 0.075, color);
            }
        }
        Icon::Speaker => {
            let pts = vec![
                pos2(c.x - s * 0.30, c.y - s * 0.10),
                pos2(c.x - s * 0.14, c.y - s * 0.10),
                pos2(c.x + s * 0.04, c.y - s * 0.26),
                pos2(c.x + s * 0.04, c.y + s * 0.26),
                pos2(c.x - s * 0.14, c.y + s * 0.10),
                pos2(c.x - s * 0.30, c.y + s * 0.10),
            ];
            painter.add(egui::Shape::closed_line(pts, thin));
            painter.line_segment(
                [
                    pos2(c.x + s * 0.18, c.y - s * 0.14),
                    pos2(c.x + s * 0.18, c.y + s * 0.14),
                ],
                thin,
            );
            painter.line_segment(
                [
                    pos2(c.x + s * 0.29, c.y - s * 0.22),
                    pos2(c.x + s * 0.29, c.y + s * 0.22),
                ],
                thin,
            );
        }
        Icon::Battery => {
            let body = Rect::from_min_max(
                pos2(c.x - s * 0.34, c.y - s * 0.19),
                pos2(c.x + s * 0.24, c.y + s * 0.19),
            );
            painter.rect_stroke(body, CornerRadius::same(2), stroke, egui::StrokeKind::Inside);
            painter.line_segment(
                [
                    pos2(c.x + s * 0.32, c.y - s * 0.09),
                    pos2(c.x + s * 0.32, c.y + s * 0.09),
                ],
                stroke,
            );
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(c.x - s * 0.22, c.y - s * 0.08),
                    pos2(c.x + s * 0.06, c.y + s * 0.08),
                ),
                CornerRadius::same(1),
                color,
            );
        }
        Icon::Language => {
            painter.circle_stroke(c, s * 0.32, thin);
            painter.line_segment([pos2(c.x - s * 0.32, c.y), pos2(c.x + s * 0.32, c.y)], thin);
            painter.line_segment([pos2(c.x, c.y - s * 0.32), pos2(c.x, c.y + s * 0.32)], thin);
        }
        Icon::Eye => {
            let top: Vec<Pos2> = (0..=8)
                .map(|i| {
                    let t = -1.0 + 2.0 * (i as f32 / 8.0);
                    pos2(c.x + t * s * 0.36, c.y - (1.0 - t * t) * s * 0.22)
                })
                .collect();
            let bot: Vec<Pos2> = (0..=8)
                .map(|i| {
                    let t = -1.0 + 2.0 * (i as f32 / 8.0);
                    pos2(c.x + t * s * 0.36, c.y + (1.0 - t * t) * s * 0.22)
                })
                .collect();
            painter.add(egui::Shape::line(top, thin));
            painter.add(egui::Shape::line(bot, thin));
            painter.circle_filled(c, s * 0.11, color);
        }
        Icon::Close => {
            let d = s * 0.26;
            painter.line_segment([pos2(c.x - d, c.y - d), pos2(c.x + d, c.y + d)], stroke);
            painter.line_segment([pos2(c.x + d, c.y - d), pos2(c.x - d, c.y + d)], stroke);
        }
        Icon::Back => {
            painter.line_segment(
                [pos2(c.x - s * 0.30, c.y), pos2(c.x + s * 0.30, c.y)],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - s * 0.30, c.y),
                    pos2(c.x - s * 0.04, c.y - s * 0.24),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - s * 0.30, c.y),
                    pos2(c.x - s * 0.04, c.y + s * 0.24),
                ],
                stroke,
            );
        }
        Icon::Pencil => {
            painter.line_segment(
                [
                    pos2(c.x - s * 0.26, c.y + s * 0.26),
                    pos2(c.x + s * 0.24, c.y - s * 0.24),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - s * 0.28, c.y + s * 0.28),
                    pos2(c.x - s * 0.10, c.y + s * 0.26),
                ],
                thin,
            );
        }
        Icon::Qr => {
            let q = s * 0.24;
            for (dx, dy) in [(-q, -q), (q * 0.2, -q), (-q, q * 0.2)] {
                let r = Rect::from_min_size(pos2(c.x + dx, c.y + dy), Vec2::splat(q * 0.85));
                painter.rect_stroke(r, CornerRadius::same(1), thin, egui::StrokeKind::Inside);
            }
            painter.rect_filled(
                Rect::from_min_size(pos2(c.x + q * 0.35, c.y + q * 0.35), Vec2::splat(q * 0.65)),
                CornerRadius::same(1),
                color,
            );
        }
        Icon::DotsVertical => {
            for dy in [-s * 0.26, 0.0, s * 0.26] {
                painter.circle_filled(pos2(c.x, c.y + dy), s * 0.075, color);
            }
        }
        Icon::DoubleCheck => {
            let p1 = pos2(c.x - s * 0.38, c.y + s * 0.04);
            let p2 = pos2(c.x - s * 0.18, c.y + s * 0.24);
            let p3 = pos2(c.x + s * 0.16, c.y - s * 0.22);
            painter.line_segment([p1, p2], thin);
            painter.line_segment([p2, p3], thin);
            let q2 = pos2(c.x + s * 0.06, c.y + s * 0.24);
            let q3 = pos2(c.x + s * 0.38, c.y - s * 0.22);
            painter.line_segment([pos2(c.x - s * 0.06, c.y + s * 0.12), q2], thin);
            painter.line_segment([q2, q3], thin);
        }
        Icon::Pin => {
            painter.circle_stroke(pos2(c.x + s * 0.10, c.y - s * 0.10), s * 0.14, thin);
            painter.line_segment(
                [
                    pos2(c.x, c.y),
                    pos2(c.x - s * 0.24, c.y + s * 0.24),
                ],
                thin,
            );
        }
        Icon::Send => {
            let poly = vec![
                pos2(c.x - s * 0.34, c.y - s * 0.28),
                pos2(c.x + s * 0.36, c.y),
                pos2(c.x - s * 0.34, c.y + s * 0.28),
                pos2(c.x - s * 0.18, c.y),
            ];
            painter.add(egui::Shape::convex_polygon(poly, color, Stroke::NONE));
        }
        Icon::Link => {
            let r1 = Rect::from_center_size(pos2(c.x - s * 0.12, c.y), Vec2::new(s * 0.36, s * 0.22));
            let r2 = Rect::from_center_size(pos2(c.x + s * 0.12, c.y), Vec2::new(s * 0.36, s * 0.22));
            painter.rect_stroke(r1, CornerRadius::same(5), thin, egui::StrokeKind::Inside);
            painter.rect_stroke(r2, CornerRadius::same(5), thin, egui::StrokeKind::Inside);
        }
        Icon::Calendar => {
            let r = Rect::from_center_size(pos2(c.x, c.y + s * 0.04), Vec2::new(s * 0.62, s * 0.56));
            painter.rect_stroke(r, CornerRadius::same(2), thin, egui::StrokeKind::Inside);
            painter.line_segment(
                [
                    pos2(r.left(), r.top() + s * 0.16),
                    pos2(r.right(), r.top() + s * 0.16),
                ],
                thin,
            );
        }
        Icon::ChevronUp => {
            painter.line_segment(
                [
                    pos2(c.x - s * 0.24, c.y + s * 0.12),
                    pos2(c.x, c.y - s * 0.12),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x, c.y - s * 0.12),
                    pos2(c.x + s * 0.24, c.y + s * 0.12),
                ],
                stroke,
            );
        }
        Icon::ChevronDown => {
            painter.line_segment(
                [
                    pos2(c.x - s * 0.24, c.y - s * 0.12),
                    pos2(c.x, c.y + s * 0.12),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x, c.y + s * 0.12),
                    pos2(c.x + s * 0.24, c.y - s * 0.12),
                ],
                stroke,
            );
        }
        Icon::Sort => {
            for (i, w) in [(0, 0.32), (1, 0.22), (2, 0.12)] {
                let y = c.y - s * 0.20 + (i as f32) * s * 0.20;
                painter.line_segment([pos2(c.x - s * 0.32, y), pos2(c.x - s * 0.32 + s * w * 2.0, y)], thin);
            }
        }
        Icon::Trash => {
            // Crisp trash bin with top handle, lid bar, tapered body, and two vertical ribs
            let handle = Rect::from_min_max(
                pos2(c.x - s * 0.11, c.y - s * 0.30),
                pos2(c.x + s * 0.11, c.y - s * 0.19),
            );
            painter.rect_stroke(handle, CornerRadius::same(1), thin, egui::StrokeKind::Inside);
            painter.line_segment(
                [
                    pos2(c.x - s * 0.30, c.y - s * 0.19),
                    pos2(c.x + s * 0.30, c.y - s * 0.19),
                ],
                stroke,
            );
            let body = Rect::from_min_max(
                pos2(c.x - s * 0.22, c.y - s * 0.19),
                pos2(c.x + s * 0.22, c.y + s * 0.31),
            );
            painter.rect_stroke(body, CornerRadius::same(3), thin, egui::StrokeKind::Inside);
            for dx in [-s * 0.08, s * 0.08] {
                painter.line_segment(
                    [pos2(c.x + dx, c.y - s * 0.07), pos2(c.x + dx, c.y + s * 0.20)],
                    thin,
                );
            }
        }
        Icon::Question => {
            painter.circle_stroke(c, s * 0.30, thin);
            painter.text(
                c,
                egui::Align2::CENTER_CENTER,
                "?",
                egui::FontId::proportional(s * 0.55),
                color,
            );
        }
        Icon::Paperclip => {
            let pts = vec![
                pos2(c.x + s * 0.14, c.y - s * 0.24),
                pos2(c.x - s * 0.14, c.y + s * 0.04),
                pos2(c.x - s * 0.14, c.y + s * 0.18),
                pos2(c.x - s * 0.02, c.y + s * 0.26),
                pos2(c.x + s * 0.14, c.y + s * 0.14),
                pos2(c.x + s * 0.26, c.y - s * 0.14),
                pos2(c.x + s * 0.14, c.y - s * 0.32),
                pos2(c.x - s * 0.04, c.y - s * 0.24),
                pos2(c.x - s * 0.24, c.y - s * 0.04),
            ];
            painter.add(egui::Shape::line(pts, thin));
        }
        Icon::MutualArrows => {
            // Top right-pointing arrow
            let y1 = c.y - s * 0.15;
            painter.line_segment([pos2(c.x - s * 0.30, y1), pos2(c.x + s * 0.28, y1)], thin);
            painter.line_segment(
                [pos2(c.x + s * 0.12, y1 - s * 0.14), pos2(c.x + s * 0.28, y1)],
                thin,
            );
            painter.line_segment(
                [pos2(c.x + s * 0.12, y1 + s * 0.14), pos2(c.x + s * 0.28, y1)],
                thin,
            );
            // Bottom left-pointing arrow
            let y2 = c.y + s * 0.17;
            painter.line_segment([pos2(c.x - s * 0.28, y2), pos2(c.x + s * 0.30, y2)], thin);
            painter.line_segment(
                [pos2(c.x - s * 0.12, y2 - s * 0.14), pos2(c.x - s * 0.28, y2)],
                thin,
            );
            painter.line_segment(
                [pos2(c.x - s * 0.12, y2 + s * 0.14), pos2(c.x - s * 0.28, y2)],
                thin,
            );
        }
        Icon::Emoji => {
            painter.circle_stroke(c, s * 0.34, thin);
            painter.circle_filled(pos2(c.x - s * 0.12, c.y - s * 0.08), s * 0.05, color);
            painter.circle_filled(pos2(c.x + s * 0.12, c.y - s * 0.08), s * 0.05, color);
            let smile: Vec<Pos2> = (0..=8)
                .map(|i| {
                    let a = 0.18 * PI + (i as f32 / 8.0) * (0.64 * PI);
                    pos2(c.x + a.cos() * s * 0.17, c.y + s * 0.02 + a.sin() * s * 0.15)
                })
                .collect();
            painter.add(egui::Shape::line(smile, thin));
        }
        Icon::Document => {
            let pts = vec![
                pos2(c.x - s * 0.26, c.y - s * 0.34),
                pos2(c.x + s * 0.10, c.y - s * 0.34),
                pos2(c.x + s * 0.28, c.y - s * 0.16),
                pos2(c.x + s * 0.28, c.y + s * 0.34),
                pos2(c.x - s * 0.26, c.y + s * 0.34),
            ];
            painter.add(egui::Shape::closed_line(pts, thin));
            painter.line_segment(
                [pos2(c.x - s * 0.14, c.y - s * 0.02), pos2(c.x + s * 0.16, c.y - s * 0.02)],
                thin,
            );
            painter.line_segment(
                [pos2(c.x - s * 0.14, c.y + s * 0.14), pos2(c.x + s * 0.12, c.y + s * 0.14)],
                thin,
            );
        }
        Icon::Download => {
            painter.line_segment(
                [pos2(c.x, c.y - s * 0.30), pos2(c.x, c.y + s * 0.14)],
                stroke,
            );
            painter.line_segment(
                [pos2(c.x - s * 0.18, c.y - s * 0.02), pos2(c.x, c.y + s * 0.16)],
                stroke,
            );
            painter.line_segment(
                [pos2(c.x + s * 0.18, c.y - s * 0.02), pos2(c.x, c.y + s * 0.16)],
                stroke,
            );
            painter.line_segment(
                [pos2(c.x - s * 0.28, c.y + s * 0.30), pos2(c.x + s * 0.28, c.y + s * 0.30)],
                stroke,
            );
        }
        Icon::ShieldStar => {
            // AyuGram-style Ghost / Privacy shield icon (exact Screenshot 5 aesthetic)
            let shield = vec![
                pos2(c.x, c.y - s * 0.34),
                pos2(c.x + s * 0.29, c.y - s * 0.22),
                pos2(c.x + s * 0.27, c.y + s * 0.07),
                pos2(c.x, c.y + s * 0.35),
                pos2(c.x - s * 0.27, c.y + s * 0.07),
                pos2(c.x - s * 0.29, c.y - s * 0.22),
            ];
            painter.add(egui::Shape::closed_line(shield, stroke));
            let mut star = Vec::with_capacity(10);
            for i in 0..10 {
                let a = -PI / 2.0 + (i as f32) * PI / 5.0;
                let r = if i % 2 == 0 { s * 0.15 } else { s * 0.065 };
                star.push(pos2(c.x + a.cos() * r, c.y - s * 0.01 + a.sin() * r));
            }
            painter.add(egui::Shape::closed_line(star, thin));
        }
        Icon::ClipboardHistory => {
            // AyuGram-style Deleted/Edited archive clipboard icon (exact Screenshot 5 aesthetic)
            let board = Rect::from_min_max(
                pos2(c.x - s * 0.25, c.y - s * 0.23),
                pos2(c.x + s * 0.25, c.y + s * 0.33),
            );
            painter.rect_stroke(board, CornerRadius::same(4), stroke, egui::StrokeKind::Inside);
            let clip = Rect::from_min_max(
                pos2(c.x - s * 0.12, c.y - s * 0.32),
                pos2(c.x + s * 0.12, c.y - s * 0.16),
            );
            painter.rect_filled(clip, CornerRadius::same(2), color);
            for dy in [0.0, s * 0.14] {
                painter.line_segment(
                    [pos2(c.x - s * 0.13, c.y + dy), pos2(c.x + s * 0.13, c.y + dy)],
                    thin,
                );
            }
        }
        Icon::SidebarRight => {
            // Authentic Telegram Desktop split-pane info sidebar toggle icon (exact Screenshot 5!)
            let outer = Rect::from_center_size(c, Vec2::new(s * 0.68, s * 0.56));
            painter.rect_stroke(outer, CornerRadius::same(4), stroke, egui::StrokeKind::Inside);
            let split_x = outer.right() - outer.width() * 0.34;
            painter.line_segment(
                [pos2(split_x, outer.top()), pos2(split_x, outer.bottom())],
                stroke,
            );
        }
        Icon::WindowMin => {
            let w_stroke = Stroke::new(1.15, color);
            painter.line_segment([pos2(c.x - 5.0, c.y), pos2(c.x + 5.0, c.y)], w_stroke);
        }
        Icon::WindowMax => {
            let w_stroke = Stroke::new(1.15, color);
            let r = Rect::from_center_size(c, Vec2::splat(9.5));
            painter.rect_stroke(r, CornerRadius::same(1), w_stroke, egui::StrokeKind::Inside);
        }
        Icon::WindowRestore => {
            let w_stroke = Stroke::new(1.15, color);
            let front = Rect::from_center_size(pos2(c.x - 1.2, c.y + 1.2), Vec2::splat(8.0));
            painter.rect_stroke(front, CornerRadius::same(1), w_stroke, egui::StrokeKind::Inside);
            painter.line_segment(
                [pos2(front.left() + 2.0, front.top() - 2.5), pos2(front.right() + 2.5, front.top() - 2.5)],
                w_stroke,
            );
            painter.line_segment(
                [pos2(front.right() + 2.5, front.top() - 2.5), pos2(front.right() + 2.5, front.bottom() - 2.0)],
                w_stroke,
            );
        }
        Icon::WindowClose => {
            let w_stroke = Stroke::new(1.2, color);
            painter.line_segment([pos2(c.x - 4.5, c.y - 4.5), pos2(c.x + 4.5, c.y + 4.5)], w_stroke);
            painter.line_segment([pos2(c.x + 4.5, c.y - 4.5), pos2(c.x - 4.5, c.y + 4.5)], w_stroke);
        }
    }
}

pub fn icon_button(ui: &mut Ui, icon: Icon, size: f32, color: Color32, hover_color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if resp.hovered() {
        ui.painter().circle_filled(
            rect.center(),
            size * 0.5,
            Color32::from_rgba_unmultiplied(255, 255, 255, 16),
        );
    }
    let c = if resp.hovered() { hover_color } else { color };
    paint_icon(ui.painter(), rect.shrink(size * 0.18), icon, c);
    resp
}

/// Authentic Telegram Desktop rounded pill toggle switch.
pub fn telegram_switch(ui: &mut Ui, on: &mut bool, accent: Color32, track_off: Color32) -> Response {
    let desired_size = Vec2::new(36.0, 19.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired_size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let how_on = ui.ctx().animate_bool_responsive(resp.id, *on);
    let track_rect = rect.shrink2(Vec2::new(2.0, 3.0));
    let track_color = if *on { accent } else { track_off };
    ui.painter()
        .rect_filled(track_rect, CornerRadius::same(7), track_color);

    let radius = rect.height() * 0.44;
    let cx = egui::lerp((rect.left() + radius + 1.0)..=(rect.right() - radius - 1.0), how_on);
    let center = pos2(cx, rect.center().y);
    ui.painter().circle_filled(center, radius, Color32::WHITE);
    ui.painter()
        .circle_stroke(center, radius, Stroke::new(1.5, track_color));
    resp
}

pub fn paint_call_arrow(painter: &Painter, rect: Rect, outgoing: bool, missed: bool) {
    let color = if missed {
        Color32::from_rgb(239, 91, 91)
    } else if outgoing {
        Color32::from_rgb(94, 181, 247)
    } else {
        Color32::from_rgb(92, 199, 128)
    };
    let s = rect.width().min(rect.height()) * 0.34;
    let c = rect.center();
    let stroke = Stroke::new(1.5, color);
    if outgoing {
        let a = pos2(c.x - s, c.y + s);
        let b = pos2(c.x + s, c.y - s);
        painter.line_segment([a, b], stroke);
        painter.line_segment([b, pos2(b.x - s * 1.1, b.y)], stroke);
        painter.line_segment([b, pos2(b.x, b.y + s * 1.1)], stroke);
    } else {
        let a = pos2(c.x + s, c.y - s);
        let b = pos2(c.x - s, c.y + s);
        painter.line_segment([a, b], stroke);
        painter.line_segment([b, pos2(b.x + s * 1.1, b.y)], stroke);
        painter.line_segment([b, pos2(b.x, b.y - s * 1.1)], stroke);
    }
}

/// Renders a real, camera-scannable Telegram QR code (`tg://login?token=...`)
/// with quiet zone and centered Telegram paper-plane emblem (EC Level M).
pub fn paint_qr_code(painter: &Painter, rect: Rect, data: &str, accent: Color32) -> bool {
    let Ok(code) = qrcode::QrCode::with_error_correction_level(data.as_bytes(), qrcode::EcLevel::M)
    else {
        return false;
    };

    painter.rect_filled(rect, CornerRadius::same(14), Color32::WHITE);

    let modules = code.width();
    let pad = (rect.width() * 0.08).max(12.0);
    let inner = rect.shrink(pad);
    let side = inner.width().min(inner.height());
    let origin = pos2(
        inner.center().x - side * 0.5,
        inner.center().y - side * 0.5,
    );
    let cell = side / modules as f32;
    let dark = Color32::from_rgb(18, 28, 40);

    // Leave a tiny centered circular clear area for the Telegram emblem (well within EC-M tolerance).
    let logo_r = side * 0.115;
    let center = rect.center();

    for y in 0..modules {
        for x in 0..modules {
            if code[(x, y)] == qrcode::Color::Dark {
                let mr = Rect::from_min_size(
                    pos2(origin.x + x as f32 * cell, origin.y + y as f32 * cell),
                    Vec2::splat(cell + 0.35),
                );
                if mr.center().distance(center) > logo_r + cell * 0.4 {
                    painter.rect_filled(mr, CornerRadius::same(1), dark);
                }
            }
        }
    }

    painter.circle_filled(center, logo_r, Color32::WHITE);
    painter.circle_filled(center, logo_r * 0.84, accent);
    paint_icon(
        painter,
        Rect::from_center_size(center, Vec2::splat(logo_r * 1.05)),
        Icon::Send,
        Color32::WHITE,
    );
    true
}
