use super::*;
use layout::{HEIGHT, WIDTH};

type Pt = Point<f32>;
fn pixels(p: Pt) -> Point<Pixels> {
    point(px(p.x), px(p.y))
}
fn raw(p: Point<Pixels>) -> Pt {
    point(f32::from(p.x), f32::from(p.y))
}
fn distance(a: Pt, b: Pt) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

#[derive(Clone, Copy)]
pub(super) struct View {
    origin: Pt,
    zoom: f32,
}
impl View {
    fn fit(nodes: &[FlowNode], size: Size<Pixels>) -> Self {
        let w = f32::from(size.width).max(1.);
        let h = f32::from(size.height).max(1.);
        let mut min = point(f32::MAX, f32::MAX);
        let mut max = point(f32::MIN, f32::MIN);
        for n in nodes {
            let x = n.position.x as f32;
            let y = n.position.y as f32;
            min.x = min.x.min(x);
            min.y = min.y.min(y);
            max.x = max.x.max(x + WIDTH);
            max.y = max.y.max(y + HEIGHT);
        }
        let z = (w / (max.x - min.x).max(1.)).min(h / (max.y - min.y).max(1.));
        let zoom = (z / 1.2).clamp(0.25, 1.);
        Self {
            origin: point(
                (w - (max.x + min.x) * zoom) / 2.,
                (h - (max.y + min.y) * zoom) / 2.,
            ),
            zoom,
        }
    }
    fn at(self, n: &FlowNode) -> Pt {
        self.origin
            + point(
                n.position.x as f32 * self.zoom,
                n.position.y as f32 * self.zoom,
            )
    }
    fn port(self, n: &FlowNode, out: bool) -> Pt {
        self.at(n)
            + point(
                if out { WIDTH * self.zoom } else { 0. },
                HEIGHT * self.zoom / 2.,
            )
    }
    fn zoom_at(&mut self, at: Pt, multiplier: f32) {
        let zoom = (self.zoom * multiplier).clamp(0.25, 1.5);
        self.origin = at - (at - self.origin) * (zoom / self.zoom);
        self.zoom = zoom;
    }
}

#[derive(Clone, Copy)]
pub(super) enum Drag {
    Pan(Pt),
    Step(usize, Pt),
    Wire(usize, Pt),
}

#[derive(Clone, Copy)]
struct Curve {
    start: Pt,
    c1: Pt,
    c2: Pt,
    end: Pt,
}
impl Curve {
    fn new(start: Pt, end: Pt) -> Self {
        let x = end.x - start.x;
        let delta = point(if x >= 0. { x / 2. } else { 6.25 * (-x).sqrt() }, 0.);
        Self {
            start,
            c1: start + delta,
            c2: end - delta,
            end,
        }
    }
    fn hit(self, p: Pt) -> bool {
        let steps = ((distance(self.start, self.c1)
            + distance(self.c1, self.c2)
            + distance(self.c2, self.end))
            / 5.)
            .ceil()
            .clamp(10., 2048.) as usize;
        (0..=steps).any(|i| {
            let t = i as f32 / steps as f32;
            let s = 1. - t;
            distance(
                p,
                self.start * s.powi(3)
                    + self.c1 * (3. * s * s * t)
                    + self.c2 * (3. * s * t * t)
                    + self.end * t.powi(3),
            ) <= 12.
        })
    }
    fn paint(self, offset: Point<Pixels>, zoom: f32, active: bool, window: &mut Window) {
        let pos = |p| pixels(p) + offset;
        let mut line = PathBuilder::stroke(px((2. * zoom).max(1.)));
        line.move_to(pos(self.start));
        line.cubic_bezier_to(pos(self.end), pos(self.c1), pos(self.c2));
        let color = rgb(if active { 0xe76a30 } else { 0x8e8e8c });
        if let Ok(path) = line.build() {
            window.paint_path(path, color);
        }
        let mut arrow = PathBuilder::fill();
        arrow.move_to(pos(self.end));
        arrow.line_to(pos(self.end - point(14., 6.) * zoom));
        arrow.line_to(pos(self.end - point(14., -6.) * zoom));
        arrow.close();
        if let Ok(path) = arrow.build() {
            window.paint_path(path, color);
        }
    }
}

fn edges(flow: &Flow, view: View) -> Vec<(usize, usize, Curve)> {
    let mut list = Vec::new();
    for (b, target) in flow.nodes.iter().enumerate() {
        for id in &target.depends_on {
            if let Some(a) = flow.nodes.iter().position(|node| &node.id == id) {
                list.push((
                    a,
                    b,
                    Curve::new(view.port(&flow.nodes[a], true), view.port(target, false)),
                ));
            }
        }
    }
    list
}

fn card(n: &FlowNode, i: usize, view: View, selected: bool) -> Div {
    let p = view.at(n);
    let z = view.zoom;
    let port = |x: f32| {
        div()
            .absolute()
            .left(px(x * z - 5.))
            .top(px(HEIGHT * z / 2. - 5.))
            .size(px(10.))
            .cursor_crosshair()
            .rounded_full()
            .bg(rgb(0x272727))
            .border_2()
            .border_color(rgb(if selected { 0xe2935e } else { 0x787876 }))
    };
    let name = if n.name.is_empty() {
        "Untitled".to_string()
    } else {
        n.name.clone()
    };
    let model = if n.model.is_empty() {
        "Default model".to_string()
    } else {
        n.model.clone()
    };
    col()
        .absolute()
        .left(px(p.x))
        .top(px(p.y))
        .w(px(WIDTH * z))
        .h(px(HEIGHT * z))
        .p(px(16. * z))
        .cursor_move()
        .rounded(px(8. * z))
        .border_1()
        .border_color(rgb(if selected { 0xd69b6b } else { 0x4a4a48 }))
        .bg(rgb(0x272727))
        .child(
            row()
                .justify_between()
                .mb(px(12. * z))
                .child(
                    row()
                        .justify_center()
                        .size(px(32. * z))
                        .border_1()
                        .border_color(rgb(0x393937))
                        .rounded(px(6. * z))
                        .bg(rgb(0x272727))
                        .child(icon("robot", 20. * z, 0x9c9c9a)),
                )
                .child(
                    muted(format!("{:02}", i + 1))
                        .text_size(px(12. * z))
                        .line_height(px(16. * z)),
                ),
        )
        .child(
            label(name)
                .truncate()
                .text_size(px(12. * z))
                .line_height(px(20. * z))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            muted(format!(
                "{}   ·   {}",
                inspector::agent_name(&n.agent),
                if n.access == "write" { "Write" } else { "Read" }
            ))
            .text_size(px(12. * z))
            .line_height(px(16. * z))
            .mt(px(4. * z)),
        )
        .child(
            muted(model)
                .truncate()
                .mt(px(12. * z))
                .text_size(px(12. * z))
                .line_height(px(16. * z)),
        )
        .child(port(0.))
        .child(port(WIDTH))
}

impl Desktop {
    fn pointer(&self, pos: Point<Pixels>) -> Pt {
        raw(pos - self.flow.bounds.get().origin)
    }
    fn begin_drag(&mut self, pos: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some((_, f)) = self.current_flow() else {
            return;
        };
        let p = self.pointer(pos);
        let v = self
            .flow
            .view
            .unwrap_or_else(|| View::fit(&f.nodes, self.flow.bounds.get().size));
        self.flow.view = Some(v);
        if let Some(focus) = &self.flow.focus {
            focus.focus(window, cx);
        }
        self.flow.menu = None;
        self.flow.edge = None;
        cx.notify();
        for (i, n) in f.nodes.iter().enumerate().rev() {
            if distance(p, v.port(n, true)) < 12. {
                self.flow.drag = Some(Drag::Wire(i, p));
                return;
            }
            let d = p - v.at(n);
            if d.x >= 0. && d.y >= 0. && d.x < WIDTH * v.zoom && d.y < HEIGHT * v.zoom {
                // Let a drag finish before the inspector changes the canvas width.
                self.flow.drag = Some(Drag::Step(i, p));
                return;
            }
        }
        self.flow.selected = None;
        if let Some((a, b, _)) = edges(&f, v).into_iter().find(|(_, _, curve)| curve.hit(p)) {
            self.flow.edge = Some((a, b));
        } else {
            self.flow.drag = Some(Drag::Pan(p));
        }
    }
    fn move_drag(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.busy || event.pressed_button != Some(MouseButton::Left) {
            self.flow.drag = None;
            return;
        }
        let p = self.pointer(event.position);
        let Some(view) = self.flow.view.as_mut() else {
            return;
        };
        match self.flow.drag {
            None => return,
            Some(Drag::Pan(last)) => {
                view.origin += p - last;
                self.flow.drag = Some(Drag::Pan(p));
            }
            Some(Drag::Step(i, last)) => {
                if distance(last, p) < 1. {
                    return;
                }
                let d = (p - last) * (1. / view.zoom);
                self.flow.drag = Some(Drag::Step(i, p));
                self.edit_flow(cx, |f| {
                    let pos = &mut f.nodes[i].position;
                    pos.x += f64::from(d.x);
                    pos.y += f64::from(d.y);
                });
            }
            Some(Drag::Wire(i, _)) => self.flow.drag = Some(Drag::Wire(i, p)),
        }
        cx.notify();
    }
    fn end_drag(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.flow.drag.take() else {
            return;
        };
        if let Drag::Step(i, _) = drag {
            self.flow.selected = Some(i);
        }
        if let Drag::Wire(i, _) = drag
            && let Some(view) = self.flow.view
            && let Some((_, f)) = self.current_flow()
            && let Some(j) = f
                .nodes
                .iter()
                .position(|n| distance(self.pointer(pos), view.port(n, false)) <= 18.)
        {
            self.change_graph(cx, |f| layout::connect(f, i, j));
        }
        cx.notify();
    }
    fn zoom_at(&mut self, pos: Pt, factor: f32, cx: &mut Context<Self>) {
        if let Some((_, flow)) = self.current_flow() {
            let size = self.flow.bounds.get().size;
            self.flow
                .view
                .get_or_insert_with(|| View::fit(&flow.nodes, size))
                .zoom_at(pos, factor);
            cx.notify();
        }
    }
    pub(super) fn canvas_view(&mut self, f: &Flow, cx: &mut Context<Self>) -> AnyElement {
        let base = col()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(rgb(0x181818))
            .overflow_hidden();
        if f.nodes.is_empty() {
            let help = "Add a step, choose an agent and write its instructions. Connect outputs to set the order.";
            return base
                .items_center()
                .justify_center()
                .gap_3()
                .p_6()
                .child(
                    row()
                        .justify_center()
                        .size(px(64.))
                        .bg(rgb(0x272727))
                        .rounded(px(12.))
                        .border_1()
                        .border_color(rgb(0x393937))
                        .child(icon("git-branch", 32., 0x939391)),
                )
                .child(label("Your workflow starts here").font_weight(FontWeight::MEDIUM))
                .child(muted(help).text_center().max_w(px(400.)))
                .child(button(
                    "first-step",
                    "Add first step",
                    true,
                    cx,
                    |s, _, cx| s.add_step(cx),
                ))
                .into_any_element();
        }
        let measured = self.flow.bounds.clone();
        let v = self
            .flow
            .view
            .unwrap_or_else(|| View::fit(&f.nodes, measured.get().size));
        let selected = self.flow.selected;
        let edge = self.flow.edge;
        let mut lines = edges(f, v);
        if let Some(Drag::Wire(i, p)) = self.flow.drag {
            lines.push((i, i, Curve::new(v.port(&f.nodes[i], true), p)));
        }
        let drawing = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                if measured.replace(bounds).size != bounds.size {
                    window.request_animation_frame();
                }
                let gap = 24. * v.zoom;
                let mut x = v.origin.x.rem_euclid(gap);
                while x < f32::from(bounds.size.width) {
                    let mut y = v.origin.y.rem_euclid(gap);
                    while y < f32::from(bounds.size.height) {
                        window.paint_quad(fill(
                            Bounds::new(
                                bounds.origin + point(px(x), px(y)),
                                size(px(1.5), px(1.5)),
                            ),
                            rgb(0x363636),
                        ));
                        y += gap;
                    }
                    x += gap;
                }
                for (a, b, line) in lines {
                    line.paint(
                        bounds.origin,
                        v.zoom,
                        a == b
                            || selected == Some(a)
                            || selected == Some(b)
                            || edge == Some((a, b)),
                        window,
                    );
                }
            },
        )
        .absolute()
        .size_full();
        let focus = self
            .flow
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let surface = div()
            .absolute()
            .size_full()
            .track_focus(&focus)
            .child(drawing)
            .children(
                f.nodes
                    .iter()
                    .enumerate()
                    .map(|(i, n)| card(n, i, v, selected == Some(i))),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, w, cx| s.begin_drag(e.position, w, cx)),
            )
            .on_mouse_move(cx.listener(|s, e, _, cx| s.move_drag(e, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, e: &MouseUpEvent, _, cx| s.end_drag(e.position, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| {
                    s.flow.drag = None;
                    cx.notify();
                }),
            )
            .on_pinch(cx.listener(|s, e: &PinchEvent, _, cx| {
                s.zoom_at(s.pointer(e.position), 1. + e.delta, cx);
                cx.stop_propagation();
            }))
            .on_scroll(cx.listener(|s, e: &ScrollEvent, _, cx| {
                let delta = raw(e.delta.pixel_delta(px(16.)));
                s.zoom_at(s.pointer(e.position), (delta.y * 0.002).exp(), cx);
                cx.stop_propagation();
            }))
            .on_key_down(cx.listener(
                |s, e: &KeyDownEvent, _, cx| match e.keystroke.key.as_str() {
                    "delete" | "backspace" => {
                        s.remove_selection(cx);
                        cx.stop_propagation();
                    }
                    "escape" => {
                        s.flow.selected = None;
                        s.flow.drag = None;
                        s.flow.edge = None;
                        cx.notify();
                    }
                    _ => {}
                },
            ));
        let mut controls = col().absolute().left_3().bottom_3();
        for (name, factor) in [("plus", 1.2), ("minus", 1. / 1.2), ("corners-out", 0.)] {
            controls = controls.child(
                row()
                    .id(name)
                    .justify_center()
                    .bg(rgb(0x272727))
                    .size(px(28.))
                    .border_1()
                    .border_color(rgb(0x464644))
                    .cursor_pointer()
                    .child(icon(name, 16., 0xb4b4b2))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if factor == 0. {
                            s.flow.view = None;
                            cx.notify();
                        } else {
                            let size = s.flow.bounds.get().size;
                            s.zoom_at(
                                point(f32::from(size.width) / 2., f32::from(size.height) / 2.),
                                factor,
                                cx,
                            );
                        }
                    })),
            );
        }
        base.child(surface)
            .child(controls)
            .child(
                row()
                    .absolute()
                    .bottom_4()
                    .left(px(48.))
                    .right_0()
                    .justify_center()
                    .gap_1()
                    .child(icon("arrows-out", 14., 0x939391))
                    .child(muted("Drag to move · Connect the dots · Delete to remove")),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Curve, View, distance, point};
    #[test]
    fn cursor_anchor_does_not_move_during_zoom() {
        let mut v = View {
            origin: point(10., 30.),
            zoom: 0.5,
        };
        let cursor = point(50., 80.);
        let point_before = (cursor - v.origin) * (1. / v.zoom);
        v.zoom_at(cursor, 4.);
        assert_eq!(v.zoom, 1.5);
        assert!(distance(v.origin + point_before * v.zoom, cursor) < 0.001);
    }
    #[test]
    fn curve_has_selectable_stroke_not_a_rectangular_hitbox() {
        let c = Curve::new(point(0., 0.), point(200., 120.));
        assert!(c.hit(point(100., 60.)));
        assert!(!c.hit(point(0., 120.)));
    }
}
